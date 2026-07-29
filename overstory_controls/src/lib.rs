// Copyright 2026 the Overstory Authors
// SPDX-License-Identifier: Apache-2.0 OR MIT

#![no_std]

//! Rich, reusable controls for Overstory applications.
//!
//! # Fence
//!
//! This crate owns reusable control semantics, retained composition,
//! accessibility, and a neutral fallback presentation; it explicitly does not
//! own application workflow, domain models, asynchronous execution,
//! persistence, networking, or a visual look.
//!
//! Controls in this crate use only Overstory's public API. Reusable
//! deterministic mechanisms belong in separate `understory_*` crates and stay
//! independent from Overstory elements, input events, templates,
//! accessibility, and styling.
//!
//! ```
//! use overstory::{TextResources, Ui};
//! use overstory_controls::StatusIndicator;
//!
//! let mut ui = Ui::with_text_resources(&TextResources::empty());
//! let root = ui.root();
//! let _status = ui.append(root, StatusIndicator::success("Index complete"));
//! ```

extern crate alloc;

mod status_indicator;
mod structured_row;

pub use status_indicator::{
    StatusAnnouncement, StatusIndicator, StatusIndicatorState, StatusIndicatorStyleTokens,
    StatusIndicatorTokens, set_status_indicator_state, set_status_indicator_text,
    status_indicator_label, status_indicator_state, status_indicator_text,
};
pub use structured_row::{
    StructuredRow, StructuredRowChildUiExt, StructuredRowDensity, StructuredRowRegion,
    StructuredRowStyleTokens, StructuredRowTokens, structured_row_region,
};

/// Common imports for authoring UIs with this crate's controls.
pub mod prelude {
    pub use crate::{
        StatusAnnouncement, StatusIndicator, StatusIndicatorState, StructuredRow,
        StructuredRowChildUiExt, StructuredRowDensity, StructuredRowRegion,
        set_status_indicator_state, set_status_indicator_text, status_indicator_label,
        status_indicator_state, status_indicator_text, structured_row_region,
    };
}
