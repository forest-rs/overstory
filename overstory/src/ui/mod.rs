// Copyright 2026 the Overstory Authors
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! The root [`Ui`] context: public facade and coordinator for one retained
//! Overstory tree.
//!
//! Phase 1c added the style cascade integration; Phase 1d added pointer
//! dispatch + `:hover` lifecycle; Phase 1e added layout; Phase 1f
//! added template substrate, text rendering, `:pressed`, the Button
//! control, and property bindings via `understory_property_binding`. Later
//! phases bring the full responder routing, more controls, and timeline.
//!
//! Roadmap:
//! - Keep `Ui` as the app-facing facade while pushing owned subsystems into
//!   focused runtimes. Public convenience lives here; subsystem policy should
//!   not collapse back into one large file.
//! - Make the frame pipeline explicit: flush bindings, restyle, expand
//!   templates, compute layout, update presentation, update composition, and
//!   expose host-consumable changes.
//! - Add diagnostics APIs for invalidation, layout, text cache, event routing,
//!   focus, timers, overlays, presentation, and composition.
//! - Keep platform and renderer work in host crates while `Ui` exposes enough
//!   normalized hooks for hosts to drive input, timers, accessibility, and
//!   frame presentation.
//! - Continue splitting implementation modules by system as the facade grows,
//!   and promote repeated patterns down into Understory crates when they stop
//!   being Overstory-specific.

use alloc::boxed::Box;
use alloc::vec::Vec;
use core::cell::RefCell;
use core::sync::atomic::{AtomicUsize, Ordering};

use invalidation::{ChannelSet, InvalidationBatch, InvalidationTracker};
use understory_property::{
    LocalValueSource, Property, PropertyId, PropertyMetadataBuilder, PropertyRegistry,
};
use understory_property_binding::BindingGraph;
use understory_style::StyleVocabulary;

use crate::binding::{BindingOwner, BindingSourceRuntime};
use crate::channels::{ARRANGE, BINDING, COMPOSE, GEOMETRY, LAYOUT, PAINT, STYLE, TEMPLATE};
use crate::composition::{CompositionRuntime, CompositionSurface};
use crate::controls::menu::ContextMenu;
use crate::diagnostics::{
    LayoutStabilizationCause, UiFrameStats, UiFrameTimings, UiRendererTimings,
};
use crate::element::{Element, ElementId, ElementStore};
use crate::element_side_map::ElementSideMap;
use crate::event_runtime::EventRuntime;
use crate::focus_runtime::FocusRuntime;
use crate::geometry_runtime::GeometryRuntime;
use crate::inspection_runtime::InspectionChangeRuntime;
use crate::layout_runtime::LayoutRuntime;
use crate::overlay::OverlayRuntime;
use crate::properties::BuiltInProperties;
use crate::scroll_runtime::ScrollRuntime;
use crate::semantic_callback_runtime::SemanticCallbackRuntime;
use crate::style_runtime::StyleRuntime;
use crate::template::TemplateRuntime;
use crate::text::{TextEngine, TextLayoutCacheStats, TextResources};
use crate::timeline_properties::TimelinePropertyRegistry;
use crate::timeline_runtime::TimelineRuntime;
use crate::timer_runtime::TimerRuntime;
use crate::widget::{RootWidget, Widget};

mod actions;
mod bindings;
mod context_menus;
mod events;
mod inspection;
mod layout;
mod overlays;
pub(crate) mod paint;
mod popups;
mod property_changes;
mod responder;
mod scroll;
mod semantic_callbacks;
mod state;
mod style;
mod style_vocabulary;
mod text_input_status;
mod timeline;
mod timers;
mod tooltips;
mod transition_planner;
mod tree;
mod visual;

pub use actions::ActionSender;
pub use events::RoutedEvents;
pub use text_input_status::{TextInputDocumentSnapshot, TextInputStatus};
pub use tree::ChildUi;

