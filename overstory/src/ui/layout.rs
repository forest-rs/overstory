// Copyright 2026 the Overstory Authors
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Layout computation, bounds writes, and box-tree geometry queries.

use alloc::vec::Vec;
use core::any::TypeId;

use kurbo::{Point, Rect, RoundedRect, Size, Vec2};
use understory_box_tree::NodeId;
use understory_presentation::{BorderStyle, Edges};
use understory_property::{DependencyObject, LocalValueSource};

use crate::behavior::{KnownDimensions, MeasureConstraints};
use crate::channels::{ARRANGE, ARRANGE_WIDGET, LAYOUT, REALIZE_ELEMENTS};
use crate::diagnostics::{LayoutOutcome, LayoutStabilizationCause, LayoutStabilizationPhase};
use crate::element::{Element, ElementId};
use crate::layouts::{
    Layout, LayoutAlignment, LayoutContainer, LayoutDirection, LayoutEdges, LayoutOverflow,
    LayoutPlacement, LayoutSize, LayoutSpacing, taffy_scalar,
};
use crate::motion::{PresentationSlot, PresentationTarget};
use crate::properties::Visibility;
use crate::widget_reads::Phase;

use super::{Ui, Widget};

const LAYOUT_PASS_BUDGET: usize = 4;

/// Cache the participants in one phase in tree order. Each phase takes its
/// own snapshot because earlier callbacks may have changed the tree.
#[derive(Default)]
pub(super) struct LayoutHooks {
    revision: Option<u64>,
    ids: Vec<ElementId>,
    pending: invalidation::InvalidationBatch<ElementId>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum HookScope {
    All,
    Readers,
}

impl LayoutHooks {
    fn run(
        &mut self,
        ui: &mut Ui,
        phase: Phase,
        scope: HookScope,
        mut visit: impl FnMut(ElementId, &mut dyn Widget, &mut Ui) -> Option<TypeId>,
    ) {
        let channel = phase.channel();
        let mut dispatch = |id, ui: &mut Ui| {
            // A temporarily borrowed widget stays eligible. A wrapper may call
            // another widget's default hook, so only retire the default for
            // the actual receiver. An unchanged result is still a real hook.
            let mut keep = true;
            ui.with_widget_mut(id, |widget, ui| {
                let previous = ui.layout_reader.replace(ui.widget_reads.begin(id, phase));
                let default_for = visit(id, widget, ui);
                ui.layout_reader = previous;
                if let Some(default_for) = default_for {
                    keep = default_for != (*widget).type_id();
                }
            });
            keep
        };
        // Take a snapshot before dispatch so that callbacks can schedule more work.
        if scope == HookScope::Readers {
            if !ui.invalidation.has_invalidated(channel) {
                return;
            }
            ui.invalidation.drain_into(channel, &mut self.pending);
            // A single reader needs no ordering or discovery pass.
            if self.pending.len() == 1 {
                for id in self.pending.iter() {
                    dispatch(id, ui);
                }
                return;
            }
        } else {
            // The normal pass already visits every participant.
            ui.invalidation.clear(channel);
        }

        let revision = ui.elements.tree_revision();
        if self.revision != Some(revision) {
            self.ids.clear();
            super::walk_preorder(ui, ui.root(), &mut self.ids);
            self.revision = Some(revision);
        }

        self.ids.retain(|&id| {
            if !ui.get(id).is_some_and(Element::has_widget_identity) {
                return false;
            }
            if scope == HookScope::Readers && !self.pending.contains(id) {
                return true;
            }
            dispatch(id, ui)
        });
    }
}

fn available_to_f64(s: taffy::AvailableSpace) -> f64 {
    match s {
        taffy::AvailableSpace::Definite(v) => f64::from(v),
        taffy::AvailableSpace::MinContent | taffy::AvailableSpace::MaxContent => f64::INFINITY,
    }
}

fn finite_non_negative(value: f64) -> f64 {
    if value.is_finite() && value > 0.0 {
        value
    } else {
        0.0
    }
}

impl Ui {
    /// Sets the inherited inline direction for a retained subtree.
    ///
    /// The ordinary property-change pipeline preserves element identity and
    /// interaction state while invalidating every inheriting descendant for
    /// direction-aware layout, presentation, and accessibility updates.
    pub fn set_layout_direction(&mut self, id: ElementId, direction: LayoutDirection) {
        self.set_local(id, self.properties.layout_direction, direction);
    }

