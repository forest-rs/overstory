// Copyright 2026 the Overstory Authors
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Frame diagnostics captured by the reusable host runtime.

use core::time::Duration;

use frameclock::FrameTimingSummary;
use overstory::diagnostics::UiFrameStats;

/// Wall-clock timings for one host frame preparation.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct FrameTimings {
    /// Time spent advancing the UI clock and presentation timeline.
    pub set_now: Duration,
    /// Time spent in layout, including bindings, realization hooks, and
    /// composition-layer geometry synchronization.
    pub layout: Duration,
    /// Separately timed surface refresh, or zero when included in `compose`.
    pub surface_refresh: Duration,
    /// Time spent synchronizing a backend's separate surface cache, if any.
    pub sync_surfaces: Duration,
    /// Time spent producing the logical scene. Hosts using `Ui::paint`
    /// include surface refresh in this measurement.
    pub compose: Duration,
    /// Time spent scaling the logical scene for the physical render target.
    pub scale: Duration,
    /// Total time spent preparing the frame.
    pub total: Duration,
}

/// Diagnostics captured for one host frame preparation.
#[derive(Clone, Copy, Debug, Default)]
pub struct FrameDiagnostics {
    /// Host-side wall-clock timings by stage.
    pub timings: FrameTimings,
    /// Core UI counters captured after the frame was prepared.
    pub ui: UiFrameStats,
    /// Number of scenes cached separately by the host. Zero for direct painting.
    /// See `ui.composition_surfaces` for the UI's retained scene count.
    pub surface_cache_len: usize,
    /// Whether the scaled output scene is empty.
    pub output_empty: bool,
    /// Frameclock scheduling and pacing facts for the most recently submitted
    /// frame.
    pub frame_timing: Option<FrameTimingSummary>,
}