use transition_planner::{MotionPolicy, PresentationTransitionPlan};

#[cfg(test)]
mod tests;

/// Process-local identity for handles that can outlive or move with their UI.
/// A token is issued once per tree. Refuse to wrap and alias an old handle.
#[derive(Copy, Clone, Debug, Eq, PartialEq, Hash)]
pub(crate) struct UiId(usize);

impl UiId {
    fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let id = NEXT
            .try_update(Ordering::Relaxed, Ordering::Relaxed, |v| v.checked_add(1))
            .expect("exhausted UI identities");
        Self(id)
    }
}

/// Public facade for an Overstory UI instance.
///
/// `Ui` keeps the app-facing API concentrated in one object while delegating
/// narrow responsibilities to internal runtimes such as `ElementStore` and
/// `TemplateRuntime`. Normal app code builds controls and handles semantic
/// callbacks on those controls. [`Ui::events`] is the explicit advanced path
/// for raw routed input such as custom gestures, capture-phase observation, or
/// handled-event diagnostics.
pub struct Ui {
    pub(crate) id: UiId,
    /// Retained element tree and per-element widget/property storage.
    elements: ElementStore,
    /// Property metadata registry used for typed property storage and
    /// invalidation-channel lookup.
    registry: PropertyRegistry,
    /// Built-in property ids registered into `registry`.
    properties: BuiltInProperties,
    /// Widget-owned translation of retained content inside a fixed layout box.
    content_offset: Property<kurbo::Vec2>,
    /// Dirty-channel tracker keyed by element id.
    invalidation: InvalidationTracker<ElementId>,
    widget_reads: crate::widget_reads::WidgetReads,
    layout_reader: Option<crate::widget_reads::Reader>,
    arrange_batch: InvalidationBatch<ElementId>,
    /// Box-tree geometry, hit testing, spatial index, and focus flags.
    geometry: GeometryRuntime,
    /// Compositor-neutral layer topology and geometry.
    composition: CompositionRuntime,
    style: StyleRuntime,
    layout: LayoutRuntime,
    /// Retained default-template expansion data for each templated owner.
    templates: TemplateRuntime,
    /// Shared text shaping engine. `RefCell` because text behaviors borrow
    /// it mutably while the owning `&Ui` borrow is otherwise immutable.
    text: RefCell<TextEngine>,
    /// Property binding graph; temporarily absent while a drain owns it.
    bindings: Option<BindingGraph<BindingOwner, LocalValueSource>>,
    /// Host effects that require the graph after an active drain.
    binding_effects: Vec<bindings::BindingEffect>,
    /// Local app state and external value adapters that feed bindings.
    binding_sources: BindingSourceRuntime,
    /// Routed event handlers, pointer capture, hover, click, and drag state.
    events: EventRuntime,
    /// Reversible value edit owned by the active primary press.
    pub(crate) numeric_drag: Option<crate::controls::edit::NumericDrag>,
    /// Focused element, focusable preferences, and keyboard navigation policy.
    focus: FocusRuntime,
    /// Allow editable fields to derive committed text from character keys.
    pub(crate) key_text_fallback: bool,
    /// Subtree roots whose live responder paths are being retired before removal.
    ///
    /// Keeping them live until `FocusLost` finishes preserves routed-event
    /// ancestry; excluding them here prevents callbacks from reviving focus in
    /// a subtree whose removal has already begun.
    interaction_exit_roots: Vec<ElementId>,
    /// Internal presentation timeline tracks sampled from host time.
    timeline: TimelineRuntime,
    /// Internal policy for planning presentation transitions from state changes.
    motion_policy: MotionPolicy,
    /// Before-state journal for the active scoped motion transaction.
    motion_transaction: Option<PresentationTransitionPlan>,
    /// Property adapters that can receive timeline samples.
    timeline_properties: TimelinePropertyRegistry,
    /// Retained timer queue and per-element timer handlers.
    timers: TimerRuntime,
    /// Tooltip and popup declarations plus currently active overlay stack.
    overlays: OverlayRuntime,
    /// Context-menu declarations attached to retained elements.
    context_menus: ElementSideMap<ContextMenu>,
    /// Scrollable target registry shared by scrollbars and semantic actions.
    scrolling: ScrollRuntime,
    /// FIFO application callbacks deferred until toolkit widget behavior settles.
    semantic_callbacks: SemanticCallbackRuntime,
    /// Cheap counters for the current or most recently prepared frame.
    frame_stats: UiFrameStats,
    arrange_hooks: layout::LayoutHooks,
    realize_hooks: layout::LayoutHooks,
    /// Widgets that requested the final additional layout pass.
    layout_stabilization_causes: Vec<LayoutStabilizationCause>,
    /// Live inspection change accumulator drained by devtools/hosts.
    inspection_changes: InspectionChangeRuntime,
    /// Human-readable style vocabulary for selectors and inspectors.
    style_vocabulary: StyleVocabulary,
    /// Last viewport size used during layout/paint.
    last_viewport: kurbo::Size,
}

