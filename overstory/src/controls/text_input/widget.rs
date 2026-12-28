// Copyright 2026 the Overstory Authors
// SPDX-License-Identifier: Apache-2.0 OR MIT

use alloc::{string::String, vec::Vec};

use cursor_icon::CursorIcon;
use understory_style::TypeTag;

use crate::accessibility::{accesskit_bounds, apply_accesskit_text_attributes};
use crate::behavior::{ArrangeContext, ArrangeResult, WidgetEventContext};
use crate::element::{Element, ElementId};
use crate::event_runtime::{ClickEvent, DragEvent, FocusEvent, KeyEvent, TextInputRoutedEvent};
use crate::template::TemplateContract;
use crate::ui::{TextInputDocumentSnapshot, Ui};
use crate::widget::Widget;

use super::editor::{
    TextInputEditState, TextInputPointerState, editor_local_point, move_editor_to_point,
    refresh_text_input_parts, sync_text_input_editor,
};
use super::events::{
    TextInputEditCommitReason, TextInputEditCommittedEvent, TextInputEditCommittedSlot,
    TextInputEditRejectReason, TextInputEditRejectedEvent, TextInputEditRejectedSlot,
    TextInputSubmitEvent, TextInputSubmitSlot, TextInputTextChangeSource,
    TextInputTextChangedEvent, TextInputTextChangedSlot,
};
use super::ids::{
    SLOT_TEXT_INPUT_CARET, SLOT_TEXT_INPUT_SELECTION, SLOT_TEXT_INPUT_TEXT, TYPE_TEXT_INPUT,
};

/// Per-element widget for `TextInput`.
pub(crate) struct TextInputWidget {
    pub(super) placeholder: Option<String>,
    pub(super) edit: TextInputEditState,
    pub(super) pointer: TextInputPointerState,
    pub(super) edit_session_start: String,
    pub(super) submit: TextInputSubmitSlot,
    pub(super) text_changed: TextInputTextChangedSlot,
    pub(super) edit_committed: TextInputEditCommittedSlot,
    pub(super) edit_rejected: TextInputEditRejectedSlot,
}

impl core::fmt::Debug for TextInputWidget {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("TextInputWidget")
            .field("placeholder", &self.placeholder)
            .field("has_submit_handler", &self.submit.has_handler())
            .field("has_text_changed_handler", &self.text_changed.has_handler())
            .field(
                "has_edit_committed_handler",
                &self.edit_committed.has_handler(),
            )
            .field(
                "has_edit_rejected_handler",
                &self.edit_rejected.has_handler(),
            )
            .finish_non_exhaustive()
    }
}

impl Widget for TextInputWidget {
    fn type_tag(&self) -> Option<TypeTag> {
        Some(TYPE_TEXT_INPUT)
    }

    fn cursor_icon(&self, _element: &Element) -> Option<CursorIcon> {
        Some(CursorIcon::Text)
    }

    fn accessibility_role(
        &self,
        _element: &Element,
        _ctx: &crate::AccessibilityContext<'_>,
    ) -> Option<accesskit::Role> {
        Some(accesskit::Role::TextInput)
    }

    fn configure_accessibility(
        &self,
        element: &Element,
        ctx: &crate::AccessibilityContext<'_>,
        node: &mut accesskit::Node,
    ) {
        let input = element.id();
        node.clear_label();
        apply_editor_direction(node, &self.edit);
        // The value, child run and selection must describe the same document.
        // Preedit is visible to assistive technology without committing it.
        node.set_value(String::from(self.edit.text()));
        if let Some(placeholder) = self.placeholder.as_deref() {
            node.set_placeholder(placeholder);
        }

        let read_only = ctx.is_read_only(element);
        if read_only {
            node.set_read_only();
        }

        if ctx.is_enabled(input) {
            node.add_action(accesskit::Action::SetTextSelection);
            if !read_only {
                node.add_action(accesskit::Action::ReplaceSelectedText);
                node.add_action(accesskit::Action::SetValue);
            }
        }
    }

