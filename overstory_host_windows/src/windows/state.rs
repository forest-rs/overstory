// Copyright 2026 the Overstory Authors
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Retained Win32 window, renderer, and UI host state.
//!
//! Per-window state lives behind a `Box<WindowState>` whose raw pointer is
//! stored in the window's `GWLP_USERDATA` slot.

#![expect(unsafe_code, reason = "wgpu surface creation and Win32 FFI")]

use alloc::{boxed::Box, vec::Vec};
use core::ptr::{self, NonNull};
use std::sync::mpsc::{self, Receiver};

use accesskit::{ActionRequest, TreeUpdate};
use accesskit_windows::{Adapter, QueuedEvents};
use frameclock::{
    Duration as FrameDuration, FrameDemand, FrameOpportunity, FrameWait, HostTime, OutputId,
};
use overstory::{CursorIcon, TimerInstant, Ui};
use overstory_host::{FrameViewport, HostDispatchResult, UiHost};
use overstory_presenter_wgpu::{WgpuPresentResult, WgpuPresenter, WgpuPresenterDescriptor};
use ui_events_windows::{MessageResponse, WindowMessageReducer};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::{
    GWLP_USERDATA, HTCLIENT, SIZE_MINIMIZED, SetWindowLongPtrW, WM_CHAR, WM_CLOSE,
    WM_DISPLAYCHANGE, WM_DPICHANGED, WM_ENTERMENULOOP, WM_ENTERSIZEMOVE, WM_EXITMENULOOP,
    WM_EXITSIZEMOVE, WM_KILLFOCUS, WM_PAINT, WM_SETCURSOR, WM_SETFOCUS, WM_SIZE, WM_TIMER,
    WM_WINDOWPOSCHANGED,
};

use super::{HostResult, input, time::TimeMap, window::client_size};

pub(super) const FALLBACK_REFRESH_INTERVAL: FrameDuration = FrameDuration(16_666_667);
pub(super) const DEFAULT_OUTPUT: OutputId = OutputId(0);

/// The disposition of a message after the state borrow has been released.
pub(crate) enum MessageOutcome {
    /// Forward the message to `DefWindowProcW`.
    Forward,
    /// Forward the parameters adjusted by the native input method.
    ForwardWithParameters(WPARAM, LPARAM),
    /// Return the contained result without default processing.
    Handled(isize),
    /// Destroy the window after restoring its state pointer.
    Close,
}

pub(crate) struct WindowState {
    pub(crate) hwnd: HWND,
    accesskit: Adapter,
    presenter: WgpuPresenter,
    host: UiHost,
    message_reducer: WindowMessageReducer,
    ime: input::Ime,
    accesskit_actions: Receiver<ActionRequest>,
    pending_accesskit_events: Vec<QueuedEvents>,
    scale_factor: f64,
    refresh_interval: FrameDuration,
    cursor: CursorIcon,
    time_map: TimeMap,
    display: super::display::Display,
    drawable: bool,
    modal: bool,
    retry_at: Option<HostTime>,
}

impl WindowState {
    pub(crate) fn new<F>(hwnd: HWND, build_ui: F) -> HostResult<Self>
    where
        F: FnOnce() -> Ui,
    {
        // SAFETY: `hwnd` was just created by `create_window`.
        let scale_factor = unsafe { super::window::dpi_scale_factor(hwnd) };

        let instance = wgpu::Instance::default();
        let target = wgpu::SurfaceTargetUnsafe::RawHandle {
            raw_display_handle: Some(wgpu::rwh::RawDisplayHandle::Windows(
                wgpu::rwh::WindowsDisplayHandle::new(),
            )),
            raw_window_handle: wgpu::rwh::RawWindowHandle::Win32(
                wgpu::rwh::Win32WindowHandle::new(
                    hwnd.0
                        .addr()
                        .cast_signed()
                        .try_into()
                        .expect("window handle to be non-null"),
                ),
            ),
        };
        // SAFETY: `hwnd` is a valid, live top-level window for at least as long as the resulting surface.
        //          The surface is destroyed via dropping `WindowState` before destroying the window.
        let surface = unsafe { instance.create_surface_unsafe(target) }?;

        // SAFETY: `hwnd` is valid.
        let (width, height) = unsafe { client_size(hwnd) }?;
        let presenter = WgpuPresenter::new(
            &instance,
            surface,
            width,
            height,
            WgpuPresenterDescriptor::new("overstory_host_windows"),
        )?;

        let (accesskit_sender, accesskit_actions) = mpsc::channel();
        let accesskit = Adapter::new(
            hwnd,
            false,
            super::accessibility::AccessKitActions::new(hwnd, accesskit_sender),
        );
        let host = input::create_host(build_ui());
        let refresh_interval = Self::refresh_interval(hwnd).unwrap_or(FALLBACK_REFRESH_INTERVAL);

        Ok(Self {
            hwnd,
            accesskit,
            presenter,
            host,
            // SAFETY: the reducer stays in the state of this live HWND on its owning thread.
            message_reducer: unsafe { WindowMessageReducer::new(hwnd.0, scale_factor) },
            ime: input::Ime::default(),
            accesskit_actions,
            pending_accesskit_events: Vec::new(),
            scale_factor,
            refresh_interval,
            cursor: CursorIcon::Default,
            time_map: TimeMap::new(),
            display: super::display::Display::default(),
            drawable: width != 0 && height != 0,
            modal: false,
            retry_at: None,
        })
    }

