// Copyright 2026 the Overstory Authors
// SPDX-License-Identifier: Apache-2.0 OR MIT

use alloc::{rc::Rc, string::String, vec::Vec};
use core::cell::{Cell, RefCell};

use super::widget::{TextInputWidget, text_input_text_run_node_id};
use super::*;
use crate::accessibility::accesskit_node_id;
use crate::element::ElementId;
use crate::layouts::{Layout, LayoutDirection};
use crate::pseudos::{PSEUDO_PLACEHOLDER_SHOWN, PSEUDO_READ_ONLY};
use crate::test_support::{pointer_down, pointer_move, pointer_up};
use crate::ui::Ui;
use crate::{Language, ParagraphDirection, TextSpecExt};
use accesskit::{
    Action, ActionData, ActionRequest, Node, NodeId, Role, TextPosition, TextSelection, TreeId,
    TreeUpdate,
};
use cursor_icon::CursorIcon;
use kurbo::{Point, Size};
use ui_events::keyboard::{Code, Key, KeyboardEvent, NamedKey};
use ui_events::text::{
    CompositionState, TextDeleteSurroundingEvent, TextInputAction, TextInputEvent, TextRange,
    TextTargetRange,
};
use understory_property::DependencyObjectExt;

#[test]
fn text_input_edits_content_from_keyboard() {
    let mut ui = Ui::new();
    let root = ui.root();
    let input = ui.append(root, TextInput::new().placeholder("Search"));
    ui.set_focus(Some(input));

    let key = KeyboardEvent::key_down(Key::Character(String::from("a")), Code::KeyA);
    let result = ui.dispatch_key(&key);
    assert!(result.handled);
    assert_eq!(
        ui.get(input)
            .and_then(|el| el.get_local_value(ui.properties().content))
            .map(String::as_str),
        Some("a")
    );

    let backspace = KeyboardEvent::key_down(Key::Named(NamedKey::Backspace), Code::Backspace);
    let result = ui.dispatch_key(&backspace);
    assert!(result.handled);
    assert_eq!(
        ui.get(input)
            .and_then(|el| el.get_local_value(ui.properties().content))
            .map(String::as_str),
        Some("")
    );
}

#[test]
fn text_input_edits_content_from_text_input_event() {
    let changes = Rc::new(RefCell::new(Vec::new()));
    let seen = changes.clone();

    let mut ui = Ui::new();
    let root = ui.root();
    let input = ui.append(
        root,
        TextInput::new().on_text_changed(move |_ui, event| {
            seen.borrow_mut().push(event);
        }),
    );
    ui.set_focus(Some(input));

    let result = ui.dispatch_text_input_event(&TextInputEvent::insert("é🙂"));

    assert!(result.handled);
    assert_eq!(text_input_text(&ui, input).as_deref(), Some("é🙂"));
    assert_eq!(
        changes.borrow().as_slice(),
        [TextInputTextChangedEvent {
            input,
            previous_text: String::new(),
            text: String::from("é🙂"),
            source: TextInputTextChangeSource::TextInput,
        }]
    );
}

#[test]
fn text_input_composition_update_redraws_without_committing_content() {
    let changes = Rc::new(RefCell::new(Vec::new()));
    let seen = changes.clone();

    let mut ui = Ui::new();
    let root = ui.root();
    let input = ui.append(
        root,
        TextInput::new().on_text_changed(move |_ui, event| {
            seen.borrow_mut().push(event);
        }),
    );
    ui.set_focus(Some(input));

    let result = ui.dispatch_text_input_event(&TextInputEvent::CompositionUpdate(
        CompositionState::new("ni").with_selection(TextRange::new(2, 2)),
    ));

    assert!(result.handled);
    assert_eq!(text_input_text(&ui, input).as_deref(), Some(""));
    assert!(changes.borrow().is_empty());
    let text_part = ui.slot(input, SLOT_TEXT_INPUT_TEXT).unwrap();
    assert_eq!(
        ui.get(text_part)
            .and_then(|el| el.get_local_value(ui.properties().text))
            .map(String::as_str),
        Some("ni")
    );
}

#[test]
fn text_input_focus_loss_clears_preedit_display() {
    let mut ui = Ui::new();
    let root = ui.root();
    let input = ui.append(root, TextInput::new());
    ui.set_focus(Some(input));

    assert!(
        ui.dispatch_text_input_event(&TextInputEvent::CompositionUpdate(
            CompositionState::new("ni").with_selection(TextRange::new(2, 2)),
        ))
        .handled
    );
    assert_eq!(text_part_text(&ui, input).as_deref(), Some("ni"));

    assert!(ui.set_focus(None));

    assert_eq!(text_input_text(&ui, input).as_deref(), Some(""));
    assert_eq!(text_part_text(&ui, input).as_deref(), Some(""));
}

#[test]
fn text_input_composition_end_then_insert_replaces_preedit() {
    let mut ui = Ui::new();
    let root = ui.root();
    let input = ui.append(root, TextInput::new());
    ui.set_focus(Some(input));

    assert!(
        ui.dispatch_text_input_event(&TextInputEvent::CompositionUpdate(
            CompositionState::new("ni").with_selection(TextRange::new(2, 2)),
        ))
        .handled
    );
    assert!(
        ui.dispatch_text_input_event(&TextInputEvent::CompositionEnd)
            .handled
    );
    assert!(
        ui.dispatch_text_input_event(&TextInputEvent::insert("你"))
            .handled
    );

    assert_eq!(text_input_text(&ui, input).as_deref(), Some("你"));
}

#[test]
fn text_input_insert_commits_active_composition_without_composition_end() {
    let mut ui = Ui::new();
    let root = ui.root();
    let input = ui.append(root, TextInput::new());
    ui.set_focus(Some(input));

    assert!(
        ui.dispatch_text_input_event(&TextInputEvent::CompositionUpdate(
            CompositionState::new("huo").with_selection(TextRange::new(3, 3)),
        ))
        .handled
    );
    assert!(
        ui.dispatch_text_input_event(&TextInputEvent::insert("火"))
            .handled
    );

    assert_eq!(text_input_text(&ui, input).as_deref(), Some("火"));
    assert_eq!(text_part_text(&ui, input).as_deref(), Some("火"));
    assert_eq!(text_input_raw_compose_range(&mut ui, input), None);
    assert_eq!(text_input_raw_selection_range(&mut ui, input), 3..3);

    assert!(
        ui.dispatch_text_input_event(&TextInputEvent::CompositionUpdate(
            CompositionState::new("yan").with_selection(TextRange::new(3, 3)),
        ))
        .handled
    );

    assert_eq!(text_input_text(&ui, input).as_deref(), Some("火"));
    assert_eq!(text_part_text(&ui, input).as_deref(), Some("火yan"));
    assert_eq!(text_input_raw_compose_range(&mut ui, input), Some(3..6));
    assert_eq!(text_input_raw_selection_range(&mut ui, input), 6..6);
}

#[test]
fn text_input_replace_event_updates_content_from_explicit_byte_range() {
    let mut ui = Ui::new();
    let root = ui.root();
    let input = ui.append(root, TextInput::new().text("crate-host"));
    ui.set_focus(Some(input));

    let result = ui.dispatch_text_input_event(&TextInputEvent::replace(
        "view",
        TextTargetRange::utf8_bytes(6, 10),
    ));

    assert!(result.handled);
    assert_eq!(text_input_text(&ui, input).as_deref(), Some("crate-view"));
}

#[test]
fn text_input_surrounding_byte_delete_keeps_selection_centered() {
    let mut ui = Ui::new();
    let root = ui.root();
    let input = ui.append(root, TextInput::new().text("overstory"));
    ui.set_focus(Some(input));

    assert!(
        ui.dispatch_text_input_event(&TextInputEvent::set_selection(TextTargetRange::utf8_bytes(
            4, 4
        ),))
            .handled
    );
    assert!(
        ui.dispatch_text_input_event(&TextInputEvent::delete_surrounding_utf8(2, 3))
            .handled
    );

    assert_eq!(text_input_text(&ui, input).as_deref(), Some("ovry"));
}

#[test]
fn text_input_surrounding_delete_rejects_out_of_bounds_context() {
    let mut ui = Ui::new();
    let root = ui.root();
    let input = ui.append(root, TextInput::new().text("a🙂bc"));
    ui.set_focus(Some(input));

    let result = ui.dispatch_text_input_event(&TextInputEvent::DeleteSurrounding(
        TextDeleteSurroundingEvent::unicode_code_points(1, 1),
    ));

    assert!(!result.handled);
    assert_eq!(text_input_text(&ui, input).as_deref(), Some("a🙂bc"));
}

#[test]
fn text_input_composing_region_tracks_existing_text_without_changing_content() {
    let mut ui = Ui::new();
    let root = ui.root();
    let input = ui.append(root, TextInput::new().text("prefix"));
    ui.set_focus(Some(input));

    let result = ui.dispatch_text_input_event(&TextInputEvent::SetComposingRegion(
        TextTargetRange::utf8_bytes(2, 5),
    ));

    assert!(result.handled);
    assert_eq!(text_input_text(&ui, input).as_deref(), Some("prefix"));
    assert_eq!(text_part_text(&ui, input).as_deref(), Some("prefix"));
    assert_eq!(text_input_raw_compose_range(&mut ui, input), Some(2..5));
}

#[test]
fn text_input_composition_replacement_range_updates_raw_preedit_only() {
    let mut ui = Ui::new();
    let root = ui.root();
    let input = ui.append(root, TextInput::new().text("garden"));
    ui.set_focus(Some(input));

    let result = ui.dispatch_text_input_event(&TextInputEvent::CompositionUpdate(
        CompositionState::new("IME")
            .with_selection(TextRange::new(1, 3))
            .with_replacement_range(TextTargetRange::utf8_bytes(2, 4)),
    ));

    assert!(result.handled);
    assert_eq!(text_input_text(&ui, input).as_deref(), Some("garden"));
    assert_eq!(text_part_text(&ui, input).as_deref(), Some("gaIMEen"));
    assert_eq!(text_input_raw_compose_range(&mut ui, input), Some(2..5));
    assert_eq!(text_input_raw_selection_range(&mut ui, input), 3..5);
}

#[test]
fn soft_keyboard_return_uses_text_input_submit_path() {
    let submitted = Rc::new(RefCell::new(Vec::new()));
    let seen = submitted.clone();

    let mut ui = Ui::new();
    let root = ui.root();
    let input = ui.append(
        root,
        TextInput::new()
            .text("lookup")
            .on_submit(move |_ui, event| {
                seen.borrow_mut().push(String::from(event.text()));
                TextInputSubmitAction::Keep
            }),
    );
    ui.set_focus(Some(input));

    let result = ui.dispatch_text_input_event(&TextInputEvent::action(TextInputAction::Newline));

    assert!(result.handled);
    assert_eq!(submitted.borrow().as_slice(), ["lookup"]);
    assert_eq!(text_input_text(&ui, input).as_deref(), Some("lookup"));
}

