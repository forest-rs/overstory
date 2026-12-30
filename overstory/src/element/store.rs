// Copyright 2026 the Overstory Authors
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Retained element arena and parent/child storage.
//!
//! Roadmap:
//! - Keep element lifetime centralized here so every side runtime can trust
//!   generational `ElementId` validity.
//! - Support more efficient subtree mutation, keyed child reconciliation, and
//!   recycling as templates, lists, and graph examples realize more elements.
//! - Keep behavior out of the arena; this module should know about parentage
//!   and slots, not styling, events, layout, or rendering policy.
//! - Add storage diagnostics and benchmarks before arena changes become
//!   performance-sensitive.

use alloc::boxed::Box;
use alloc::vec::Vec;

use understory_style::PartTag;

use super::{Element, ElementId};
use crate::widget::Widget;

/// Only the original widget can be returned after a callback.
pub(crate) struct DispatchedWidget {
    id: ElementId,
    widget: Box<dyn Widget>,
}

impl DispatchedWidget {
    pub(crate) fn widget_mut(&mut self) -> &mut dyn Widget {
        self.widget.as_mut()
    }
}

/// Retained element arena plus parent/child links for one UI tree.
pub(crate) struct ElementStore {
    slots: Vec<Slot>,
    free: Vec<u32>,
    root: ElementId,
    tree_revision: u64,
}

impl ElementStore {
    pub(crate) fn new(root_widget: Box<dyn Widget>) -> Self {
        let mut store = Self {
            slots: Vec::new(),
            free: Vec::new(),
            root: ElementId::new(0, 0),
            tree_revision: 0,
        };
        let root = store.alloc_element(None, None, None, Some(root_widget));
        store.root = root;
        store
    }

    #[inline]
    pub(crate) fn root(&self) -> ElementId {
        self.root
    }

    #[inline]
    pub(crate) fn len(&self) -> usize {
        self.slots.len() - self.free.len()
    }

    #[inline]
    pub(crate) fn free_len(&self) -> usize {
        self.free.len()
    }

    #[inline]
    pub(crate) fn is_empty(&self) -> bool {
        self.len() == 0
    }

    pub(crate) fn get(&self, id: ElementId) -> Option<&Element> {
        let slot = self.slots.get(id.slot() as usize)?;
        if slot.generation == id.generation() {
            slot.element.as_ref()
        } else {
            None
        }
    }

    pub(crate) fn get_mut(&mut self, id: ElementId) -> Option<&mut Element> {
        let slot = self.slots.get_mut(id.slot() as usize)?;
        if slot.generation == id.generation() {
            slot.element.as_mut()
        } else {
            None
        }
    }

    pub(crate) fn take_for_dispatch(&mut self, id: ElementId) -> Option<DispatchedWidget> {
        let widget = self.get_mut(id)?.widget.take()?;
        Some(DispatchedWidget { id, widget })
    }

    pub(crate) fn restore_after_dispatch(&mut self, dispatched: DispatchedWidget) {
        if let Some(element) = self.get_mut(dispatched.id) {
            debug_assert!(element.widget.is_none(), "widget replaced during dispatch");
            element.widget = Some(dispatched.widget);
        }
    }

    /// Specialize a live widget without changing its selector identity. The
    /// caller marks the work required by the new behavior.
    pub(crate) fn replace_widget(&mut self, id: ElementId, widget: Box<dyn Widget>) {
        let element = self.get_mut(id).expect("live widget");
        assert!(
            element.widget.is_some(),
            "widget unavailable during dispatch"
        );
        assert_eq!(
            element.type_tag,
            widget.type_tag(),
            "replacement must preserve selector identity"
        );
        element.widget = Some(widget);
        element.reuse_arrangement = false;
        self.tree_revision = self.tree_revision.wrapping_add(1);
    }

    /// Changes when the reachable preorder or its widget implementations change.
    pub(crate) fn tree_revision(&self) -> u64 {
        self.tree_revision
    }

    pub(crate) fn insert_child(
        &mut self,
        parent: ElementId,
        templated_parent: Option<ElementId>,
        part_tag: Option<PartTag>,
        widget: Option<Box<dyn Widget>>,
    ) -> ElementId {
        assert!(
            self.get(parent).is_some(),
            "insert_child: parent id is stale"
        );
        self.tree_revision = self.tree_revision.wrapping_add(1);
        let child = self.alloc_element(Some(parent), templated_parent, part_tag, widget);
        self.get_mut(parent)
            .expect("parent was just checked")
            .children_mut()
            .push(child);
        child
    }

    pub(crate) fn detach_from_parent(&mut self, id: ElementId) -> Option<ElementId> {
        let parent = self.get(id).and_then(Element::parent)?;
        self.tree_revision = self.tree_revision.wrapping_add(1);
        self.get_mut(parent)?
            .children_mut()
            .retain(|child| *child != id);
        if let Some(element) = self.get_mut(id) {
            element.set_parent(None);
        }
        Some(parent)
    }

    pub(crate) fn move_child(
        &mut self,
        child: ElementId,
        new_parent: ElementId,
    ) -> Option<ElementId> {
        assert!(
            self.get(new_parent).is_some(),
            "move_child: new parent id is stale"
        );
        let old_parent = self.detach_from_parent(child);
        self.tree_revision = self.tree_revision.wrapping_add(1);
        self.get_mut(child)?.set_parent(Some(new_parent));
        self.get_mut(new_parent)?.children_mut().push(child);
        old_parent
    }

    pub(crate) fn remove_slot(&mut self, id: ElementId) -> bool {
        let Some(slot) = self.slots.get_mut(id.slot() as usize) else {
            return false;
        };
        if slot.generation != id.generation() || slot.element.is_none() {
            return false;
        }
        slot.element = None;
        slot.generation = slot.generation.wrapping_add(1);
        self.free.push(id.slot());
        true
    }

    fn alloc_element(
        &mut self,
        parent: Option<ElementId>,
        templated_parent: Option<ElementId>,
        part_tag: Option<PartTag>,
        widget: Option<Box<dyn Widget>>,
    ) -> ElementId {
        if let Some(slot_index) = self.free.pop() {
            let slot = &mut self.slots[slot_index as usize];
            debug_assert!(slot.element.is_none(), "free slots are vacant");
            let id = ElementId::new(slot_index, slot.generation);
            slot.element = Some(Element::new(id, parent, templated_parent, part_tag, widget));
            id
        } else {
            let slot_index = u32::try_from(self.slots.len()).expect("Ui slot index overflowed u32");
            let id = ElementId::new(slot_index, 0);
            self.slots.push(Slot {
                generation: 0,
                element: Some(Element::new(id, parent, templated_parent, part_tag, widget)),
            });
            id
        }
    }
}

struct Slot {
    /// Generation for the current live element, or the next element to occupy
    /// this slot when vacant.
    generation: u32,
    element: Option<Element>,
}