    /// Used to prevent deferred characters from crossing a field change.
    /// Check editability and native focus at `WM_CHAR` dispatch, as usual.
    pub(super) fn focused(&self) -> Option<overstory::ElementId> {
        self.host.ui().focused()
    }

    /// Handles one raw Win32 message for this window.
    ///
    /// Destructive work in the returned outcome must be performed only after
    /// the [`WindowStateMut`] guard has been dropped.
    pub(crate) fn handle_message(
        &mut self,
        msg: u32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> MessageOutcome {
        let now = self.time_map.now();
        // Keep queued focus changes in message order. Draining them ahead of
        // a character or IME message could redirect an edit to a new field.
        if msg == super::accessibility::ACCESSKIT_ACTION_MESSAGE {
            self.dispatch_queued_accesskit_actions(now.ticks());
        }

        let result = self.handle_overstory_message(msg, wparam, lparam, now.ticks());
        if msg == WM_CLOSE {
            return MessageOutcome::Close;
        }
        let now = self.time_map.now();
        if self.display.next_poll().is_some_and(|at| at <= now) {
            self.display.poll(
                &self.presenter,
                &mut self.host,
                self.time_map,
                self.refresh_interval,
            );
        }
        self.host.pump_timers(now.ticks());
        // A live resize must present at the new size before returning to
        // Windows. Otherwise coalesce input and draw on a paint or deadline.
        let synchronous = matches!(msg, WM_SIZE | WM_DPICHANGED) && self.drawable;
        if synchronous || (matches!(msg, WM_PAINT | WM_TIMER) && self.frame_due(now)) {
            self.retry_at = None;
            if let Err(err) = self.render(now, synchronous) {
                eprintln!("overstory_host_windows: render error: {err}");
            }
        }
        // Layout, timers and accessibility actions can also move the caret.
        match self.ime.sync(self.host.ui(), &mut self.message_reducer) {
            Ok(Some(end)) => {
                let result = input::dispatch(&mut self.host, end, now.ticks());
                self.finish_dispatch(result);
            }
            Ok(None) => {}
            Err(error) => eprintln!("overstory_host_windows: {error}"),
        }

        // A submitted or expired frame can leave fresh demand without
        // any timer. InvalidateRect coalesces repeated redraw requests.
        if self.frame_due(self.time_map.now()) {
            // SAFETY: we own this live window on its UI thread.
            if let Err(error) = unsafe { super::window::request_paint(self.hwnd) } {
                eprintln!("overstory_host_windows: failed to request paint: {error}");
            }
        }
        let was_modal = self.modal;
        match msg {
            WM_ENTERSIZEMOVE | WM_ENTERMENULOOP => self.modal = true,
            WM_EXITSIZEMOVE | WM_EXITMENULOOP => self.modal = false,
            _ => {}
        }
        if self.modal || was_modal {
            let delay = if self.modal {
                self.duration_until_next_wakeup()
            } else {
                None
            };
            if let Err(error) = super::window::arm_modal_wakeup(self.hwnd, delay) {
                eprintln!("overstory_host_windows: failed to arm modal timer: {error}");
            }
        }
        match msg {
            WM_TIMER => MessageOutcome::Handled(0),
            super::accessibility::ACCESSKIT_ACTION_MESSAGE => MessageOutcome::Handled(0),
            _ => result,
        }
    }

    pub(crate) fn handle_overstory_message(
        &mut self,
        msg: u32,
        wparam: WPARAM,
        lparam: LPARAM,
        now: TimerInstant,
    ) -> MessageOutcome {
        // WM_CHAR is decoded independently of the IMM32 association. Don't
        // carry a queued character or half a surrogate across a focus gap.
        if msg == WM_CHAR && !(self.ime.window_focused && self.host.ui().text_input_status().active)
        {
            return MessageOutcome::Forward;
        }
        if WindowMessageReducer::handles_message(msg) {
            // SAFETY: the window procedure passes through the original parameters
            // for this HWND. The reducer owns any touch handle it consumes.
            let reduction = unsafe { self.message_reducer.reduce(msg, wparam.0, lparam.0, now) };
            let mut handled = false;
            for event in reduction.events {
                let result = input::dispatch(&mut self.host, event, now);
                handled |= result.handled;
                self.finish_dispatch(result);
            }
            return input_outcome(reduction.response, handled);
        }

        if matches!(msg, WM_SETFOCUS | WM_KILLFOCUS) {
            self.ime.window_focused = msg == WM_SETFOCUS;
        }

        let result = match msg {
            WM_SIZE if wparam.0 == SIZE_MINIMIZED as usize => {
                self.display.reset(&mut self.host);
                self.drawable = false;
                Some(0)
            }
            WM_SIZE => {
                self.resize();
                self.request_frame(FrameDemand::CONTINUOUS_INPUT);
                Some(0)
            }
            WM_DPICHANGED => {
                // SAFETY: `lparam` is the suggested `RECT` supplied with this
                // `WM_DPICHANGED` message.
                if let Err(error) = unsafe { super::window::apply_dpi_change(self.hwnd, lparam) } {
                    eprintln!("overstory_host_windows: failed to apply DPI bounds: {error}");
                }
                self.update_scale_factor();
                self.update_refresh_interval();
                self.resize();
                self.request_frame(FrameDemand::CONTINUOUS_INPUT);
                Some(0)
            }
            WM_SETFOCUS | WM_EXITMENULOOP | WM_EXITSIZEMOVE => {
                let events = self.accesskit.update_window_focus_state(true);
                self.queue_accesskit_events(events);
                (msg == WM_SETFOCUS).then_some(0)
            }
            WM_KILLFOCUS | WM_ENTERMENULOOP | WM_ENTERSIZEMOVE => {
                let events = self.accesskit.update_window_focus_state(false);
                self.queue_accesskit_events(events);
                (msg == WM_KILLFOCUS).then_some(0)
            }
            WM_SETCURSOR => {
                let hit_test = u16::try_from(lparam.0.cast_unsigned() & usize::from(u16::MAX))
                    .expect("the hit-test field is 16 bits");
                if u32::from(hit_test) == HTCLIENT {
                    self.sync_cursor();
                    // SAFETY: called on this window's owning thread,
                    //          in response to a message this window received.
                    unsafe { super::cursor::set_cursor(self.cursor) };
                    Some(1)
                } else {
                    None
                }
            }
            WM_PAINT => Some(0),
            WM_DISPLAYCHANGE | WM_WINDOWPOSCHANGED => {
                self.update_refresh_interval();
                None
            }
            _ => None,
        };
        result.map_or(MessageOutcome::Forward, MessageOutcome::Handled)
    }

    /// Requests the first frame after window/renderer initialization.
    pub(crate) fn request_initial_frame(&mut self) {
        self.request_frame(FrameDemand::ANIMATION);
    }

    pub(crate) fn accesskit_tree_update(&self) -> TreeUpdate {
        self.host.accesskit_tree_update(self.scale_factor)
    }

    fn dispatch_accesskit_action(&mut self, request: &ActionRequest, now: TimerInstant) {
        let result = self.host.handle_accesskit_action_at(request, now);
        self.finish_dispatch(result);
    }

    fn dispatch_queued_accesskit_actions(&mut self, now: TimerInstant) {
        while let Ok(request) = self.accesskit_actions.try_recv() {
            self.dispatch_accesskit_action(&request, now);
        }
    }

    pub(crate) fn take_accesskit_events(&mut self) -> Vec<QueuedEvents> {
        core::mem::take(&mut self.pending_accesskit_events)
    }

    fn frame_due(&self, now: HostTime) -> bool {
        self.drawable
            && self.retry_at.is_none_or(|at| at <= now)
            && redraw_due(self.host.next_frame_wake(), now)
    }

    pub(crate) fn duration_until_next_wakeup(&self) -> Option<core::time::Duration> {
        let now = self.time_map.now();
        if !self.drawable {
            let ui = self.host.ui();
            return ui.next_wakeup_deadline().map(|deadline| {
                core::time::Duration::from_nanos(deadline.saturating_sub(now.ticks().max(ui.now())))
            });
        }
        let wait = self.host.duration_until_next_wakeup_at(now.ticks());
        if let Some(at) = self
            .retry_at
            .into_iter()
            .chain(self.display.next_poll())
            .min()
        {
            let delay = core::time::Duration::from_nanos(at.ticks().saturating_sub(now.ticks()));
            Some(wait.map_or(delay, |wait| wait.min(delay)))
        } else {
            wait
        }
    }

    fn finish_dispatch(&mut self, result: HostDispatchResult) {
        if result.needs_redraw {
            self.request_frame(result.frame_demand);
        }
        self.sync_cursor();
    }

    fn request_frame(&mut self, demand: FrameDemand) {
        self.host.request_frame(demand);
    }

    fn sync_cursor(&mut self) {
        if let Some(cursor) = self.host.cursor_update() {
            self.cursor = cursor;
        }
    }

    fn sync_accessibility(&mut self) {
        let scale_factor = self.scale_factor;
        let host = &self.host;
        let events = self
            .accesskit
            .update_if_active(|| host.accesskit_tree_update(scale_factor));
        self.queue_accesskit_events(events);
    }

    fn queue_accesskit_events(&mut self, events: Option<QueuedEvents>) {
        if let Some(events) = events {
            self.pending_accesskit_events.push(events);
        }
    }

    fn update_scale_factor(&mut self) {
        // SAFETY: `self.hwnd` is this window's own valid handle.
        self.scale_factor = unsafe { super::window::dpi_scale_factor(self.hwnd) };
        self.message_reducer.set_scale_factor(self.scale_factor);
    }

    fn update_refresh_interval(&mut self) {
        self.display.reset(&mut self.host);
        self.refresh_interval =
            Self::refresh_interval(self.hwnd).unwrap_or(FALLBACK_REFRESH_INTERVAL);
    }

    fn resize(&mut self) {
        self.display.reset(&mut self.host);
        // SAFETY: `self.hwnd` is this window's own valid handle.
        match unsafe { client_size(self.hwnd) } {
            Ok((width, height)) => {
                self.drawable = width != 0 && height != 0;
                if self.drawable {
                    self.presenter.resize(width, height);
                }
            }
            Err(error) => {
                eprintln!("overstory_host_windows: failed to read client size: {error}");
            }
        }
    }

    fn size(&self) -> (u32, u32) {
        self.presenter.size()
    }

    fn frame_opportunity(&self, now: HostTime) -> FrameOpportunity {
        self.display.opportunity(now, self.refresh_interval)
    }

    #[expect(
        clippy::cast_possible_truncation,
        reason = "Win32 structure sizes fit their u32 and u16 size fields"
    )]
    fn refresh_interval(hwnd: HWND) -> Option<FrameDuration> {
        use windows::Win32::Graphics::Gdi;

        let hmonitor = unsafe { Gdi::MonitorFromWindow(hwnd, Gdi::MONITOR_DEFAULTTONEAREST) };
        let mut monitor_info = Gdi::MONITORINFOEXW::default();
        monitor_info.monitorInfo.cbSize = size_of_val(&monitor_info) as _;
        if !unsafe { Gdi::GetMonitorInfoW(hmonitor, (&raw mut monitor_info).cast()) }.as_bool() {
            return None;
        };

        let device_name = monitor_info.szDevice.as_ptr();
        let mut mode = Gdi::DEVMODEW::default();
        mode.dmSize = size_of_val(&mode) as _;
        if !unsafe {
            Gdi::EnumDisplaySettingsExW(
                windows::core::PCWSTR(device_name),
                Gdi::ENUM_CURRENT_SETTINGS,
                &mut mode,
                Gdi::ENUM_DISPLAY_SETTINGS_FLAGS::default(),
            )
        }
        .as_bool()
        {
            return None;
        }

        let hertz = mode.dmDisplayFrequency;
        if hertz <= 1 {
            return None;
        }
        hertz
            .checked_mul(1_000)
            .and_then(super::time::refresh_interval_from_millihertz)
    }

    fn submitted_at(&self) -> HostTime {
        self.time_map.now()
    }

    fn render(&mut self, now: HostTime, synchronous: bool) -> HostResult<()> {
        let (width, height) = self.size();
        if width == 0 || height == 0 {
            return Ok(());
        }

        let viewport = FrameViewport::from_physical_size(width, height, self.scale_factor);
        let opportunity = self.frame_opportunity(now);
        let (present, demand, index) = {
            let prepared = if synchronous {
                self.host.prepare_synchronous_frame(viewport, now)
            } else if let Some(prepared) = self.host.prepare_requested_frame(viewport, opportunity)
            {
                prepared
            } else {
                return Ok(());
            };
            debug_assert!(
                !prepared.demand().is_empty(),
                "requested frames should carry non-empty planned demand"
            );
            (
                self.presenter.present_scene(prepared.scene()),
                prepared.demand(),
                prepared.plan().expect("scheduled frame").frame_index,
            )
        };

        let present = match present {
            Ok(present) => present,
            Err(err) => {
                self.host.discard_prepared_frame();
                return Err(Box::new(err));
            }
        };
        let submitted_at = self.submitted_at();
        let WgpuPresentResult::Presented(timings) = present else {
            self.sync_accessibility();
            self.display.reset(&mut self.host);
            // Avoid an immediate paint loop on an occluded or lost surface.
            let delay = match present {
                WgpuPresentResult::SurfaceReconfigured => self.refresh_interval,
                _ => FrameDuration(100_000_000),
            };
            self.retry_at = Some(retry_frame(&mut self.host, demand, submitted_at, delay));
            return Ok(());
        };
        let submission = self.display.submission(
            &self.presenter,
            &mut self.host,
            index,
            submitted_at,
            self.refresh_interval,
        );
        self.host.record_frame_submission(timings, submission);
        self.sync_accessibility();
        Ok(())
    }

    /// Installs `self` as `self.hwnd`'s window state.
    ///
    /// The allocation is placed in `GWLP_USERDATA` when the returned
    /// [`WindowStateMut`] is dropped, or reclaimed by [`WindowStateMut::destroy`].
    pub(crate) fn attach(self) -> WindowStateMut {
        let ptr = NonNull::from(Box::leak(Box::new(self)));
        WindowStateMut { ptr }
    }

    /// Returns a mutable borrow to `hwnd`'s window state, if any is currently attached.
    ///
    /// This prevents re-entrance. For more information, see [`Self::attach`].
    ///
    /// # Safety
    ///
    /// `hwnd` must be a valid window owned by the current thread. If
    /// `GWLP_USERDATA` is non-zero, it must be a pointer previously installed
    /// by [`Self::attach`].
    pub(crate) unsafe fn fetch(hwnd: HWND) -> Option<WindowStateMut> {
        // SAFETY: `hwnd` is valid.
        let address = unsafe { SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0) }.cast_unsigned();
        let ptr = ptr::with_exposed_provenance_mut::<Self>(address);
        NonNull::new(ptr).map(|ptr| WindowStateMut { ptr })
    }
}