#[test]
fn text_input_enter_submits_text_and_can_clear() {
    let submitted = Rc::new(RefCell::new(Vec::new()));
    let seen = submitted.clone();

    let mut ui = Ui::new();
    let root = ui.root();
    let input = ui.append(
        root,
        TextInput::new()
            .text("send me")
            .on_submit(move |_ui, event| {
                seen.borrow_mut().push(String::from(event.text()));
                TextInputSubmitAction::Clear
            }),
    );
    ui.set_focus(Some(input));

    let enter = KeyboardEvent::key_down(Key::Named(NamedKey::Enter), Code::Enter);
    let result = ui.dispatch_key(&enter);

    assert!(result.handled);
    assert_eq!(submitted.borrow().as_slice(), ["send me"]);
    assert_eq!(text_input_text(&ui, input).as_deref(), Some(""));
}

#[test]
fn text_input_text_changed_reports_old_new_and_source() {
    let changes = Rc::new(RefCell::new(Vec::new()));
    let seen = changes.clone();

    let mut ui = Ui::new();
    let root = ui.root();
    let input = ui.append(
        root,
        TextInput::new().on_text_changed(move |_ui, event| {
            seen.borrow_mut().push(event);
        }),
    );
    ui.set_focus(Some(input));

    let key = KeyboardEvent::key_down(Key::Character(String::from("a")), Code::KeyA);
    assert!(ui.dispatch_key(&key).handled);

    assert_eq!(
        changes.borrow().as_slice(),
        [TextInputTextChangedEvent {
            input,
            previous_text: String::new(),
            text: String::from("a"),
            source: TextInputTextChangeSource::Keyboard,
        }]
    );
}

#[test]
fn text_input_text_changed_reports_programmatic_and_accessibility_sources() {
    let changes = Rc::new(RefCell::new(Vec::new()));
    let seen = changes.clone();

    let mut ui = Ui::new();
    let root = ui.root();
    let input = ui.append(
        root,
        TextInput::new()
            .text("old")
            .on_text_changed(move |_ui, event| {
                seen.borrow_mut().push(event);
            }),
    );

    assert!(set_text_input_text(&mut ui, input, "new"));
    assert!(ui.handle_accesskit_action(&text_action(input, Action::SetValue, "final")));

    assert_eq!(
        changes.borrow().as_slice(),
        [
            TextInputTextChangedEvent {
                input,
                previous_text: String::from("old"),
                text: String::from("new"),
                source: TextInputTextChangeSource::Programmatic,
            },
            TextInputTextChangedEvent {
                input,
                previous_text: String::from("new"),
                text: String::from("final"),
                source: TextInputTextChangeSource::Accessibility,
            },
        ]
    );
}

#[test]
fn text_changed_handler_can_query_and_mutate_same_input() {
    let input_id = Rc::new(Cell::new(None));
    let input_id_for_handler = Rc::clone(&input_id);
    let observations = Rc::new(RefCell::new(Vec::new()));
    let observations_for_handler = Rc::clone(&observations);
    let mut ui = Ui::new();
    let root = ui.root();
    let input = ui.append(
        root,
        TextInput::new().on_text_changed(move |ui, event| {
            let input = input_id_for_handler
                .get()
                .expect("text input id is installed before text changes");
            observations_for_handler.borrow_mut().push((
                ui.get(input).and_then(|element| element.widget()).is_some(),
                text_input_text(ui, input),
                event.text.clone(),
            ));
            if event.text == "first" {
                assert!(set_text_input_text(ui, input, "second"));
            }
        }),
    );
    input_id.set(Some(input));

    assert!(set_text_input_text(&mut ui, input, "first"));

    assert_eq!(
        observations.borrow().as_slice(),
        [
            (true, Some(String::from("first")), String::from("first")),
            (true, Some(String::from("second")), String::from("second")),
        ]
    );
    assert_eq!(text_input_text(&ui, input).as_deref(), Some("second"));
}

#[test]
fn submit_handler_can_mutate_same_input_before_submit_action() {
    let input_id = Rc::new(Cell::new(None));
    let input_id_for_handler = Rc::clone(&input_id);
    let widget_was_installed = Rc::new(Cell::new(false));
    let widget_was_installed_for_handler = Rc::clone(&widget_was_installed);
    let mut ui = Ui::new();
    let root = ui.root();
    let input = ui.append(
        root,
        TextInput::new()
            .text("send me")
            .on_submit(move |ui, _event| {
                let input = input_id_for_handler
                    .get()
                    .expect("text input id is installed before submission");
                widget_was_installed_for_handler
                    .set(ui.get(input).and_then(|element| element.widget()).is_some());
                assert!(set_text_input_text(ui, input, "handler edit"));
                TextInputSubmitAction::Replace(String::from("submit action"))
            }),
    );
    input_id.set(Some(input));
    ui.set_focus(Some(input));

    let enter = KeyboardEvent::key_down(Key::Named(NamedKey::Enter), Code::Enter);
    assert!(ui.dispatch_key(&enter).handled);

    assert!(widget_was_installed.get());
    assert_eq!(
        text_input_text(&ui, input).as_deref(),
        Some("submit action")
    );
}

#[test]
fn text_input_escape_rejects_edit_session() {
    let rejected = Rc::new(RefCell::new(Vec::new()));
    let seen = rejected.clone();

    let mut ui = Ui::new();
    let root = ui.root();
    let input = ui.append(
        root,
        TextInput::new()
            .text("draft")
            .on_edit_rejected(move |_ui, event| {
                seen.borrow_mut().push(event);
            }),
    );
    ui.set_focus(Some(input));

    let key = KeyboardEvent::key_down(Key::Character(String::from("x")), Code::KeyX);
    assert!(ui.dispatch_key(&key).handled);
    assert_eq!(text_input_text(&ui, input).as_deref(), Some("draftx"));

    let escape = KeyboardEvent::key_down(Key::Named(NamedKey::Escape), Code::Escape);
    assert!(ui.dispatch_key(&escape).handled);

    assert_eq!(text_input_text(&ui, input).as_deref(), Some("draft"));
    assert_eq!(
        rejected.borrow().as_slice(),
        [TextInputEditRejectedEvent {
            input,
            restored_text: String::from("draft"),
            rejected_text: String::from("draftx"),
            reason: TextInputEditRejectReason::Escape,
        }]
    );
}

#[test]
fn text_input_focus_loss_commits_edit_session() {
    let committed = Rc::new(RefCell::new(Vec::new()));
    let seen = committed.clone();

    let mut ui = Ui::new();
    let root = ui.root();
    let input = ui.append(
        root,
        TextInput::new()
            .text("draft")
            .on_edit_committed(move |_ui, event| {
                seen.borrow_mut().push(event);
            }),
    );
    ui.set_focus(Some(input));

    let key = KeyboardEvent::key_down(Key::Character(String::from("x")), Code::KeyX);
    assert!(ui.dispatch_key(&key).handled);
    assert!(ui.set_focus(None));

    assert_eq!(
        committed.borrow().as_slice(),
        [TextInputEditCommittedEvent {
            input,
            previous_text: String::from("draft"),
            text: String::from("draftx"),
            reason: TextInputEditCommitReason::FocusLost,
        }]
    );
}

#[test]
fn text_input_placeholder_shown_tracks_empty_text() {
    let mut ui = Ui::new();
    let root = ui.root();
    let input = ui.append(root, TextInput::new().placeholder("Search"));

    assert!(
        ui.get(input)
            .map(|el| el.pseudos().contains(&PSEUDO_PLACEHOLDER_SHOWN))
            .unwrap_or(false)
    );

    ui.set_focus(Some(input));
    let key = KeyboardEvent::key_down(Key::Character(String::from("a")), Code::KeyA);
    assert!(ui.dispatch_key(&key).handled);
    assert!(
        !ui.get(input)
            .map(|el| el.pseudos().contains(&PSEUDO_PLACEHOLDER_SHOWN))
            .unwrap_or(false)
    );

    let backspace = KeyboardEvent::key_down(Key::Named(NamedKey::Backspace), Code::Backspace);
    assert!(ui.dispatch_key(&backspace).handled);
    assert!(
        ui.get(input)
            .map(|el| el.pseudos().contains(&PSEUDO_PLACEHOLDER_SHOWN))
            .unwrap_or(false)
    );
}

#[test]
fn text_input_select_all_replaces_text() {
    use ui_events::keyboard::Modifiers;

    for modifiers in [Modifiers::CONTROL, Modifiers::META] {
        let mut ui = Ui::new();
        let root = ui.root();
        let input = ui.append(root, TextInput::new().text("hello"));
        ui.set_focus(Some(input));

        let mut select_all = KeyboardEvent::key_down(Key::Character(String::from("a")), Code::KeyA);
        select_all.modifiers = modifiers;
        assert!(ui.dispatch_key(&select_all).handled);

        let replacement = KeyboardEvent::key_down(Key::Character(String::from("x")), Code::KeyX);
        assert!(ui.dispatch_key(&replacement).handled);
        assert_eq!(
            ui.get(input)
                .and_then(|el| el.get_local_value(ui.properties().content))
                .map(String::as_str),
            Some("x")
        );
    }
}

#[test]
fn text_input_shift_arrows_extend_selection_for_replacement() {
    let mut ui = Ui::new();
    let root = ui.root();
    let input = ui.append(root, TextInput::new().text("hello"));
    ui.set_focus(Some(input));

    let mut left = KeyboardEvent::key_down(Key::Named(NamedKey::ArrowLeft), Code::ArrowLeft);
    left.modifiers = ui_events::keyboard::Modifiers::SHIFT;
    assert!(ui.dispatch_key(&left).handled);
    assert!(ui.dispatch_key(&left).handled);

    let replacement = KeyboardEvent::key_down(Key::Character(String::from("y")), Code::KeyY);
    assert!(ui.dispatch_key(&replacement).handled);
    assert_eq!(
        ui.get(input)
            .and_then(|el| el.get_local_value(ui.properties().content))
            .map(String::as_str),
        Some("hely")
    );
}

#[test]
fn text_input_caret_tracks_shaped_text_width() {
    let mut ui = Ui::new();
    let root = ui.root();
    ui.set_layout(root, Layout::flex().logical_size(360.0, 80.0));
    let input = ui.append(root, TextInput::new().text("George of he Jungle"));
    let text = ui.slot(input, SLOT_TEXT_INPUT_TEXT).unwrap();
    let caret = ui.slot(input, SLOT_TEXT_INPUT_CARET).unwrap();

    ui.compute_layout(Size::new(360.0, 80.0));

    let text_bounds = ui.effective_bounds(text);
    let caret_bounds = ui.effective_bounds(caret);
    assert!(
        caret_bounds.x0 > text_bounds.x0 && caret_bounds.x1 <= text_bounds.x1,
        "caret should land at the shaped position inside the text line; text={text_bounds:?}, caret={caret_bounds:?}"
    );
}