    fn append_accessibility_children(
        &self,
        element: &Element,
        ctx: &crate::AccessibilityContext<'_>,
        node: &mut accesskit::Node,
        nodes: &mut Vec<(accesskit::NodeId, accesskit::Node)>,
    ) {
        let text_run = text_input_text_run_node_id(element.id());
        let run = text_input_text_run_node(&self.edit, element, ctx);
        if self.edit.editor.is_cursor_visible() {
            let selection = self.edit.editor.raw_selection();
            let position = |byte| accesskit::TextPosition {
                node: text_run,
                character_index: character_index_for_byte(run.character_lengths(), byte),
            };
            node.set_text_selection(accesskit::TextSelection {
                anchor: position(selection.anchor().index()),
                focus: position(selection.focus().index()),
            });
        }
        node.push_child(text_run);
        nodes.push((text_run, run));
    }

    fn template_contract(&self) -> TemplateContract {
        TemplateContract::new()
            .with_required_slot(SLOT_TEXT_INPUT_TEXT)
            .with_required_slot(SLOT_TEXT_INPUT_CARET)
            .with_optional_slot(SLOT_TEXT_INPUT_SELECTION)
    }

    fn template_expanded(&mut self, input: ElementId, ui: &mut Ui) {
        self.refresh_parts(ui, input);
    }

    fn arrange(&mut self, ctx: &mut ArrangeContext<'_>) -> ArrangeResult {
        let input = ctx.id();
        if !sync_text_input_editor(ctx.ui(), input, &mut self.edit) {
            return ArrangeResult::UNCHANGED;
        }
        self.refresh_parts(ctx.ui_mut(), input);
        ArrangeResult::LAYOUT_CHANGED
    }

    fn handle_focus(&mut self, ctx: &mut WidgetEventContext<'_>, event: FocusEvent<'_>) {
        let input = ctx.id();
        if event.focused == Some(input) {
            self.edit_session_start = self.edit.committed_text();
        }
        if event.previous == Some(input) && event.focused != Some(input) {
            self.edit.clear_composition(ctx);
            self.refresh_parts(ctx, input);
            self.commit_edit_session(ctx, input, TextInputEditCommitReason::FocusLost);
        }
    }

    fn handle_click(&mut self, ctx: &mut WidgetEventContext<'_>, event: ClickEvent<'_>) {
        let input = ctx.id();
        if !event.is_semantic_target() {
            return;
        }
        if !ctx.is_enabled(input) {
            return;
        }
        if self.pointer.take_dragged() {
            event.mark_handled();
            return;
        }
        sync_text_input_editor(ctx, input, &mut self.edit);
        move_editor_to_point(
            ctx,
            input,
            event.position,
            &self.edit.style,
            &mut self.edit.editor,
        );
        self.refresh_parts(ctx, input);
        event.mark_handled();
    }

    fn handle_drag(&mut self, ctx: &mut WidgetEventContext<'_>, event: DragEvent<'_>) {
        let input = ctx.id();
        if !event.is_semantic_target() {
            return;
        }
        if !ctx.is_enabled(input) {
            return;
        }
        sync_text_input_editor(ctx, input, &mut self.edit);
        if !self.pointer.dragging {
            let (x, y) = editor_local_point(ctx, input, event.press_position, &self.edit.style);
            ctx.with_plain_editor(&mut self.edit.editor, |driver| {
                driver.move_to_point(x, y);
            });
            self.pointer.dragging = true;
        }
        self.pointer.dragged = true;
        let (x, y) = editor_local_point(ctx, input, event.position, &self.edit.style);
        ctx.with_plain_editor(&mut self.edit.editor, |driver| {
            driver.extend_selection_to_point(x, y);
        });
        self.refresh_parts(ctx, input);
        event.mark_handled();
    }

