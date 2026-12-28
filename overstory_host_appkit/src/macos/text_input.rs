// Copyright 2026 the Overstory Authors
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! AppKit owns the input context. Overstory owns the focused editor and its
//! UTF-8 buffer. Convert native ranges only against the current document.

use alloc::{rc::Rc, string::String};
use core::{cell::Cell, ops::Range};

use dpi::{PhysicalPosition, PhysicalSize};
use objc2_foundation::{NSPoint, NSRect, NSSize};
use overstory::{ElementId, TextInputDocumentSnapshot};
use ui_events::edit::EditCommandEvent;
use ui_events::keyboard::KeyboardEvent;
use ui_events::text::{TextInputAction, TextInputEvent, TextRangeEncoding, TextTargetRange};
use ui_events_appkit::{AppKitTextInputResponderHost, EventDisposition};
use ui_text_input::{
    CompositionSnapshot, TextGeometryProvider, TextHitTestProvider, TextInputHost, TextInputRect,
    TextInputSnapshot, TextRangeConverter, TextRangeProvider, TextRangeRect, TextRangeSlice,
    TextSelection, utf8_range_to_target_range,
};

use super::input::dispatch_input;
use super::state::{WindowState, with_window_state_cell};

// Changes to selection or marked ranges may leave the caret bounds unchanged.
#[derive(PartialEq)]
pub(super) struct TextState {
    snapshot: TextInputSnapshot,
    caret: Option<TextInputRect>,
}

fn caret(doc: &TextInputDocumentSnapshot<'_>, scale: f64) -> Option<TextInputRect> {
    let area = doc.cursor_area?;
    Some(TextInputRect::new(
        PhysicalPosition::new(area.x0 * scale, area.y0 * scale),
        PhysicalSize::new(area.width() * scale, area.height() * scale),
    ))
}

// AppKit can ask for text synchronously during a responder change. Never hold
// a mutable borrow of the window state across that change.
pub(super) fn sync_text_input() {
    let change = with_window_state_cell(|cell| {
        let mut state = cell.try_borrow_mut().ok()?;
        let state = state.as_mut()?;
        let next = state.host.text_input_document_snapshot().and_then(|doc| {
            Some(TextState {
                caret: caret(&doc, state.scale_factor()),
                snapshot: snapshot(doc)?,
            })
        });
        let target = next.as_ref().and(state.host.ui().focused());
        let responders = state.content_view.responders();
        let old = responders.editor.get();
        if target == old && next == state.last_text_state {
            return None;
        }
        state.last_text_state = next;
        Some((
            state.window.clone(),
            responders.input.clone(),
            responders.text.clone(),
            responders.editor.clone(),
            old,
            target,
        ))
    });
    let Some((window, input, text, editor, old, target)) = change else {
        return;
    };
    if old != target {
        // A discard can send unmarkText synchronously. It belongs to the old
        // editor even when focus went directly from one field to another.
        editor.set(None);
        if old.is_some() {
            text.discard_marked_text();
        }
        if target.is_some() {
            editor.set(target);
            if old.is_none() && !window.makeFirstResponder(Some(&text)) {
                editor.set(None);
                return;
            }
        } else {
            let _ = window.makeFirstResponder(Some(&input));
        }
    }
    if target.is_some() {
        text.notify_selection_changed();
        text.invalidate_character_coordinates();
    }
}

pub(super) struct TextHost {
    editor: Rc<Cell<Option<ElementId>>>,
}

impl TextHost {
    pub(super) fn new(editor: Rc<Cell<Option<ElementId>>>) -> Self {
        Self { editor }
    }

    fn edit(&self, events: &[TextInputEvent]) -> EventDisposition {
        let Some(editor) = self.editor.get() else {
            return EventDisposition::Unhandled;
        };
        dispatch_input(|state| {
            state.host.ui().focused() == Some(editor) && state.dispatch_text_input(events)
        })
    }