#[test]
fn runtime_direction_change_realigns_editor_without_losing_selection_or_focus() {
    let mut ui = Ui::new();
    let root = ui.root();
    ui.set_layout(root, Layout::flex().logical_size(360.0, 80.0));
    let input = ui.append(root, TextInput::new().text("George"));
    let caret = ui.slot(input, SLOT_TEXT_INPUT_CARET).unwrap();
    assert!(ui.set_focus(Some(input)));

    ui.compute_layout(Size::new(360.0, 80.0));
    let ltr_caret = ui.effective_bounds(caret);
    let ltr_update = ui.accesskit_tree_update();
    let selection = accesskit_node_for(&ltr_update, input)
        .text_selection()
        .cloned();

    ui.set_layout_direction(root, LayoutDirection::Rtl);
    ui.compute_layout(Size::new(360.0, 80.0));
    let rtl_caret = ui.effective_bounds(caret);
    let rtl_update = ui.accesskit_tree_update();
    let input_node = accesskit_node_for(&rtl_update, input);
    let text_run = accesskit_node_for_id(&rtl_update, text_input_text_run_node_id(input));

    assert!(rtl_caret.x0 > ltr_caret.x0);
    assert_eq!(ui.focused(), Some(input));
    assert_eq!(input_node.text_selection(), selection.as_ref());
    assert_eq!(
        input_node.text_direction(),
        Some(accesskit::TextDirection::RightToLeft)
    );
    assert_eq!(
        text_run.text_direction(),
        Some(accesskit::TextDirection::RightToLeft)
    );
}

#[test]
fn runtime_paragraph_override_realigns_editor_without_changing_application_flow() {
    let mut ui = Ui::new();
    let root = ui.root();
    ui.set_layout(root, Layout::flex().logical_size(360.0, 80.0));
    let input = ui.append(
        root,
        TextInput::new()
            .text("AR-1082-B")
            .paragraph_direction(ParagraphDirection::Ltr),
    );
    let caret = ui.slot(input, SLOT_TEXT_INPUT_CARET).unwrap();
    assert!(ui.set_focus(Some(input)));

    ui.compute_layout(Size::new(360.0, 80.0));
    let ltr_caret = ui.effective_bounds(caret);
    let ltr_update = ui.accesskit_tree_update();
    let selection = accesskit_node_for(&ltr_update, input)
        .text_selection()
        .cloned();
    assert_eq!(
        accesskit_node_for(&ltr_update, input).text_direction(),
        Some(accesskit::TextDirection::LeftToRight)
    );

    let property = ui.properties().paragraph_direction;
    ui.set_local(input, property, ParagraphDirection::Rtl);
    ui.compute_layout(Size::new(360.0, 80.0));
    let rtl_caret = ui.effective_bounds(caret);
    let rtl_update = ui.accesskit_tree_update();
    let input_node = accesskit_node_for(&rtl_update, input);
    let text_run = accesskit_node_for_id(&rtl_update, text_input_text_run_node_id(input));

    assert!(rtl_caret.x0 > ltr_caret.x0);
    assert_eq!(ui.layout_direction(input), Some(LayoutDirection::Ltr));
    assert_eq!(ui.focused(), Some(input));
    assert_eq!(input_node.text_selection(), selection.as_ref());
    assert_eq!(
        input_node.text_direction(),
        Some(accesskit::TextDirection::RightToLeft)
    );
    assert_eq!(
        text_run.text_direction(),
        Some(accesskit::TextDirection::RightToLeft)
    );

    ui.set_local(input, property, ParagraphDirection::Auto);
    ui.compute_layout(Size::new(360.0, 80.0));
    let auto_update = ui.accesskit_tree_update();
    assert_eq!(
        accesskit_node_for(&auto_update, input).text_direction(),
        Some(accesskit::TextDirection::LeftToRight)
    );
    assert_eq!(
        accesskit_node_for_id(&auto_update, text_input_text_run_node_id(input)).text_direction(),
        Some(accesskit::TextDirection::LeftToRight)
    );
    assert_eq!(ui.focused(), Some(input));
}

#[test]
fn text_input_reports_text_cursor_on_hover() {
    let mut ui = Ui::new();
    let root = ui.root();
    ui.set_layout(root, Layout::flex().logical_size(360.0, 80.0));
    let input = ui.append(root, TextInput::new().text("edit me"));
    ui.compute_layout(Size::new(360.0, 80.0));

    let hover = pointer_move(ui.effective_bounds(input).center(), 1, false);
    assert!(ui.dispatch_pointer_event(&hover).changed());

    assert_eq!(ui.cursor_icon(), Some(CursorIcon::Text));
}

#[test]
fn text_input_status_tracks_focused_editable_input() {
    let mut ui = Ui::new();
    let root = ui.root();
    ui.set_layout(root, Layout::flex().logical_size(360.0, 80.0));
    let input = ui.append(root, TextInput::new().text("edit me"));
    ui.compute_layout(Size::new(360.0, 80.0));

    assert_eq!(ui.text_input_status(), crate::TextInputStatus::INACTIVE);

    ui.set_focus(Some(input));

    let status = ui.text_input_status();
    let caret = ui.slot(input, SLOT_TEXT_INPUT_CARET).unwrap();
    assert!(status.is_active());
    assert_eq!(status.cursor_area, Some(ui.effective_bounds(caret)));

    ui.set_local(input, ui.properties().is_read_only, true);

    assert_eq!(ui.text_input_status(), crate::TextInputStatus::INACTIVE);
}

#[test]
fn text_input_document_snapshot_reports_raw_composition_state() {
    let mut ui = Ui::new();
    let root = ui.root();
    ui.set_layout(root, Layout::flex().logical_size(360.0, 80.0));
    let input = ui.append(root, TextInput::new().text("abef"));
    ui.compute_layout(Size::new(360.0, 80.0));
    ui.set_focus(Some(input));

    assert!(
        ui.dispatch_text_input_event(&TextInputEvent::CompositionUpdate(
            CompositionState::new("cd")
                .with_selection(TextRange::new(1, 2))
                .with_replacement_range(TextTargetRange::utf8_bytes(2, 2)),
        ))
        .handled
    );

    let snapshot = ui
        .text_input_document_snapshot()
        .expect("focused input should expose a text snapshot");
    assert_eq!(snapshot.text, "abcdef");
    assert_eq!(snapshot.composing_range, Some(2..4));
    assert_eq!(snapshot.selection, 3..4);
    assert_eq!(&snapshot.text[snapshot.composing_range.unwrap()], "cd");
    assert!(snapshot.cursor_area.is_some());

    ui.set_local(input, ui.properties().is_read_only, true);

    assert_eq!(ui.text_input_document_snapshot(), None);
}

#[test]
fn text_input_collapses_selection_geometry_after_typing() {
    let mut ui = Ui::new();
    let root = ui.root();
    ui.set_layout(root, Layout::flex().logical_size(360.0, 80.0));
    let input = ui.append(root, TextInput::new().text("hello"));
    let selection = ui.slot(input, SLOT_TEXT_INPUT_SELECTION).unwrap();
    ui.set_focus(Some(input));

    let mut left = KeyboardEvent::key_down(Key::Named(NamedKey::ArrowLeft), Code::ArrowLeft);
    left.modifiers = ui_events::keyboard::Modifiers::SHIFT;
    assert!(ui.dispatch_key(&left).handled);
    ui.compute_layout(Size::new(360.0, 80.0));
    assert!(ui.effective_bounds(selection).width() > 0.0);

    let replacement = KeyboardEvent::key_down(Key::Character(String::from("y")), Code::KeyY);
    assert!(ui.dispatch_key(&replacement).handled);
    ui.compute_layout(Size::new(360.0, 80.0));
    assert_eq!(ui.effective_bounds(selection).width(), 0.0);
}

#[test]
fn read_only_text_input_allows_selection_without_mutating_content() {
    let mut ui = Ui::new();
    let root = ui.root();
    let input = ui.append(root, TextInput::new().text("locked").read_only(true));
    ui.set_focus(Some(input));

    let key = KeyboardEvent::key_down(Key::Character(String::from("x")), Code::KeyX);
    let result = ui.dispatch_key(&key);

    assert!(result.handled);
    assert_eq!(
        ui.get(input)
            .and_then(|el| el.get_local_value(ui.properties().content))
            .map(String::as_str),
        Some("locked")
    );
    assert!(
        ui.get(input)
            .map(|el| el.pseudos().contains(&PSEUDO_READ_ONLY))
            .unwrap_or(false)
    );
}

#[test]
fn direct_is_read_only_write_updates_pseudo_and_behavior() {
    let mut ui = Ui::new();
    let root = ui.root();
    let input = ui.append(root, TextInput::new().text("locked"));
    ui.set_focus(Some(input));

    ui.set_local(input, ui.properties().is_read_only, true);

    assert!(
        ui.get(input)
            .map(|el| el.pseudos().contains(&PSEUDO_READ_ONLY))
            .unwrap_or(false)
    );
    let key = KeyboardEvent::key_down(Key::Character(String::from("x")), Code::KeyX);
    assert!(ui.dispatch_key(&key).handled);
    assert_eq!(
        ui.get(input)
            .and_then(|el| el.get_local_value(ui.properties().content))
            .map(String::as_str),
        Some("locked")
    );

    ui.set_local(input, ui.properties().is_read_only, false);

    assert!(
        !ui.get(input)
            .map(|el| el.pseudos().contains(&PSEUDO_READ_ONLY))
            .unwrap_or(false)
    );
}

#[test]
fn text_input_accessibility_exposes_editable_value_and_placeholder() {
    let mut ui = Ui::new();
    let root = ui.root();
    let input = ui.append(
        root,
        TextInput::new()
            .text("George")
            .placeholder("Character name"),
    );
    ui.compute_layout(Size::new(360.0, 80.0));

    let update = ui.accesskit_tree_update();
    let node = accesskit_node_for(&update, input);

    assert_eq!(node.role(), Role::TextInput);
    assert_eq!(node.value(), Some("George"));
    assert_eq!(node.placeholder(), Some("Character name"));
    assert_eq!(node.label(), None);
    assert!(node.supports_action(Action::ReplaceSelectedText));
    assert!(node.supports_action(Action::SetValue));
    assert!(node.supports_action(Action::SetTextSelection));
    assert!(!node.is_read_only());

    let text_run_id = text_input_text_run_node_id(input);
    assert_eq!(node.children(), &[text_run_id]);
    assert_eq!(
        node.text_selection(),
        Some(&TextSelection {
            anchor: TextPosition {
                node: text_run_id,
                character_index: 6
            },
            focus: TextPosition {
                node: text_run_id,
                character_index: 6
            }
        })
    );

    let text_run = accesskit_node_for_id(&update, text_run_id);
    assert_eq!(text_run.role(), Role::TextRun);
    assert_eq!(text_run.value(), Some("George"));
    assert_eq!(text_run.character_lengths(), &[1, 1, 1, 1, 1, 1]);
}