/// A mutable, re-entrance-checked borrow of a [`WindowState`].
pub(crate) struct WindowStateMut {
    ptr: NonNull<WindowState>,
}

impl core::ops::Deref for WindowStateMut {
    type Target = WindowState;

    fn deref(&self) -> &WindowState {
        // SAFETY: the pointer was removed from `GWLP_USERDATA` for the lifetime
        // of this guard, so no other guard can alias it.
        unsafe { self.ptr.as_ref() }
    }
}

impl core::ops::DerefMut for WindowStateMut {
    fn deref_mut(&mut self) -> &mut WindowState {
        // SAFETY: the pointer was removed from `GWLP_USERDATA` for the lifetime
        // of this guard, so no other guard can alias it.
        unsafe { self.ptr.as_mut() }
    }
}

impl Drop for WindowStateMut {
    fn drop(&mut self) {
        let address = self.ptr.as_ptr().expose_provenance().cast_signed();
        // SAFETY: `hwnd` is valid and `address` preserves the provenance of the
        // allocation installed by `WindowState::attach`.
        unsafe { SetWindowLongPtrW(self.hwnd, GWLP_USERDATA, address) };
    }
}

impl WindowStateMut {
    /// Handles `WM_GETOBJECT`, restoring the window state before AccessKit
    /// calls into UI Automation.
    pub(crate) fn handle_wm_getobject(mut self, wparam: WPARAM, lparam: LPARAM) -> Option<LRESULT> {
        let tree = self.accesskit_tree_update();
        let result = self.accesskit.handle_wm_getobject(
            wparam,
            lparam,
            &mut super::accessibility::AccessKitActivation(tree),
        );
        drop(self);
        result.map(Into::into)
    }