    /// Returns the resolved inline direction for an element.
    #[must_use]
    pub fn layout_direction(&self, id: ElementId) -> Option<LayoutDirection> {
        let element = self.get(id)?;
        Some(self.resolve_value_for(element, self.properties.layout_direction))
    }

    /// Sets an element's layout contribution.
    ///
    /// This is the app-facing shortcut for writing layout longhands. Only
    /// contributions explicitly carried by `layout` are written, so a size
    /// update does not shadow styled padding, alignment, or placement.
    pub fn set_layout(&mut self, id: ElementId, layout: impl Into<Layout>) {
        let parts = layout.into().into_parts();
        if let Some(container) = parts.container {
            self.set_layout_container(id, container);
        }
        if let Some(size) = parts.size {
            self.set_layout_size(id, size);
        }
        if let Some(spacing) = parts.spacing {
            self.set_layout_spacing(id, spacing);
        }
        if let Some(alignment) = parts.alignment {
            self.set_layout_alignment(id, alignment);
        }
        if let Some(overflow) = parts.overflow {
            self.set_layout_overflow(id, overflow);
        }
        if let Some(placement) = parts.placement {
            self.set_layout_placement(id, placement);
        }
    }

    /// Sets an element's container-layout contribution.
    pub fn set_layout_container(&mut self, id: ElementId, container: impl Into<LayoutContainer>) {
        self.set_local(id, self.properties.layout_container, container.into());
    }

    /// Sets an element's size and flex-item contribution.
    pub fn set_layout_size(&mut self, id: ElementId, size: impl Into<LayoutSize>) {
        self.set_local(id, self.properties.layout_size, size.into());
    }

    /// Sets an element's margin and child-gap contribution.
    pub fn set_layout_spacing(&mut self, id: ElementId, spacing: impl Into<LayoutSpacing>) {
        self.set_local(id, self.properties.layout_spacing, spacing.into());
    }

    /// Sets the canonical box padding used by both layout and surface
    /// decoration geometry.
    ///
    /// The values are physical top/right/bottom/left logical pixels. Layout
    /// combines this padding with resolved border widths to derive the Taffy
    /// content inset; painting resolves the same properties into
    /// `SurfacePrimitive::padding_widths`.
    pub fn set_box_padding(&mut self, id: ElementId, padding: Edges<f64>) {
        let properties = self.properties.surface.padding_widths;
        self.set_local(id, properties.top, padding.top);
        self.set_local(id, properties.right, padding.right);
        self.set_local(id, properties.bottom, padding.bottom);
        self.set_local(id, properties.left, padding.left);
    }

    /// Sets an element's child and self-alignment contribution.
    pub fn set_layout_alignment(&mut self, id: ElementId, alignment: impl Into<LayoutAlignment>) {
        self.set_local(id, self.properties.layout_alignment, alignment.into());
    }

    /// Sets an element's overflow contribution.
    pub fn set_layout_overflow(&mut self, id: ElementId, overflow: impl Into<LayoutOverflow>) {
        self.set_local(id, self.properties.layout_overflow, overflow.into());
    }

    /// Sets an element's layout placement contribution.
    ///
    /// This controls flow-vs-absolute positioning independently from the
    /// element's sizing, padding, and child layout. If the element has a
    /// style-authored [`crate::motion::PresentationTarget::layer_offset`] rule,
    /// changing placement also requests a composition-sampled placement
    /// transition for the next layout pass.
    pub fn set_layout_placement(&mut self, id: ElementId, placement: impl Into<LayoutPlacement>) {
        self.request_styled_presentation_transition(
            id,
            PresentationTarget::Slot(PresentationSlot::LayerOffset),
        );
        self.set_layout_placement_raw(id, placement);
    }