/// Shared construction-time interaction state.
///
/// `enabled` is the element's direct preference; effective enabled state also
/// requires every retained ancestor to be enabled. Effective state controls
/// pointer/key activation and `:disabled` styling for the complete subtree.
/// `focusable` is the control's desired participation in focus traversal;
/// disabled elements are temporarily removed from traversal but regain this
/// preference when their complete ancestor chain is re-enabled.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct ControlState {
    /// Whether the element directly permits user interaction.
    pub enabled: bool,
    /// Whether the control should participate in focus traversal while enabled.
    pub focusable: bool,
}

impl ControlState {
    /// Returns the default interactive state: enabled and focusable.
    #[must_use]
    #[inline]
    pub const fn interactive() -> Self {
        Self {
            enabled: true,
            focusable: true,
        }
    }

    /// Sets whether the control is enabled.
    #[must_use]
    #[inline]
    pub const fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }

    /// Returns this state with `enabled = false`.
    #[must_use]
    #[inline]
    pub const fn disabled(self) -> Self {
        self.enabled(false)
    }

    /// Sets whether the control should participate in focus traversal.
    #[must_use]
    #[inline]
    pub const fn focusable(mut self, focusable: bool) -> Self {
        self.focusable = focusable;
        self
    }
}

impl Default for ControlState {
    fn default() -> Self {
        Self::interactive()
    }
}

impl core::fmt::Debug for Ui {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("Ui")
            .field("elements", &self.elements.len())
            .field("free_slots", &self.elements.free_len())
            .field("paint_dirty", &self.invalidation.has_invalidated(PAINT))
            .field("style_dirty", &self.invalidation.has_invalidated(STYLE))
            .finish_non_exhaustive()
    }
}

impl Ui {
    /// Creates a new [`Ui`] with an empty root `RootWidget`, built-in
    /// properties registered, the generic behavior installed, built-in
    /// framework styles, and an empty app cascade and theme.
    ///
    /// This constructs platform text resources for this UI. Use
    /// [`Self::with_text_resources`] when constructing many UIs that should
    /// share font discovery and source-cache state.
    ///
    /// Use [`Self::set_cascade`] / [`Self::set_theme`] to install
    /// application-supplied styling and resources.
    #[cfg(feature = "system-fonts")]
    #[must_use]
    pub fn new() -> Self {
        Self::with_text_resources(&TextResources::system_fonts())
    }

    /// Creates a new [`Ui`] with explicit shared text resources.
    ///
    /// Use this when a host or benchmark constructs multiple UIs and wants
    /// font discovery and source-cache ownership to stay outside the UI
    /// instance. Each UI still receives its own mutable text layout context.
    #[must_use]
    pub fn with_text_resources(text_resources: &TextResources) -> Self {
        Self::with_text_engine(TextEngine::from_resources(text_resources))
    }

