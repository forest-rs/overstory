// Copyright 2026 the Overstory Authors
// SPDX-License-Identifier: Apache-2.0 OR MIT

#![no_std]

//! Rich, reusable controls for Overstory applications.
//!
//! # Fence
//!
//! This crate owns reusable control semantics, retained composition,
//! accessibility, and theme-aware default presentation; it explicitly does
//! not own application workflow, domain models, asynchronous execution,
//! persistence, or networking.
//!
//! Controls in this crate use only Overstory's public API. Reusable
//! deterministic mechanisms belong in separate `understory_*` crates and stay
//! independent from Overstory elements, input events, templates,
//! accessibility, and styling.
//!
//! ```
//! use overstory::{TextResources, Ui};
//! use overstory_controls::{StatusIndicator, install_default_styles};
//!
//! let mut ui = Ui::with_text_resources(&TextResources::empty());
//! install_default_styles(&mut ui);
//! let root = ui.root();
//! let _status = ui.append(root, StatusIndicator::success("Index complete"));
//! ```

extern crate alloc;

mod action_chip;
mod empty_state;
mod filter_chip_group;
mod status_indicator;
mod structured_row;
mod styles;

pub use action_chip::{
    ActionChip, ActionChipStyleTokens, ActionChipTokens, action_chip_label, is_action_chip,
    set_action_chip_label,
};
pub use empty_state::{
    EmptyState, EmptyStateChildUiExt, EmptyStateRegion, EmptyStateStyleTokens, EmptyStateTokens,
    empty_state_description, empty_state_region, empty_state_title, is_empty_state,
    set_empty_state_description, set_empty_state_title,
};
pub use filter_chip_group::{
    FilterChipEmptySelectionPolicy, FilterChipGroup, FilterChipGroupStyleTokens,
    FilterChipGroupTokens, FilterChipOption, FilterChipSelectionChangedEvent,
    FilterChipSelectionUpdate, filter_chip, filter_chip_is_selected, filter_chip_selected_keys,
    is_filter_chip_group, set_filter_chip_selected, toggle_filter_chip,
};
pub use status_indicator::{
    StatusAnnouncement, StatusIndicator, StatusIndicatorState, StatusIndicatorStyleTokens,
    StatusIndicatorTokens, set_status_indicator_state, set_status_indicator_text,
    status_indicator_label, status_indicator_marker, status_indicator_state, status_indicator_text,
};
pub use structured_row::{
    StructuredRow, StructuredRowChildUiExt, StructuredRowDensity, StructuredRowRegion,
    StructuredRowStyleTokens, StructuredRowTokens, structured_row_region,
};
pub use styles::{default_style_cascade, install_default_styles, remove_default_styles};

// Region classes belong to the immediate owner, never nested controls.
fn child_with_class(
    ui: &overstory::Ui,
    owner: &overstory::Element,
    class: overstory::style::ClassId,
) -> Option<overstory::ElementId> {
    owner.children().iter().copied().find(|child| {
        ui.get(*child)
            .is_some_and(|element| element.classes().contains(&class))
    })
}

/// Common imports for authoring UIs with this crate's controls.
pub mod prelude {
    pub use crate::{
        ActionChip, EmptyState, EmptyStateChildUiExt, EmptyStateRegion,
        FilterChipEmptySelectionPolicy, FilterChipGroup, FilterChipOption, StatusAnnouncement,
        StatusIndicator, StatusIndicatorState, StructuredRow, StructuredRowChildUiExt,
        StructuredRowDensity, StructuredRowRegion, action_chip_label, empty_state_description,
        empty_state_region, empty_state_title, filter_chip, filter_chip_is_selected,
        filter_chip_selected_keys, install_default_styles, is_action_chip, is_empty_state,
        is_filter_chip_group, set_action_chip_label, set_empty_state_description,
        set_empty_state_title, set_filter_chip_selected, set_status_indicator_state,
        set_status_indicator_text, status_indicator_label, status_indicator_marker,
        status_indicator_state, status_indicator_text, structured_row_region, toggle_filter_chip,
    };
}