    fn handle_key(&mut self, ctx: &mut WidgetEventContext<'_>, event: KeyEvent<'_>) {
        use ui_events::keyboard::KeyState;
        use ui_events::keyboard::{Key, NamedKey};
        let input = ctx.id();
        if !event.is_target() {
            return;
        }
        if event.key.state != KeyState::Down {
            return;
        }
        if !ctx.is_enabled(input) {
            return;
        }
        // The IME owns editing keys while choosing a candidate, including
        // Enter and Escape. Only translated text events should edit preedit.
        if event.key.is_composing || self.edit.editor.is_composing() {
            return;
        }
        if matches!(event.key.key, Key::Named(NamedKey::Enter)) {
            self.submit(ctx, input);
            event.mark_handled();
            return;
        }
        if matches!(event.key.key, Key::Named(NamedKey::Escape)) {
            self.reject_edit_session(ctx, input, TextInputEditRejectReason::Escape);
            event.mark_handled();
            return;
        }
        let read_only = read_only_from_ctx(ctx);
        sync_text_input_editor(ctx, input, &mut self.edit);
        let previous_text = self.edit.committed_text();
        let edit = self.edit.edit_from_key(ctx, event.key, read_only);
        if edit.handled {
            if edit.changed {
                self.commit_content_changed(
                    ctx,
                    input,
                    previous_text,
                    TextInputTextChangeSource::Keyboard,
                );
            }
            self.refresh_parts(ctx, input);
            event.mark_handled();
        }
    }

    fn handle_text_input(
        &mut self,
        ctx: &mut WidgetEventContext<'_>,
        event: TextInputRoutedEvent<'_>,
    ) {
        use ui_events::text::{TextInputAction, TextInputEvent};

        let input = ctx.id();
        if !event.is_target() {
            return;
        }
        if !ctx.is_enabled(input) {
            return;
        }
        let read_only = read_only_from_ctx(ctx);
        if matches!(
            event.text,
            TextInputEvent::Action(
                TextInputAction::Done
                    | TextInputAction::Go
                    | TextInputAction::Search
                    | TextInputAction::Send
                    | TextInputAction::Newline
            )
        ) {
            if read_only || self.edit.editor.is_composing() {
                return;
            }
            self.submit(ctx, input);
            event.mark_handled();
            return;
        }
        let Some(element) = ctx.element() else {
            return;
        };
        sync_text_input_editor(ctx, input, &mut self.edit);
        let edit = self
            .edit
            .edit_from_text_input_event(ctx, event.text, read_only);
        if edit.handled {
            if edit.changed {
                // Content remains committed until the edit succeeds. Preedit
                // and selection changes never need to copy the document.
                let previous_text = ctx.resolve_value_for(element, ctx.properties().content);
                self.commit_content_changed(
                    ctx,
                    input,
                    previous_text,
                    TextInputTextChangeSource::TextInput,
                );
            }
            self.refresh_parts(ctx, input);
            event.mark_handled();
        }
    }

    fn handle_accessibility_action(
        &mut self,
        ctx: &mut WidgetEventContext<'_>,
        request: &accesskit::ActionRequest,
    ) -> bool {
        let input = ctx.id();
        if !ctx.is_enabled(input) {
            return false;
        }

        match request.action {
            accesskit::Action::SetTextSelection => {
                let Some(accesskit::ActionData::SetTextSelection(selection)) =
                    request.data.as_ref()
                else {
                    return false;
                };
                let Some((anchor, focus)) =
                    byte_range_from_accesskit_selection(&self.edit, input, selection)
                else {
                    return false;
                };
                if !ctx.with_plain_editor(&mut self.edit.editor, |driver| {
                    super::editor::select_directional(
                        driver,
                        anchor.min(focus)..anchor.max(focus),
                        anchor > focus,
                    )
                }) {
                    return false;
                }
            }
            accesskit::Action::ReplaceSelectedText => {
                if read_only_from_ctx(ctx) {
                    return false;
                }
                let Some(accesskit::ActionData::Value(value)) = request.data.as_ref() else {
                    return false;
                };
                let previous_text = self.edit.committed_text();
                self.edit.finish_composition(ctx);
                ctx.with_plain_editor(&mut self.edit.editor, |driver| {
                    driver.insert_or_replace_selection(value);
                });
                self.commit_content_changed(
                    ctx,
                    input,
                    previous_text,
                    TextInputTextChangeSource::Accessibility,
                );
            }
            accesskit::Action::SetValue => {
                if read_only_from_ctx(ctx) {
                    return false;
                }
                let Some(accesskit::ActionData::Value(value)) = request.data.as_ref() else {
                    return false;
                };
                let previous_text = self.edit.committed_text();
                self.edit.finish_composition(ctx);
                ctx.with_plain_editor(&mut self.edit.editor, |driver| {
                    driver.editor.set_text(value);
                    driver.move_to_text_end();
                });
                self.commit_content_changed(
                    ctx,
                    input,
                    previous_text,
                    TextInputTextChangeSource::Accessibility,
                );
            }
            _ => return false,
        }

        self.refresh_parts(ctx, input);
        true
    }
}