    /// Sets whether an element participates in presentation and layout.
    pub fn set_visibility(&mut self, id: ElementId, visibility: Visibility) {
        self.set_local(id, self.properties.visibility, visibility);
    }

    /// Returns an element's resolved visibility.
    #[must_use]
    pub fn visibility(&self, id: ElementId) -> Option<Visibility> {
        let element = self.get(id)?;
        Some(self.resolve_value_for(element, self.properties.visibility))
    }

    /// Returns whether an element and every retained ancestor are visible.
    #[must_use]
    pub fn is_effectively_visible(&self, id: ElementId) -> bool {
        let mut current = Some(id);
        while let Some(candidate) = current {
            let Some(element) = self.get(candidate) else {
                return false;
            };
            if self.resolve_value_for(element, self.properties.visibility) != Visibility::Visible {
                return false;
            }
            current = element.parent();
        }
        true
    }

    /// Sets an element's layout placement without requesting presentation
    /// motion, cancelling any active layer-offset transition for the element.
    pub(crate) fn set_layout_placement_without_motion(
        &mut self,
        id: ElementId,
        placement: impl Into<LayoutPlacement>,
    ) {
        self.clear_presentation_target(id, PresentationTarget::Slot(PresentationSlot::LayerOffset));
        self.mark_channels(id, ARRANGE.into());
        self.set_layout_placement_raw(id, placement);
    }

    fn set_layout_placement_raw(&mut self, id: ElementId, placement: impl Into<LayoutPlacement>) {
        let placement_prop = self.properties.layout_placement;
        self.set_local(id, placement_prop, placement.into());
    }

    /// Hit-tests `point` against the box tree and returns the topmost,
    /// deepest element whose node covers it.
    ///
    /// Internally delegates to `understory_box_tree`'s spatial index.
    /// Returns `None` if no node is hit. Requires that the most recent
    /// geometry mutation has been committed; `compute_layout` commits as its
    /// last step, and read-only consumers in tests either go through layout or
    /// write nothing first.
    #[must_use]
    pub fn hit_test(&self, point: Point) -> Option<ElementId> {
        self.responder().hit_test(point)
    }

    /// Returns the element that owns a given `NodeId`, if any. Helper
    /// for callers that bridge between the box tree's id-space and
    /// the element id-space (e.g. responder integration).
    #[must_use]
    pub fn node_to_element(&self, node: NodeId) -> Option<ElementId> {
        self.geometry.node_to_element(node)
    }

    /// Returns the primary box-tree node for `id`, or `None` for
    /// stale ids.
    #[must_use]
    pub fn box_for(&self, id: ElementId) -> Option<NodeId> {
        self.geometry.box_for(id)
    }

    /// Resolves the effective `Bounds` for `id` through the cascade.
    #[must_use]
    pub fn effective_bounds(&self, id: ElementId) -> Rect {
        self.resolved_value(id, self.properties.bounds)
            .unwrap_or(Rect::ZERO)
    }

    /// Resolves the complete effective `Layout` for `id` through the cascade.
    #[must_use]
    pub fn effective_layout(&self, id: ElementId) -> Layout {
        let Some(element) = self.get(id) else {
            return Layout::default();
        };
        self.effective_layout_for_element(element)
    }

