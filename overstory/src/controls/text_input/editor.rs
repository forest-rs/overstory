// Copyright 2026 the Overstory Authors
// SPDX-License-Identifier: Apache-2.0 OR MIT

use alloc::{borrow::Cow, string::String};
use core::num::NonZeroUsize;

use kurbo::{Rect, Vec2};
use parley::{FontFeatures, FontVariations, PlainEditor, PlainEditorDriver, StyleProperty};
use smallvec::SmallVec;
use ui_events::edit::EditCommandEvent as Command;
use ui_events::keyboard::{Key, KeyboardEvent, NamedKey};
use ui_events::text::{
    TextDeleteSurroundingEvent, TextInputEvent, TextRangeEncoding, TextTargetRange,
};
use understory_presentation::{TextLayout, TextLineHeight, TextStyle};
use understory_property::DependencyObjectExt;

use crate::controls::text::{text_layout, text_style};
use crate::element::ElementId;
use crate::layouts::{LayoutDimension, LayoutPlacement, LayoutSize};
use crate::pseudos::PSEUDO_PLACEHOLDER_SHOWN;
use crate::text::{BrushIndex, FOREGROUND, parley_alignment, parley_scalar};
use crate::ui::Ui;

use super::ids::{
    SLOT_TEXT_INPUT_CARET, SLOT_TEXT_INPUT_SELECTION, SLOT_TEXT_INPUT_TEXT, TEXT_INPUT_HEIGHT,
    TEXT_INPUT_PADDING_X,
};

pub(super) struct TextInputEditState {
    pub(super) editor: PlainEditor<BrushIndex>,
    // Parley stores preedit in the raw buffer. Keep only the displaced text
    // so cancelling can restore it and a following commit can replace it.
    displaced: String,
    original_selection: (usize, usize),
    displayed_mark: Option<core::ops::Range<usize>>,
    pub(super) style: TextStyle,
    layout: TextLayout,
    width: f32,
}

impl TextInputEditState {
    pub(super) fn new(text: String, style: TextStyle) -> Self {
        let mut editor = PlainEditor::new(style.font_size);
        apply_editor_style(&mut editor, &style);
        editor.set_text(&text);
        Self {
            editor,
            displaced: String::new(),
            original_selection: (0, 0),
            displayed_mark: None,
            style,
            layout: TextLayout::default(),
            width: 0.0,
        }
    }

    pub(super) fn text(&self) -> &str {
        self.editor.raw_text()
    }

    pub(super) fn committed_text(&self) -> String {
        let mut text = String::from(self.text());
        if let Some(range) = self.editor.raw_compose() {
            text.replace_range(range.clone(), &self.displaced);
        }
        text
    }

    fn sync(&mut self, style: &TextStyle, layout: TextLayout, width: f32) -> bool {
        let mut changed = false;
        if self.style != *style {
            self.style = style.clone();
            apply_editor_style(&mut self.editor, style);
            changed = true;
        }
        if self.layout != layout {
            self.layout = layout;
            self.editor.set_base_direction(layout.base_direction);
            self.editor.set_alignment(parley_alignment(layout.align));
            changed = true;
        }
        if self.width != width {
            self.width = width;
            self.editor.set_width(Some(width));
            changed = true;
        }
        changed
    }

    // External edits address the visible text run. Preserve its selection and
    // retire the mark before applying the edit, without an intermediate commit.
    pub(super) fn finish_composition(&mut self, ui: &Ui) {
        if self.editor.is_composing() {
            ui.with_plain_editor(&mut self.editor, |driver| driver.finish_compose());
            self.displaced.clear();
        }
    }

    pub(super) fn replace_document(&mut self, ui: &Ui, text: &str) {
        // Parley's set_text drops the marked range but leaves a hidden
        // cursor hidden. Finish composition while the range still exists.
        self.finish_composition(ui);
        ui.with_plain_editor(&mut self.editor, |driver| {
            driver.editor.set_text(text);
            driver.move_to_text_end();
        });
    }