#[test]
fn text_input_accessibility_uses_one_runtime_language_for_owner_and_text_run() {
    let arabic = Language::parse("ar-SA").unwrap();
    let english = Language::parse("EN-gb").unwrap();
    let french = Language::parse("fr-FR").unwrap();
    let mut ui = Ui::new();
    let root = ui.root();
    let property = ui.properties().text_language;
    ui.set_local(root, property, Some(arabic));
    let input = ui.append(
        root,
        TextInput::new().text("AR-1082-B").text_language(english),
    );
    ui.compute_layout(Size::new(360.0, 80.0));

    let update = ui.accesskit_tree_update();
    assert_eq!(accesskit_node_for(&update, input).language(), Some("en-GB"));
    assert_eq!(
        accesskit_node_for_id(&update, text_input_text_run_node_id(input)).language(),
        Some("en-GB")
    );

    ui.set_local(input, property, Some(french));
    let update = ui.accesskit_tree_update();
    assert_eq!(accesskit_node_for(&update, input).language(), Some("fr-FR"));
    assert_eq!(
        accesskit_node_for_id(&update, text_input_text_run_node_id(input)).language(),
        Some("fr-FR")
    );
    assert!(ui.get(input).is_some());
}

#[test]
fn read_only_text_input_accessibility_rejects_mutating_actions() {
    let mut ui = Ui::new();
    let root = ui.root();
    let input = ui.append(root, TextInput::new().text("locked").read_only(true));
    ui.compute_layout(Size::new(360.0, 80.0));

    let update = ui.accesskit_tree_update();
    let node = accesskit_node_for(&update, input);
    assert_eq!(node.value(), Some("locked"));
    assert!(node.is_read_only());
    assert!(node.supports_action(Action::SetTextSelection));
    assert!(!node.supports_action(Action::ReplaceSelectedText));
    assert!(!node.supports_action(Action::SetValue));

    let handled = ui.handle_accesskit_action(&text_action(input, Action::SetValue, "changed"));

    assert!(!handled);
    assert_eq!(
        ui.get(input)
            .and_then(|el| el.get_local_value(ui.properties().content))
            .map(String::as_str),
        Some("locked")
    );
}

#[test]
fn accesskit_set_value_updates_text_input_content_and_parts() {
    let mut ui = Ui::new();
    let root = ui.root();
    let input = ui.append(root, TextInput::new().text("old"));
    let text = ui.slot(input, SLOT_TEXT_INPUT_TEXT).unwrap();
    ui.compute_layout(Size::new(360.0, 80.0));

    let handled = ui.handle_accesskit_action(&text_action(input, Action::SetValue, "new"));

    assert!(handled);
    assert_eq!(
        ui.get(input)
            .and_then(|el| el.get_local_value(ui.properties().content))
            .map(String::as_str),
        Some("new")
    );
    assert_eq!(
        ui.get(text)
            .and_then(|el| el.get_local_value(ui.properties().text))
            .map(String::as_str),
        Some("new")
    );
}

#[test]
fn set_text_input_text_updates_editor_and_content() {
    let mut ui = Ui::new();
    let root = ui.root();
    let input = ui.append(root, TextInput::new().text("draft"));
    let text = ui.slot(input, SLOT_TEXT_INPUT_TEXT).unwrap();

    assert_eq!(text_input_text(&ui, input).as_deref(), Some("draft"));
    assert!(set_text_input_text(&mut ui, input, "sent"));
    assert_eq!(text_input_text(&ui, input).as_deref(), Some("sent"));
    assert_eq!(
        ui.get(text)
            .and_then(|el| el.get_local_value(ui.properties().text))
            .map(String::as_str),
        Some("sent")
    );
    assert!(!set_text_input_text(&mut ui, input, "sent"));
}

#[test]
fn accesskit_replace_selected_text_uses_plain_editor_selection() {
    let mut ui = Ui::new();
    let root = ui.root();
    let input = ui.append(root, TextInput::new().text("old"));
    ui.set_focus(Some(input));

    let mut select_all = KeyboardEvent::key_down(Key::Character(String::from("a")), Code::KeyA);
    select_all.modifiers = ui_events::keyboard::Modifiers::CONTROL;
    assert!(ui.dispatch_key(&select_all).handled);

    let handled =
        ui.handle_accesskit_action(&text_action(input, Action::ReplaceSelectedText, "new"));

    assert!(handled);
    assert_eq!(
        ui.get(input)
            .and_then(|el| el.get_local_value(ui.properties().content))
            .map(String::as_str),
        Some("new")
    );
}

#[test]
fn accesskit_set_text_selection_updates_plain_editor_selection() {
    let mut ui = Ui::new();
    let root = ui.root();
    let input = ui.append(root, TextInput::new().text("old"));
    ui.compute_layout(Size::new(360.0, 80.0));

    let selection = TextSelection {
        anchor: TextPosition {
            node: text_input_text_run_node_id(input),
            character_index: 1,
        },
        focus: TextPosition {
            node: text_input_text_run_node_id(input),
            character_index: 3,
        },
    };
    let selected = ui.handle_accesskit_action(&selection_action(input, selection));
    let replaced =
        ui.handle_accesskit_action(&text_action(input, Action::ReplaceSelectedText, "X"));

    assert!(selected);
    assert!(replaced);
    assert_eq!(
        ui.get(input)
            .and_then(|el| el.get_local_value(ui.properties().content))
            .map(String::as_str),
        Some("oX")
    );
}

#[test]
fn text_input_drag_extends_selection_and_ignores_trailing_click() {
    let mut ui = Ui::new();
    let root = ui.root();
    ui.set_layout(root, Layout::flex().logical_size(360.0, 80.0));
    let input = ui.append(root, TextInput::new().text("drag selection"));
    let selection = ui.slot(input, SLOT_TEXT_INPUT_SELECTION).unwrap();
    ui.compute_layout(Size::new(360.0, 80.0));

    let bounds = ui.effective_bounds(input);
    let press = Point::new(bounds.x0 + 16.0, bounds.center().y);
    let drag = Point::new(bounds.x0 + 96.0, bounds.center().y);
    assert!(ui.dispatch_pointer_event(&pointer_down(press, 1)).changed());
    assert!(
        ui.dispatch_pointer_event(&pointer_move(drag, 2, true))
            .changed()
    );
    assert!(ui.dispatch_pointer_event(&pointer_up(drag, 3)).changed());
    ui.compute_layout(Size::new(360.0, 80.0));

    assert!(ui.effective_bounds(selection).width() > 0.0);
}

fn text_action(input: ElementId, action: Action, value: &str) -> ActionRequest {
    ActionRequest {
        action,
        target_tree: TreeId::ROOT,
        target_node: accesskit_node_id(input),
        data: Some(ActionData::Value(String::from(value).into_boxed_str())),
    }
}

fn selection_action(input: ElementId, selection: TextSelection) -> ActionRequest {
    ActionRequest {
        action: Action::SetTextSelection,
        target_tree: TreeId::ROOT,
        target_node: accesskit_node_id(input),
        data: Some(ActionData::SetTextSelection(selection)),
    }
}

fn text_part_text(ui: &Ui, input: ElementId) -> Option<String> {
    let text = ui.slot(input, SLOT_TEXT_INPUT_TEXT)?;
    ui.get(text)
        .and_then(|el| el.get_local_value(ui.properties().text))
        .cloned()
}

fn text_input_raw_compose_range(ui: &mut Ui, input: ElementId) -> Option<core::ops::Range<usize>> {
    let mut range = None;
    ui.with_widget_mut(input, |widget, _ui| {
        let Some(widget) = widget.downcast_mut::<TextInputWidget>() else {
            return;
        };
        range = widget.edit.editor.raw_compose().clone();
    });
    range
}

fn text_input_raw_selection_range(ui: &mut Ui, input: ElementId) -> core::ops::Range<usize> {
    let mut range = 0..0;
    ui.with_widget_mut(input, |widget, _ui| {
        let Some(widget) = widget.downcast_mut::<TextInputWidget>() else {
            return;
        };
        range = widget.edit.editor.raw_selection().text_range();
    });
    range
}

fn accesskit_node_for(update: &TreeUpdate, element: ElementId) -> &Node {
    accesskit_node_for_id(update, accesskit_node_id(element))
}

fn accesskit_node_for_id(update: &TreeUpdate, node_id: NodeId) -> &Node {
    update
        .nodes
        .iter()
        .find(|(id, _)| *id == node_id)
        .map(|(_, node)| node)
        .expect("node should exist")
}

#[test]
fn cancelled_preedit_restores_the_replaced_selection_before_commit() {
    let mut ui = Ui::new();
    let input = ui.append(ui.root(), TextInput::new().text("a🙂b"));
    ui.set_focus(Some(input));
    assert!(
        ui.dispatch_text_input_event(&TextInputEvent::SetSelection(
            TextTargetRange::utf16_code_units(1, 3)
        ))
        .handled
    );
    let preedit = TextInputEvent::CompositionUpdate(
        CompositionState::new("ni").with_replacement_range(TextTargetRange::utf16_code_units(1, 3)),
    );
    assert!(ui.dispatch_text_input_event(&preedit).handled);
    assert!(
        ui.dispatch_text_input_event(&TextInputEvent::composition("nih"))
            .handled
    );
    assert!(
        ui.dispatch_text_input_event(&TextInputEvent::CompositionEnd)
            .handled
    );
    let document = ui.text_input_document_snapshot().unwrap();
    assert_eq!(document.text, "a🙂b");
    assert_eq!(document.selection, 1..5);
    assert!(
        ui.dispatch_text_input_event(&TextInputEvent::insert("你"))
            .handled
    );
    assert_eq!(text_input_text(&ui, input).as_deref(), Some("a你b"));
}

#[test]
fn malformed_native_ranges_leave_the_editor_untouched() {
    let mut ui = Ui::new();
    let input = ui.append(ui.root(), TextInput::new().text("a🙂b"));
    ui.set_focus(Some(input));
    let selection = ui.text_input_document_snapshot().unwrap().selection;
    // Model malformed input at the host boundary. The checked builder
    // rejects these ranges before they reach the editor.
    let mut split = CompositionState::new("é");
    split.selection = Some(TextRange::new(1, 1));
    let mut beyond = CompositionState::new("x");
    beyond.selection = Some(TextRange::new(0, 7));
    for event in [
        TextInputEvent::replace("x", TextTargetRange::utf16_code_units(1, 2)),
        TextInputEvent::CompositionUpdate(
            CompositionState::new("x").with_replacement_range(TextTargetRange::utf8_bytes(2, 4)),
        ),
        TextInputEvent::CompositionUpdate(split),
        TextInputEvent::CompositionUpdate(beyond),
    ] {
        assert!(!ui.dispatch_text_input_event(&event).handled);
        let after = ui.text_input_document_snapshot().unwrap();
        assert_eq!(after.text, "a🙂b");
        assert_eq!(after.selection, selection);
        assert_eq!(after.composing_range, None);
    }
}