    /// Clears cached shaped text layouts.
    pub fn clear_text_layout_cache(&mut self) {
        self.text.borrow_mut().clear_layout_cache();
        self.inspection_changes.record_change();
    }

    /// Returns the number of cached shaped text layouts.
    #[must_use]
    pub fn text_layout_cache_len(&self) -> usize {
        self.text.borrow().layout_cache_len()
    }

    /// Returns shaped text layout cache counters.
    #[must_use]
    pub fn text_layout_cache_stats(&self) -> TextLayoutCacheStats {
        self.text.borrow().layout_cache_stats()
    }

    fn with_text_engine(text_engine: TextEngine) -> Self {
        let mut registry = PropertyRegistry::new();
        let properties = BuiltInProperties::register(&mut registry);
        let content_offset = registry.register(
            "ContentOffset",
            PropertyMetadataBuilder::new(kurbo::Vec2::ZERO)
                .affects_channels(COMPOSE.into_set())
                .build(),
        );
        let mut timeline_properties = TimelinePropertyRegistry::new();
        timeline_properties.register_solid_brush_color(properties.surface.background);
        timeline_properties.register_solid_brush_color(properties.surface.border_brushes.top);
        timeline_properties.register_solid_brush_color(properties.surface.border_brushes.right);
        timeline_properties.register_solid_brush_color(properties.surface.border_brushes.bottom);
        timeline_properties.register_solid_brush_color(properties.surface.border_brushes.left);
        timeline_properties.register_brush_color(properties.foreground);
        timeline_properties.register(properties.opacity);
        timeline_properties.register(properties.surface.border_widths.top);
        timeline_properties.register(properties.surface.border_widths.right);
        timeline_properties.register(properties.surface.border_widths.bottom);
        timeline_properties.register(properties.surface.border_widths.left);
        // Channel-to-channel cascade in the invalidation tracker:
        // STYLE → TEMPLATE → LAYOUT → ARRANGE → GEOMETRY → PAINT → COMPOSE. Once
        // registered, marking any upstream channel auto-marks every
        // downstream one for the same key, so call sites don't have
        // to enumerate every channel a change touches. Bindings live
        // outside this chain.
        let mut invalidation = InvalidationTracker::new();
        invalidation
            .add_cascade(STYLE, TEMPLATE)
            .expect("STYLE → TEMPLATE cascade should be acyclic");
        invalidation
            .add_cascade(TEMPLATE, LAYOUT)
            .expect("TEMPLATE → LAYOUT cascade should be acyclic");
        invalidation
            .add_cascade(LAYOUT, ARRANGE)
            .expect("LAYOUT → ARRANGE cascade should be acyclic");
        invalidation
            .add_cascade(ARRANGE, GEOMETRY)
            .expect("ARRANGE → GEOMETRY cascade should be acyclic");
        invalidation
            .add_cascade(GEOMETRY, PAINT)
            .expect("GEOMETRY → PAINT cascade should be acyclic");
        invalidation
            .add_cascade(PAINT, COMPOSE)
            .expect("PAINT → COMPOSE cascade should be acyclic");

        // A hook can cache derived state that its widget later paints.
        for channel in [
            crate::channels::ARRANGE_WIDGET,
            crate::channels::REALIZE_ELEMENTS,
        ] {
            invalidation
                .add_cascade(channel, PAINT)
                .expect("widget hooks precede paint");
        }

        let elements = ElementStore::new(Box::new(RootWidget));
        let root = elements.root();

        let id = UiId::new();
        let mut me = Self {
            id,
            elements,
            registry,
            properties,
            content_offset,
            invalidation,
            widget_reads: crate::widget_reads::WidgetReads::default(),
            layout_reader: None,
            arrange_batch: InvalidationBatch::new(),
            geometry: GeometryRuntime::new(),
            composition: CompositionRuntime::new(),
            style: StyleRuntime::new(crate::theme::default_cascade(&properties)),
            layout: LayoutRuntime::new(),
            templates: TemplateRuntime::new(),
            text: RefCell::new(text_engine),
            bindings: Some(BindingGraph::new(BINDING)),
            binding_effects: Vec::new(),
            binding_sources: BindingSourceRuntime::new(id),
            events: EventRuntime::new(),
            numeric_drag: None,
            focus: FocusRuntime::new(),
            key_text_fallback: true,
            interaction_exit_roots: Vec::new(),
            timeline: TimelineRuntime::new(),
            motion_policy: MotionPolicy::new(),
            motion_transaction: None,
            timeline_properties,
            timers: TimerRuntime::new(),
            overlays: OverlayRuntime::default(),
            context_menus: ElementSideMap::new(),
            scrolling: ScrollRuntime::new(),
            semantic_callbacks: SemanticCallbackRuntime::default(),
            frame_stats: UiFrameStats::default(),
            arrange_hooks: layout::LayoutHooks::default(),
            realize_hooks: layout::LayoutHooks::default(),
            layout_stabilization_causes: Vec::new(),
            inspection_changes: InspectionChangeRuntime::default(),
            style_vocabulary: StyleVocabulary::new(),
            last_viewport: kurbo::Size::ZERO,
        };
        me.register_builtin_style_vocabulary();
        me.mirror_allocated_element(root, None);
        me.style_one(root);
        me
    }