fn read_only_from_ctx(ctx: &WidgetEventContext<'_>) -> bool {
    ctx.element()
        .is_some_and(|element| ctx.get_value(element, ctx.properties().is_read_only))
}

pub(super) fn text_input_text_run_node_id(input: ElementId) -> accesskit::NodeId {
    // Element nodes use generation:slot. The editable text run is a synthetic
    // child node, so set the high generation bit as a local convention; generic
    // actions only dispatch when decoding the node id finds a live element.
    accesskit::NodeId(
        (0x8000_0000_u64 | u64::from(input.generation())) << 32 | u64::from(input.slot()),
    )
}

// The accessible run currently represents the whole paragraph. Expose the
// direction Parley actually resolved, including first-strong inference.
fn apply_editor_direction(node: &mut accesskit::Node, edit: &TextInputEditState) {
    if !edit.text().is_empty()
        && let Some(layout) = edit.editor.try_layout()
    {
        node.set_text_direction(if layout.is_rtl() {
            accesskit::TextDirection::RightToLeft
        } else {
            accesskit::TextDirection::LeftToRight
        });
    }
}

fn text_input_text_run_node(
    edit: &TextInputEditState,
    element: &Element,
    ctx: &crate::AccessibilityContext<'_>,
) -> accesskit::Node {
    let text = edit.text();
    let mut node = accesskit::Node::new(accesskit::Role::TextRun);
    let part = ctx
        .slot_element(element.id(), SLOT_TEXT_INPUT_TEXT)
        .unwrap_or(element);
    apply_accesskit_text_attributes(&mut node, part, ctx);
    apply_editor_direction(&mut node, edit);
    let mut bounds = ctx.bounds(part.id());
    if !text.is_empty()
        && let Some(layout) = edit.editor.try_layout()
        && let Some(line) = layout.get(0)
        && layout.get(1).is_none()
    {
        let metrics = line.metrics();
        bounds.x0 += f64::from(metrics.offset);
        bounds.x1 = bounds.x0 + f64::from(metrics.advance);
        bounds.y1 = bounds.y0 + f64::from(layout.height());
    }
    node.set_bounds(accesskit_bounds(bounds));
    node.set_font_size(edit.style.font_size);
    node.set_value(String::from(text));
    let mut lengths = Vec::new();
    let mut words = Vec::new();
    let mut positions = Vec::new();
    let mut widths = Vec::new();
    let mut advance = 0.0;
    visit_characters(edit, |length, word_start, width| {
        if word_start && let Ok(index) = u8::try_from(lengths.len()) {
            words.push(index);
        }
        lengths.push(length);
        if let Some(width) = width {
            positions.push(advance);
            widths.push(width);
            advance += width;
        }
    });
    if !positions.is_empty() && positions.len() == lengths.len() {
        node.set_character_positions(positions);
        node.set_character_widths(widths);
    }
    node.set_character_lengths(lengths);
    if !words.is_empty() {
        node.set_word_starts(words);
    }
    node
}