#[test]
fn clearing_a_marked_document_range_preserves_the_original_text() {
    let mut ui = Ui::new();
    let input = ui.append(ui.root(), TextInput::new().text("prefix"));
    ui.set_focus(Some(input));
    assert!(
        ui.dispatch_text_input_event(&TextInputEvent::SetComposingRegion(
            TextTargetRange::utf8_bytes(2, 5)
        ))
        .handled
    );
    ui.set_focus(None);
    assert_eq!(text_part_text(&ui, input).as_deref(), Some("prefix"));
    assert_eq!(text_input_text(&ui, input).as_deref(), Some("prefix"));
}

#[test]
fn accesskit_selection_and_value_follow_visible_preedit_without_committing_it() {
    let mut ui = Ui::new();
    let input = ui.append(ui.root(), TextInput::new().text("abc"));
    ui.set_focus(Some(input));
    let preedit = CompositionState::new("🌱え")
        .with_selection(TextRange::new(4, 7))
        .with_replacement_range(TextTargetRange::utf8_bytes(1, 2));
    assert!(
        ui.dispatch_text_input_event(&TextInputEvent::CompositionUpdate(preedit))
            .handled
    );
    let update = ui.accesskit_tree_update();
    let owner = accesskit_node_for(&update, input);
    let run = accesskit_node_for_id(&update, text_input_text_run_node_id(input));
    assert_eq!(run.value(), Some("a🌱えc"));
    assert_eq!(owner.value(), run.value());
    let selection = owner.text_selection().unwrap();
    assert_eq!(selection.anchor.character_index, 2);
    assert_eq!(selection.focus.character_index, 3);
    assert_eq!(text_input_text(&ui, input).as_deref(), Some("abc"));
    assert!(
        ui.dispatch_text_input_event(&TextInputEvent::CompositionEnd)
            .handled
    );
    let update = ui.accesskit_tree_update();
    assert_eq!(accesskit_node_for(&update, input).value(), Some("abc"));
}

#[test]
fn replacing_preedit_from_accesskit_leaves_no_stale_marked_range() {
    let mut ui = Ui::new();
    let input = ui.append(ui.root(), TextInput::new().text("abc"));
    ui.set_focus(Some(input));
    let preedit = CompositionState::new("🌱え")
        .with_selection(TextRange::new(0, 7))
        .with_replacement_range(TextTargetRange::utf8_bytes(1, 2));
    assert!(
        ui.dispatch_text_input_event(&TextInputEvent::CompositionUpdate(preedit))
            .handled
    );
    assert!(ui.handle_accesskit_action(&text_action(input, Action::ReplaceSelectedText, "X")));
    let doc = ui.text_input_document_snapshot().unwrap();
    assert_eq!(doc.text, "aXc");
    assert_eq!(doc.composing_range, None);
    assert_eq!(text_input_text(&ui, input).as_deref(), Some("aXc"));
}

#[test]
fn unresolved_replacement_does_not_append_to_the_end_of_an_unshaped_document() {
    let mut ui = Ui::with_text_resources(&crate::TextResources::empty());
    let input = ui.append(ui.root(), TextInput::new().text("🌲ab"));
    ui.set_focus(Some(input));
    let range = TextTargetRange::utf8_bytes(4, 5);
    for event in [
        TextInputEvent::CompositionUpdate(CompositionState::new("x").with_replacement_range(range)),
        TextInputEvent::replace("x", range),
    ] {
        assert!(!ui.dispatch_text_input_event(&event).handled);
        let doc = ui.text_input_document_snapshot().unwrap();
        assert_eq!(doc.text, "🌲ab");
        assert!(doc.composing_range.is_none());
    }
}

#[test]
fn cancellation_restores_a_backward_selection_including_its_active_end() {
    let mut ui = Ui::new();
    let input = ui.append(ui.root(), TextInput::new().text("x🌲yz"));
    ui.set_focus(Some(input));
    let select = TextInputEvent::SetSelection(TextTargetRange::utf16_code_units(3, 1));
    assert!(ui.dispatch_text_input_event(&select).handled);
    for event in [
        TextInputEvent::composition("ni"),
        TextInputEvent::composition("に"),
        TextInputEvent::CompositionEnd,
    ] {
        assert!(ui.dispatch_text_input_event(&event).handled);
    }
    let update = ui.accesskit_tree_update();
    let selection = accesskit_node_for(&update, input).text_selection().unwrap();
    assert_eq!(
        (
            selection.anchor.character_index,
            selection.focus.character_index
        ),
        (2, 1)
    );
    let doc = ui.text_input_document_snapshot().unwrap();
    assert_eq!(doc.text, "x🌲yz");
    assert_eq!(doc.selection, 1..5);
}

#[test]
fn surrounding_delete_is_atomic_for_unicode_boundaries() {
    for (delete, valid) in [
        (TextDeleteSurroundingEvent::utf8_bytes(4, 1), false),
        (TextDeleteSurroundingEvent::utf16_code_units(2, 1), false),
        (TextDeleteSurroundingEvent::utf16_code_units(2, 2), true),
        (TextDeleteSurroundingEvent::unicode_code_points(1, 1), true),
    ] {
        let mut ui = Ui::new();
        let input = ui.append(ui.root(), TextInput::new().text("a🌲z🌱b"));
        ui.set_focus(Some(input));
        assert!(
            ui.dispatch_text_input_event(&TextInputEvent::SetSelection(
                TextTargetRange::utf8_bytes(5, 6)
            ))
            .handled
        );
        assert_eq!(
            ui.dispatch_text_input_event(&TextInputEvent::DeleteSurrounding(delete))
                .handled,
            valid
        );
        let doc = ui.text_input_document_snapshot().unwrap();
        assert_eq!(doc.text, if valid { "azb" } else { "a🌲z🌱b" });
        assert_eq!(doc.selection, if valid { 1..2 } else { 5..6 });
    }
}

#[test]
fn surrounding_delete_preserves_preedit_and_updates_rollback() {
    let mut ui = Ui::new();
    let input = ui.append(ui.root(), TextInput::new().text("a🌲z🌱b"));
    ui.set_focus(Some(input));
    assert!(
        ui.dispatch_text_input_event(&TextInputEvent::SetSelection(TextTargetRange::utf8_bytes(
            5, 6
        )))
        .handled
    );
    let mark = CompositionState::new("ni").with_selection(TextRange::new(1, 1));
    assert!(
        ui.dispatch_text_input_event(&TextInputEvent::CompositionUpdate(mark))
            .handled
    );
    let delete = TextDeleteSurroundingEvent::utf16_code_units(2, 2);
    assert!(
        ui.dispatch_text_input_event(&TextInputEvent::DeleteSurrounding(delete))
            .handled
    );
    let doc = ui.text_input_document_snapshot().unwrap();
    assert_eq!(doc.text, "anib");
    assert_eq!(doc.selection, 2..2);
    assert_eq!(doc.composing_range, Some(1..3));
    assert_eq!(text_input_text(&ui, input).as_deref(), Some("azb"));
    assert!(
        ui.dispatch_text_input_event(&TextInputEvent::CompositionEnd)
            .handled
    );
    let doc = ui.text_input_document_snapshot().unwrap();
    assert_eq!(doc.text, "azb");
    assert_eq!(doc.selection, 1..2);
}

#[test]
fn explicit_preedit_target_does_not_replace_the_original_caret_on_cancel() {
    let mut ui = Ui::new();
    let input = ui.append(ui.root(), TextInput::new().text("a🌱b"));
    ui.set_focus(Some(input));
    let before = ui.text_input_document_snapshot().unwrap().selection;
    let update =
        CompositionState::new("ni").with_replacement_range(TextTargetRange::utf16_code_units(1, 3));
    assert!(
        ui.dispatch_text_input_event(&TextInputEvent::CompositionUpdate(update))
            .handled
    );
    assert!(
        ui.dispatch_text_input_event(&TextInputEvent::CompositionEnd)
            .handled
    );
    let doc = ui.text_input_document_snapshot().unwrap();
    assert_eq!(doc.text, "a🌱b");
    assert_eq!(doc.selection, before);
}

#[test]
fn native_commands_use_editor_selection_and_leave_candidate_navigation_alone() {
    use ui_events::edit::EditCommandEvent as Command;
    let mut ui = Ui::new();
    let input = ui.append(ui.root(), TextInput::new().text("abc"));
    ui.set_focus(Some(input));
    assert!(
        ui.dispatch_edit_command(Command::MoveLeftAndModifySelection)
            .handled
    );
    let selection = ui.text_input_document_snapshot().unwrap();
    assert_eq!(selection.selection, 2..3);
    assert!(selection.selection_reversed);
    assert!(
        ui.dispatch_text_input_event(&TextInputEvent::composition("ni"))
            .handled
    );
    assert!(!ui.dispatch_edit_command(Command::MoveRight).handled);
    assert_eq!(ui.text_input_document_snapshot().unwrap().text, "abni");
    assert!(ui.dispatch_edit_command(Command::CancelOperation).handled);
    assert_eq!(ui.text_input_document_snapshot().unwrap().text, "abc");
    assert!(ui.dispatch_edit_command(Command::DeleteBackward).handled);
    assert_eq!(text_input_text(&ui, input).as_deref(), Some("ab"));
    assert!(ui.dispatch_edit_command(Command::SelectAll).handled);
    assert_eq!(ui.text_input_document_snapshot().unwrap().selection, 0..2);
    set_text_input_read_only(&mut ui, input, true);
    assert!(!ui.dispatch_edit_command(Command::DeleteForward).handled);
    assert_eq!(text_input_text(&ui, input).as_deref(), Some("ab"));
}