    /// Returns the id of the tree root.
    #[must_use]
    #[inline]
    pub fn root(&self) -> ElementId {
        self.elements.root()
    }

    /// Returns the property registry. Application code can register its own
    /// properties on top of the built-ins.
    #[must_use]
    #[inline]
    pub fn registry(&self) -> &PropertyRegistry {
        &self.registry
    }

    /// Mutably borrows the property registry.
    #[inline]
    pub fn registry_mut(&mut self) -> &mut PropertyRegistry {
        &mut self.registry
    }

    /// Returns the built-in property handles.
    #[must_use]
    #[inline]
    pub fn properties(&self) -> &BuiltInProperties {
        &self.properties
    }

    /// Returns the total number of live elements (including the root).
    #[must_use]
    pub fn len(&self) -> usize {
        self.elements.len()
    }

    /// Returns `true` if no elements are live.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.elements.is_empty()
    }

    /// Returns a reference to the element with the given id, or `None` if the
    /// id is stale.
    ///
    /// Use [`Self::add_class`] and [`Self::remove_class`] for style changes so
    /// the affected selectors are reevaluated.
    ///
    /// ```compile_fail
    /// use overstory::prelude::*;
    /// let mut ui = Ui::new();
    /// let root = ui.root();
    /// ui.get_mut(root).unwrap();
    /// ```
    #[must_use]
    pub fn get(&self, id: ElementId) -> Option<&Element> {
        self.elements.get(id)
    }

    /// Returns a mutable reference to the element with the given id.
    #[must_use]
    pub(crate) fn get_mut(&mut self, id: ElementId) -> Option<&mut Element> {
        if self.elements.get(id).is_some() {
            self.inspection_changes.record_tree_update(id);
        }
        self.elements.get_mut(id)
    }

    /// Returns typed widget state for an element.
    ///
    /// This is an authoring primitive for external control crates. Application
    /// code should normally prefer the control's semantic query functions over
    /// depending on its retained widget type directly.
    #[must_use]
    pub fn widget_state<T: Widget>(&self, id: ElementId) -> Option<&T> {
        self.get(id)?.widget()?.downcast_ref::<T>()
    }

    /// Returns mutable typed widget state for an element.
    ///
    /// This is an authoring primitive for external control crates. Application
    /// code should normally prefer the control's semantic mutation functions,
    /// which can preserve the control's invariants and notifications.
    #[must_use]
    pub fn widget_state_mut<T: Widget>(&mut self, id: ElementId) -> Option<&mut T> {
        self.get_mut(id)?.widget_mut()?.downcast_mut::<T>()
    }

    /// Replace a widget in place, preserving its element and selector identity.
    pub(crate) fn replace_widget(
        &mut self,
        id: ElementId,
        widget: Box<dyn Widget>,
        affected: ChannelSet,
    ) {
        self.elements.replace_widget(id, widget);
        self.widget_reads.forget_widget_inputs(id);
        self.mark_channels(id, affected);
    }

    /// Marks every channel in `set` dirty for `id` in the tracker.
    pub fn mark_channels(&mut self, id: ElementId, set: ChannelSet) {
        if set.is_empty() {
            return;
        }
        for channel in set.iter() {
            self.frame_stats.channel_marks.record(channel);
            self.invalidation.mark(id, channel);
        }
        self.record_element_tree_update(id);
    }

    pub(crate) fn surface_aware_channels(
        &self,
        property: PropertyId,
        channels: ChannelSet,
    ) -> ChannelSet {
        surface_aware_channels(self.properties, property, channels)
    }

    /// Clears frame-pipeline counters before a host prepares a new frame.
    pub fn reset_frame_stats(&mut self) {
        let renderer_timings = self.frame_stats.renderer_timings;
        let frame_timing = self.frame_stats.frame_timing;
        self.layout_stabilization_causes.clear();
        self.frame_stats = UiFrameStats {
            renderer_timings,
            frame_timing,
            ..UiFrameStats::default()
        };
        self.inspection_changes.record_change();
    }

    /// Records host-measured timings for the most recently prepared frame.
    ///
    /// Core Overstory owns frame counters, but hosts own wall-clock time
    /// collection. Host crates call this after preparing a frame so inspection
    /// snapshots can report the same timing data as host diagnostics.
    pub fn set_frame_timings(&mut self, timings: UiFrameTimings) {
        self.frame_stats.timings = timings;
        self.inspection_changes.record_change();
    }

    /// Records host-measured backend renderer timings for the most recently
    /// submitted frame.
    ///
    /// These timings are separate from [`Self::set_frame_timings`] because
    /// platform hosts usually learn renderer submission costs only after
    /// `prepare_frame` has returned the scene to render.
    pub fn set_renderer_timings(&mut self, timings: UiRendererTimings) {
        self.frame_stats.renderer_timings = timings;
        self.inspection_changes.record_change();
    }

    /// Records host-supplied frame scheduling and presentation facts for the
    /// most recently submitted frame.
    ///
    /// Hosts call this after resolving `frameclock` feedback so inspection
    /// snapshots can explain why a frame was scheduled, when it sampled UI
    /// state, and how the scheduler adapted afterward.
    pub fn set_frame_timing_summary(&mut self, timing: Option<frameclock::FrameTimingSummary>) {
        self.frame_stats.frame_timing = timing;
        self.inspection_changes.record_change();
    }

    /// Records the demand that selected the currently prepared frame.
    ///
    /// Hosts call this while preparing a retained `frameclock` frame so
    /// diagnostics can distinguish input, continuous input, animation, and
    /// background work for the frame whose UI counters are being reported.
    pub fn set_prepared_frame_demand(&mut self, demand: frameclock::FrameDemand) {
        self.frame_stats.prepared_demand = demand;
        self.inspection_changes.record_change();
    }

    /// Returns a snapshot of the current frame-pipeline counters.
    #[must_use]
    pub fn frame_stats(&self) -> UiFrameStats {
        let mut stats = self.frame_stats;
        stats.elements = self.len();
        stats.composition_surfaces = self.composition.surface_count();
        stats.composition_surface_updates = self.composition.surface_update_count();
        stats.text_layout_cache = self.text_layout_cache_stats();
        stats
    }

    /// Returns the invalidation tracker for diagnostics or custom drainers.
    #[must_use]
    #[inline]
    pub fn invalidation(&self) -> &InvalidationTracker<ElementId> {
        &self.invalidation
    }

    /// Returns the retained layer tree derived from this UI.
    ///
    /// Read computed transforms and traversal order after [`Self::compute_layout`]
    /// or [`Self::flush_composition`] has evaluated the latest edits.
    #[must_use]
    #[inline]
    pub fn composition_layers(&self) -> &understory_layer_tree::layer::LayerStore {
        self.composition.layers()
    }

    /// Returns changes from the most recent [`Self::flush_composition`].
    ///
    /// Apply removals before additions, since a new layer may reuse a retired
    /// slot. Layers created and removed between evaluations are omitted. Consume
    /// the changes before editing the tree or evaluating it again.
    #[must_use]
    #[inline]
    pub fn composition_changes(&self) -> &understory_layer_tree::layer::FrameChanges {
        self.composition.last_changes()
    }

    /// Returns every Overstory-owned scene currently attached to a composition
    /// surface.
    ///
    /// The first nonempty recording attaches a surface. Later clears send
    /// an empty scene with the same ID through [`Self::composition_surface_updates`].
    ///
    /// These scenes are keyed by the [`SurfaceId`](crate::SurfaceId)
    /// attached to layers in [`Self::composition_layers`]. Hosts can use this
    /// as the scene content registry until a backend replaces selected
    /// surfaces with GPU or platform resources.
    pub fn composition_surfaces(&self) -> impl Iterator<Item = CompositionSurface<'_>> + '_ {
        self.composition.surfaces()
    }

    /// Returns surfaces whose Overstory-owned scenes were rewritten by the
    /// most recent [`Self::paint`] or [`Self::refresh_presentation_surfaces`] call.
    pub fn composition_surface_updates(&self) -> impl Iterator<Item = CompositionSurface<'_>> + '_ {
        self.composition.surface_updates()
    }

    /// Evaluates pending layer changes and refreshes
    /// [`Self::composition_changes`].
    pub fn flush_composition(&mut self) {
        self.sync_composition_values();
        self.composition.evaluate();
        self.inspection_changes.record_change();
    }
}

