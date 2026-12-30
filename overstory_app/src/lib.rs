// Copyright 2026 the Overstory Authors
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Application runner facade for Overstory native hosts.
//!
//! This crate owns app-facing host selection and "run this UI" plumbing. It
//! explicitly does not own native event loops, rendering surfaces, input
//! normalization, or Overstory UI semantics.

#[cfg(not(any(
    feature = "appkit-host",
    feature = "windows-host",
    feature = "winit-host",
    feature = "wayland-host"
)))]
compile_error!(
    "select an Overstory app host feature: `winit-host`, `wayland-host`, `appkit-host`, or \
     `windows-host`"
);

#[cfg(all(feature = "appkit-host", target_os = "macos"))]
use overstory_host_appkit as selected;

#[cfg(all(feature = "wayland-host", target_os = "linux"))]
use overstory_host_wayland as selected;

#[cfg(all(feature = "windows-host", target_os = "windows"))]
use overstory_host_windows as selected;

#[cfg(all(
    feature = "winit-host",
    not(all(feature = "appkit-host", target_os = "macos")),
    not(all(feature = "wayland-host", target_os = "linux")),
    not(all(feature = "windows-host", target_os = "windows")),
))]
use overstory_host_winit as selected;

// When a native host is selected on another platform without the portable
// fallback, re-export that host's unsupported-platform facade. The order only
// resolves otherwise-ambiguous combinations of multiple unsupported native
// hosts.
#[cfg(all(
    feature = "appkit-host",
    not(feature = "winit-host"),
    not(any(
        all(feature = "appkit-host", target_os = "macos"),
        all(feature = "wayland-host", target_os = "linux"),
        all(feature = "windows-host", target_os = "windows"),
    )),
))]
use overstory_host_appkit as selected;

#[cfg(all(
    feature = "wayland-host",
    not(feature = "appkit-host"),
    not(feature = "winit-host"),
    not(any(
        all(feature = "wayland-host", target_os = "linux"),
        all(feature = "windows-host", target_os = "windows"),
    )),
))]
use overstory_host_wayland as selected;

#[cfg(all(
    feature = "windows-host",
    not(feature = "appkit-host"),
    not(feature = "wayland-host"),
    not(feature = "winit-host"),
    not(target_os = "windows"),
))]
use overstory_host_windows as selected;

pub use selected::{HostResult, WindowOptions, run};
