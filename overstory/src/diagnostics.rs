// Copyright 2026 the Overstory Authors
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Lightweight diagnostics snapshots for the UI frame pipeline.
//!
//! The counters here are intentionally cheap and always available in the
//! `no_std` core crate. Host crates own wall-clock timing because they already
//! depend on a monotonic platform clock.

use core::time::Duration;

use crate::channels::{ARRANGE, BINDING, COMPOSE, GEOMETRY, LAYOUT, PAINT, STYLE, TEMPLATE};
use crate::element::ElementId;
use crate::text::TextLayoutCacheStats;
use frameclock::{FrameDemand, FrameTimingSummary};
use understory_property_binding::TwoWayReport;

/// Stable identity supplied by the host for asynchronous renderer measurements.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct RenderFrameId {
    /// Host/window frame stream.
    pub stream: u32,
    /// Stream generation after its numbering was reset.
    pub generation: u32,
    /// Frame index within the stream and generation.
    pub index: u64,
}

/// Outcome of one bounded layout-stabilization attempt.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum LayoutOutcome {
    /// Layout reached a fixed point within the pass budget.
    Stable {
        /// Number of layout passes used by this attempt.
        passes: usize,
    },
    /// Layout still requested another pass after consuming the pass budget.
    ///
    /// The pending work remains invalidated so a host can schedule another
    /// frame. [`UiFrameStats::layout_stabilization_causes`] reports how many
    /// widgets requested the final additional pass.
    Deferred {
        /// Number of layout passes used by this attempt.
        passes: usize,
    },
}

impl LayoutOutcome {
    /// Returns the number of layout passes used by this attempt.
    #[must_use]
    pub const fn passes(self) -> usize {
        match self {
            Self::Stable { passes } | Self::Deferred { passes } => passes,
        }
    }

    /// Returns whether another frame is required to continue stabilization.
    #[must_use]
    pub const fn needs_another_frame(self) -> bool {
        matches!(self, Self::Deferred { .. })
    }
}

impl Default for LayoutOutcome {
    fn default() -> Self {
        Self::Stable { passes: 0 }
    }
}

/// Layout stage that requested another stabilization pass.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum LayoutStabilizationPhase {
    /// A widget's arrange hook changed layout-affecting state.
    Arrange,
    /// A widget's element-realization hook changed retained layout structure.
    ElementRealization,
    /// Layout-affecting state remained invalidated after widget hooks.
    LayoutInvalidation,
}

/// Widget responsible for requesting another layout-stabilization pass.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct LayoutStabilizationCause {
    /// Widget element that requested another pass.
    pub element: ElementId,
    /// Stage that requested another pass.
    pub phase: LayoutStabilizationPhase,
}

/// Count of invalidation-channel marks observed during a frame.
///
/// Multiple marks for one reader can result in a single callback. Use
/// `..Default::default()` to initialize the new `arrange_widget` and
/// `realize_elements` fields when constructing counters.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct ChannelMarkStats {
    /// Number of `STYLE` channel marks.
    pub style: usize,
    /// Number of `TEMPLATE` channel marks.
    pub template: usize,
    /// Number of `LAYOUT` channel marks.
    pub layout: usize,
    /// Number of `ARRANGE` channel marks.
    pub arrange: usize,
    /// Number of `GEOMETRY` channel marks.
    pub geometry: usize,
    /// Number of `PAINT` channel marks.
    pub paint: usize,
    /// Number of `COMPOSE` channel marks.
    pub compose: usize,
    /// Requests for arrangement callbacks on already solved geometry.
    pub arrange_widget: usize,
    /// Requests for child realization on already solved geometry.
    pub realize_elements: usize,
    /// Number of binding-runtime channel marks.
    pub binding: usize,
}