    pub(super) fn clear_composition(&mut self, ui: &Ui) {
        if self.editor.is_composing() {
            ui.with_plain_editor(&mut self.editor, |driver| {
                cancel_preedit(driver, &mut self.displaced, self.original_selection);
            });
        }
    }

    pub(super) fn edit_from_key(
        &mut self,
        ui: &Ui,
        event: &KeyboardEvent,
        read_only: bool,
    ) -> EditOutcome {
        if let Some(command) = key_command(event) {
            return ui.with_plain_editor(&mut self.editor, |driver| {
                drive_command(driver, command, read_only)
            });
        }
        let Key::Character(text) = &event.key else {
            return EditOutcome::Ignored;
        };
        if !ui.key_text_fallback
            || event.modifiers.ctrl()
            || event.modifiers.meta()
            || !editable_text(text)
        {
            return EditOutcome::Ignored;
        }
        if read_only {
            return EditOutcome::Handled;
        }
        ui.with_plain_editor(&mut self.editor, |driver| {
            driver.insert_or_replace_selection(text);
        });
        EditOutcome::Changed
    }

    pub(super) fn edit_from_text_input_event(
        &mut self,
        ui: &Ui,
        event: &TextInputEvent,
        read_only: bool,
    ) -> EditOutcome {
        if read_only
            && !matches!(
                event,
                TextInputEvent::SetSelection(_) | TextInputEvent::CompositionEnd
            )
        {
            return EditOutcome::Ignored;
        }
        let displaced = &mut self.displaced;
        let original_selection = &mut self.original_selection;
        ui.with_plain_editor(&mut self.editor, |driver| match event {
            TextInputEvent::Insert(insert) => {
                if !editable_text(&insert.text) {
                    return EditOutcome::Handled;
                }
                let replacement_range = match insert.replacement_range {
                    Some(range) => {
                        let Some(range) = range.to_range_in(driver.editor.raw_text()) else {
                            return EditOutcome::Ignored;
                        };
                        Some(range)
                    }
                    None => driver.editor.raw_compose().clone(),
                };
                if let Some(range) = replacement_range
                    && !select_exact(driver, range)
                {
                    return EditOutcome::Ignored;
                }
                if driver.editor.is_composing() {
                    driver.finish_compose();
                    displaced.clear();
                }
                driver.insert_or_replace_selection(&insert.text);
                EditOutcome::Changed
            }
            TextInputEvent::DeleteBackward => {
                drive_command(driver, Command::DeleteBackward, read_only)
            }
            TextInputEvent::DeleteForward => {
                drive_command(driver, Command::DeleteForward, read_only)
            }
            TextInputEvent::DeleteSurrounding(delete) => {
                match delete_surrounding(driver, *delete, original_selection, displaced.len()) {
                    DeleteSurroundingOutcome::Changed => EditOutcome::Changed,
                    DeleteSurroundingOutcome::Handled => EditOutcome::Handled,
                    DeleteSurroundingOutcome::Ignored => EditOutcome::Ignored,
                }
            }
            TextInputEvent::SetSelection(target) => {
                // Only selection endpoints are directional. Replacement and
                // composition ranges must still be valid ordered slices.
                let mut ordered = *target;
                let reversed = ordered.range.start > ordered.range.end;
                if reversed {
                    core::mem::swap(&mut ordered.range.start, &mut ordered.range.end);
                }
                if let Some(range) = ordered.to_range_in(driver.editor.raw_text())
                    && select_directional(driver, range, reversed)
                {
                    EditOutcome::Handled
                } else {
                    EditOutcome::Ignored
                }
            }
            TextInputEvent::SetComposingRegion(range) => {
                let Some(range) = range.to_range_in(driver.editor.raw_text()) else {
                    return EditOutcome::Ignored;
                };
                if let Some(active) = driver.editor.raw_compose() {
                    return if *active == range {
                        EditOutcome::Handled
                    } else {
                        EditOutcome::Ignored
                    };
                }
                *original_selection = selection_ends(driver);
                displaced.clear();
                displaced.push_str(&driver.editor.raw_text()[range.clone()]);
                driver.set_compose_byte_range(range.start, range.end);
                EditOutcome::Handled
            }
            TextInputEvent::CompositionUpdate(state) => {
                let selection = match state.selection {
                    Some(selection) => {
                        let Some(range) =
                            TextTargetRange::utf8_bytes(selection.start, selection.end)
                                .to_range_in(&state.text)
                        else {
                            return EditOutcome::Ignored;
                        };
                        Some((range.start, range.end))
                    }
                    None => None,
                };
                let previous = selection_ends(driver);
                if let Some(range) = state.replacement_range {
                    let Some(range) = range.to_range_in(driver.editor.raw_text()) else {
                        return EditOutcome::Ignored;
                    };
                    if let Some(active) = driver.editor.raw_compose() {
                        if *active != range {
                            return EditOutcome::Ignored;
                        }
                    } else if !state.text.is_empty() && !select_exact(driver, range) {
                        return EditOutcome::Ignored;
                    }
                }
                if state.text.is_empty() {
                    cancel_preedit(driver, displaced, *original_selection);
                } else {
                    if !driver.editor.is_composing() {
                        *original_selection = previous;
                        let range = driver.editor.raw_selection().text_range();
                        displaced.clear();
                        displaced.push_str(&driver.editor.raw_text()[range]);
                    }
                    driver.set_compose(&state.text, selection);
                }
                EditOutcome::Handled
            }
            TextInputEvent::CompositionEnd => {
                cancel_preedit(driver, displaced, *original_selection);
                EditOutcome::Handled
            }
            TextInputEvent::Action(_) => EditOutcome::Ignored,
            _ => EditOutcome::Ignored,
        })
    }
}