// AccessKit character indices count selectable units. Walk the editor's
// clusters in document order, even when runs are laid out in visual order.
fn visit_characters(edit: &TextInputEditState, mut visit: impl FnMut(u8, bool, Option<f32>)) {
    let text = edit.text();
    let scalar_length =
        |ch: char| u8::try_from(ch.len_utf8()).expect("UTF-8 takes at most four bytes");
    if let Some(layout) = edit.editor.try_layout() {
        let mut runs = layout
            .lines()
            .flat_map(|line| line.runs())
            .collect::<smallvec::SmallVec<[_; 4]>>();
        runs.sort_unstable_by_key(|run| run.text_range().start);
        // One AccessKit run can only describe one line and direction.
        let positioned =
            layout.len() == 1 && runs.iter().all(|run| run.is_rtl() == layout.is_rtl());
        if !runs.is_empty()
            && runs.iter().map(|run| run.text_range().len()).sum::<usize>() == text.len()
        {
            for cluster in runs.iter().flat_map(|run| run.clusters()) {
                let range = cluster.text_range();
                let word = cluster.is_word_boundary() && !cluster.is_space_or_nbsp();
                if let Ok(len) = u8::try_from(range.len()) {
                    visit(len, word, positioned.then(|| cluster.advance()));
                } else {
                    // AccessKit stores byte counts in u8. Never truncate a long sequence.
                    for (i, ch) in text[range].chars().enumerate() {
                        visit(scalar_length(ch), word && i == 0, None);
                    }
                }
            }
            return;
        }
    }
    // No fonts or no prepared layout. Preserve the full accessible value.
    let mut in_word = false;
    for ch in text.chars() {
        let word = !ch.is_whitespace();
        visit(scalar_length(ch), word && !in_word, None);
        in_word = word;
    }
}

fn character_index_for_byte(lengths: &[u8], mut byte: usize) -> usize {
    for (i, &len) in lengths.iter().enumerate() {
        let Some(next) = byte.checked_sub(usize::from(len)) else {
            return i;
        };
        byte = next;
    }
    lengths.len()
}

fn byte_range_from_accesskit_selection(
    edit: &TextInputEditState,
    input: ElementId,
    selection: &accesskit::TextSelection,
) -> Option<(usize, usize)> {
    let text_run = text_input_text_run_node_id(input);
    if selection.anchor.node != text_run || selection.focus.node != text_run {
        return None;
    }
    let anchor = selection.anchor.character_index;
    let focus = selection.focus.character_index;
    let mut bytes = (0, 0);
    let mut count = 0;
    visit_characters(edit, |length, _, _| {
        if count < anchor {
            bytes.0 += usize::from(length);
        }
        if count < focus {
            bytes.1 += usize::from(length);
        }
        count += 1;
    });
    (anchor <= count && focus <= count).then_some(bytes)
}

impl TextInputWidget {
    pub(crate) fn is_composing(&self) -> bool {
        self.edit.editor.is_composing()
    }

    pub(crate) fn apply_edit_command(
        &mut self,
        ui: &mut Ui,
        input: ElementId,
        command: ui_events::edit::EditCommandEvent,
    ) -> bool {
        use ui_events::edit::EditCommandEvent as Command;
        sync_text_input_editor(ui, input, &mut self.edit);
        let previous = matches!(
            command,
            Command::DeleteWordBackward | Command::DeleteWordForward
        )
        .then(|| self.edit.committed_text());
        let handled = ui.with_plain_editor(&mut self.edit.editor, |driver| {
            match command {
                Command::SelectAll => driver.select_all(),
                Command::MoveLeft => driver.move_left(),
                Command::MoveRight => driver.move_right(),
                Command::MoveLeftAndModifySelection => driver.select_left(),
                Command::MoveRightAndModifySelection => driver.select_right(),
                Command::MoveWordLeft => driver.move_word_left(),
                Command::MoveWordRight => driver.move_word_right(),
                Command::MoveWordLeftAndModifySelection => driver.select_word_left(),
                Command::MoveWordRightAndModifySelection => driver.select_word_right(),
                Command::MoveToBeginningOfLine | Command::MoveToBeginningOfDocument => {
                    driver.move_to_text_start();
                }
                Command::MoveToEndOfLine | Command::MoveToEndOfDocument => {
                    driver.move_to_text_end();
                }
                Command::MoveToBeginningOfLineAndModifySelection
                | Command::MoveToBeginningOfDocumentAndModifySelection => {
                    driver.select_to_text_start();
                }
                Command::MoveToEndOfLineAndModifySelection
                | Command::MoveToEndOfDocumentAndModifySelection => driver.select_to_text_end(),
                Command::DeleteWordBackward => driver.backdelete_word(),
                Command::DeleteWordForward => driver.delete_word(),
                _ => return false,
            }
            true
        });
        if let Some(previous) = previous {
            self.commit_content_changed(ui, input, previous, TextInputTextChangeSource::TextInput);
        }
        if handled {
            self.refresh_parts(ui, input);
        }
        handled
    }