impl ChannelMarkStats {
    pub(crate) fn record(&mut self, channel: invalidation::Channel) {
        if channel == STYLE {
            self.style += 1;
        } else if channel == TEMPLATE {
            self.template += 1;
        } else if channel == LAYOUT {
            self.layout += 1;
        } else if channel == ARRANGE {
            self.arrange += 1;
        } else if channel == GEOMETRY {
            self.geometry += 1;
        } else if channel == PAINT {
            self.paint += 1;
        } else if channel == COMPOSE {
            self.compose += 1;
        } else if channel == crate::channels::ARRANGE_WIDGET {
            self.arrange_widget += 1;
        } else if channel == crate::channels::REALIZE_ELEMENTS {
            self.realize_elements += 1;
        } else if channel == BINDING {
            self.binding += 1;
        }
    }
}

/// Binding evaluations and writes observed while driving one UI frame.
///
/// Counts accumulate across every binding drain since
/// [`Ui::reset_frame_stats`](crate::Ui::reset_frame_stats), including drains
/// run automatically by layout and paint. A failed drain still records work
/// completed before the error because binding writes are not rolled back.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct BindingWorkStats {
    /// Number of binding drain calls.
    pub drains: usize,
    /// Number of drains that completed without a binding evaluation error.
    pub successful_drains: usize,
    /// Number of drains that stopped on a binding evaluation error.
    pub failed_drains: usize,
    /// Forward binding evaluators that ran.
    pub forward_evaluated: usize,
    /// Forward target writes that changed observable values.
    pub forward_changed: usize,
    /// Forward evaluations skipped because their source was missing.
    pub forward_skipped_missing_source: usize,
    /// Reverse write-back evaluators that ran.
    pub reverse_evaluated: usize,
    /// Reverse writes that changed observable values.
    pub reverse_changed: usize,
    /// Reverse writes skipped because their target was missing.
    pub reverse_skipped_missing_target: usize,
    /// Reverse writes rejected by conversion or target type checks.
    pub reverse_rejected: usize,
}

impl BindingWorkStats {
    pub(crate) fn record<K>(&mut self, report: &TwoWayReport<K>, failed: bool) {
        self.drains += 1;
        if failed {
            self.failed_drains += 1;
        } else {
            self.successful_drains += 1;
        }
        let forward = report.forward();
        self.forward_evaluated += forward.evaluated_bindings();
        self.forward_changed += forward.changed_bindings();
        self.forward_skipped_missing_source += forward.skipped_missing_source();
        self.reverse_evaluated += report.reverse_writes();
        self.reverse_changed += report.reverse_changed();
        self.reverse_skipped_missing_target += report.reverse_skipped_missing_target();
        self.reverse_rejected += report.reverse_rejected();
    }
}

