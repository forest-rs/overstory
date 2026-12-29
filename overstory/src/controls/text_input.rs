// Copyright 2026 the Overstory Authors
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! `TextInput`: single-line editable text field.
//!
//! Parley's [`parley::PlainEditor`] supplies one layout for painting,
//! editing, selection, hit testing and IME geometry. The field keeps
//! the active end visible during editing and when the field resizes.
//! Horizontal wheel movement pans the line without changing the selection.
//! Unused scroll input remains available to ancestor scroll views.
//!
//! Shift-click extends the selection. With host click counts, double-click
//! selects a word and triple-click selects the line. Dragging extends the
//! selection in the same units.

mod api;
mod builder;
mod editor;
mod events;
mod geometry;
mod ids;
mod template;
mod widget;

#[cfg(test)]
mod tests;

pub use api::{set_text_input_read_only, set_text_input_text, text_input_text};
pub use builder::TextInput;
pub use events::{
    TextInputEditCommitReason, TextInputEditCommittedEvent, TextInputEditRejectReason,
    TextInputEditRejectedEvent, TextInputSubmitAction, TextInputSubmitEvent,
    TextInputTextChangeSource, TextInputTextChangedEvent,
};
pub use ids::{
    PART_TEXT_INPUT_CARET, PART_TEXT_INPUT_SELECTION, PART_TEXT_INPUT_TEXT, SLOT_TEXT_INPUT_CARET,
    SLOT_TEXT_INPUT_SELECTION, SLOT_TEXT_INPUT_TEXT, TYPE_TEXT_INPUT,
};

pub(crate) use template::default_text_input_template;
pub(crate) use widget::TextInputWidget;

// A template text slot borrows its owner's layout only for the document
// actually displayed. Placeholders and unrelated slots remain plain labels.
pub(super) fn prepared_layout<'a>(
    part: &crate::element::Element,
    source: &'a impl crate::resolved_properties::ResolvedPropertySource,
    display: &str,
) -> Option<&'a parley::Layout<crate::text::BrushIndex>> {
    if part.part_tag() != Some(PART_TEXT_INPUT_TEXT) || display.is_empty() {
        return None;
    }
    let owner = source.element(part.templated_parent()?)?;
    let input = owner.widget()?.downcast_ref::<TextInputWidget>()?;
    if input.edit.text() != display {
        return None;
    }
    input.edit.editor.try_layout()
}