    pub(crate) fn document_snapshot(
        &self,
        cursor_area: Option<kurbo::Rect>,
    ) -> TextInputDocumentSnapshot<'_> {
        TextInputDocumentSnapshot {
            text: self.edit.text(),
            selection: self.edit.editor.raw_selection().text_range(),
            selection_reversed: self.edit.editor.raw_selection().anchor().index()
                > self.edit.editor.raw_selection().focus().index(),
            composing_range: self.edit.editor.raw_compose().clone(),
            cursor_area,
        }
    }

    fn submit(&mut self, ctx: &mut WidgetEventContext<'_>, input: ElementId) {
        let submit_text = self.edit.committed_text();
        let submit = TextInputSubmitEvent::new(input, &submit_text);
        self.submit.dispatch(ctx, submit);
    }

    fn commit_content(&self, ui: &mut Ui, input: ElementId) {
        let content = ui.properties().content;
        ui.set_local(input, content, self.edit.committed_text());
    }

    fn commit_content_changed(
        &self,
        ui: &mut Ui,
        input: ElementId,
        previous_text: String,
        source: TextInputTextChangeSource,
    ) -> bool {
        let text = self.edit.committed_text();
        if text == previous_text {
            return false;
        }
        self.commit_content(ui, input);
        self.text_changed.dispatch(
            ui,
            input,
            TextInputTextChangedEvent::new(input, previous_text, text, source),
        );
        true
    }

    pub(super) fn replace_text(
        &mut self,
        ui: &mut Ui,
        input: ElementId,
        text: String,
        source: TextInputTextChangeSource,
    ) -> bool {
        let previous_text = self.edit.committed_text();
        if previous_text == text {
            return false;
        }
        self.edit.editor.set_text(&text);
        ui.with_plain_editor(&mut self.edit.editor, |driver| {
            driver.move_to_text_end();
        });
        self.commit_content_changed(ui, input, previous_text, source)
    }

    fn commit_edit_session(
        &mut self,
        ui: &mut Ui,
        input: ElementId,
        reason: TextInputEditCommitReason,
    ) {
        if self.edit_session_start == self.edit.committed_text() {
            return;
        }
        let previous_text = self.edit_session_start.clone();
        let text = self.edit.committed_text();
        self.edit_session_start = text.clone();
        self.edit_committed.dispatch(
            ui,
            input,
            TextInputEditCommittedEvent {
                input,
                previous_text,
                text,
                reason,
            },
        );
    }

    fn reject_edit_session(
        &mut self,
        ui: &mut Ui,
        input: ElementId,
        reason: TextInputEditRejectReason,
    ) {
        let restored_text = self.edit_session_start.clone();
        let rejected_text = self.edit.committed_text();
        if restored_text == rejected_text {
            return;
        }
        self.replace_text(
            ui,
            input,
            restored_text.clone(),
            TextInputTextChangeSource::Reject,
        );
        self.edit_session_start = restored_text.clone();
        self.edit_rejected.dispatch(
            ui,
            input,
            TextInputEditRejectedEvent {
                input,
                restored_text,
                rejected_text,
                reason,
            },
        );
        self.refresh_parts(ui, input);
    }

    pub(super) fn refresh_parts(&mut self, ui: &mut Ui, input: ElementId) {
        let Some(text_part) = ui.slot(input, SLOT_TEXT_INPUT_TEXT) else {
            return;
        };
        let selection_part = ui.slot(input, SLOT_TEXT_INPUT_SELECTION);
        let Some(caret_part) = ui.slot(input, SLOT_TEXT_INPUT_CARET) else {
            return;
        };
        refresh_text_input_parts(
            ui,
            input,
            text_part,
            selection_part,
            caret_part,
            &mut self.edit,
            self.placeholder.as_deref(),
        );
    }
}
