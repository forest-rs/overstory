// Copyright 2026 the Overstory Authors
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Native Windows Overstory host built directly on Win32 through `windows-rs`
//! and `overstory_presenter_wgpu`.
//!
//! This crate owns window-class registration, `HWND` lifetime, the Win32
//! message loop, native input registration, platform clocking, and
//! accessibility marshalling. Messages understood by
//! `ui_events_windows::WindowMessageReducer` are normalized for Overstory; messages
//! the UI does not own continue through `DefWindowProcW`.
//!
//! Frame timing uses the Win32 `QueryPerformanceCounter` clock through
//! `frameclock_windows`. Shared `wgpu` / Vello presentation is delegated to
//! `overstory_presenter_wgpu`. UI semantics and portable frame policy remain
//! outside this crate.

extern crate alloc;

#[cfg(target_os = "windows")]
mod windows;

#[cfg(target_os = "windows")]
pub use windows::{HostResult, WindowOptions, run};

#[cfg(not(target_os = "windows"))]
mod unsupported;

#[cfg(not(target_os = "windows"))]
pub use unsupported::{HostResult, UnsupportedPlatform, WindowOptions, run};
