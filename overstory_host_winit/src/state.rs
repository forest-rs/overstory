// Copyright 2026 the Overstory Authors
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Retained winit window, renderer, surface, accessibility, and UI host state.

use alloc::{boxed::Box, sync::Arc};

use accesskit_winit::{
    Adapter as AccessKitAdapter, Event as AccessKitEvent, WindowEvent as AccessKitWindowEvent,
};
use frameclock::{
    Duration as FrameDuration, FrameDemand, FrameOpportunity, FrameSubmission, FrameWait, OutputId,
};
use overstory::Ui;
use overstory_host::{FrameViewport, HostDispatchResult, UiHost};
use overstory_presenter_wgpu::{WgpuPresentResult, WgpuPresenter, WgpuPresenterDescriptor};
use ui_events_winit::{WindowEventReducer, WindowEventTranslation};
use web_time::Instant;
use winit::dpi::{LogicalPosition, LogicalSize, PhysicalSize};
use winit::event::{StartCause, WindowEvent};
use winit::event_loop::{ActiveEventLoop, EventLoopProxy};
use winit::window::Window;

use crate::app::HostEvent;
use crate::{HostResult, WindowOptions};

const FALLBACK_REFRESH_INTERVAL: FrameDuration = FrameDuration(16_666_667);
const DEFAULT_OUTPUT: OutputId = OutputId(0);

pub(crate) struct WindowState {
    window: Arc<Window>,
    accesskit: AccessKitAdapter,
    presenter: WgpuPresenter,
    host: UiHost,
    event_reducer: WindowEventReducer,
}

impl WindowState {
    pub(crate) fn request_frame(&mut self, demand: FrameDemand) {
        self.host.request_frame(demand);
        self.request_redraw_if_needed();
    }

    // Pending demand may be retained behind a timed frame. Requesting a
    // redraw for it on every early wake would spin until the start arrives.
    fn request_redraw_if_needed(&self) -> bool {
        let due = match self.host.next_frame_wake() {
            Some(FrameWait::NextTick) => true,
            Some(FrameWait::Until(start)) => start <= self.host.frame_now(),
            None => false,
        };
        if due {
            self.window.request_redraw();
        }
        due
    }

    pub(crate) fn handle_window_event(&mut self, event_loop: &ActiveEventLoop, event: WindowEvent) {
        self.accesskit.process_event(&self.window, &event);
        if self.host.pump_timers_now() {
            self.request_redraw_if_needed();
        }

        let event_time = self.host.frame_now().ticks();
        if let Some(translation) =
            self.event_reducer
                .reduce(self.window.scale_factor(), &event, event_time)
        {
            self.dispatch_translated_event(translation, event_time);
        }

        match event {
            WindowEvent::CloseRequested => event_loop.exit(),
            WindowEvent::Resized(new_size) => {
                self.resize(new_size);
                self.request_frame(FrameDemand::CONTINUOUS_INPUT);
            }
            WindowEvent::ScaleFactorChanged { .. } => {
                self.request_frame(FrameDemand::CONTINUOUS_INPUT);
            }
            WindowEvent::Occluded(false) => {
                // The surface may have skipped the first frame while the
                // window was still hidden. A redraw alone cannot replace
                // the demand consumed by that discarded frame.
                self.request_frame(FrameDemand::ANIMATION);
            }
            WindowEvent::RedrawRequested => {
                if let Err(err) = self.render() {
                    eprintln!("overstory_host_winit: render error: {err}");
                }
            }
            _ => {}
        }

        self.arm_next_wakeup(event_loop);
    }

    pub(crate) fn handle_accesskit_event(&mut self, event: AccessKitEvent) {
        if event.window_id != self.window.id() {
            return;
        }
        match event.window_event {
            AccessKitWindowEvent::InitialTreeRequested => {
                self.sync_accessibility();
            }
            AccessKitWindowEvent::ActionRequested(request) => {
                let now = self.host.frame_now().ticks();
                let result = self.host.handle_accesskit_action_at(&request, now);
                self.finish_dispatch(result);
                self.sync_accessibility();
                self.sync_cursor();
                self.sync_text_input();
            }
            AccessKitWindowEvent::AccessibilityDeactivated => {}
        }
    }

