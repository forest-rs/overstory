// Copyright 2026 the Overstory Authors
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Internal layout-engine state for one retained UI tree.
//!
//! Roadmap:
//! - Keep Taffy internal. Public controls and examples should use Overstory
//!   layout intent rather than storing or passing Taffy node ids.
//! - Collect changes as Taffy rounds boxes. The UI owns the decision to
//!   refresh picking, clipping and composition for each affected branch.
//! - Support custom measurement, viewport constraints, and bring-into-view
//!   requests without leaking engine-specific types.
//! - Preserve replaceability: if a future layout engine fits better, this
//!   runtime should be the narrow adapter boundary.

use kurbo::{Rect, Size};
use taffy::util::ResolveOrZero;
use taffy::{NodeId, RoundTree, TaffyTree, TraversePartialTree, TraverseTree};

use crate::behavior::{MeasureConstraints, MeasureResult, MeasureSpace};
use crate::element::ElementId;
use crate::element_side_map::ElementSideMap;
use crate::layouts::taffy_scalar;

/// Only these four coordinates feed Overstory geometry. Keep them in the
/// existing per-node measurement context so we can compare consecutive solves.
#[derive(Clone, Copy, Default, PartialEq)]
pub(crate) struct LayoutBox {
    pub(crate) location: taffy::Point<f32>,
    pub(crate) size: taffy::Size<f32>,
}

struct LayoutNode {
    element: ElementId,
    rounded: LayoutBox,
}

/// Taffy layout tree plus the element-to-layout-node map.
pub(crate) struct LayoutRuntime {
    /// Internal Taffy tree. Overstory keeps Taffy behind this runtime so most
    /// callers deal in `ElementId` rather than layout-node ids.
    taffy: TaffyTree<LayoutNode>,
    /// Mapping from retained elements to their Taffy layout nodes.
    element_to_taffy: ElementSideMap<NodeId>,
}

impl LayoutRuntime {
    pub(crate) fn new() -> Self {
        let mut taffy = TaffyTree::new();
        // Run the same rounding algorithm ourselves to observe final boxes.
        taffy.disable_rounding();
        Self {
            taffy,
            element_to_taffy: ElementSideMap::new(),
        }
    }

    pub(crate) fn insert_element(&mut self, id: ElementId, parent: Option<ElementId>) {
        let taffy_node = self
            .taffy
            .new_leaf_with_context(
                taffy::Style::default(),
                LayoutNode {
                    element: id,
                    rounded: LayoutBox::default(),
                },
            )
            .expect("taffy leaf allocation should succeed");
        self.element_to_taffy.insert(id, taffy_node);
        if let Some(parent_id) = parent
            && let Some(parent_node) = self.element_to_taffy.get(parent_id).copied()
        {
            self.taffy
                .add_child(parent_node, taffy_node)
                .expect("taffy add_child should succeed for fresh node");
        }
    }

    pub(crate) fn reparent(&mut self, id: ElementId, parent: Option<ElementId>) {
        let node = self.node_for(id).expect("retained child has a layout node");
        if let Some(old) = self.taffy.parent(node) {
            self.taffy
                .remove_child(old, node)
                .expect("layout child belongs to its parent");
        }
        if let Some(parent) = parent {
            let parent = self.node_for(parent).expect("slot has a layout node");
            self.taffy
                .add_child(parent, node)
                .expect("layout child is detached");
        }
    }

    pub(crate) fn remove_element(&mut self, id: ElementId) {
        if let Some(taffy_node) = self.element_to_taffy.remove(id) {
            let _ = self.taffy.remove(taffy_node);
        }
    }

    pub(crate) fn node_for(&self, id: ElementId) -> Option<NodeId> {
        self.element_to_taffy.get(id).copied()
    }

    pub(crate) fn set_style(&mut self, node: NodeId, style: taffy::Style) {
        // Rounding and world-space geometry both use the direct parent as
        // the containing block. Keep this in sync with LayoutPlacement.
        debug_assert!(
            matches!(
                style.position,
                taffy::Position::Relative | taffy::Position::Absolute
            ),
            "rounding requires each parent to be its children's containing block"
        );
        let _ = self.taffy.set_style(node, style);
    }

    pub(crate) fn layout(&self, node: NodeId) -> Option<LayoutBox> {
        self.taffy.get_node_context(node).map(|node| node.rounded)
    }

    pub(crate) fn content_bounds(&self, id: ElementId, bounds: Rect) -> Rect {
        let Some(node) = self.node_for(id) else {
            return bounds;
        };
        // Overstory folds visible borders into the layout padding.
        let inset = self.taffy.unrounded_layout(node).padding;
        let x = bounds.x0 + f64::from(inset.left);
        let y = bounds.y0 + f64::from(inset.top);
        Rect::new(
            x,
            y,
            (bounds.x1 - f64::from(inset.right)).max(x),
            (bounds.y1 - f64::from(inset.bottom)).max(y),
        )
    }