#[test]
fn paragraph_alignment_moves_painted_glyphs_with_the_caret() {
    use imaging::record::{Command, Draw, Scene};

    let mut ui = Ui::new();
    let root = ui.root();
    ui.set_layout(root, Layout::flex().logical_size(360.0, 80.0));
    let input = ui.append(root, TextInput::new().text("George"));
    let caret = ui.slot(input, SLOT_TEXT_INPUT_CARET).unwrap();
    assert!(ui.set_focus(Some(input)));

    let mut positions = |direction| {
        ui.set_local(input, ui.properties().paragraph_direction, direction);
        ui.compute_layout(Size::new(360.0, 80.0));
        let mut scene = Scene::new();
        ui.paint(&mut scene);
        let glyph_x = scene
            .commands()
            .iter()
            .find_map(|command| {
                let Command::Draw(id) = command else {
                    return None;
                };
                let Draw::GlyphRun(run) = scene.draw_op(*id) else {
                    return None;
                };
                let glyph = run.glyphs.first()?;
                let origin = Point::new(f64::from(glyph.x), f64::from(glyph.y));
                Some((run.transform * origin).x)
            })
            .expect("input should paint text");
        (glyph_x, ui.effective_bounds(caret).x0)
    };

    let (ltr_text, ltr_caret) = positions(ParagraphDirection::Ltr);
    let (rtl_text, rtl_caret) = positions(ParagraphDirection::Rtl);
    assert!(rtl_caret > ltr_caret);
    // Caret bounds are rounded to logical pixels.
    assert!(((rtl_text - ltr_text) - (rtl_caret - ltr_caret)).abs() <= 1.0);
}

#[test]
fn automatic_direction_and_accessible_bounds_follow_the_editor() {
    let mut ui = Ui::new();
    let input = ui.append(
        ui.root(),
        TextInput::new()
            .text("مرحبا")
            .paragraph_direction(ParagraphDirection::Auto),
    );
    assert!(ui.set_focus(Some(input)));
    let part = ui.slot(input, SLOT_TEXT_INPUT_TEXT).unwrap();
    let caret = ui.slot(input, SLOT_TEXT_INPUT_CARET).unwrap();
    for (text, direction) in [
        ("مرحبا", accesskit::TextDirection::RightToLeft),
        ("hello", accesskit::TextDirection::LeftToRight),
    ] {
        set_text_input_text(&mut ui, input, text);
        ui.compute_layout(Size::new(360., 80.));
        let update = ui.accesskit_tree_update();
        let run = accesskit_node_for_id(&update, text_input_text_run_node_id(input));
        let bounds = run.bounds().unwrap();
        let field = ui.effective_bounds(part);
        let cursor = ui.effective_bounds(caret);
        assert_eq!(run.text_direction(), Some(direction));
        assert_eq!(
            accesskit_node_for(&update, input).text_direction(),
            Some(direction)
        );
        assert!(bounds.x1 > bounds.x0 && bounds.x1 - bounds.x0 < field.width() * 0.75);
        if direction == accesskit::TextDirection::RightToLeft {
            assert!((bounds.x1 - field.x1).abs() <= 1.);
            assert!((bounds.x0 - cursor.x0).abs() <= 1.);
        } else {
            assert!((bounds.x0 - field.x0).abs() <= 1.);
            assert!((bounds.x1 - cursor.x0).abs() <= 1.);
        }
    }
}

#[test]
fn preedit_without_a_cursor_keeps_the_ime_anchor_but_hides_the_caret() {
    let mut ui = Ui::new();
    let input = ui.append(ui.root(), TextInput::new().text("before"));
    assert!(ui.set_focus(Some(input)));
    let size = Size::new(360.0, 80.0);
    ui.compute_layout(size);
    let original = ui.text_input_status().cursor_area.unwrap();
    let mark = CompositionState::new("ni");
    assert!(
        ui.dispatch_text_input_event(&TextInputEvent::CompositionUpdate(mark.clone()))
            .handled
    );
    ui.compute_layout(size);
    let doc = ui.text_input_document_snapshot().unwrap();
    assert_eq!(doc.composing_range, Some(6..8));
    let anchor = doc.cursor_area.unwrap();
    assert_eq!(anchor.width(), 0.0);
    assert!(anchor.height() > 0.0);
    assert_eq!(anchor.x0, original.x0);
    let tree = ui.accesskit_tree_update();
    let node = accesskit_node_for(&tree, input);
    assert_eq!(node.value(), Some("beforeni"));
    assert!(node.text_selection().is_none());

    assert!(
        ui.dispatch_text_input_event(&TextInputEvent::CompositionUpdate(
            mark.with_selection(TextRange::new(2, 2))
        ))
        .handled
    );
    ui.compute_layout(size);
    let visible = ui.text_input_status().cursor_area.unwrap();
    assert!(visible.width() > 0.0 && visible.x0 > original.x0);
    let tree = ui.accesskit_tree_update();
    let selection = accesskit_node_for(&tree, input).text_selection().unwrap();
    assert_eq!(selection.focus.character_index, 8);
}

#[test]
fn accesskit_selection_round_trips_parley_clusters_in_both_directions() {
    let mut ui = Ui::new();
    let input = ui.append(ui.root(), TextInput::new().text("ae\u{301}b"));
    assert!(ui.set_focus(Some(input)));
    ui.compute_layout(Size::new(360., 80.));
    let node = text_input_text_run_node_id(input);
    let tree = ui.accesskit_tree_update();
    let run = accesskit_node_for_id(&tree, node);
    assert_eq!(run.character_lengths(), &[1, 3, 1]);
    let positions = run.character_positions().unwrap();
    let widths = run.character_widths().unwrap();
    assert_eq!(positions, &[0.0, widths[0], widths[0] + widths[1]]);
    assert_eq!(widths.len(), 3);
    let bounds = run.bounds().unwrap();
    assert!((f64::from(widths.iter().sum::<f32>()) - (bounds.x1 - bounds.x0)).abs() < 0.01);

    let pos = |character_index| TextPosition {
        node,
        character_index,
    };
    for (anchor, focus) in [(2, 1), (1, 2)] {
        let selection = TextSelection {
            anchor: pos(anchor),
            focus: pos(focus),
        };
        assert!(ui.handle_accesskit_action(&selection_action(input, selection)));
        let doc = ui.text_input_document_snapshot().unwrap();
        assert_eq!(doc.selection, 1..4);
        assert_eq!(doc.selection_reversed, anchor > focus);
        let tree = ui.accesskit_tree_update();
        assert_eq!(
            accesskit_node_for(&tree, input).text_selection(),
            Some(&selection)
        );
    }
    assert!(!ui.handle_accesskit_action(&selection_action(
        input,
        TextSelection {
            anchor: pos(1),
            focus: pos(4)
        }
    )));
    assert!(ui.handle_accesskit_action(&text_action(input, Action::ReplaceSelectedText, "X")));
    assert_eq!(text_input_text(&ui, input).as_deref(), Some("aXb"));
}

#[test]
fn accesskit_keeps_logical_order_across_direction_changes() {
    let mut ui = Ui::new();
    let input = ui.append(ui.root(), TextInput::new().text("aאב12ג"));
    ui.compute_layout(Size::new(360., 80.));
    let tree = ui.accesskit_tree_update();
    let run = accesskit_node_for_id(&tree, text_input_text_run_node_id(input));
    assert_eq!(run.character_lengths(), &[1, 2, 2, 1, 1, 2]);
    assert!(run.character_positions().is_none());
    assert!(run.character_widths().is_none());
}

#[test]
fn accesskit_rejects_unshaped_selection_without_redirecting_it() {
    let mut ui = Ui::with_text_resources(&crate::TextResources::empty());
    let input = ui.append(ui.root(), TextInput::new().text("🌲ab"));
    assert!(ui.set_focus(Some(input)));
    ui.compute_layout(Size::new(360., 80.));
    let tree = ui.accesskit_tree_update();
    let node = text_input_text_run_node_id(input);
    let run = accesskit_node_for_id(&tree, node);
    assert_eq!(run.character_lengths(), &[4, 1, 1]);
    assert!(run.character_positions().is_none());
    let original = ui.text_input_document_snapshot().unwrap().selection;
    let selection = TextSelection {
        anchor: TextPosition {
            node,
            character_index: 1,
        },
        focus: TextPosition {
            node,
            character_index: 2,
        },
    };
    assert!(!ui.handle_accesskit_action(&selection_action(input, selection)));
    assert_eq!(
        ui.text_input_document_snapshot().unwrap().selection,
        original
    );
}

#[test]
fn replacing_text_restores_a_caret_hidden_by_preedit() {
    let mut ui = Ui::new();
    let input = ui.append(ui.root(), TextInput::new().text("before"));
    assert!(ui.set_focus(Some(input)));
    let size = Size::new(360., 80.);
    ui.compute_layout(size);
    assert!(
        ui.dispatch_text_input_event(&TextInputEvent::CompositionUpdate(CompositionState::new(
            "ni"
        ),))
            .handled
    );
    assert!(set_text_input_text(&mut ui, input, "after"));
    ui.compute_layout(size);
    let doc = ui.text_input_document_snapshot().unwrap();
    assert_eq!(doc.text, "after");
    assert_eq!(doc.composing_range, None);
    assert_eq!(doc.selection, 5..5);
    assert!(doc.cursor_area.unwrap().width() > 0.);
    let tree = ui.accesskit_tree_update();
    let selection = accesskit_node_for(&tree, input).text_selection().unwrap();
    assert_eq!(selection.focus.character_index, 5);
}

#[test]
fn word_shortcuts_and_native_commands_use_the_same_parley_boundaries() {
    use ui_events::edit::EditCommandEvent as Command;
    use ui_events::keyboard::Modifiers;

    let word = if cfg!(target_vendor = "apple") {
        Modifiers::ALT
    } else {
        Modifiers::CONTROL
    };
    for native in [false, true] {
        let mut ui = Ui::new();
        let changes = Rc::new(RefCell::new(Vec::new()));
        let seen = changes.clone();
        let input = ui.append(
            ui.root(),
            TextInput::new()
                .text("one two three")
                .on_text_changed(move |_, event| seen.borrow_mut().push(event)),
        );
        assert!(ui.set_focus(Some(input)));
        let send = |ui: &mut Ui, named, code, modifiers, command| {
            if native {
                assert!(ui.dispatch_edit_command(command).handled);
            } else {
                let mut key = KeyboardEvent::key_down(Key::Named(named), code);
                key.modifiers = modifiers;
                assert!(ui.dispatch_key(&key).handled);
            }
        };
        send(
            &mut ui,
            NamedKey::ArrowLeft,
            Code::ArrowLeft,
            word,
            Command::MoveWordLeft,
        );
        assert_eq!(ui.text_input_document_snapshot().unwrap().selection, 8..8);
        send(
            &mut ui,
            NamedKey::ArrowLeft,
            Code::ArrowLeft,
            word | Modifiers::SHIFT,
            Command::MoveWordLeftAndModifySelection,
        );
        let doc = ui.text_input_document_snapshot().unwrap();
        assert_eq!(doc.selection, 4..8);
        assert!(doc.selection_reversed);
        send(
            &mut ui,
            NamedKey::ArrowRight,
            Code::ArrowRight,
            word | Modifiers::SHIFT,
            Command::MoveWordRightAndModifySelection,
        );
        // Moving right stops at the end of "two", before the space.
        assert_eq!(ui.text_input_document_snapshot().unwrap().selection, 7..8);
        send(
            &mut ui,
            NamedKey::ArrowRight,
            Code::ArrowRight,
            Modifiers::empty(),
            Command::MoveRight,
        );
        assert_eq!(ui.text_input_document_snapshot().unwrap().selection, 8..8);
        assert!(changes.borrow().is_empty());
        send(
            &mut ui,
            NamedKey::Backspace,
            Code::Backspace,
            word,
            Command::DeleteWordBackward,
        );
        assert_eq!(changes.borrow().len(), 1);
        assert_eq!(changes.borrow()[0].previous_text, "one two three");
        assert_eq!(changes.borrow()[0].text, "one three");
        assert_eq!(
            changes.borrow()[0].source,
            if native {
                TextInputTextChangeSource::TextInput
            } else {
                TextInputTextChangeSource::Keyboard
            }
        );
    }
}