    fn query<T>(&self, read: impl FnOnce(TextInputDocumentSnapshot<'_>) -> Option<T>) -> Option<T> {
        let editor = self.editor.get()?;
        with_state(|state| {
            if state.host.ui().focused() != Some(editor) {
                return None;
            }
            read(state.host.text_input_document_snapshot()?)
        })
    }
}

fn with_state<T>(read: impl FnOnce(&WindowState) -> Option<T>) -> Option<T> {
    with_window_state_cell(|cell| read(cell.try_borrow().ok()?.as_ref()?))
}

impl AppKitTextInputResponderHost for TextHost {
    fn handle_keyboard_event(&self, event: KeyboardEvent) -> EventDisposition {
        dispatch_input(|state| state.dispatch_keyboard_event(&event))
    }

    fn handle_text_input_event(&self, event: TextInputEvent) {
        // AppKit sends unmarkText to accept the current preedit in place.
        // cancelOperation: is the separate request to undo it.
        if matches!(event, TextInputEvent::CompositionEnd) {
            if let Some(edits) = self.query(accept_marked_text) {
                self.edit(&edits);
            }
        } else {
            self.edit(&[event]);
        }
    }

    fn handle_edit_command_event(&self, command: EditCommandEvent) -> EventDisposition {
        let event = match command {
            EditCommandEvent::CancelOperation
                if self.query(|doc| doc.composing_range).is_some() =>
            {
                TextInputEvent::CompositionEnd
            }
            EditCommandEvent::DeleteBackward
            | EditCommandEvent::DeleteBackwardByDecomposingPreviousCharacter => {
                TextInputEvent::DeleteBackward
            }
            EditCommandEvent::DeleteForward => TextInputEvent::DeleteForward,
            EditCommandEvent::InsertNewline
            | EditCommandEvent::InsertLineBreak
            | EditCommandEvent::InsertParagraphSeparator => {
                TextInputEvent::action(TextInputAction::Newline)
            }
            _ => return EventDisposition::Unhandled,
        };
        self.edit(&[event])
    }

    fn text_input_rect_to_screen_rect(&self, rect: TextInputRect) -> NSRect {
        with_state(|state| {
            let scale = state.scale_factor();
            let local = NSRect::new(
                NSPoint::new(rect.origin.x / scale, rect.origin.y / scale),
                NSSize::new(rect.size.width / scale, rect.size.height / scale),
            );
            let window_rect = state.content_view.convertRect_toView(local, None);
            Some(state.window.convertRectToScreen(window_rect))
        })
        .unwrap_or_default()
    }

