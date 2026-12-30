// Copyright 2026 the Overstory Authors
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Built-in controls.
//!
//! Use [`crate::prelude`] to build ordinary controls. For control-specific
//! events, semantic operations and template parts, import from the control
//! module, for example [`slider::set_slider_value`] or [`button::SLOT_BUTTON_CONTENT`].

pub mod accordion;
pub mod badge;
pub mod badged;
pub mod button;
pub mod checkbox;
pub(crate) mod choice;
pub(crate) mod disclosure;
pub mod divider;
pub mod edit;
pub mod expander;
pub mod indexed_stack;
pub mod list;
pub mod menu;
pub mod outline;
pub mod panel;
pub mod popup;
pub mod progress;
pub mod radio;
pub(crate) mod range;
pub mod scroll;
pub mod segmented;
pub mod select;
pub mod slider;
pub mod spinner;
pub mod splitter;
pub(crate) mod support;
pub mod tab_bar;
pub mod tab_view;
pub mod text;
pub mod text_input;
pub mod toggle;
pub mod tooltip;
pub mod vector_path;
pub mod viewport;
pub mod zstack;
