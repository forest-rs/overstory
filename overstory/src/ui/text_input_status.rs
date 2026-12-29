// Copyright 2026 the Overstory Authors
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Host-facing text input state derived from the focused element.

use core::ops::Range;

use kurbo::Rect;

use crate::controls::text_input::TextInputWidget;
use crate::controls::text_input::{SLOT_TEXT_INPUT_CARET, TYPE_TEXT_INPUT};

use super::Ui;

/// Text input state that platform hosts map to their native IME or software
/// keyboard lifecycle.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TextInputStatus {
    /// Whether the focused element currently accepts editable text input.
    pub active: bool,
    /// Current caret rectangle in logical UI coordinates, when a caret template
    /// slot is available.
    pub cursor_area: Option<Rect>,
}

impl TextInputStatus {
    /// Text input is inactive and the host should not keep a native text input
    /// session open.
    pub const INACTIVE: Self = Self {
        active: false,
        cursor_area: None,
    };

    /// Creates an active text input status with an optional caret area.
    #[must_use]
    pub const fn active(cursor_area: Option<Rect>) -> Self {
        Self {
            active: true,
            cursor_area,
        }
    }

    /// Returns whether text input is active.
    #[must_use]
    pub const fn is_active(self) -> bool {
        self.active
    }
}

/// Host-facing snapshot of the focused editable text input document.
///
/// Ranges are UTF-8 byte ranges into [`Self::text`]. The snapshot uses the
/// editor's raw text buffer, so active IME preedit text is included in
/// [`Self::text`] and described by [`Self::composing_range`].
#[derive(Clone, Debug, PartialEq)]
pub struct TextInputDocumentSnapshot<'a> {
    /// Raw document text, including active IME preedit text.
    pub text: &'a str,
    /// Ordered selection in the raw document text.
    pub selection: Range<usize>,
    /// Whether the active end (caret) is at the start of the selection.
    pub selection_reversed: bool,
    /// Current composing range in the raw document text, when composition is active.
    pub composing_range: Option<Range<usize>>,
    /// Current caret rectangle in logical UI coordinates, when available.
    pub cursor_area: Option<Rect>,
}

impl Ui {
    /// Returns host-facing text input state for the currently focused element.
    ///
    /// Editable [`crate::TextInput`] controls activate text input and report
    /// the caret slot bounds as the preferred native IME cursor area. Disabled,
    /// read-only, stale, or non-text-input focus targets return
    /// [`TextInputStatus::INACTIVE`].
    #[must_use]
    pub fn text_input_status(&self) -> TextInputStatus {
        let Some((focused, _widget)) = self.focused_editable_text_input() else {
            return TextInputStatus::INACTIVE;
        };
        let cursor_area = self
            .slot(focused, SLOT_TEXT_INPUT_CARET)
            .map(|caret| self.effective_bounds(caret));
        TextInputStatus::active(cursor_area)
    }

    /// Returns a snapshot of the currently focused editable text input.
    ///
    /// Disabled, read-only, stale, or non-text-input focus targets return
    /// `None`. See [`TextInputDocumentSnapshot`] for range and composition
    /// semantics.
    #[must_use]
    pub fn text_input_document_snapshot(&self) -> Option<TextInputDocumentSnapshot<'_>> {
        let (focused, widget) = self.focused_editable_text_input()?;
        let cursor_area = self
            .slot(focused, SLOT_TEXT_INPUT_CARET)
            .map(|caret| self.effective_bounds(caret));
        Some(widget.document_snapshot(cursor_area))
    }

    pub(crate) fn focused_editable_text_input(
        &self,
    ) -> Option<(crate::ElementId, &TextInputWidget)> {
        let focused = self.focused()?;
        let element = self.get(focused)?;
        if element.type_tag() != Some(TYPE_TEXT_INPUT) || !self.is_enabled(focused) {
            return None;
        }
        if self.resolve_value_for(element, self.properties.is_read_only) {
            return None;
        }
        let widget = element.widget()?.downcast_ref::<TextInputWidget>()?;
        Some((focused, widget))
    }
}