    pub(crate) fn destroy(self) {
        let ptr = self.ptr.as_ptr();
        core::mem::forget(self);
        // SAFETY: `ptr` was obtained from the sole `Box` created by
        // `WindowState::attach`, and forgetting the guard prevents reattachment.
        drop(unsafe { Box::from_raw(ptr) });
    }
}

fn retry_frame(
    host: &mut UiHost,
    demand: FrameDemand,
    now: HostTime,
    delay: FrameDuration,
) -> HostTime {
    host.discard_prepared_frame();
    host.request_frame(demand);
    now.checked_add(delay).unwrap_or(HostTime(u64::MAX))
}

fn redraw_due(wake: Option<FrameWait>, now: HostTime) -> bool {
    match wake {
        Some(FrameWait::NextTick) => true,
        Some(FrameWait::Until(start)) => start <= now,
        None => false,
    }
}

fn input_outcome(response: MessageResponse, handled: bool) -> MessageOutcome {
    match response {
        MessageResponse::ConsumeIfHandled(result) if handled => MessageOutcome::Handled(result),
        MessageResponse::ConsumeIfHandled(_) | MessageResponse::Forward => MessageOutcome::Forward,
        MessageResponse::Consume(result) => MessageOutcome::Handled(result),
        MessageResponse::ForwardWithParameters { wparam, lparam } => {
            MessageOutcome::ForwardWithParameters(WPARAM(wparam), LPARAM(lparam))
        }
    }
}