// Only fallback key events need shortcut interpretation. Native commands
// have already been resolved by the platform, including user key bindings.
fn key_command(event: &KeyboardEvent) -> Option<Command> {
    let modifiers = event.modifiers;
    let action = modifiers.ctrl() || modifiers.meta();
    let word = if cfg!(target_vendor = "apple") {
        modifiers.alt()
    } else {
        modifiers.ctrl()
    };
    let extend = modifiers.shift();
    Some(match &event.key {
        Key::Character(s) if action && s.eq_ignore_ascii_case("a") => Command::SelectAll,
        Key::Named(NamedKey::Backspace) if word || action => Command::DeleteWordBackward,
        Key::Named(NamedKey::Delete) if word || action => Command::DeleteWordForward,
        Key::Named(NamedKey::Backspace) => Command::DeleteBackward,
        Key::Named(NamedKey::Delete) => Command::DeleteForward,
        Key::Named(NamedKey::ArrowLeft) if word && extend => {
            Command::MoveWordLeftAndModifySelection
        }
        Key::Named(NamedKey::ArrowLeft) if word => Command::MoveWordLeft,
        Key::Named(NamedKey::ArrowRight) if word && extend => {
            Command::MoveWordRightAndModifySelection
        }
        Key::Named(NamedKey::ArrowRight) if word => Command::MoveWordRight,
        Key::Named(NamedKey::ArrowLeft) if !action && extend => Command::MoveLeftAndModifySelection,
        Key::Named(NamedKey::ArrowLeft) if !action => Command::MoveLeft,
        Key::Named(NamedKey::ArrowRight) if !action && extend => {
            Command::MoveRightAndModifySelection
        }
        Key::Named(NamedKey::ArrowRight) if !action => Command::MoveRight,
        Key::Named(NamedKey::ArrowLeft | NamedKey::Home | NamedKey::ArrowUp) => {
            if extend {
                Command::MoveToBeginningOfDocumentAndModifySelection
            } else {
                Command::MoveToBeginningOfDocument
            }
        }
        Key::Named(NamedKey::ArrowRight | NamedKey::End | NamedKey::ArrowDown) => {
            if extend {
                Command::MoveToEndOfDocumentAndModifySelection
            } else {
                Command::MoveToEndOfDocument
            }
        }
        _ => return None,
    })
}