#[test]
fn click_count_and_shift_select_through_parley() {
    use ui_events::{keyboard::Modifiers, pointer::PointerEvent};

    let mut ui = Ui::new();
    let input = ui.append(ui.root(), TextInput::new().text("first second"));
    ui.compute_layout(Size::new(360., 80.));
    let bounds = ui.effective_bounds(ui.slot(input, SLOT_TEXT_INPUT_TEXT).unwrap());
    let first = Point::new(bounds.x0 + 1., bounds.center().y);
    let end = Point::new(bounds.x1 - 2., first.y);
    let click = |ui: &mut Ui, point, count| {
        let mut down = pointer_down(point, 1);
        let PointerEvent::Down(press) = &mut down else {
            unreachable!()
        };
        press.state.count = count;
        ui.dispatch_pointer_event(&down);
        // An adapter may only report the click count on down.
        ui.dispatch_pointer_event(&pointer_up(point, 2));
    };
    click(&mut ui, first, 2);
    assert_eq!(ui.text_input_document_snapshot().unwrap().selection, 0..5);
    click(&mut ui, first, 3);
    assert_eq!(ui.text_input_document_snapshot().unwrap().selection, 0..12);
    click(&mut ui, end, 1);
    assert_eq!(ui.text_input_document_snapshot().unwrap().selection, 12..12);
    assert!(
        ui.synthesize_click_with_modifiers(input, first, Modifiers::SHIFT)
            .handled
    );
    let doc = ui.text_input_document_snapshot().unwrap();
    assert_eq!(doc.selection, 0..12);
    assert!(doc.selection_reversed);
}

#[test]
fn drag_released_outside_does_not_swallow_the_next_click() {
    let mut ui = Ui::new();
    let input = ui.append(ui.root(), TextInput::new().text("first second"));
    ui.compute_layout(Size::new(360., 80.));
    let bounds = ui.effective_bounds(ui.slot(input, SLOT_TEXT_INPUT_TEXT).unwrap());
    let first = Point::new(bounds.x0 + 1., bounds.center().y);
    let outside = Point::new(450., first.y);
    ui.dispatch_pointer_event(&pointer_down(first, 1));
    ui.dispatch_pointer_event(&pointer_move(outside, 2, true));
    ui.dispatch_pointer_event(&pointer_up(outside, 3));
    assert_eq!(ui.text_input_document_snapshot().unwrap().selection, 0..12);
    ui.dispatch_pointer_event(&pointer_down(first, 4));
    ui.dispatch_pointer_event(&pointer_up(first, 5));
    assert_eq!(ui.text_input_document_snapshot().unwrap().selection, 0..0);
}

#[test]
fn word_drag_extends_by_whole_words_from_the_initial_press() {
    use ui_events::pointer::PointerEvent;
    let mut ui = Ui::new();
    let input = ui.append(ui.root(), TextInput::new().text("one two three"));
    assert!(ui.set_focus(Some(input)));
    let size = Size::new(360., 80.);
    ui.compute_layout(size);
    let point_at = |ui: &mut Ui, byte| {
        assert!(
            ui.dispatch_text_input_event(&TextInputEvent::set_selection(
                TextTargetRange::utf8_bytes(byte, byte)
            ))
            .handled
        );
        ui.compute_layout(size);
        ui.text_input_status().cursor_area.unwrap().center()
    };
    let start = point_at(&mut ui, 1);
    let middle = point_at(&mut ui, 5);
    let end = point_at(&mut ui, 10);
    let mut down = pointer_down(start, 1);
    let PointerEvent::Down(press) = &mut down else {
        unreachable!()
    };
    press.state.count = 2;
    ui.dispatch_pointer_event(&down);
    ui.dispatch_pointer_event(&pointer_move(middle, 2, true));
    assert_eq!(ui.text_input_document_snapshot().unwrap().selection, 0..7);
    ui.dispatch_pointer_event(&pointer_move(end, 3, true));
    ui.dispatch_pointer_event(&pointer_up(end, 4));
    assert_eq!(ui.text_input_document_snapshot().unwrap().selection, 0..13);
}

#[test]
fn overflowing_line_follows_the_active_end_in_both_directions() {
    use ui_events::edit::EditCommandEvent as Command;
    for text in ["abcdefghijklmno".repeat(4), "אבגדהוזחט".repeat(6)] {
        let mut ui = Ui::new();
        let input = ui.append(
            ui.root(),
            TextInput::new()
                .width(100.)
                .text(text.clone())
                .paragraph_direction(ParagraphDirection::Auto),
        );
        let part = ui.slot(input, SLOT_TEXT_INPUT_TEXT).unwrap();
        let size = Size::new(640., 80.);
        ui.compute_layout(size);
        assert!(ui.set_focus(Some(input)));
        let check = |ui: &mut Ui| {
            ui.compute_layout(size);
            ui.refresh_presentation_surfaces();
            let field = ui.effective_bounds(input);
            let cursor = ui.text_input_status().cursor_area.unwrap();
            assert!(
                cursor.x0 >= field.x0 + 11. && cursor.x1 <= field.x1 - 9.,
                "{cursor:?} outside {field:?}"
            );
            let update = ui.accesskit_tree_update();
            let run = accesskit_node_for_id(&update, text_input_text_run_node_id(input));
            let bounds = run.bounds().unwrap();
            assert!(bounds.x1 - bounds.x0 > field.width());
            assert!(
                (bounds.x0 - cursor.x0)
                    .abs()
                    .min((bounds.x1 - cursor.x0).abs())
                    <= 1.
            );
            (bounds.x0, cursor)
        };
        let (end, cursor) = check(&mut ui);
        assert!(
            ui.dispatch_edit_command(Command::MoveToBeginningOfDocumentAndModifySelection)
                .handled
        );
        let (start, _) = check(&mut ui);
        assert!((end - start).abs() > 100.);
        let doc = ui.text_input_document_snapshot().unwrap();
        assert_eq!(doc.selection, 0..text.len());
        assert!(doc.selection_reversed);
        assert!(
            ui.dispatch_edit_command(Command::MoveToEndOfDocument)
                .handled
        );
        assert_eq!(check(&mut ui).0, end);
        assert!(
            ui.synthesize_click(input, cursor.origin() + kurbo::Vec2::new(0., 4.))
                .handled
        );
        assert_eq!(
            ui.text_input_document_snapshot().unwrap().selection,
            text.len()..text.len()
        );
        assert!(set_text_input_text(&mut ui, input, "fit"));
        ui.compute_layout(size);
        assert_eq!(ui.content_offset(part), kurbo::Vec2::ZERO);
        assert_eq!(
            ui.effective_bounds(part).x0,
            ui.effective_bounds(input).x0 + 12.
        );
    }
}

#[test]
fn horizontal_scroll_consumes_only_available_travel_and_typing_reveals_the_caret() {
    use ui_events::ScrollDelta::LineDelta;
    let mut ui = Ui::new();
    let input = ui.append(
        ui.root(),
        TextInput::new().width(100.).text("1234567890".repeat(8)),
    );
    let part = ui.slot(input, SLOT_TEXT_INPUT_TEXT).unwrap();
    let size = Size::new(360., 80.);
    assert!(ui.set_focus(Some(input)));
    ui.compute_layout(size);
    let start = ui.content_offset(part).x;
    assert!(start < -100.);
    assert!(
        !ui.synthesize_scroll(part, Point::ZERO, LineDelta(0., 1.))
            .handled
    );
    assert_eq!(ui.content_offset(part).x, start);
    assert!(
        !ui.synthesize_scroll(part, Point::ZERO, LineDelta(-1., 0.))
            .handled
    );
    assert!(
        ui.synthesize_scroll(part, Point::ZERO, LineDelta(1., 0.))
            .handled
    );
    ui.compute_layout(size);
    assert!(ui.content_offset(part).x > start);
    assert!(
        !ui.synthesize_scroll(part, Point::ZERO, LineDelta(100., 0.))
            .handled
    );
    ui.compute_layout(size);
    assert_eq!(ui.content_offset(part).x, 0.);
    assert_eq!(ui.text_input_document_snapshot().unwrap().selection, 80..80);
    assert!(
        ui.dispatch_text_input_event(&TextInputEvent::insert("!"))
            .handled
    );
    ui.compute_layout(size);
    assert!(ui.content_offset(part).x < start);
    assert!(ui.text_input_status().cursor_area.unwrap().x1 <= ui.effective_bounds(input).x1);
}

#[test]
fn resize_and_preedit_keep_the_ime_anchor_inside_the_field() {
    use crate::layouts::LayoutSize;
    // Leave room for the full line across platform font choices.
    let wide = 640.;
    let mut ui = Ui::new();
    let input = ui.append(
        ui.root(),
        TextInput::new().width(wide).text("word ".repeat(7)),
    );
    let part = ui.slot(input, SLOT_TEXT_INPUT_TEXT).unwrap();
    let size = Size::new(wide, 80.);
    assert!(ui.set_focus(Some(input)));
    ui.compute_layout(size);
    assert_eq!(ui.content_offset(part).x, 0.);
    ui.set_layout_size(input, LayoutSize::logical(80., 40.));
    ui.compute_layout(size);
    let before = ui.text_input_status().cursor_area.unwrap();
    assert!(before.x1 < ui.effective_bounds(input).x1);
    let mark = CompositionState::new("nihao").with_selection(TextRange::new(5, 5));
    assert!(
        ui.dispatch_text_input_event(&TextInputEvent::CompositionUpdate(mark))
            .handled
    );
    ui.compute_layout(size);
    let marked = ui.text_input_document_snapshot().unwrap();
    assert_eq!(marked.composing_range, Some(35..40));
    assert!((marked.cursor_area.unwrap().x0 - before.x0).abs() <= 1.);
    assert!(
        ui.dispatch_text_input_event(&TextInputEvent::CompositionEnd)
            .handled
    );
    ui.compute_layout(size);
    assert_eq!(ui.text_input_status().cursor_area.unwrap(), before);
    // Shrink past the usual pair of twelve-pixel insets.
    ui.set_layout_size(input, LayoutSize::logical(12., 40.));
    ui.compute_layout(size);
    assert!(ui.text_input_status().cursor_area.unwrap().x1 <= ui.effective_bounds(input).x1);
    ui.set_layout_size(input, LayoutSize::logical(wide, 40.));
    ui.compute_layout(size);
    assert_eq!(ui.content_offset(part).x, 0.);
}

