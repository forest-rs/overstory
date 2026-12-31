// Copyright 2026 the Overstory Authors
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! State for one `zwp_text_input_v3`, independent of the Wayland connection.

use overstory::{ElementId, TextInputDocumentSnapshot, Ui};
use ui_events::text::TextInputEvent;
use ui_events_wayland::text_input::{MAX_SURROUNDING_TEXT_BYTES, WaylandTextInputBatch};

#[derive(Debug, PartialEq)]
pub(crate) enum Request<'a> {
    Enable,
    Disable,
    Surrounding(&'a str, i32, i32),
    ExternalChange,
    Cursor(i32, i32, i32, i32),
    Commit,
}

#[derive(Default)]
pub(crate) struct Session {
    pub(crate) entered: bool,
    pub(crate) pending: WaylandTextInputBatch,
    serial: u32,
    enabled_at: u32,
    editor: Option<ElementId>,
    deferred: bool,
    surrounding: Option<(String, i32, i32)>,
    cursor: Option<(i32, i32, i32, i32)>,
}

impl Session {
    /// Leave invalidates the editor and pending batch, but the serial belongs
    /// to the proxy and keeps counting across surface focus changes.
    pub(crate) fn leave(&mut self, ui: &Ui) -> bool {
        let cancel = self.editor.is_some()
            && self.editor == ui.focused()
            && ui
                .text_input_document_snapshot()
                .is_some_and(|doc| doc.composing_range.is_some());
        *self = Self {
            serial: self.serial,
            ..Self::default()
        };
        cancel
    }

    pub(crate) fn done(&mut self, ui: &Ui, serial: u32) -> Vec<TextInputEvent> {
        let batch = core::mem::take(&mut self.pending);
        // A delayed batch from an earlier enable must never edit a new field.
        // Compare distances from the current commit so wrapping is harmless.
        if self.editor.is_none()
            || self.editor != ui.focused()
            || self.serial.wrapping_sub(serial) > self.serial.wrapping_sub(self.enabled_at)
        {
            return Vec::new();
        }
        let Some(doc) = ui.text_input_document_snapshot() else {
            return Vec::new();
        };
        // text-input-v3.done requires edits to be applied even on a serial
        // mismatch. Only the outgoing state waits for a matching done.
        self.deferred = serial != self.serial;
        batch.into_events(doc.composing_range.is_some())
    }

    pub(crate) fn sync(&mut self, ui: &Ui, from_ime: bool, mut send: impl FnMut(Request<'_>)) {
        if !self.entered {
            return;
        }
        let document = ui.text_input_document_snapshot();
        let editor = document.as_ref().and_then(|_| ui.focused());
        if self.editor != editor && self.editor.is_some() {
            send(Request::Disable);
            send(Request::Commit);
            self.serial = self.serial.wrapping_add(1);
            self.editor = None;
            self.pending = WaylandTextInputBatch::default();
            self.deferred = false;
            self.surrounding = None;
            self.cursor = None;
        }
        let Some(doc) = document else { return };
        if self.deferred {
            return;
        }

        let enabling = self.editor.is_none();
        if enabling {
            // No events received while disabled belong to this session.
            self.pending = WaylandTextInputBatch::default();
            self.editor = editor;
            self.enabled_at = self.serial.wrapping_add(1);
            send(Request::Enable);
        }
        let mut changed = enabling;
        if let Some((left, right, active, anchor)) = surrounding(&doc) {
            let unchanged = self.surrounding.as_ref().is_some_and(|(text, a, b)| {
                (*a, *b) == (active, anchor) && text.strip_prefix(left) == Some(right)
            });
            if !unchanged {
                let (text, a, b) = self.surrounding.get_or_insert_with(Default::default);
                text.clear();
                text.push_str(left);
                text.push_str(right);
                *a = active;
                *b = anchor;
                if !enabling && !from_ime {
                    send(Request::ExternalChange);
                }
                send(Request::Surrounding(text, active, anchor));
                changed = true;
            }
        } else if self.surrounding.take().is_some() {
            // An oversized selection cannot be represented. Clear the old
            // context rather than letting the IME operate on stale offsets.
            send(Request::ExternalChange);
            send(Request::Surrounding("", 0, 0));
            changed = true;
        }
        if let Some(rect) = doc.cursor_area.and_then(cursor_rect)
            && self.cursor != Some(rect)
        {
            self.cursor = Some(rect);
            let (x, y, w, h) = rect;
            send(Request::Cursor(x, y, w, h));
            changed = true;
        }
        if changed {
            send(Request::Commit);
            self.serial = self.serial.wrapping_add(1);
        }
    }
}

// Overstory caret bounds are already surface-local logical units.
#[expect(
    clippy::cast_possible_truncation,
    reason = "round outwards to integral surface coordinates, saturating at i32 bounds"
)]
fn cursor_rect(area: overstory::Rect) -> Option<(i32, i32, i32, i32)> {
    if !area.is_finite() {
        return None;
    }
    let x = area.x0.floor() as i32;
    let y = area.y0.floor() as i32;
    let w = (area.x1.ceil() as i32).saturating_sub(x).max(1);
    let h = (area.y1.ceil() as i32).saturating_sub(y).max(1);
    Some((x, y, w, h))
}