pub(super) fn drive_command(
    driver: &mut PlainEditorDriver<'_, BrushIndex>,
    command: Command,
    read_only: bool,
) -> EditOutcome {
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
        // TextInput is a single-line control.
        Command::MoveToBeginningOfLine | Command::MoveToBeginningOfDocument | Command::MoveUp => {
            driver.move_to_text_start();
        }
        Command::MoveToEndOfLine | Command::MoveToEndOfDocument | Command::MoveDown => {
            driver.move_to_text_end();
        }
        Command::MoveToBeginningOfLineAndModifySelection
        | Command::MoveToBeginningOfDocumentAndModifySelection
        | Command::MoveUpAndModifySelection => driver.select_to_text_start(),
        Command::MoveToEndOfLineAndModifySelection
        | Command::MoveToEndOfDocumentAndModifySelection
        | Command::MoveDownAndModifySelection => driver.select_to_text_end(),
        _ => {
            let delete = match command {
                Command::DeleteBackward => PlainEditorDriver::backdelete,
                Command::DeleteForward => PlainEditorDriver::delete,
                Command::DeleteWordBackward => PlainEditorDriver::backdelete_word,
                Command::DeleteWordForward => PlainEditorDriver::delete_word,
                _ => return EditOutcome::Ignored,
            };
            if !read_only {
                delete(driver);
                return EditOutcome::Changed;
            }
        }
    }
    EditOutcome::Handled
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub(super) enum EditOutcome {
    Ignored,
    Handled,
    // The edit may have changed committed text. Compare it before notifying.
    Changed,
}

pub(super) fn refresh_text_input_parts(
    ui: &mut Ui,
    input: ElementId,
    text_part: ElementId,
    state: &mut TextInputEditState,
    placeholder: Option<&str>,
) {
    sync_text_input_editor(ui, input, state);
    let text_width = f64::from(state.width);
    let text = state.editor.raw_text();
    let display = if text.is_empty() {
        placeholder.unwrap_or("")
    } else {
        text
    };
    // A commit may leave the visible string unchanged while retiring
    // a preedit underline. Moving the caret alone needs no glyph repaint.
    if &state.displayed_mark != state.editor.raw_compose() {
        state.displayed_mark.clone_from(state.editor.raw_compose());
        ui.mark_channels(text_part, crate::channels::PAINT.into_set());
    }
    let text_property = ui.properties().text;
    if ui
        .get(text_part)
        .and_then(|part| part.get_local_value(text_property))
        .map(String::as_str)
        != Some(display)
    {
        ui.set_local(text_part, text_property, String::from(display));
    }
    ui.set_layout_size(
        text_part,
        LayoutSize::new().width(LayoutDimension::Logical(text_width)),
    );
    if text.is_empty() && !display.is_empty() {
        ui.add_pseudo(input, PSEUDO_PLACEHOLDER_SHOWN);
    } else {
        ui.remove_pseudo(input, PSEUDO_PLACEHOLDER_SHOWN);
    }
    ui.with_plain_editor(&mut state.editor, |driver| driver.refresh_layout());
    position_editor(ui, input, text_part, state, None);
}

// A wheel gesture pans independently of the selection. Editing and resizing
// instead reveal the active end, moving the viewport only as far as needed.
pub(super) fn position_editor(
    ui: &mut Ui,
    input: ElementId,
    text_part: ElementId,
    state: &TextInputEditState,
    pan: Option<f64>,
) -> f64 {
    let Some(caret_part) = ui.slot(input, SLOT_TEXT_INPUT_CARET) else {
        return 0.;
    };
    let width = f64::from(state.width);
    let caret = caret_rect(&state.editor);
    // Parley right-aligns overflowing RTL lines to the left of zero.
    let previous = -ui.content_offset(text_part).x;
    let target = match pan {
        Some(delta) => previous + delta,
        None if ui.focused() == Some(input) => previous.clamp(caret.x0 - width, caret.x0),
        None => 0.,
    };
    let scroll_x = clamp_scroll(&state.editor, width, target);
    if previous != scroll_x {
        ui.set_content_offset(text_part, Vec2::new(-scroll_x, 0.));
    } else if pan.is_some() {
        return 0.;
    }
    let left = text_inset(ui.effective_bounds(input).width());
    let top = text_top(state.style.font_size);
    if pan.is_none() {
        ui.set_layout_placement(text_part, LayoutPlacement::absolute_at(left, top));
    }
    let origin = Vec2::new(left - scroll_x, top);
    if let Some(selection_part) = ui.slot(input, SLOT_TEXT_INPUT_SELECTION) {
        let selection = selection_rect(ui, selection_part, &state.editor);
        place_rect(ui, selection_part, selection + origin);
    }
    place_rect(ui, caret_part, caret + origin);
    scroll_x - previous
}