    fn effective_layout_for_element(&self, element: &Element) -> Layout {
        let mut layout = self.resolve_value_for(element, self.properties.layout);
        layout.merge_container(self.resolve_value_for(element, self.properties.layout_container));
        layout.merge_size(self.resolve_value_for(element, self.properties.layout_size));
        layout.merge_spacing(self.resolve_value_for(element, self.properties.layout_spacing));
        layout.merge_alignment(self.resolve_value_for(element, self.properties.layout_alignment));
        layout.merge_overflow(self.resolve_value_for(element, self.properties.layout_overflow));
        layout.merge_placement(self.resolve_value_for(element, self.properties.layout_placement));
        if self.resolve_value_for(element, self.properties.visibility) == Visibility::Collapsed {
            layout.merge_container(
                LayoutContainer::new().display(crate::layouts::LayoutDisplay::None),
            );
        }
        layout
    }

    fn effective_layout_for_taffy(&self, id: ElementId) -> Option<Layout> {
        let element = self.get(id)?;
        let mut layout = self.effective_layout_for_element(element);
        if let Some(inset) = self.effective_box_layout_inset(element) {
            layout.merge_spacing(LayoutSpacing::new().padding(inset));
        }
        Some(layout)
    }

    /// Resolves the effective `LayoutPlacement` for `id` through the cascade.
    #[must_use]
    pub fn effective_layout_placement(&self, id: ElementId) -> LayoutPlacement {
        self.effective_layout(id).placement()
    }

    /// Computes layout for the tree against the given viewport size and
    /// writes each element's `Bounds` (via the cascade-resolved `Layout`).
    ///
    /// Drains pending property bindings first so binding-driven writes
    /// participate in this frame's layout. Then flushes the LAYOUT
    /// channel: any element whose `Layout` has changed gets its engine style
    /// pushed before layout is recomputed. Arrange-only invalidations, such as
    /// scroll offsets, reuse the previous layout results and only rewrite
    /// world-space bounds, hit-test geometry, and composition geometry.
    /// `Bounds` writes use the standard `set_local_notifying` path so
    /// GEOMETRY/PAINT cascade naturally for elements whose box changed.
    ///
    /// A changed property can also wake just its arrangement or realization
    /// readers on the existing bounds. These callbacks can run even when
    /// the outcome reports zero layout passes. A change to layout or the
    /// child tree still requests a bounded layout pass.
    ///
    /// Returns whether layout stabilized within the bounded pass budget.
    /// A [`LayoutOutcome::Deferred`] result preserves a `LAYOUT` invalidation;
    /// direct callers should arrange another frame, while the `overstory_host`
    /// driver does so automatically.
    ///
    /// Existing statement-style calls may ignore the returned value. Frame
    /// drivers should handle [`LayoutOutcome::Deferred`] before treating the
    /// current frame as terminal.
    pub fn compute_layout(&mut self, viewport: Size) -> LayoutOutcome {
        self.flush_bindings();
        self.sync_overlay_directions();
        if self.last_viewport != viewport {
            self.last_viewport = viewport;
            self.mark_channels(self.root(), LAYOUT.into());
        }
        let mut needs_layout = self.invalidation.has_invalidated(LAYOUT);
        let needs_arrange = self.invalidation.has_invalidated(ARRANGE);
        if !needs_layout {
            self.layout_stabilization_causes.clear();
            if needs_arrange {
                self.write_arranged_bounds();
                // Moving a child can invalidate another widget's measurement.
                // Solve before dispatching hooks that need those new bounds.
                needs_layout = self.invalidation.has_invalidated(LAYOUT);
            }
            if !needs_layout && self.hooks_pending() {
                let mut causes = core::mem::take(&mut self.layout_stabilization_causes);
                self.run_arrange_widgets(&mut causes, HookScope::Readers);
                if causes.is_empty() && !self.invalidation.has_invalidated(LAYOUT) {
                    self.run_element_realization(&mut causes, HookScope::Readers);
                }
                needs_layout = !causes.is_empty()
                    || self.invalidation.has_invalidated(LAYOUT)
                    || self.hooks_pending();
                self.layout_stabilization_causes = causes;
            }
        }
        self.frame_stats.layout_requested |= needs_layout;
        let outcome = if needs_layout {
            self.compute_layout_until_stable(viewport)
        } else {
            LayoutOutcome::default()
        };
        self.frame_stats.layout_outcome = outcome;
        self.frame_stats.layout_stabilization_causes = self.layout_stabilization_causes.len();
        if needs_layout || needs_arrange {
            self.reposition_overlays(viewport);
        }
        // Finalize the box tree: refresh world-space data and the
        // spatial index so the next `hit_test` (or any other tree
        // query) reflects this frame's geometry.
        self.geometry.commit();
        if needs_layout || needs_arrange || self.overlays.frame_needs_refresh() {
            self.refresh_overlay_frame();
        }
        self.flush_composition();
        self.inspection_changes.record_change();
        outcome
    }