    fn screen_point_to_host(&self, point: NSPoint) -> PhysicalPosition<f64> {
        with_state(|state| {
            let point = state.window.convertPointFromScreen(point);
            let local = state.content_view.convertPoint_fromView(point, None);
            let scale = state.scale_factor();
            Some(PhysicalPosition::new(local.x * scale, local.y * scale))
        })
        .unwrap_or_default()
    }
}

fn accept_marked_text(doc: TextInputDocumentSnapshot<'_>) -> Option<[TextInputEvent; 2]> {
    let marked = doc.text.get(doc.composing_range.clone()?)?;
    Some([
        TextInputEvent::insert(marked),
        TextInputEvent::SetSelection(selection_range(&doc)?),
    ])
}

fn utf8(range: Range<usize>) -> Option<TextTargetRange> {
    Some(TextTargetRange::utf8_bytes(
        u32::try_from(range.start).ok()?,
        u32::try_from(range.end).ok()?,
    ))
}

fn selection_range(doc: &TextInputDocumentSnapshot<'_>) -> Option<TextTargetRange> {
    let mut selection = utf8(doc.selection.clone())?;
    if doc.selection_reversed {
        core::mem::swap(&mut selection.range.start, &mut selection.range.end);
    }
    Some(selection)
}

fn snapshot(doc: TextInputDocumentSnapshot<'_>) -> Option<TextInputSnapshot> {
    let selection = selection_range(&doc)?.range;
    let mut snapshot = TextInputSnapshot::new()
        .with_document_range(utf8(0..doc.text.len())?)
        .with_selection(TextSelection::utf8_bytes(selection.start, selection.end));
    if let Some(range) = doc.composing_range {
        snapshot = snapshot.with_composition(CompositionSnapshot::new(utf8(range)?));
    }
    Some(snapshot)
}

impl TextInputHost for TextHost {
    fn text_input_snapshot(&self) -> TextInputSnapshot {
        self.query(snapshot).unwrap_or_default()
    }
}

impl TextRangeProvider for TextHost {
    fn text_for_range(&self, range: TextTargetRange) -> Option<TextRangeSlice> {
        self.query(|doc| {
            let bytes = range.to_range_in(doc.text)?;
            TextRangeSlice::new(String::from(&doc.text[bytes]), range)
        })
    }
}

fn convert(
    text: &str,
    range: TextTargetRange,
    encoding: TextRangeEncoding,
) -> Option<TextTargetRange> {
    utf8_range_to_target_range(text, range.to_utf8_range_in(text)?, encoding)
}

impl TextRangeConverter for TextHost {
    fn convert_range(
        &self,
        range: TextTargetRange,
        encoding: TextRangeEncoding,
    ) -> Option<TextTargetRange> {
        self.query(|doc| convert(doc.text, range, encoding))
    }
}

impl TextGeometryProvider for TextHost {
    fn caret_rect(&self) -> Option<TextInputRect> {
        let scale = with_state(|state| Some(state.scale_factor()))?;
        self.query(|doc| caret(&doc, scale))
    }

    fn first_rect_for_range(&self, range: TextTargetRange) -> Option<TextRangeRect> {
        // Only claim coverage for the insertion point. The responder uses
        // caret_rect as a fallback for arbitrary substring requests.
        self.query(|doc| {
            let bytes = range.to_range_in(doc.text)?;
            (bytes.is_empty() && bytes == doc.selection).then_some(())
        })?;
        Some(TextRangeRect::new(range, self.caret_rect()?))
    }
}

impl TextHitTestProvider for TextHost {
    fn text_offset_at_point(
        &self,
        _point: PhysicalPosition<f64>,
        _encoding: TextRangeEncoding,
    ) -> Option<u32> {
        // The host has no exact character rectangles. AppKit expects NSNotFound.
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use objc2_foundation::{NSNotFound, NSRange, NSString};
    use overstory::{TextInput, Ui, controls::text_input::text_input_text};
    use overstory_host::UiHost;
    use ui_events_appkit::{
        composition_update_event_from_nsobject_and_ranges,
        insert_text_event_from_nsobject_and_replacement_range,
        text_host::{has_marked_text_from_host, marked_range_from_host, selected_range_from_host},
    };

    struct Document<'a>(TextInputDocumentSnapshot<'a>);

    impl TextInputHost for Document<'_> {
        fn text_input_snapshot(&self) -> TextInputSnapshot {
            snapshot(self.0.clone()).unwrap()
        }
    }