    /// Returns the number of boxes rounded. For each changed box, indicate
    /// whether its local origin moved as well.
    pub(crate) fn round_layout(
        &mut self,
        root: NodeId,
        changed: impl FnMut(ElementId, bool),
    ) -> usize {
        let mut rounding = Rounding {
            tree: &mut self.taffy,
            changed,
            visited: 0,
        };
        taffy::round_layout(&mut rounding, root);
        rounding.visited
    }

    /// Let Taffy handle leaf constraints, padding, borders and aspect ratios.
    /// A missing intrinsic measurement contributes zero content size.
    pub(crate) fn compute_layout(
        &mut self,
        root: NodeId,
        viewport: Size,
        mut measure: impl FnMut(ElementId, MeasureConstraints) -> MeasureResult,
    ) {
        let available = taffy::Size {
            width: taffy::AvailableSpace::Definite(taffy_scalar(viewport.width)),
            height: taffy::AvailableSpace::Definite(taffy_scalar(viewport.height)),
        };
        self.taffy
            .compute_layout_with_measure(root, available, |inputs, _, node, style| {
                let mut baselines = taffy::Baselines::NONE;
                let mut output = taffy::compute_leaf_layout(
                    inputs,
                    style,
                    // Overstory dimensions never contain CSS calc() expressions.
                    |_, _| 0.,
                    |_, available| {
                        // During final layout the callback's known dimensions are
                        // empty. Take the assignment from the outer inputs and
                        // its content-box length from Taffy's adjusted space.
                        let known = inputs.known_dimensions;
                        let constraints = MeasureConstraints {
                            width: measure_space(available.width, known.width),
                            height: measure_space(available.height, known.height),
                        };
                        let id = node
                            .expect("every retained layout node has a context")
                            .element;
                        let result = measure(id, constraints);
                        let baseline = |offset| {
                            let top = style
                                .padding
                                .top
                                .resolve_or_zero(inputs.parent_size.width, |_, _| 0.);
                            top + taffy_scalar(offset)
                        };
                        baselines.first = result.first_baseline.map(baseline);
                        baselines.last = result.last_baseline.map(baseline);
                        taffy::Size {
                            width: taffy_scalar(result.size.width),
                            height: taffy_scalar(result.size.height),
                        }
                    },
                );
                output.baselines = baselines;
                output
            })
            .expect("retained root has a layout node");
    }
}

fn measure_space(space: taffy::AvailableSpace, known: Option<f32>) -> MeasureSpace {
    match space {
        taffy::AvailableSpace::MinContent => MeasureSpace::MinContent,
        taffy::AvailableSpace::MaxContent => MeasureSpace::MaxContent,
        taffy::AvailableSpace::Definite(value) => {
            let length = f64::from(value.max(0.));
            if known.is_some() {
                MeasureSpace::Exact(length)
            } else {
                MeasureSpace::AtMost(length)
            }
        }
    }
}

/// Let Taffy apply its cumulative rounding rules, including fractional
/// shifts that change a child while its parent still rounds to the same box.
struct Rounding<'a, F> {
    tree: &'a mut TaffyTree<LayoutNode>,
    changed: F,
    visited: usize,
}

impl<F> TraversePartialTree for Rounding<'_, F> {
    type ChildIter<'a>
        = <TaffyTree<LayoutNode> as TraversePartialTree>::ChildIter<'a>
    where
        Self: 'a;

    #[inline]
    fn child_ids(&self, id: NodeId) -> Self::ChildIter<'_> {
        self.tree.child_ids(id)
    }

    #[inline]
    fn child_count(&self, id: NodeId) -> usize {
        self.tree.child_count(id)
    }

    #[inline]
    fn get_child_id(&self, id: NodeId, index: usize) -> NodeId {
        self.tree.get_child_id(id, index)
    }
}

impl<F> TraverseTree for Rounding<'_, F> {}

impl<F: FnMut(ElementId, bool)> RoundTree for Rounding<'_, F> {
    // Every Overstory parent establishes a containing block. Its positioned
    // children already appear at the correct depth in the retained tree.
    // Round them there exactly once, including when a collapsed ancestor
    // leaves them out of Taffy's list of hoisted boxes.
    fn is_out_of_flow(&self, _: NodeId) -> bool {
        false
    }

    fn hoisted_child_count(&self, _: NodeId) -> usize {
        0
    }

    fn get_hoisted_child_id(&self, _: NodeId, _: usize) -> NodeId {
        unreachable!("rounding visits positioned children through their parent")
    }

    #[inline]
    fn get_unrounded_layout(&self, id: NodeId) -> taffy::Layout {
        *self.tree.unrounded_layout(id)
    }

    #[inline]
    fn set_final_layout(&mut self, id: NodeId, layout: &taffy::Layout) {
        self.visited += 1;
        let node = self
            .tree
            .get_node_context_mut(id)
            .expect("every retained layout node has a context");
        let rounded = LayoutBox {
            location: layout.location,
            size: layout.size,
        };
        if node.rounded != rounded {
            let moved = node.rounded.location != rounded.location;
            node.rounded = rounded;
            (self.changed)(node.element, moved);
        }
    }
}
