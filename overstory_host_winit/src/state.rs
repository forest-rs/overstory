// Copyright 2026 the Overstory Authors
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Retained winit window, renderer, surface, accessibility, and UI host state.

use alloc::sync::Arc;

use accesskit_winit::{
    Adapter as AccessKitAdapter, Event as AccessKitEvent, WindowEvent as AccessKitWindowEvent,
};
use core::time::Duration;
use frameclock::FrameDemand;
use frameclock_winit::{Redraw, WindowTiming};
use overstory::Ui;
use overstory_host::{FrameViewport, HostDispatchResult, UiHost};
use overstory_presenter_wgpu::{WgpuPresentResult, WgpuPresenter, WgpuPresenterDescriptor};
use ui_events_winit::{WindowEventReducer, WindowEventTranslation};
use winit::dpi::{LogicalPosition, LogicalSize};
use winit::event::WindowEvent;
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoopProxy};
use winit::window::Window;

use crate::app::HostEvent;
use crate::{HostResult, WindowOptions};

pub(crate) struct WindowState {
    window: Arc<Window>,
    accesskit: AccessKitAdapter,
    presenter: WgpuPresenter,
    host: UiHost,
    timing: WindowTiming,
    event_reducer: WindowEventReducer,
}

impl WindowState {
    pub(crate) fn request_frame(&mut self, demand: FrameDemand) {
        self.host.request_frame(demand);
    }

    pub(crate) fn handle_window_event(&mut self, event_loop: &ActiveEventLoop, event: WindowEvent) {
        self.accesskit.process_event(&self.window, &event);
        self.host.pump_timers_now();
        self.host.request_frame(self.timing.reduce(&event));

        let event_time = self.host.frame_now().ticks();
        if let Some(translation) =
            self.event_reducer
                .reduce(self.window.scale_factor(), &event, event_time)
        {
            self.dispatch_translated_event(translation, event_time);
        }

        match event {
            WindowEvent::CloseRequested => event_loop.exit(),
            WindowEvent::Resized(size) => {
                self.presenter.resize(size.width, size.height);
                self.sync_text_input();
            }
            WindowEvent::RedrawRequested => {
                if let Err(err) = self.render() {
                    eprintln!("overstory_host_winit: render error: {err}");
                }
            }
            _ => {}
        }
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

    pub(crate) fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        #[cfg(feature = "footfall")]
        if let Err(error) = self.presenter.poll_gpu_profiles() {
            eprintln!("GPU result polling failed: {error}");
            event_loop.exit();
            return;
        }
        self.host.pump_timers_now();
        let now = self.host.frame_now();
        let mut sleep = self
            .host
            .duration_until_next_ui_wakeup_at(now.ticks())
            .map_or(ControlFlow::Wait, ControlFlow::wait_duration);
        if self.presenter.needs_gpu_poll() {
            Redraw::After(Duration::from_millis(4)).apply(&self.window, &mut sleep);
        }
        self.timing
            .redraw(&self.window, now, self.host.next_frame_wake())
            .apply(&self.window, &mut sleep);
        event_loop.set_control_flow(sleep);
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
        let (width, height) = self.presenter.size();
        if width == 0 || height == 0 {
            return Ok(());
        }
        let scale_factor = self.window.scale_factor();
        let viewport = FrameViewport::from_physical_size(width, height, scale_factor);
        let now = self.host.frame_clock();
        let Some(opportunity) = self.timing.opportunity(&self.window, now()) else {
            return Ok(());
        };
        if self
            .host
            .render_requested_frame(viewport, opportunity, |frame| {
                self.presenter
                    .present_scene(frame.scene(), &now, frame.render_id())
                    .map(|result| {
                        // Surface occlusion need not produce a winit visibility event.
                        // A real visibility event clears the retry timer immediately.
                        let delay = match result {
                            WgpuPresentResult::Presented(..) => return result.submission(),
                            WgpuPresentResult::Occluded => frameclock::Duration(250_000_000),
                            WgpuPresentResult::Skipped | WgpuPresentResult::SurfaceReconfigured => {
                                opportunity.display_timing.min_interval()
                            }
                        };
                        self.timing.retry_at(now() + delay);
                        None
                    })
            })?
        {
            self.sync_accessibility();
            self.sync_text_input();
        }
        Ok(())
    }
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
        timing: WindowTiming::default(),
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
}