    fn compute_layout_until_stable(&mut self, viewport: Size) -> LayoutOutcome {
        for passes in 1..=LAYOUT_PASS_BUDGET {
            if !self.compute_layout_pass(viewport) {
                return LayoutOutcome::Stable { passes };
            }
        }
        // A widget explicitly requested another pass. Preserve that work for
        // the next frame instead of committing an apparently stable terminal
        // state after silently exhausting this frame's budget.
        self.mark_channels(self.root(), LAYOUT.into());
        LayoutOutcome::Deferred {
            passes: LAYOUT_PASS_BUDGET,
        }
    }

    fn compute_layout_pass(&mut self, viewport: Size) -> bool {
        self.frame_stats.layout_passes += 1;
        self.layout_stabilization_causes.clear();
        // Bindings first — they may dirty LAYOUT/GEOMETRY/PAINT for their
        // targets.
        self.flush_bindings();
        // Push any pending Layout changes into the layout engine. We collect
        // first to separate the immutable cascade walk from the mutable engine
        // update.
        let dirty: Vec<ElementId> = self.invalidation.drain_sorted(LAYOUT).collect();
        let updates: Vec<_> = dirty
            .into_iter()
            .filter_map(|id| {
                let taffy_node = self.layout.node_for(id)?;
                let element = self.get(id)?;
                let direction = self.resolve_value_for(element, self.properties.layout_direction);
                let mut style = self.effective_layout_for_taffy(id)?.to_taffy();
                style.direction = direction.to_taffy();
                Some((id, taffy_node, style))
            })
            .collect();
        self.frame_stats.layout_style_updates += updates.len();
        for (id, node, style) in updates {
            // Taffy discards every constraint cached on this node in set_style.
            // A viewport-only pass may still reuse measurements on other nodes.
            self.layout.set_style(node, style);
            self.widget_reads.forget_measurements(id);
        }

        let Some(root_taffy) = self.layout.node_for(self.root()) else {
            return false;
        };
        let available = taffy::Size {
            width: taffy::AvailableSpace::Definite(taffy_scalar(viewport.width)),
            height: taffy::AvailableSpace::Definite(taffy_scalar(viewport.height)),
        };

        // Run taffy with a measure callback that dispatches to the elements'
        // widgets. Split-borrow the disjoint Ui fields so the closure can
        // read everything it needs while the taffy tree is &mut.
        let mut measured_widgets = 0_usize;
        {
            let taffy = self.layout.taffy_mut();
            let registry = &self.registry;
            let properties = &self.properties;
            let style = &self.style;
            let elements = &self.elements;
            let text = &self.text;
            let _ = taffy.compute_layout_with_measure(
                root_taffy,
                available,
                |known, avail, _node_id, ctx_id, _style| {
                    let Some(&id) = ctx_id.map(|v| &*v) else {
                        return taffy::Size::ZERO;
                    };
                    let Some(element) = elements.get(id) else {
                        return taffy::Size::ZERO;
                    };
                    let Some(widget) = element.widget() else {
                        // Anonymous container: defer to taffy's
                        // default style-based sizing.
                        return taffy::Size::ZERO;
                    };
                    measured_widgets += 1;
                    let match_state = style.match_state(id);
                    let measure_ctx = crate::behavior::MeasureContext {
                        registry,
                        properties,
                        theme: style.theme(),
                        expressions: style.expressions(),
                        cascade: style.cascade(),
                        match_state,
                        lookup: crate::lookup::ElementResolveLookup::new(elements, style),
                        reads: &self.widget_reads,
                        reader: self.widget_reads.begin(id, Phase::Measure),
                        text,
                    };
                    let constraints = MeasureConstraints {
                        available: Size::new(
                            available_to_f64(avail.width),
                            available_to_f64(avail.height),
                        ),
                        known: KnownDimensions {
                            width: known.width.map(f64::from),
                            height: known.height.map(f64::from),
                        },
                    };
                    match widget.measure(element, &measure_ctx, constraints) {
                        Some(size) => taffy::Size {
                            width: taffy_scalar(size.width),
                            height: taffy_scalar(size.height),
                        },
                        None => taffy::Size::ZERO,
                    }
                },
            );
        }
        self.frame_stats.measured_widgets += measured_widgets;

        self.write_arranged_bounds();
        let mut causes = core::mem::take(&mut self.layout_stabilization_causes);
        self.run_arrange_widgets(&mut causes, HookScope::All);
        if causes.is_empty() {
            self.run_element_realization(&mut causes, HookScope::All);
        }
        for element in self.invalidation.peek_sorted(LAYOUT) {
            if !causes.iter().any(|cause| cause.element == element) {
                causes.push(LayoutStabilizationCause {
                    element,
                    phase: LayoutStabilizationPhase::LayoutInvalidation,
                });
            }
        }
        let changed = !causes.is_empty() || self.hooks_pending();
        self.layout_stabilization_causes = causes;
        changed
    }

