// Copyright 2026 the Overstory Authors
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Internal layout-engine state for one retained UI tree.
//!
//! Roadmap:
//! - Keep Taffy internal. Public controls and examples should use Overstory
//!   layout intent rather than storing or passing Taffy node ids.
//! - Add incremental layout and layout diagnostics before examples become large
//!   enough that whole-tree recomputation hides performance problems.
//! - Support custom measurement, viewport constraints, and bring-into-view
//!   requests without leaking engine-specific types.
//! - Preserve replaceability: if a future layout engine fits better, this
//!   runtime should be the narrow adapter boundary.

use crate::element::ElementId;
use crate::element_side_map::ElementSideMap;

/// Taffy layout tree plus the element-to-layout-node map.
pub(crate) struct LayoutRuntime {
    /// Internal Taffy tree. Overstory keeps Taffy behind this runtime so most
    /// callers deal in `ElementId` rather than layout-node ids.
    taffy: taffy::TaffyTree<ElementId>,
    /// Mapping from retained elements to their Taffy layout nodes.
    element_to_taffy: ElementSideMap<taffy::NodeId>,
}

impl LayoutRuntime {
    pub(crate) fn new() -> Self {
        Self {
            taffy: taffy::TaffyTree::new(),
            element_to_taffy: ElementSideMap::new(),
        }
    }

    pub(crate) fn insert_element(&mut self, id: ElementId, parent: Option<ElementId>) {
        let taffy_node = self
            .taffy
            .new_leaf_with_context(taffy::Style::default(), id)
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

    pub(crate) fn node_for(&self, id: ElementId) -> Option<taffy::NodeId> {
        self.element_to_taffy.get(id).copied()
    }

    pub(crate) fn set_style(&mut self, node: taffy::NodeId, style: taffy::Style) {
        let _ = self.taffy.set_style(node, style);
    }

    pub(crate) fn layout(&self, node: taffy::NodeId) -> Option<taffy::Layout> {
        self.taffy.layout(node).copied().ok()
    }

    pub(crate) fn taffy_mut(&mut self) -> &mut taffy::TaffyTree<ElementId> {
        &mut self.taffy
    }
}