#[test]
fn document_geometry_follows_scrolled_text_in_both_directions() {
    for text in ["abcdef".repeat(10), "אבגדהו".repeat(10)] {
        let mut ui = Ui::new();
        let input = ui.append(
            ui.root(),
            TextInput::new()
                .width(100.)
                .text(text.clone())
                .paragraph_direction(ParagraphDirection::Auto),
        );
        ui.set_focus(Some(input));
        let size = Size::new(360., 80.);
        ui.compute_layout(size);
        let end = text.len();
        let first_end = text.chars().next().unwrap().len_utf8();
        let last = text.char_indices().next_back().unwrap().0;
        let (_, rect) = ui.text_input_first_rect(last..end).unwrap();
        assert_eq!(ui.text_input_offset_at_point(rect.center()), Some(last));
        let (_, clipped) = ui.text_input_first_rect(0..first_end).unwrap();
        assert_eq!(ui.text_input_offset_at_point(clipped.center()), None);
        let (_, caret) = ui.text_input_first_rect(end..end).unwrap();
        assert_eq!(Some(caret), ui.text_input_status().cursor_area);
        assert!((rect.x0 - caret.x0).abs().min((rect.x1 - caret.x0).abs()) <= 1.);
        assert!(
            ui.dispatch_text_input_event(&TextInputEvent::set_selection(
                TextTargetRange::utf8_bytes(0, 0)
            ))
            .handled
        );
        ui.compute_layout(size);
        let (_, first) = ui.text_input_first_rect(0..first_end).unwrap();
        assert_eq!(ui.text_input_offset_at_point(first.center()), Some(0));
        assert_eq!(ui.text_input_document_snapshot().unwrap().selection, 0..0);
    }
}

#[test]
fn document_geometry_reports_only_contiguous_complete_clusters() {
    let mut ui = Ui::new();
    let input = ui.append(ui.root(), TextInput::new().text("abe\u{301}אבc"));
    ui.set_focus(Some(input));
    ui.compute_layout(Size::new(360., 80.));
    let (bytes, latin) = ui.text_input_first_rect(0..7).unwrap();
    assert_eq!(bytes, 0..5);
    assert_eq!(ui.text_input_first_rect(0..3).unwrap().0, 0..2);
    assert!(ui.text_input_first_rect(2..3).is_none());
    assert!(ui.text_input_first_rect(3..5).is_none());
    assert!(ui.text_input_first_rect(3..3).is_none());
    assert!(ui.text_input_first_rect(0..4).is_none());
    assert!(ui.text_input_first_rect(11..11).is_none());
    let (_, mark) = ui.text_input_first_rect(2..5).unwrap();
    assert_eq!(ui.text_input_offset_at_point(mark.center()), Some(2));
    assert_eq!(ui.text_input_first_rect(2..2).unwrap().1.x0, mark.x0);
    assert!((latin.x1 - mark.x1).abs() < 0.01);
    let (bytes, rtl) = ui.text_input_first_rect(5..10).unwrap();
    assert_eq!(bytes, 5..9);
    let (_, aleph) = ui.text_input_first_rect(5..7).unwrap();
    assert!((rtl.x1 - aleph.x1).abs() < 0.01);
    assert_eq!(ui.text_input_offset_at_point(aleph.center()), Some(5));
}

#[test]
fn document_geometry_uses_preedit_and_rejects_padding_and_placeholder() {
    let mut ui = Ui::new();
    let input = ui.append(ui.root(), TextInput::new().placeholder("Search"));
    ui.set_focus(Some(input));
    let size = Size::new(360., 80.);
    ui.compute_layout(size);
    let mark = CompositionState::new("ni");
    assert!(
        ui.dispatch_text_input_event(&TextInputEvent::CompositionUpdate(mark))
            .handled
    );
    ui.compute_layout(size);
    let (_, rect) = ui.text_input_first_rect(0..1).unwrap();
    let field = ui.effective_bounds(input);
    assert_eq!(ui.text_input_offset_at_point(rect.center()), Some(0));
    assert_eq!(
        ui.text_input_offset_at_point(Point::new(rect.center().x, field.y0)),
        None
    );
    assert_eq!(
        ui.text_input_offset_at_point(Point::new(field.x1 - 1., rect.center().y)),
        None
    );
    assert!(
        ui.dispatch_text_input_event(&TextInputEvent::CompositionEnd)
            .handled
    );
    ui.compute_layout(size);
    assert_eq!(ui.text_input_offset_at_point(rect.center()), None);
    assert!(ui.text_input_first_rect(0..1).is_none());
    assert!(ui.text_input_first_rect(0..0).is_some());
    set_text_input_read_only(&mut ui, input, true);
    assert!(ui.text_input_first_rect(0..0).is_none());
}

#[test]
fn separate_character_input_preserves_keys_and_inserts_only_committed_text() {
    use ui_events::keyboard::{KeyState, Modifiers};
    let mut ui = Ui::new();
    let input = ui.append(ui.root(), TextInput::new());
    ui.set_focus(Some(input));
    ui.set_key_text_fallback(false);
    let keys = Rc::new(Cell::new(0));
    let seen = keys.clone();
    ui.events(input).key(move |_, event| {
        if matches!(&event.key.key, Key::Character(s) if s == "e") {
            seen.set(seen.get() + 1);
        }
    });
    let mut key = KeyboardEvent::key_down(Key::Character("e".into()), Code::KeyE);
    let _ = ui.dispatch_key(&key);
    key.state = KeyState::Up;
    let _ = ui.dispatch_key(&key);
    assert_eq!(keys.get(), 2);
    assert!(
        ui.dispatch_text_input_event(&TextInputEvent::insert("é"))
            .handled
    );
    assert_eq!(ui.text_input_document_snapshot().unwrap().text, "é");

    let mut select_all = KeyboardEvent::key_down(Key::Character("a".into()), Code::KeyA);
    select_all.modifiers = Modifiers::CONTROL;
    assert!(ui.dispatch_key(&select_all).handled);
    assert_eq!(ui.text_input_document_snapshot().unwrap().selection, 0..2);
    let delete = KeyboardEvent::key_down(Key::Named(NamedKey::Backspace), Code::Backspace);
    assert!(ui.dispatch_key(&delete).handled);
    assert_eq!(ui.text_input_document_snapshot().unwrap().text, "");
}

#[test]
fn focus_transfer_accepts_the_visible_preedit_once_in_the_original_field() {
    let changes = Rc::new(RefCell::new(Vec::new()));
    let commits = Rc::new(RefCell::new(Vec::new()));
    let changed = changes.clone();
    let committed = commits.clone();
    let mut ui = Ui::new();
    let first = ui.append(
        ui.root(),
        TextInput::new()
            .text("a🙂b")
            .on_text_changed(move |_, event| changed.borrow_mut().push(event))
            .on_edit_committed(move |_, event| committed.borrow_mut().push(event)),
    );
    let second = ui.append(ui.root(), TextInput::new().text("other"));
    ui.set_focus(Some(first));
    let update = TextInputEvent::CompositionUpdate(
        CompositionState::new("未").with_replacement_range(TextTargetRange::utf16_code_units(1, 3)),
    );
    assert!(ui.dispatch_text_input_event(&update).handled);
    assert!(changes.borrow().is_empty());
    assert!(ui.set_pointer_focus(Some(second)));
    assert_eq!(text_input_text(&ui, first).as_deref(), Some("a未b"));
    assert_eq!(text_part_text(&ui, first).as_deref(), Some("a未b"));
    assert_eq!(ui.text_input_document_snapshot().unwrap().text, "other");
    ui.set_focus(Some(first));
    assert!(
        ui.text_input_document_snapshot()
            .unwrap()
            .composing_range
            .is_none()
    );
    ui.set_focus(Some(second));
    assert_eq!(
        changes.borrow().as_slice(),
        [TextInputTextChangedEvent {
            input: first,
            previous_text: String::from("a🙂b"),
            text: String::from("a未b"),
            source: TextInputTextChangeSource::TextInput
        }]
    );
    assert_eq!(
        commits.borrow().as_slice(),
        [TextInputEditCommittedEvent {
            input: first,
            previous_text: String::from("a🙂b"),
            text: String::from("a未b"),
            reason: TextInputEditCommitReason::FocusLost
        }]
    );
}

#[test]
fn explicit_cancellation_before_focus_transfer_does_not_commit() {
    let mut ui = Ui::new();
    let first = ui.append(ui.root(), TextInput::new().text("original"));
    let second = ui.append(ui.root(), TextInput::new());
    ui.set_focus(Some(first));
    assert!(
        ui.dispatch_text_input_event(&TextInputEvent::composition("ni"))
            .handled
    );
    assert!(
        ui.dispatch_text_input_event(&TextInputEvent::CompositionEnd)
            .handled
    );
    ui.set_focus(Some(second));
    assert_eq!(text_input_text(&ui, first).as_deref(), Some("original"));
    assert_eq!(ui.text_input_document_snapshot().unwrap().text, "");
}

#[test]
fn submission_retry_keeps_the_original_escape_restore_point() {
    let mut ui = Ui::new();
    let input = ui.append(
        ui.root(),
        TextInput::new().text("440").on_submit(|_, event| {
            if event.text().parse::<u32>().is_ok() {
                TextInputSubmitAction::Keep
            } else {
                TextInputSubmitAction::Retry
            }
        }),
    );
    ui.set_focus(Some(input));
    let enter = KeyboardEvent::key_down(Key::Named(NamedKey::Enter), Code::Enter);
    let escape = KeyboardEvent::key_down(Key::Named(NamedKey::Escape), Code::Escape);
    assert!(
        ui.dispatch_text_input_event(&TextInputEvent::insert("0"))
            .handled
    );
    assert!(ui.dispatch_key(&enter).handled);
    assert!(
        ui.dispatch_text_input_event(&TextInputEvent::insert("x"))
            .handled
    );
    assert!(ui.dispatch_key(&enter).handled);
    assert_eq!(text_input_text(&ui, input).as_deref(), Some("4400x"));
    assert!(
        ui.dispatch_text_input_event(&TextInputEvent::insert("y"))
            .handled
    );
    assert_eq!(text_input_text(&ui, input).as_deref(), Some("4400xy"));
    assert!(
        ui.dispatch_text_input_event(&TextInputEvent::action(TextInputAction::Newline))
            .handled
    );
    assert_eq!(ui.focused(), Some(input));
    assert!(ui.dispatch_key(&escape).handled);
    assert_eq!(text_input_text(&ui, input).as_deref(), Some("4400"));
}
