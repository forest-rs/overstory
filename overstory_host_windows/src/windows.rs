// Copyright 2026 the Overstory Authors
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Win32 backend entry point.
//!
//! Ties together window creation ([`window`]), retained per-window state ([`state`]),
//! AccessKit ([`accessibility`]), cursor mapping ([`cursor`]), and frame-pacing helpers ([`time`])
//! into the [`run`] function application crates call.

#![expect(unsafe_code, reason = "Win32 FFI")]

use alloc::{boxed::Box, string::String};

use overstory::Ui;
use windows::Win32::UI::WindowsAndMessaging::DestroyWindow;

mod accessibility;
mod cursor;
mod display;
mod input;
mod state;
mod time;
mod wake;
mod window;

use state::WindowState;

/// Result type used by the Win32 host.
pub type HostResult<T> = Result<T, Box<dyn core::error::Error>>;

const DEFAULT_INITIAL_SIZE: (u32, u32) = (1024, 768);

/// Window options for [`crate::run`].
#[derive(Clone, Debug)]
pub struct WindowOptions {
    title: String,
    initial_size: (u32, u32),
}

impl WindowOptions {
    /// Creates options with `title` and a default logical window size.
    pub fn new(title: impl Into<String>) -> Self {
        Self {
            title: title.into(),
            initial_size: DEFAULT_INITIAL_SIZE,
        }
    }

    /// Sets the initial logical window size.
    #[must_use]
    pub const fn initial_size(mut self, width: u32, height: u32) -> Self {
        self.initial_size = (width, height);
        self
    }

    /// Returns the platform window title.
    #[must_use]
    pub fn title(&self) -> &str {
        &self.title
    }

    /// Returns the initial logical window size.
    #[must_use]
    pub const fn size(&self) -> (u32, u32) {
        self.initial_size
    }
}

impl Default for WindowOptions {
    fn default() -> Self {
        Self::new("Overstory")
    }
}

/// Runs a native Win32 Overstory app.
///
/// `build_ui` is called once, after the platform window and GPU surface have
/// been created successfully.
pub fn run<F>(options: WindowOptions, build_ui: F) -> HostResult<()>
where
    F: FnOnce() -> Ui + 'static,
{
    window::enable_per_monitor_dpi_awareness();

    // SAFETY: called on the thread that will run the message loop below.
    let hwnd = unsafe { window::create_window(options) }?;

    let mut state = match WindowState::new(hwnd, build_ui) {
        Ok(state) => state,
        Err(error) => {
            // No retained state has been attached yet, so close the native
            // window before returning the presenter initialization error.
            // SAFETY: `hwnd` was created above on this thread.
            unsafe { discard_window(hwnd) };
            return Err(error);
        }
    };
    state.request_initial_frame();
    state.attach();

    // SAFETY: `hwnd` was just created above, on this thread.
    unsafe { window::show_window(hwnd) };

    // Explicitly enqueue the first frame instead of relying on incidental
    // messages generated while showing the window.
    // SAFETY: `hwnd` is live and owned by this thread.
    if let Err(error) = unsafe { window::request_paint(hwnd) } {
        // SAFETY: `hwnd` was created above on this thread.
        unsafe { discard_window(hwnd) };
        return Err(Box::new(error));
    }

    // SAFETY: this thread created `hwnd` and owns its message queue. Every
    // dispatched message, including this crate's `WM_TIMER` wakeups, is routed
    // through `window::wndproc`.
    if let Err(error) = unsafe { window::run_message_loop(hwnd) } {
        // Ensure the attached state and its surface are reclaimed if the
        // message pump itself fails.
        // SAFETY: `hwnd` was created on this thread and remains live here.
        unsafe { discard_window(hwnd) };
        return Err(Box::new(error));
    }

    Ok(())
}

/// Drops attached renderer state and destroys `hwnd` without asking the
/// window procedure to end a message loop that is already failing or has not
/// started.
///
/// # Safety
///
/// `hwnd` must be a live window created on the current thread.
unsafe fn discard_window(hwnd: windows::Win32::Foundation::HWND) {
    // SAFETY: any non-zero user-data pointer was installed by
    // `WindowState::attach` on this thread.
    if let Some(state) = unsafe { WindowState::fetch(hwnd) } {
        state.destroy();
    }
    // SAFETY: `hwnd` is live and owned by this thread.
    if let Err(error) = unsafe { DestroyWindow(hwnd) } {
        eprintln!("overstory_host_windows: failed to discard window: {error}");
    }
}