// Borrow two bounded slices so even a large preedit can be omitted without
// copying the document. Keep the entire selection and split spare bytes
// between both sides, giving unused space back to the longer side.
fn surrounding<'a>(doc: &TextInputDocumentSnapshot<'a>) -> Option<(&'a str, &'a str, i32, i32)> {
    let text = doc.text;
    let range = doc.composing_range.as_ref().unwrap_or(&doc.selection);
    let selected = if doc.composing_range.is_some() {
        0
    } else {
        range.len()
    };
    let spare = (MAX_SURROUNDING_TEXT_BYTES as usize).checked_sub(selected)?;
    let after = (text.len() - range.end).min(spare - (spare / 2).min(range.start));
    let start = text.ceil_char_boundary(range.start.saturating_sub(spare - after));
    let end = text.floor_char_boundary(range.end + after);
    let left = &text[start..range.start + selected];
    let right = &text[range.end..end];
    if left.contains('\0') || right.contains('\0') {
        return None;
    }
    let low = i32::try_from(range.start - start).ok()?;
    let high = i32::try_from(left.len()).ok()?;
    let (active, anchor) = if doc.selection_reversed {
        (low, high)
    } else {
        (high, low)
    };
    Some((left, right, active, anchor))
}

#[cfg(test)]
mod tests {
    use super::*;
    use overstory::{Rect, TextInput};

    fn focused() -> (Ui, Session) {
        let mut ui = Ui::new();
        let field = ui.append(ui.root(), TextInput::new());
        ui.set_focus(Some(field));
        let mut session = Session::default();
        session.sync(&ui, false, |_| panic!("request before enter"));
        session.entered = true;
        session.sync(&ui, false, |_| {});
        assert_eq!(session.serial, 1);
        session.sync(&ui, false, |_| panic!("unchanged state"));
        (ui, session)
    }

    fn apply(ui: &mut Ui, session: &mut Session, serial: u32) {
        for event in session.done(ui, serial) {
            assert!(ui.dispatch_text_input_event(&event).handled);
        }
    }

    #[test]
    fn replacing_preedit_and_deleting_utf8_context_are_batched() {
        let (mut ui, mut session) = focused();
        session.pending.set_commit_string(Some("a🙂"));
        session.pending.set_preedit(Some("ni"), 2, 2).unwrap();
        assert_eq!(ui.text_input_document_snapshot().unwrap().text, "");
        apply(&mut ui, &mut session, 1);
        assert_eq!(ui.text_input_document_snapshot().unwrap().text, "a🙂ni");
        session.sync(&ui, true, |r| assert_ne!(r, Request::ExternalChange));
        assert_eq!(session.surrounding, Some(("a🙂".into(), 5, 5)));
        session.pending.set_delete_surrounding_text(4, 0);
        session.pending.set_commit_string(Some("你"));
        session.pending.set_preedit(Some("hao"), 1, 2).unwrap();
        apply(&mut ui, &mut session, 2);
        let doc = ui.text_input_document_snapshot().unwrap();
        assert_eq!(doc.text, "a你hao");
        assert_eq!(doc.composing_range, Some(4..7));
        assert_eq!(doc.selection, 5..6);
    }

    #[test]
    fn done_without_a_replacement_restores_selection_and_repaints_before_leave() {
        use overstory::Size;
        use ui_events::text::TextTargetRange;

        let (mut ui, mut session) = focused();
        let viewport = Size::new(400., 100.);
        for edit in [
            TextInputEvent::insert("Editable value"),
            TextInputEvent::set_selection(TextTargetRange::utf8_bytes(0, 8)),
        ] {
            assert!(ui.dispatch_text_input_event(&edit).handled);
        }
        session.sync(&ui, false, |_| {});
        let serial = session.serial;
        session.pending.set_preedit(Some("ni"), 2, 2).unwrap();
        apply(&mut ui, &mut session, serial);
        ui.compute_layout(viewport);
        ui.refresh_presentation_surfaces();
        session.sync(&ui, true, |_| {});
        assert_eq!(ui.text_input_document_snapshot().unwrap().text, "ni value");

        ui.reset_frame_stats();
        let serial = session.serial;
        apply(&mut ui, &mut session, serial);
        let doc = ui.text_input_document_snapshot().unwrap();
        assert_eq!(doc.text, "Editable value");
        assert_eq!(doc.selection, 0..8);
        assert_eq!(doc.composing_range, None);
        ui.compute_layout(viewport);
        ui.refresh_presentation_surfaces();
        assert!(ui.frame_stats().composition_surface_updates > 0);
        assert!(!session.leave(&ui));
    }