    // Realization can remove its own widget and continue inspecting the tree.
    // Never restore inputs for a retired generation during that callback.
    pub(super) fn active_layout_reader(&self) -> Option<crate::widget_reads::Reader> {
        self.layout_reader
            .filter(|reader| self.get(reader.element).is_some())
    }

    fn hooks_pending(&self) -> bool {
        self.invalidation.has_invalidated(ARRANGE_WIDGET)
            || self.invalidation.has_invalidated(REALIZE_ELEMENTS)
    }

    fn run_arrange_widgets(
        &mut self,
        causes: &mut Vec<LayoutStabilizationCause>,
        scope: HookScope,
    ) {
        let mut hooks = core::mem::take(&mut self.arrange_hooks);
        hooks.run(self, Phase::Arrange, scope, |id, widget, ui| {
            ui.frame_stats.arrange_widget_visits += 1;
            let mut ctx = crate::behavior::ArrangeContext::new(id, ui);
            if widget.arrange(&mut ctx).layout_changed() {
                causes.push(LayoutStabilizationCause {
                    element: id,
                    phase: LayoutStabilizationPhase::Arrange,
                });
            }
            ctx.default_for
        });
        self.arrange_hooks = hooks;
    }

    fn run_element_realization(
        &mut self,
        causes: &mut Vec<LayoutStabilizationCause>,
        scope: HookScope,
    ) {
        let mut hooks = core::mem::take(&mut self.realize_hooks);
        hooks.run(self, Phase::Realize, scope, |id, widget, ui| {
            let mut ctx = crate::behavior::ElementRealizeContext::new(id, ui);
            let changed = widget.realize_elements(&mut ctx).changed();
            let default_for = ctx.default_for;
            ui.frame_stats.element_realize_visits += 1;
            if changed {
                ui.frame_stats.element_realize_changes += 1;
                causes.push(LayoutStabilizationCause {
                    element: id,
                    phase: LayoutStabilizationPhase::ElementRealization,
                });
            }
            default_for
        });
        self.realize_hooks = hooks;
    }

