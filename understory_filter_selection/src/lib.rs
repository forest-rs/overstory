// Copyright 2026 the Overstory Authors
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Framework-neutral keyed selection mechanics for filter controls.
//!
//! This crate deliberately has no knowledge of elements, input events,
//! accessibility, or styling. It owns only deterministic multi-selection
//! operations and the invariant governing whether the final selected key may
//! be removed.

#![no_std]

extern crate alloc;

use alloc::vec::Vec;

/// Policy governing whether a selection may become empty.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum EmptySelectionPolicy {
    /// Any number of keys, including zero, may be selected.
    #[default]
    AllowEmpty,
    /// Once a key is selected, the final selected key cannot be removed.
    RequireSelection,
}

/// Result of one requested selection mutation.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SelectionMutation {
    /// The key became selected.
    Selected,
    /// The key became deselected.
    Deselected,
    /// The key was already in the requested state.
    Unchanged,
    /// Deselection was rejected because it would remove the required selection.
    RejectedRequiredSelection,
}

impl SelectionMutation {
    /// Returns whether the selected-key set changed.
    #[must_use]
    pub const fn changed(self) -> bool {
        matches!(self, Self::Selected | Self::Deselected)
    }
}

/// Ordered set of selected stable keys.
///
/// Keys remain in selection order. A UI control can retain its own item order
/// and use [`Self::is_selected`] when it needs to present selected keys in
/// display order.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct FilterSelection<K> {
    selected: Vec<K>,
    empty_policy: EmptySelectionPolicy,
}

impl<K> FilterSelection<K> {
    /// Creates an empty selection with `empty_policy`.
    #[must_use]
    pub const fn new(empty_policy: EmptySelectionPolicy) -> Self {
        Self {
            selected: Vec::new(),
            empty_policy,
        }
    }

    /// Returns the empty-selection policy.
    #[must_use]
    pub const fn empty_selection_policy(&self) -> EmptySelectionPolicy {
        self.empty_policy
    }

    /// Returns selected keys in selection order.
    #[must_use]
    pub fn selected_keys(&self) -> &[K] {
        &self.selected
    }

    /// Returns the number of selected keys.
    #[must_use]
    pub fn len(&self) -> usize {
        self.selected.len()
    }

    /// Returns whether no keys are selected.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.selected.is_empty()
    }
}

impl<K: Eq> FilterSelection<K> {
    /// Returns whether `key` is selected.
    #[must_use]
    pub fn is_selected(&self, key: &K) -> bool {
        self.selected.contains(key)
    }

    /// Selects `key`, preserving existing selections.
    pub fn select(&mut self, key: K) -> SelectionMutation {
        if self.is_selected(&key) {
            return SelectionMutation::Unchanged;
        }
        self.selected.push(key);
        SelectionMutation::Selected
    }

    /// Deselects `key` when the empty-selection policy permits it.
    pub fn deselect(&mut self, key: &K) -> SelectionMutation {
        let Some(index) = self.selected.iter().position(|selected| selected == key) else {
            return SelectionMutation::Unchanged;
        };
        if self.empty_policy == EmptySelectionPolicy::RequireSelection && self.selected.len() == 1 {
            return SelectionMutation::RejectedRequiredSelection;
        }
        self.selected.remove(index);
        SelectionMutation::Deselected
    }

    /// Sets whether `key` is selected.
    pub fn set_selected(&mut self, key: K, selected: bool) -> SelectionMutation {
        if selected {
            self.select(key)
        } else {
            self.deselect(&key)
        }
    }

    /// Toggles whether `key` is selected.
    pub fn toggle(&mut self, key: K) -> SelectionMutation {
        if self.is_selected(&key) {
            self.deselect(&key)
        } else {
            self.select(key)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn selection_is_keyed_and_preserves_selection_order() {
        let mut selection = FilterSelection::new(EmptySelectionPolicy::AllowEmpty);

        assert_eq!(selection.select("backend"), SelectionMutation::Selected);
        assert_eq!(selection.select("ui"), SelectionMutation::Selected);
        assert_eq!(selection.select("backend"), SelectionMutation::Unchanged);
        assert_eq!(selection.selected_keys(), &["backend", "ui"]);
        assert!(selection.is_selected(&"ui"));

        assert_eq!(selection.toggle("backend"), SelectionMutation::Deselected);
        assert_eq!(selection.selected_keys(), &["ui"]);
    }

    #[test]
    fn required_selection_rejects_removing_the_final_key() {
        let mut selection = FilterSelection::new(EmptySelectionPolicy::RequireSelection);

        assert_eq!(selection.select(7_u64), SelectionMutation::Selected);
        assert_eq!(
            selection.deselect(&7),
            SelectionMutation::RejectedRequiredSelection,
        );
        assert_eq!(selection.selected_keys(), &[7]);

        assert_eq!(selection.select(9), SelectionMutation::Selected);
        assert_eq!(selection.deselect(&7), SelectionMutation::Deselected);
        assert_eq!(selection.selected_keys(), &[9]);
    }

    #[test]
    fn required_policy_allows_the_first_selection() {
        let mut selection = FilterSelection::new(EmptySelectionPolicy::RequireSelection);

        assert!(selection.is_empty());
        assert_eq!(selection.toggle("first"), SelectionMutation::Selected);
        assert_eq!(selection.len(), 1);
    }
}