fn clamp_scroll(editor: &PlainEditor<BrushIndex>, width: f64, requested: f64) -> f64 {
    let Some(line) = editor.try_layout().and_then(|layout| layout.get(0)) else {
        return 0.0;
    };
    let metrics = line.metrics();
    let left = f64::from(metrics.offset);
    let right = left + f64::from(metrics.advance);
    requested.clamp(left.min(0.0), (right - width).max(0.0))
}

pub(super) fn sync_text_input_editor(
    ui: &Ui,
    input: ElementId,
    state: &mut TextInputEditState,
) -> bool {
    // Use the same inherited and slot-local typography as the visible text.
    let part = ui.slot(input, SLOT_TEXT_INPUT_TEXT).unwrap_or(input);
    let Some(element) = ui.get(part) else {
        return false;
    };
    // TextInput is single-line even when an ancestor wraps labels.
    let mut style = text_style(element, ui);
    style.text_wrap_mode = parley::TextWrapMode::NoWrap;
    state.sync(
        &style,
        text_layout(element, ui),
        parley_scalar(text_input_text_width(ui, input)),
    )
}

fn text_input_text_width(ui: &Ui, input: ElementId) -> f64 {
    let width = ui.effective_bounds(input).width().max(0.);
    width - 2. * text_inset(width)
}

fn text_inset(width: f64) -> f64 {
    // Leave at least half the field for text even when constrained.
    TEXT_INPUT_PADDING_X.min(width * 0.25)
}

// A valid byte offset need not have a cursor in the shaped layout. Parley
// can snap to another cluster or the end when there are no fonts. Never let
// that redirect an explicit native replacement to unrelated text.
fn select_exact(
    driver: &mut PlainEditorDriver<'_, BrushIndex>,
    range: core::ops::Range<usize>,
) -> bool {
    select_directional(driver, range, false)
}

fn selection_ends(driver: &PlainEditorDriver<'_, BrushIndex>) -> (usize, usize) {
    let selection = driver.editor.raw_selection();
    (selection.anchor().index(), selection.focus().index())
}

pub(super) fn select_directional(
    driver: &mut PlainEditorDriver<'_, BrushIndex>,
    range: core::ops::Range<usize>,
    reversed: bool,
) -> bool {
    let previous = *driver.editor.raw_selection();
    if reversed {
        driver.select_byte_range(range.end, range.start);
    } else {
        driver.select_byte_range(range.start, range.end);
    }
    if driver.editor.raw_selection().text_range() == range {
        return true;
    }
    driver.select_byte_range(previous.anchor().index(), previous.focus().index());
    false
}

fn editable_text(s: &str) -> bool {
    !s.is_empty() && s.chars().all(|ch| !ch.is_control() || ch == ' ')
}

fn cancel_preedit(
    driver: &mut PlainEditorDriver<'_, BrushIndex>,
    displaced: &mut String,
    original: (usize, usize),
) {
    let Some(range) = driver.editor.raw_compose().clone() else {
        return;
    };
    if displaced.is_empty() {
        driver.clear_compose();
    } else {
        driver.finish_compose();
        driver.select_byte_range(range.start, range.end);
        driver.insert_or_replace_selection(displaced);
        displaced.clear();
    }
    driver.select_byte_range(original.0, original.1);
}