    fn write_arranged_bounds(&mut self) {
        // The tree supplies the order. Snapshot membership before writing
        // bounds so new marks remain pending for the next pass.
        self.invalidation
            .drain_into(ARRANGE, &mut self.arrange_batch);
        if self.arrange_batch.is_empty() {
            return;
        }
        // A dirty branch needs all derived state, even if layout gives it
        // the same rectangle (visibility, picking, scrolling, motion). Still
        // inspect every sibling: flex and grid can move unmarked nodes.
        self.write_bounds_recursive(self.root(), Point::ZERO, Vec2::ZERO, true, true, false);
    }

    pub(in crate::ui) fn arrange_overlay_at(&mut self, id: ElementId, origin: Point) {
        let Some(node) = self.layout.node_for(id) else {
            return;
        };
        let Some(layout) = self.layout.layout(node) else {
            return;
        };
        let translation = Vec2::new(
            origin.x - f64::from(layout.location.x),
            origin.y - f64::from(layout.location.y),
        );
        let parent = self.get(id).and_then(Element::parent);
        let parent_visible = parent.is_none_or(|parent| self.is_effectively_visible(parent));
        let parent_hit_test_visible = parent.is_none_or(|parent| {
            self.get(parent)
                .and_then(|element| {
                    element
                        .widget()
                        .map(|widget| widget.is_hit_test_subtree_visible(element))
                })
                .unwrap_or(true)
        });
        self.write_bounds_recursive(
            id,
            Point::new(translation.x, translation.y),
            translation,
            parent_visible,
            parent_hit_test_visible,
            true,
        );
    }

    fn write_bounds_recursive(
        &mut self,
        id: ElementId,
        parent_origin: Point,
        parent_child_offset: Vec2,
        parent_visible: bool,
        parent_hit_test_visible: bool,
        force_subtree: bool,
    ) {
        let Some(taffy_node) = self.layout.node_for(id) else {
            return;
        };
        let Some(layout) = self.layout.layout(taffy_node) else {
            return;
        };
        let local_offset = parent_child_offset
            + Vec2::new(f64::from(layout.location.x), f64::from(layout.location.y));
        let origin = Point::new(
            parent_origin.x + f64::from(layout.location.x),
            parent_origin.y + f64::from(layout.location.y),
        );
        let rect = Rect::new(
            origin.x,
            origin.y,
            origin.x + f64::from(layout.size.width),
            origin.y + f64::from(layout.size.height),
        );
        let bounds_prop = self.properties.bounds;
        // Compare the arranged slot itself. A matching cascade or animation
        // value must not prevent layout from establishing the local target.
        let bounds_changed = self.get(id).and_then(|element| {
            element
                .property_store()
                .get_local_at_source(bounds_prop, LocalValueSource::Local)
        }) != Some(&rect);
        let force_subtree = force_subtree || bounds_changed || self.arrange_batch.contains(id);
        if !force_subtree
            && self
                .get(id)
                .is_some_and(|element| element.children().is_empty())
        {
            return;
        }
        if bounds_changed {
            self.set_local(id, bounds_prop, rect);
            self.frame_stats.bounds_written += 1;
        }
        let visible = parent_visible && self.visibility(id) == Some(Visibility::Visible);
        let child_offset = self
            .get(id)
            .and_then(|element| {
                element
                    .widget()
                    .map(|widget| widget.child_layout_offset(element))
            })
            .unwrap_or(Vec2::ZERO);
        let clips_subtree = self
            .get(id)
            .and_then(|element| element.widget().map(|widget| widget.clips_subtree(element)))
            .unwrap_or(false);

        // Mirror the world-space bounds into the box tree's primary
        // node for this element. Since every node is currently a
        // tree root with IDENTITY transform, `local_bounds == world_bounds`
        // and hit testing matches the old element-bounds walk.
        if let Some(primary) = self.box_for(id) {
            self.geometry.set_local_bounds(primary, rect);
            let clip = clips_subtree.then(|| RoundedRect::from_rect(rect, 0.0));
            self.geometry.set_local_clip(primary, clip);
            let widget_pickable = self
                .get(id)
                .and_then(|element| {
                    element
                        .widget()
                        .map(|widget| widget.is_hit_test_visible(element))
                })
                .unwrap_or(true);
            let mut flags = self.geometry.flags(primary).unwrap_or_default();
            flags.set(
                understory_box_tree::NodeFlags::PICKABLE,
                visible && parent_hit_test_visible && widget_pickable,
            );
            self.geometry.set_flags(primary, flags);
        }
        let subtree_hit_test_visible = parent_hit_test_visible
            && self
                .get(id)
                .and_then(|element| {
                    element
                        .widget()
                        .map(|widget| widget.is_hit_test_subtree_visible(element))
                })
                .unwrap_or(true);
        let local_clip = clips_subtree.then(|| {
            RoundedRect::from_rect(
                Rect::from_origin_size((0.0, 0.0), Size::new(rect.width(), rect.height())),
                0.0,
            )
        });
        // Composition can use a sampled timeline value while layout and hit
        // testing keep the resolved target geometry.
        self.sync_composition_offset_target(id, local_offset);
        let composition_offset = self.presented_composition_offset(id, local_offset);
        self.composition.set_geometry(
            id,
            composition_offset,
            Vec2::new(rect.x0, rect.y0),
            rect.size(),
            local_clip,
            self.presented_visual_transform(id),
        );
        let opacity = self.presented_layer_opacity(id);
        self.composition.set_opacity(id, opacity);
        self.composition.set_hidden(id, !visible);

        // Arrangement writes geometry only. Widget hooks that can edit
        // the child list run in a separate pass.
        let child_origin = origin + child_offset;
        let count = self.get(id).map_or(0, |el| el.children().len());
        for index in 0..count {
            let child = self
                .elements
                .get(id)
                .expect("live layout parent")
                .children()[index];
            self.write_bounds_recursive(
                child,
                child_origin,
                child_offset,
                visible,
                subtree_hit_test_visible,
                force_subtree,
            );
        }
    }