    pub(crate) fn handle_start_cause(&mut self, event_loop: &ActiveEventLoop, cause: StartCause) {
        #[cfg(feature = "footfall")]
        if let Err(error) = self.presenter.poll_gpu_profiles() {
            eprintln!("GPU result polling failed: {error}");
            event_loop.exit();
            return;
        }
        if matches!(cause, StartCause::ResumeTimeReached { .. }) {
            self.host.pump_timers_now();
            if self.request_redraw_if_needed() {
                event_loop.set_control_flow(winit::event_loop::ControlFlow::Wait);
            } else {
                self.arm_next_wakeup(event_loop);
            }
        }
    }

    pub(crate) fn arm_next_wakeup(&self, event_loop: &ActiveEventLoop) {
        let now = self.host.frame_now();
        let wait = self.host.duration_until_next_wakeup_at(now.ticks());
        let wait = if self.presenter.needs_gpu_poll() {
            let poll = core::time::Duration::from_millis(4);
            Some(wait.map_or(poll, |wait| wait.min(poll)))
        } else {
            wait
        };
        if let Some(wait) = wait {
            event_loop.set_control_flow(winit::event_loop::ControlFlow::WaitUntil(
                Instant::now() + wait,
            ));
        } else {
            event_loop.set_control_flow(winit::event_loop::ControlFlow::Wait);
        }
    }

    fn dispatch_translated_event(
        &mut self,
        translation: WindowEventTranslation,
        now: overstory::TimerInstant,
    ) {
        match translation {
            WindowEventTranslation::Pointer(pointer) => {
                let result = self.host.dispatch_pointer_event_at(&pointer, now);
                self.finish_dispatch(result);
                self.sync_cursor();
            }
            WindowEventTranslation::Keyboard(key) => {
                let result = self.host.dispatch_key_at(&key, now);
                self.finish_dispatch(result);
            }
            WindowEventTranslation::Text(text_events) => {
                let result = self.host.dispatch_text_input_at(&text_events, now);
                self.finish_dispatch(result);
            }
        }
        self.sync_text_input();
    }

    fn finish_dispatch(&mut self, result: HostDispatchResult) {
        if result.needs_redraw {
            self.request_frame(result.frame_demand);
        }
    }

    fn resize(&mut self, size: PhysicalSize<u32>) {
        self.presenter.resize(size.width, size.height);
        self.sync_text_input();
    }

    fn size(&self) -> (u32, u32) {
        self.presenter.size()
    }

    fn sync_cursor(&mut self) {
        if let Some(next) = self.host.cursor_update() {
            self.window.set_cursor(next);
        }
    }

    fn sync_text_input(&mut self) {
        let Some(status) = self.host.text_input_status_update() else {
            return;
        };
        if let Some(area) = status.cursor_area {
            self.window.set_ime_cursor_area(
                LogicalPosition::new(area.x0, area.y0),
                LogicalSize::new(area.width(), area.height()),
            );
        }
        self.window.set_ime_allowed(status.active);
    }

    fn sync_accessibility(&mut self) {
        let host = &self.host;
        let scale_factor = self.window.scale_factor();
        self.accesskit
            .update_if_active(|| host.accesskit_tree_update(scale_factor));
    }

    fn render(&mut self) -> HostResult<()> {
        let (width, height) = self.size();
        if width == 0 || height == 0 {
            return Ok(());
        }

        let scale_factor = self.window.scale_factor();
        let viewport = FrameViewport::from_physical_size(width, height, scale_factor);
        let opportunity = self.host_frame_opportunity();
        let present = {
            let Some(prepared) = self.host.prepare_requested_frame(viewport, opportunity) else {
                self.request_redraw_if_needed();
                return Ok(());
            };
            let demand = prepared.demand();
            debug_assert!(
                !demand.is_empty(),
                "requested frames should carry non-empty planned demand"
            );
            {
                #[cfg(feature = "footfall")]
                let present = match prepared.frame_number() {
                    Some(number) => self
                        .presenter
                        .present_scene_for_frame(prepared.scene(), number.into()),
                    None => self.presenter.present_scene(prepared.scene()),
                };
                #[cfg(not(feature = "footfall"))]
                let present = self.presenter.present_scene(prepared.scene());
                present
            }
        };

        let present = match present {
            Ok(present) => present,
            Err(err) => {
                self.host.discard_prepared_frame();
                return Err(Box::new(err));
            }
        };
        self.sync_accessibility();
        self.sync_text_input();
        let WgpuPresentResult::Presented(timings) = present else {
            self.host.discard_prepared_frame();
            return Ok(());
        };
        self.host
            .record_frame_submission(timings, FrameSubmission::new(self.host.frame_now(), None));
        self.request_redraw_if_needed();
        Ok(())
    }