pub(crate) fn surface_aware_channels(
    properties: BuiltInProperties,
    property: PropertyId,
    channels: ChannelSet,
) -> ChannelSet {
    // Understory's surface bundle only knows paint-vs-geometry. Overstory
    // additionally treats border style, border width, and padding width as
    // layout inputs because they define the content inset used by Taffy.
    if channels.is_empty() || !is_surface_layout_inset_property(properties, property) {
        return channels;
    }
    channels | LAYOUT.into_set()
}

fn is_surface_layout_inset_property(properties: BuiltInProperties, property: PropertyId) -> bool {
    let surface = properties.surface;
    property == surface.border_styles.top.id()
        || property == surface.border_styles.right.id()
        || property == surface.border_styles.bottom.id()
        || property == surface.border_styles.left.id()
        || property == surface.border_widths.top.id()
        || property == surface.border_widths.right.id()
        || property == surface.border_widths.bottom.id()
        || property == surface.border_widths.left.id()
        || property == surface.padding_widths.top.id()
        || property == surface.padding_widths.right.id()
        || property == surface.padding_widths.bottom.id()
        || property == surface.padding_widths.left.id()
}

#[cfg(feature = "system-fonts")]
impl Default for Ui {
    fn default() -> Self {
        Self::new()
    }
}

fn collect_preorder(ui: &Ui, start: ElementId) -> Vec<ElementId> {
    let mut out = Vec::new();
    walk_preorder(ui, start, &mut out);
    out
}

fn walk_preorder(ui: &Ui, id: ElementId, out: &mut Vec<ElementId>) {
    let Some(element) = ui.get(id) else { return };
    out.push(id);
    for &child in element.children() {
        walk_preorder(ui, child, out);
    }
}