/// Returns whether `msg` is one this window state handles.
pub(crate) const fn would_handle_message(msg: u32, wparam: WPARAM) -> bool {
    WindowMessageReducer::handles_message(msg)
        // monitor `WindowState::handle_message` for change in this list
        || msg == WM_CLOSE
        || (msg == WM_TIMER && wparam.0 == super::window::WAKEUP_TIMER_ID)
        || msg == super::accessibility::ACCESSKIT_ACTION_MESSAGE
        // monitor `WindowState::handle_overstory_message` for change in this list
        || matches!(
            msg,
            WM_SIZE
                | WM_DPICHANGED
                | WM_SETFOCUS
                | WM_KILLFOCUS
                | WM_SETCURSOR
                | WM_PAINT
                | WM_DISPLAYCHANGE
                | WM_WINDOWPOSCHANGED
                | WM_ENTERMENULOOP
                | WM_ENTERSIZEMOVE
                | WM_EXITMENULOOP
                | WM_EXITSIZEMOVE
        )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn redraw_after_submission_needs_no_incidental_message() {
        let now = HostTime(5);
        assert!(redraw_due(Some(FrameWait::NextTick), now));
        assert!(!redraw_due(Some(FrameWait::Until(HostTime(6))), now));
        assert!(redraw_due(Some(FrameWait::Until(now)), now));
        assert!(!redraw_due(None, now));
    }

    #[test]
    fn surface_reconfiguration_keeps_the_last_resize_alive() {
        let mut host = UiHost::new(Ui::new());
        let viewport = FrameViewport::from_physical_size(600, 400, 1.0);
        host.request_frame(FrameDemand::CONTINUOUS_INPUT);
        let demand = host
            .prepare_synchronous_frame(viewport, HostTime(0))
            .demand();
        let retry = retry_frame(&mut host, demand, HostTime(10), FALLBACK_REFRESH_INTERVAL);
        assert_eq!(retry, HostTime(16_666_677));
        assert_eq!(host.next_frame_wake(), Some(FrameWait::NextTick));
        let next = FrameOpportunity::pacing_only(retry, FALLBACK_REFRESH_INTERVAL, DEFAULT_OUTPUT);
        assert_eq!(
            host.prepare_requested_frame(viewport, next)
                .unwrap()
                .demand(),
            demand
        );
    }

    #[test]
    fn native_input_responses_preserve_ownership_and_results() {
        assert!(matches!(
            input_outcome(MessageResponse::Consume(0), false),
            MessageOutcome::Handled(0)
        ));
        assert!(matches!(
            input_outcome(MessageResponse::ConsumeIfHandled(1), true),
            MessageOutcome::Handled(1)
        ));
        assert!(matches!(
            input_outcome(MessageResponse::ConsumeIfHandled(1), false),
            MessageOutcome::Forward
        ));
        assert!(matches!(
            input_outcome(
                MessageResponse::ForwardWithParameters {
                    wparam: 7,
                    lparam: 9
                },
                true
            ),
            MessageOutcome::ForwardWithParameters(WPARAM(7), LPARAM(9))
        ));
    }
}