    fn host_frame_opportunity(&self) -> FrameOpportunity {
        let now = self.host.frame_now();
        // TODO(overstory_host_winit): This is only a nominal pacing hint.
        // Plain winit does not expose presentation timing or vsync feedback,
        // so a stronger timing model would need platform-specific host support
        // rather than more information from this adapter.
        self.window
            .current_monitor()
            .and_then(|monitor| monitor.refresh_rate_millihertz())
            .and_then(refresh_interval_from_millihertz)
            .map_or_else(
                || FrameOpportunity::pacing_only(now, FALLBACK_REFRESH_INTERVAL, DEFAULT_OUTPUT),
                |interval| FrameOpportunity::pacing_only(now, interval, DEFAULT_OUTPUT),
            )
    }
}

fn refresh_interval_from_millihertz(millihertz: u32) -> Option<FrameDuration> {
    if millihertz == 0 {
        return None;
    }

    let millihertz = u64::from(millihertz);
    Some(FrameDuration(
        (1_000_000_000_000_u64 + millihertz / 2) / millihertz,
    ))
}

pub(crate) fn init_window<F>(
    event_loop: &ActiveEventLoop,
    options: &WindowOptions,
    build_ui: F,
    accesskit_proxy: EventLoopProxy<HostEvent>,
) -> HostResult<WindowState>
where
    F: FnOnce() -> Ui,
{
    let (width, height) = options.size();
    let window_attributes = Window::default_attributes()
        .with_title(options.title())
        .with_visible(false)
        .with_inner_size(LogicalSize::new(f64::from(width), f64::from(height)));
    let window = Arc::new(event_loop.create_window(window_attributes)?);
    let accesskit = AccessKitAdapter::with_event_loop_proxy(event_loop, &window, accesskit_proxy);

    let instance = wgpu::Instance::default();
    let surface = instance.create_surface(window.clone())?;

    let inner = window.inner_size();
    let initial_width = inner.width.max(1);
    let initial_height = inner.height.max(1);
    let presenter = WgpuPresenter::new(
        &instance,
        surface,
        initial_width,
        initial_height,
        WgpuPresenterDescriptor {
            gpu_profiling: cfg!(feature = "footfall"),
            ..WgpuPresenterDescriptor::new("overstory_host_winit")
        },
    )?;
    let host = UiHost::new(build_ui());
    window.set_ime_allowed(false);
    window.set_visible(true);

    Ok(WindowState {
        window,
        accesskit,
        presenter,
        host,
        event_reducer: WindowEventReducer::default(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn native_ime_commit_replaces_preedit_once() {
        use overstory::{TextInput, controls::text_input::text_input_text};
        use winit::event::Ime;

        let mut ui = Ui::with_text_resources(&overstory::TextResources::empty());
        let input = ui.append(ui.root(), TextInput::new());
        ui.set_focus(Some(input));
        let mut host = UiHost::new(ui);
        let mut reducer = WindowEventReducer::default();

        let preedit = WindowEvent::Ime(Ime::Preedit("ni".into(), Some((2, 2))));
        let Some(WindowEventTranslation::Text(events)) = reducer.reduce(1.0, &preedit, 1) else {
            panic!("expected preedit");
        };
        assert!(host.dispatch_text_input_at(&events, 1).handled);
        assert_eq!(text_input_text(host.ui(), input).as_deref(), Some(""));
        assert_eq!(host.text_input_document_snapshot().unwrap().text, "ni");

        let commit = WindowEvent::Ime(Ime::Commit("你".into()));
        let Some(WindowEventTranslation::Text(events)) = reducer.reduce(1.0, &commit, 2) else {
            panic!("expected commit");
        };
        let result = host.dispatch_text_input_at(&events, 2);
        assert!(result.handled && result.needs_redraw);
        assert_eq!(result.frame_demand, FrameDemand::INPUT);
        assert_eq!(text_input_text(host.ui(), input).as_deref(), Some("你"));
        assert_eq!(
            host.text_input_document_snapshot().unwrap().composing_range,
            None
        );
    }

    #[test]
    fn refresh_interval_from_millihertz_rounds_to_nanosecond_ticks() {
        assert_eq!(
            refresh_interval_from_millihertz(120_000),
            Some(FrameDuration(8_333_333))
        );
        assert_eq!(
            refresh_interval_from_millihertz(60_000),
            Some(FrameDuration(16_666_667))
        );
        assert_eq!(refresh_interval_from_millihertz(0), None);
    }
}