enum DeleteSurroundingOutcome {
    Changed,
    Handled,
    Ignored,
}

// Walk only the requested context, starting at the selection. Both sides
// must end at scalar boundaries before either side can be edited.
fn context_bytes(
    chars: impl Iterator<Item = char>,
    units: u32,
    encoding: TextRangeEncoding,
) -> Option<usize> {
    let mut left = usize::try_from(units).ok()?;
    let mut bytes = 0;
    for ch in chars {
        if left == 0 {
            break;
        }
        left = left.checked_sub(match encoding {
            TextRangeEncoding::Utf8Bytes => ch.len_utf8(),
            TextRangeEncoding::Utf16CodeUnits => ch.len_utf16(),
            TextRangeEncoding::UnicodeCodePoints => 1,
        })?;
        bytes += ch.len_utf8();
    }
    (left == 0).then_some(bytes)
}

fn delete_surrounding(
    driver: &mut PlainEditorDriver<'_, BrushIndex>,
    delete: TextDeleteSurroundingEvent,
    original: &mut (usize, usize),
    displaced_len: usize,
) -> DeleteSurroundingOutcome {
    let marked = driver.editor.raw_compose().clone();
    let selection = driver.editor.raw_selection().text_range();
    let range = marked.as_ref().unwrap_or(&selection);
    if marked.is_some()
        && (selection.start < range.start
            || selection.end > range.end
            || original.0.min(original.1) != range.start
            || original.0.max(original.1) != range.start + displaced_len)
    {
        // The committed selection doesn't map to this provisional range.
        return DeleteSurroundingOutcome::Ignored;
    }
    let text = driver.editor.raw_text();
    let Some(before) = context_bytes(
        text[..range.start].chars().rev(),
        delete.before_length,
        delete.encoding,
    ) else {
        return DeleteSurroundingOutcome::Ignored;
    };
    let Some(after) = context_bytes(
        text[range.end..].chars(),
        delete.after_length,
        delete.encoding,
    ) else {
        return DeleteSurroundingOutcome::Ignored;
    };
    if before == 0 && after == 0 {
        return DeleteSurroundingOutcome::Handled;
    }
    let (anchor, active) = selection_ends(driver);
    if marked.is_some() && !select_exact(driver, range.clone()) {
        return DeleteSurroundingOutcome::Ignored;
    }
    if let Some(len) = NonZeroUsize::new(after) {
        driver.delete_bytes_after_selection(len);
    }
    if let Some(len) = NonZeroUsize::new(before) {
        driver.delete_bytes_before_selection(len);
    }
    if marked.is_some() {
        original.0 -= before;
        original.1 -= before;
        driver.select_byte_range(anchor - before, active - before);
    }
    DeleteSurroundingOutcome::Changed
}

pub(super) fn select_at_point(
    driver: &mut PlainEditorDriver<'_, BrushIndex>,
    (x, y): (f32, f32),
    press: crate::event_runtime::PressGesture,
) {
    if press.modifiers.shift() {
        driver.shift_click_extension(x, y);
    } else {
        match press.count {
            0 | 1 => driver.move_to_point(x, y),
            2 => driver.select_word_at_point(x, y),
            _ => driver.select_line_at_point(x, y),
        }
    }
}

pub(super) fn editor_local_point(
    ui: &Ui,
    input: ElementId,
    position: kurbo::Point,
    state: &TextInputEditState,
) -> (f32, f32) {
    let bounds = ui.effective_bounds(input);
    let offset = ui
        .slot(input, SLOT_TEXT_INPUT_TEXT)
        .map_or(0., |part| ui.content_offset(part).x);
    let local_x = position.x - bounds.x0 - text_inset(bounds.width()) - offset;
    let local_y = (position.y - bounds.y0 - text_top(state.style.font_size)).max(0.0);
    (parley_scalar(local_x), parley_scalar(local_y))
}

