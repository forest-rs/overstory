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
    Duration as FrameDuration, FrameDemand, FrameOpportunity, FrameSubmission, HostTime, OutputId,
};
use overstory::{CursorIcon, TimerInstant, Ui};
use overstory_host::{FrameViewport, HostDispatchResult, UiHost};
use overstory_presenter_wgpu::{WgpuPresentResult, WgpuPresenter, WgpuPresenterDescriptor};
use ui_events_windows::{MessageResponse, WindowMessageReducer};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::{
    GWLP_USERDATA, HTCLIENT, SetWindowLongPtrW, WM_CHAR, WM_CLOSE, WM_DISPLAYCHANGE, WM_DPICHANGED,
    WM_ENTERMENULOOP, WM_ENTERSIZEMOVE, WM_EXITMENULOOP, WM_EXITSIZEMOVE, WM_KILLFOCUS, WM_PAINT,
    WM_SETCURSOR, WM_SETFOCUS, WM_SIZE, WM_TIMER, WM_WINDOWPOSCHANGED,
};

use super::{HostResult, input, time::TimeMap, window::client_size};

const FALLBACK_REFRESH_INTERVAL: FrameDuration = FrameDuration(16_666_667);
const DEFAULT_OUTPUT: OutputId = OutputId(0);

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
        })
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
        self.pump_frame(now);
        // Layout, timers and accessibility actions can also move the caret.
        match self.ime.sync(self.host.ui(), &mut self.message_reducer) {
            Ok(Some(end)) => {
                let result = input::dispatch(&mut self.host, end, now.ticks());
                self.finish_dispatch(result);
            }
            Ok(None) => {}
            Err(error) => eprintln!("overstory_host_windows: {error}"),
        }

        // Re-arm this crate's `frameclock`-driven wakeup timer after every message.
        if let Err(error) =
            super::window::arm_next_wakeup(self.hwnd, self.duration_until_next_wakeup())
        {
            eprintln!("overstory_host_windows: failed to arm wakeup timer: {error}");
        }

        match msg {
            WM_CLOSE => MessageOutcome::Close,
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
                    Some(0)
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

    /// Renders one frame if `frameclock` says a planned frame is due.
    ///
    /// Called after every message that might have produced frame demand.
    pub(crate) fn pump_frame(&mut self, now: HostTime) {
        self.host.pump_timers(now.ticks());
        if self.host.pending_frame_demand().is_empty() && self.host.pending_frame_start().is_none()
        {
            return;
        }
        if let Err(err) = self.render(now) {
            eprintln!("overstory_host_windows: render error: {err}");
        }
    }

    /// Returns the duration until the next pending wakeup, if any.
    ///
    /// The caller uses this to size a `SetTimer`-driven wait.
    pub(crate) fn duration_until_next_wakeup(&self) -> Option<core::time::Duration> {
        self.host
            .duration_until_next_wakeup_at(self.time_map.now().ticks())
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
        self.refresh_interval =
            Self::refresh_interval(self.hwnd).unwrap_or(FALLBACK_REFRESH_INTERVAL);
    }

    fn resize(&mut self) {
        // SAFETY: `self.hwnd` is this window's own valid handle.
        match unsafe { client_size(self.hwnd) } {
            Ok((width, height)) => self.presenter.resize(width, height),
            Err(error) => {
                eprintln!("overstory_host_windows: failed to read client size: {error}");
            }
        }
    }

    fn size(&self) -> (u32, u32) {
        self.presenter.size()
    }

    fn frame_opportunity(&self, now: HostTime) -> FrameOpportunity {
        FrameOpportunity::pacing_only(now, self.refresh_interval, DEFAULT_OUTPUT)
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

    fn render(&mut self, now: HostTime) -> HostResult<()> {
        let (width, height) = self.size();
        if width == 0 || height == 0 {
            return Ok(());
        }

        let viewport = FrameViewport::from_physical_size(width, height, self.scale_factor);
        let opportunity = self.frame_opportunity(now);
        let present = {
            let Some(prepared) = self.host.prepare_requested_frame(viewport, opportunity) else {
                return Ok(());
            };
            debug_assert!(
                !prepared.demand().is_empty(),
                "requested frames should carry non-empty planned demand"
            );
            self.presenter.present_scene(prepared.scene())
        };

        let present = match present {
            Ok(present) => present,
            Err(err) => {
                self.host.discard_prepared_frame();
                return Err(Box::new(err));
            }
        };
        self.sync_accessibility();
        let WgpuPresentResult::Presented(timings) = present else {
            self.host.discard_prepared_frame();
            return Ok(());
        };
        self.host
            .record_frame_submission(timings, FrameSubmission::new(self.submitted_at(), None));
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