    #[test]
    fn switching_fields_discards_unfinished_and_late_batches() {
        let (mut ui, mut session) = focused();
        let other = ui.append(ui.root(), TextInput::new());
        session.pending.set_commit_string(Some("old"));
        ui.set_focus(Some(other));
        let mut lifecycle = Vec::new();
        session.sync(&ui, false, |request| match request {
            Request::Disable => lifecycle.push("disable"),
            Request::Enable => lifecycle.push("enable"),
            Request::Commit => lifecycle.push("commit"),
            _ => {}
        });
        assert_eq!(lifecycle, ["disable", "commit", "enable", "commit"]);
        assert!(session.done(&ui, 3).is_empty());
        session.pending.set_commit_string(Some("late"));
        apply(&mut ui, &mut session, 1);
        assert_eq!(ui.text_input_document_snapshot().unwrap().text, "");
        session.pending.set_commit_string(Some("new"));
        apply(&mut ui, &mut session, 3);
        assert_eq!(ui.text_input_document_snapshot().unwrap().text, "new");
    }

    #[test]
    fn read_only_focus_disables_input_and_drops_pending_edits() {
        let (mut ui, mut session) = focused();
        let original = ui.focused();
        let locked = ui.append(ui.root(), TextInput::new().text("locked").read_only(true));
        ui.set_focus(Some(locked));
        let mut disabled = false;
        session.sync(&ui, false, |request| match request {
            Request::Disable => disabled = true,
            Request::Commit => assert!(disabled),
            _ => panic!("published a read-only field"),
        });
        assert!(disabled);
        session.pending.set_commit_string(Some("stale"));
        ui.set_focus(original);
        session.sync(&ui, false, |_| {});
        assert!(session.done(&ui, 3).is_empty());
    }

    #[test]
    fn serial_lag_applies_edits_but_defers_feedback() {
        let (mut ui, mut session) = focused();
        assert!(
            ui.dispatch_text_input_event(&TextInputEvent::insert("a"))
                .handled
        );
        let mut external = false;
        session.sync(&ui, false, |r| external |= r == Request::ExternalChange);
        assert!(external);
        session.pending.set_commit_string(Some("b"));
        apply(&mut ui, &mut session, 1);
        assert_eq!(ui.text_input_document_snapshot().unwrap().text, "ab");
        session.sync(&ui, true, |_| panic!("unacknowledged state"));
        apply(&mut ui, &mut session, 2);
        session.sync(&ui, true, |_| {});
        assert_eq!(session.serial, 3);
        assert_eq!(session.surrounding, Some(("ab".into(), 2, 2)));
    }

    #[test]
    fn leave_cancels_and_reenter_resends_state_without_resetting_serial() {
        let (mut ui, mut session) = focused();
        session.pending.set_preedit(Some("ni"), 2, 2).unwrap();
        apply(&mut ui, &mut session, 1);
        session.pending.set_commit_string(Some("late"));
        assert!(session.leave(&ui));
        assert!(
            ui.dispatch_text_input_event(&TextInputEvent::CompositionEnd)
                .handled
        );
        session.sync(&ui, false, |_| panic!("request after leave"));
        session.entered = true;
        session.sync(&ui, false, |_| {});
        assert_eq!(session.serial, 2);
        assert!(session.done(&ui, 2).is_empty());
        assert_eq!(session.surrounding, Some((String::new(), 0, 0)));
    }

    #[test]
    fn bounded_context_preserves_direction_and_omits_large_preedit() {
        let text = "界".repeat(3000);
        let mut doc = TextInputDocumentSnapshot {
            text: &text,
            selection: 4500..4506,
            selection_reversed: true,
            composing_range: None,
            cursor_area: None,
        };
        let (a, b, cursor, anchor) = surrounding(&doc).unwrap();
        assert!(a.len() + b.len() <= 4000);
        assert_eq!(anchor - cursor, 6);
        assert_eq!(usize::try_from(anchor).unwrap(), a.len());
        doc.selection = 3..8997;
        assert!(surrounding(&doc).is_none());
        doc.composing_range = Some(doc.selection.clone());
        assert_eq!(surrounding(&doc), Some(("界", "界", 3, 3)));
    }

    #[test]
    fn cursor_covers_fractional_logical_bounds() {
        assert_eq!(
            cursor_rect(Rect::new(-0.1, 2.2, 0.1, 9.4)),
            Some((-1, 2, 2, 8))
        );
    }
}