/// Counters collected while driving one UI frame.
///
/// Use `..Default::default()` when constructing stats by hand to initialize
/// the arrangement counters.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct UiFrameStats {
    /// Host-supplied wall-clock timings for the most recently prepared frame.
    ///
    /// Core Overstory does not read the platform clock; host crates measure
    /// these phases and write them back so devtools snapshots can display the
    /// same frame data as host-side diagnostics.
    pub timings: UiFrameTimings,
    /// Host-supplied backend renderer timings for the most recently submitted
    /// frame.
    ///
    /// These timings are zero until a platform host records renderer work.
    /// They are CPU-side submission timings, not GPU completion timestamps.
    pub renderer_timings: UiRendererTimings,
    /// Host-supplied frame scheduling facts for the most recently submitted
    /// frame.
    ///
    /// These facts come from `frameclock`: demand, frame-start time,
    /// sample-time, commit deadline, presentation feedback, and scheduler
    /// adaptation state. Core Overstory stores the summary so devtools can read
    /// it from the same frame snapshot as other UI counters.
    pub frame_timing: Option<FrameTimingSummary>,
    /// Demand that selected the currently prepared frame.
    ///
    /// This is filled by host crates when a frame is prepared through
    /// `frameclock`. It is `FrameDemand::NONE` for ad hoc preparation paths
    /// that are not backed by a retained frame plan.
    pub prepared_demand: FrameDemand,
    /// Live element count observed when the snapshot is read.
    pub elements: usize,
    /// Invalidation-channel marks observed since the last reset.
    pub channel_marks: ChannelMarkStats,
    /// Binding drains, evaluations, writes, skips, and rejections.
    pub binding_work: BindingWorkStats,
    /// Roots drained from the `STYLE` channel.
    pub style_roots: usize,
    /// Elements whose selector match state was recomputed.
    pub styled_elements: usize,
    /// Whether `compute_layout` found layout work to perform.
    pub layout_requested: bool,
    /// Number of layout passes run. Element realization can request more than
    /// one pass.
    pub layout_passes: usize,
    /// Outcome of the most recent layout-stabilization attempt.
    pub layout_outcome: LayoutOutcome,
    /// Number of widgets that requested the final additional stabilization
    /// pass.
    pub layout_stabilization_causes: usize,
    /// Layout style records pushed into the layout engine.
    pub layout_style_updates: usize,
    /// Widget measure callbacks invoked by the layout engine.
    pub measured_widgets: usize,
    /// Solver boxes visited during pixel rounding, including unchanged
    /// boxes. Each stabilization pass contributes its own traversal.
    pub layout_boxes_rounded: usize,
    /// Elements whose picking, clip and composition state was refreshed
    /// during arrangement. A refresh can leave the stored geometry unchanged.
    pub geometry_refreshes: usize,
    /// Writes to local bounds during arrangement. An element whose local
    /// rectangle is unchanged contributes zero, even when visited.
    pub bounds_written: usize,
    /// Calls to [`Widget::arrange`](crate::Widget::arrange), including
    /// discovery and callbacks that run without a layout pass.
    pub arrange_widget_visits: usize,
    /// Stable arrangement callbacks skipped during solves because their
    /// tracked inputs were unchanged. Excludes default hooks and idle frames.
    pub arrange_widget_reuses: usize,
    /// Calls to [`Widget::realize_elements`](crate::Widget::realize_elements)
    /// after arrangement. Includes calls to discover default hooks after
    /// tree edits. Skipped hooks and anonymous elements contribute zero.
    pub element_realize_visits: usize,
    /// Widgets whose element-realization hook reported a layout-affecting
    /// change.
    pub element_realize_changes: usize,
    /// Elements drained from the `PAINT` channel.
    pub painted_elements: usize,
    /// Elements drained from the `GEOMETRY` channel.
    pub geometry_elements: usize,
    /// Owned scenes recorded during paint.
    pub rebuilt_surfaces: usize,
    /// Composition surfaces rewritten during the most recent paint call.
    pub composition_surface_updates: usize,
    /// Live composition surfaces observed when the snapshot is read.
    pub composition_surfaces: usize,
    /// Text layout cache counters observed when the snapshot is read.
    pub text_layout_cache: TextLayoutCacheStats,
}

/// Wall-clock timings for one prepared UI frame.
///
/// The fields are zero when no host has supplied timing data yet.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct UiFrameTimings {
    /// Time spent advancing the UI clock and presentation timeline.
    pub set_now: Duration,
    /// Time spent in layout, including bindings, realization hooks, and
    /// composition-layer geometry synchronization.
    pub layout: Duration,
    /// Time spent refreshing presentation and rebuilding dirty surface scenes.
    pub surface_refresh: Duration,
    /// Time spent composing retained surfaces into the logical output scene.
    pub compose: Duration,
    /// Time spent scaling the logical scene for the physical render target.
    pub scale: Duration,
    /// Total time spent preparing the frame.
    pub total: Duration,
}

/// CPU-side backend renderer timings for one submitted UI frame.
///
/// These timings are filled by platform host crates. Core Overstory does not
/// own a renderer, GPU queue, or swapchain, so the default value means "not
/// measured by this host" rather than "free".
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct UiRendererTimings {
    /// Time spent rendering the prepared scene into a backend texture.
    pub scene_to_texture: Duration,
    /// Time spent acquiring the presentation surface texture.
    pub surface_acquire: Duration,
    /// CPU time encoding the blit or copy to the presentation surface.
    pub blit: Duration,
    /// Time spent presenting the frame to the platform surface.
    pub present: Duration,
    /// Total CPU time including submission and presentation overhead.
    /// This may exceed the sum of the individual phases.
    pub total: Duration,
}