    impl TextRangeConverter for Document<'_> {
        fn convert_range(
            &self,
            range: TextTargetRange,
            encoding: TextRangeEncoding,
        ) -> Option<TextTargetRange> {
            convert(self.0.text, range, encoding)
        }
    }

    #[test]
    fn appkit_ranges_round_trip_through_a_focused_editor() {
        let mut ui = Ui::new();
        let input = ui.append(ui.root(), TextInput::new().text("🌲ab"));
        ui.set_focus(Some(input));
        let mut host = UiHost::new(ui);
        let update = composition_update_event_from_nsobject_and_ranges(
            &NSString::from_str("🌱え"),
            NSRange::new(2, 1),
            NSRange::new(2, 1),
        )
        .unwrap();
        assert!(host.dispatch_text_input_at(&[update], 1).handled);
        let doc = Document(host.text_input_document_snapshot().unwrap());
        assert_eq!(doc.0.text, "🌲🌱えb");
        assert_eq!(text_input_text(host.ui(), input).as_deref(), Some("🌲ab"));
        assert!(has_marked_text_from_host(&doc));
        assert_eq!(marked_range_from_host(&doc), NSRange::new(2, 3));
        assert_eq!(selected_range_from_host(&doc), NSRange::new(4, 1));

        let commit = insert_text_event_from_nsobject_and_replacement_range(
            &NSString::from_str("絵"),
            NSRange::new(NSNotFound as usize, 0),
        )
        .unwrap();
        assert!(host.dispatch_text_input_at(&[commit], 2).handled);
        let doc = Document(host.text_input_document_snapshot().unwrap());
        assert!(!has_marked_text_from_host(&doc));
        assert_eq!(selected_range_from_host(&doc), NSRange::new(3, 0));
        assert_eq!(text_input_text(host.ui(), input).as_deref(), Some("🌲絵b"));
    }

    #[test]
    fn unmark_accepts_the_preedit_while_cancel_restores_the_original() {
        let mut ui = Ui::new();
        let input = ui.append(ui.root(), TextInput::new().text("abc"));
        ui.set_focus(Some(input));
        let mut host = UiHost::new(ui);
        let mark = composition_update_event_from_nsobject_and_ranges(
            &NSString::from_str("音"),
            NSRange::new(0, 1),
            NSRange::new(1, 1),
        )
        .unwrap();
        assert!(
            host.dispatch_text_input_at(&[mark.clone(), TextInputEvent::CompositionEnd], 1)
                .handled
        );
        assert_eq!(host.text_input_document_snapshot().unwrap().text, "abc");
        assert!(host.dispatch_text_input_at(&[mark], 2).handled);
        let edits = accept_marked_text(host.text_input_document_snapshot().unwrap()).unwrap();
        assert!(host.dispatch_text_input_at(&edits, 3).handled);
        let doc = host.text_input_document_snapshot().unwrap();
        assert_eq!(doc.text, "a音c");
        assert_eq!(doc.selection, 1..4);
        assert!(doc.composing_range.is_none());
        assert_eq!(text_input_text(host.ui(), input).as_deref(), Some("a音c"));
    }

    #[test]
    fn unmark_preserves_the_active_end_of_a_backward_selection() {
        let mut ui = Ui::new();
        let input = ui.append(ui.root(), TextInput::new().text("abc"));
        ui.set_focus(Some(input));
        let mut host = UiHost::new(ui);
        let selection = TextInputEvent::SetSelection(TextTargetRange::utf16_code_units(5, 3));
        assert!(
            host.dispatch_text_input_at(&[TextInputEvent::composition("🌱"), selection], 1)
                .handled
        );
        let before = host.text_input_document_snapshot().unwrap();
        let edits = accept_marked_text(before).unwrap();
        assert!(host.dispatch_text_input_at(&edits, 2).handled);
        let doc = Document(host.text_input_document_snapshot().unwrap());
        assert_eq!(doc.0.text, "abc🌱");
        assert_eq!(
            doc.text_input_snapshot().selection(),
            Some(TextSelection::utf8_bytes(7, 3))
        );
        assert_eq!(selected_range_from_host(&doc), NSRange::new(3, 2));
        assert!(!has_marked_text_from_host(&doc));
    }

    #[test]
    fn invalid_replacement_does_not_fall_back_to_insertion() {
        let mut ui = Ui::new();
        let input = ui.append(ui.root(), TextInput::new().text("🌲"));
        ui.set_focus(Some(input));
        let edit = insert_text_event_from_nsobject_and_replacement_range(
            &NSString::from_str("x"),
            NSRange::new(1, 1),
        )
        .unwrap();
        assert!(!ui.dispatch_text_input_event(&edit).handled);
        assert_eq!(text_input_text(&ui, input).as_deref(), Some("🌲"));
    }
}