fn caret_rect(editor: &PlainEditor<BrushIndex>) -> Rect {
    // A preedit can explicitly hide the caret. Keep the insertion point
    // available to the native IME, but give the caret no paintable width.
    let width = if editor.is_cursor_visible() { 1.5 } else { 0.0 };
    editor.try_layout().map_or(Rect::ZERO, |layout| {
        rect_from_bounding_box(editor.raw_selection().focus().geometry(layout, width))
    })
}

fn selection_rect(ui: &mut Ui, part: ElementId, editor: &PlainEditor<BrushIndex>) -> Rect {
    let mut spans = SmallVec::<[Rect; 2]>::new();
    editor.selection_geometry_with(|bounds, _| spans.push(rect_from_bounding_box(bounds)));
    let rect = spans
        .iter()
        .copied()
        .reduce(|a, b| a.union(b))
        .unwrap_or_else(|| {
            let cursor = editor
                .cursor_geometry(0.0)
                .map(rect_from_bounding_box)
                .unwrap_or(Rect::ZERO);
            Rect::new(cursor.x0, cursor.y0, cursor.x0, cursor.y1)
        });
    if spans.len() <= 1 {
        spans.clear();
    } else {
        for span in &mut spans {
            *span = *span - rect.origin().to_vec2();
        }
    }
    super::template::set_selection_fragments(ui, part, &spans);
    rect
}

pub(super) fn rect_from_bounding_box(bounds: parley::BoundingBox) -> Rect {
    Rect::new(bounds.x0, bounds.y0, bounds.x1, bounds.y1)
}

fn place_rect(ui: &mut Ui, part: ElementId, rect: Rect) {
    ui.set_layout_placement(part, LayoutPlacement::absolute_at(rect.x0, rect.y0));
    ui.set_layout_size(part, LayoutSize::logical(rect.width(), rect.height()));
}

fn apply_editor_style(editor: &mut PlainEditor<BrushIndex>, style: &TextStyle) {
    let styles = editor.edit_styles();
    styles.insert(StyleProperty::FontFamily(style.font_family.clone()));
    styles.insert(StyleProperty::FontSize(style.font_size));
    styles.insert(StyleProperty::FontWidth(style.font_width));
    styles.insert(StyleProperty::FontStyle(style.font_style));
    styles.insert(StyleProperty::FontWeight(style.font_weight));
    styles.insert(StyleProperty::FontVariations(editor_font_variations(style)));
    styles.insert(StyleProperty::FontFeatures(editor_font_features(style)));
    styles.insert(StyleProperty::Locale(style.language));
    styles.insert(StyleProperty::LineHeight(crate::text::parley_line_height(
        style.line_height,
    )));
    styles.insert(StyleProperty::LetterSpacing(style.letter_spacing));
    styles.insert(StyleProperty::WordSpacing(style.word_spacing));
    styles.insert(StyleProperty::WordBreak(style.word_break));
    styles.insert(StyleProperty::OverflowWrap(style.overflow_wrap));
    styles.insert(StyleProperty::TextWrapMode(style.text_wrap_mode));
    styles.insert(StyleProperty::Brush(FOREGROUND));
}

pub(super) fn initial_text_input_style(font_size: f64) -> TextStyle {
    TextStyle {
        font_size: parley_scalar(font_size),
        line_height: TextLineHeight::FontSizeRelative(1.2),
        ..TextStyle::default()
    }
}

fn editor_font_variations(style: &TextStyle) -> FontVariations<'static> {
    if style.font_variations.is_empty() {
        FontVariations::empty()
    } else {
        FontVariations::List(Cow::Owned(style.font_variations.to_vec()))
    }
}

fn editor_font_features(style: &TextStyle) -> FontFeatures<'static> {
    if style.font_features.is_empty() {
        FontFeatures::empty()
    } else {
        FontFeatures::List(Cow::Owned(style.font_features.to_vec()))
    }
}

pub(super) fn text_top(font_size: f32) -> f64 {
    (TEXT_INPUT_HEIGHT - f64::from(font_size) * 1.35) * 0.5
}