    fn presented_composition_offset(&self, id: ElementId, local_offset: Vec2) -> Vec2 {
        self.presented_value(
            id,
            PresentationTarget::Slot(PresentationSlot::LayerOffset),
            local_offset,
        )
    }
}

impl Ui {
    fn effective_box_layout_inset(&self, element: &Element) -> Option<LayoutEdges> {
        let surface = self.properties.surface;
        let border = Edges::new(
            visible_surface_border_width(
                self.resolve_value_for(element, surface.border_widths.top),
                self.resolve_value_for(element, surface.border_styles.top),
            ),
            visible_surface_border_width(
                self.resolve_value_for(element, surface.border_widths.right),
                self.resolve_value_for(element, surface.border_styles.right),
            ),
            visible_surface_border_width(
                self.resolve_value_for(element, surface.border_widths.bottom),
                self.resolve_value_for(element, surface.border_styles.bottom),
            ),
            visible_surface_border_width(
                self.resolve_value_for(element, surface.border_widths.left),
                self.resolve_value_for(element, surface.border_styles.left),
            ),
        );
        let padding = Edges::new(
            finite_non_negative(self.resolve_value_for(element, surface.padding_widths.top)),
            finite_non_negative(self.resolve_value_for(element, surface.padding_widths.right)),
            finite_non_negative(self.resolve_value_for(element, surface.padding_widths.bottom)),
            finite_non_negative(self.resolve_value_for(element, surface.padding_widths.left)),
        );

        let inset = LayoutEdges::from_surface_edges(Edges::new(
            border.top + padding.top,
            border.right + padding.right,
            border.bottom + padding.bottom,
            border.left + padding.left,
        ));
        (!inset.is_zero()).then_some(inset)
    }
}

fn visible_surface_border_width(width: f64, style: BorderStyle) -> f64 {
    if style.paints_border() {
        finite_non_negative(width)
    } else {
        0.0
    }
}
