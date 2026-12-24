// Copyright 2026 the Overstory Authors
// SPDX-License-Identifier: Apache-2.0 OR MIT

use super::*;

#[test]
fn scroll_view_clip_applies_to_child_surfaces() {
    use imaging::record::Command;

    let mut ui = Ui::new();
    let root = ui.root();
    ui.set_layout(root, Layout::column(0.0).logical_size(120.0, 80.0));
    let scroll = ui.append(root, crate::ScrollView::new().size(80.0, 32.0));
    let child = ui.insert_child(scroll);
    ui.set_layout(
        child,
        Layout::new().logical_size(80.0, 64.0).flex_shrink(0.0),
    );
    ui.set_local(
        child,
        ui.properties().surface.background,
        Some(Brush::Solid(Color::from_rgba8(0x00, 0x00, 0xff, 0xff))),
    );

    ui.compute_layout(Size::new(120.0, 80.0));
    let mut output = Scene::new();
    ui.paint(&mut output);

    let scroll_layer = ui.composition.layer_for(scroll).unwrap();
    let child_layer = ui.composition.layer_for(child).unwrap();
    assert!(ui.composition_layers().clip(scroll_layer).is_some());
    assert!(ui.composition_layers().content(child_layer).is_some());
    assert!(
        output
            .commands()
            .iter()
            .any(|command| matches!(command, Command::PushClip(_)))
    );
}

#[test]
fn press_marks_templated_control_not_inner_part() {
    // Pressing on a templated control's part (Button's label
    // `Text`) should put `:pressed` on the Button itself, not
    // on the label. Without this, the cascade rule keyed on
    // `TYPE_BUTTON:pressed` never matches and the button shows
    // no press feedback. Use `press_visual_target` directly so
    // the test doesn't depend on layout + hit-test plumbing.
    use crate::{Button, Text};

    let mut ui = Ui::new();
    let root = ui.root();
    let button = ui.append(root, Button::new("Click me"));
    let label = ui
        .part(button, crate::controls::button::PART_BUTTON_LABEL)
        .unwrap();
    let retained_label = ui.append(
        ui.slot(button, crate::controls::button::SLOT_BUTTON_CONTENT)
            .expect("button template should expose content slot"),
        Text::new("Retained"),
    );

    assert_eq!(ui.press_visual_target(label), button);
    assert_eq!(ui.press_visual_target(retained_label), button);
    assert_eq!(ui.press_visual_target(button), button);
    assert_eq!(ui.press_visual_target(root), root);
}

#[test]
fn disabled_button_carries_state_and_ignores_builder_click() {
    use alloc::rc::Rc;
    use core::cell::Cell;

    use crate::Button;

    let mut ui = Ui::new();
    let root = ui.root();
    let fired = Rc::new(Cell::new(false));
    let fired_for_handler = Rc::clone(&fired);
    let button = ui.append(
        root,
        Button::new("No")
            .disabled()
            .on_activate(move |_ui, _event| fired_for_handler.set(true)),
    );

    assert!(!ui.is_enabled(button));
    assert!(ui.get(button).unwrap().pseudos().contains(&PSEUDO_DISABLED));

    ui.synthesize_click(button, Point::ZERO);
    assert!(
        !fired.get(),
        "disabled button click handler should not fire"
    );

    assert!(!ui.set_focus(Some(button)));
    assert_eq!(ui.focused(), None, "disabled button should reject focus");
}

#[test]
fn set_enabled_false_clears_focus_and_pressed_state() {
    use crate::Button;

    let mut ui = Ui::new();
    let root = ui.root();
    let button = ui.append(root, Button::new("Run"));

    assert!(ui.set_focus(Some(button)));
    ui.set_press_target(Some(button));
    ui.set_pointer_capture(Some(button));
    ui.set_enabled(button, false);

    assert!(!ui.is_enabled(button));
    assert_eq!(ui.focused(), None);
    assert_eq!(ui.events.press_target(), None);
    assert_eq!(ui.pointer_capture(), None);
    let pseudos = ui.get(button).unwrap().pseudos();
    assert!(pseudos.contains(&PSEUDO_DISABLED));
    assert!(!pseudos.contains(&PSEUDO_FOCUSED));
    assert!(!pseudos.contains(&PSEUDO_FOCUS_VISIBLE));
    assert!(!pseudos.contains(&PSEUDO_PRESSED));

    ui.set_enabled(button, true);
    assert!(ui.is_enabled(button));
    assert!(
        ui.is_focusable(button),
        "re-enabling should restore the stored focusable preference"
    );
    assert!(ui.set_focus(Some(button)));
}

#[test]
fn disabled_container_owns_effective_enabled_state_for_its_subtree() {
    use crate::{Button, Panel};

    let mut ui = Ui::new();
    let root = ui.root();
    let container = ui.append(root, Panel::new().disabled());
    let inherited = ui.append(container, Button::new("Inherited"));
    let direct = ui.append(container, Button::new("Direct").disabled());
    let label = ui
        .part(inherited, crate::controls::button::PART_BUTTON_LABEL)
        .unwrap();

    for id in [container, inherited, direct, label] {
        assert!(!ui.is_enabled(id));
        assert!(ui.get(id).unwrap().pseudos().contains(&PSEUDO_DISABLED));
    }

    // A direct true is only the descendant's preference. It cannot override
    // the disabled retained ancestor.
    ui.set_enabled(inherited, true);
    assert!(!ui.is_enabled(inherited));
    assert!(!ui.is_enabled(label));

    ui.set_enabled(container, true);

    assert!(ui.is_enabled(container));
    assert!(ui.is_enabled(inherited));
    assert!(ui.is_enabled(label));
    assert!(
        !ui.get(inherited)
            .unwrap()
            .pseudos()
            .contains(&PSEUDO_DISABLED)
    );
    assert!(!ui.get(label).unwrap().pseudos().contains(&PSEUDO_DISABLED));
    assert!(
        !ui.is_enabled(direct),
        "a directly disabled child must stay disabled when its ancestor is enabled"
    );
}

#[test]
fn styled_enabled_preference_uses_the_same_subtree_projection() {
    use crate::{Button, Panel, controls::button::TYPE_BUTTON};

    const DISABLED_CONTAINER: ClassId = ClassId(91);
    const DISABLED_CONTROL: ClassId = ClassId(92);

    let mut ui = Ui::new();
    let root = ui.root();
    let container = ui.append(root, Panel::new().class(DISABLED_CONTAINER));
    let button = ui.append(container, Button::new("Styled"));
    let direct = ui.append(
        root,
        Button::new("Direct")
            .focusable(false)
            .class(DISABLED_CONTROL),
    );
    assert_eq!(
        ui.get(direct)
            .unwrap()
            .get_local_value(ui.properties().is_enabled),
        None,
        "a control's default enabled state should not occupy local precedence"
    );

    let disabled = StyleBuilder::new()
        .set(ui.properties().is_enabled, false)
        .build();
    let cascade = StyleCascadeBuilder::new()
        .push_rule(
            StyleOrigin::Sheet,
            SelectorBuilder::new(
                SelectorStep::type_tag(TYPE_GENERIC).with_class(DISABLED_CONTAINER),
            )
            .build(),
            disabled.clone(),
        )
        .push_rule(
            StyleOrigin::Sheet,
            SelectorBuilder::new(SelectorStep::type_tag(TYPE_BUTTON).with_class(DISABLED_CONTROL))
                .build(),
            disabled,
        )
        .build();
    ui.set_cascade(cascade);

    assert!(!ui.is_enabled(container));
    assert!(!ui.is_enabled(button));
    assert!(!ui.is_enabled(direct));
    assert!(
        ui.get(container)
            .unwrap()
            .pseudos()
            .contains(&PSEUDO_DISABLED)
    );
    assert!(ui.get(button).unwrap().pseudos().contains(&PSEUDO_DISABLED));
    assert!(!ui.is_focusable(button));

    ui.set_cascade(StyleCascadeBuilder::new().build());

    assert!(ui.is_enabled(container));
    assert!(ui.is_enabled(button));
    assert!(ui.is_enabled(direct));
    assert!(ui.is_focusable(button));
    assert!(
        !ui.is_focusable(direct),
        "focusability should not author an enabled override"
    );
}

#[test]
fn disabling_ancestor_retires_descendant_interaction_state() {
    use crate::{Button, Panel};

    let mut ui = Ui::new();
    let root = ui.root();
    ui.set_layout(root, Layout::flex().logical_size(200.0, 80.0));
    let container = ui.append(root, Panel::new());
    let button = ui.append(container, Button::new("Run"));
    ui.compute_layout(Size::new(200.0, 80.0));

    let center = ui.effective_bounds(button).center();
    assert!(
        ui.dispatch_pointer_event(&pointer_down(center, 1))
            .changed()
    );
    assert_eq!(ui.focused(), Some(button));
    assert!(ui.hovered().is_some());
    assert!(ui.pointer_capture().is_some());
    assert_eq!(ui.events.press_target(), Some(button));

    ui.set_enabled(container, false);

    assert_eq!(ui.focused(), None);
    assert_eq!(ui.hovered(), None);
    assert_eq!(ui.pointer_capture(), None);
    assert_eq!(ui.events.press_target(), None);
    assert!(!ui.is_focusable(button));
    assert!(!ui.get(button).unwrap().pseudos().contains(&PSEUDO_PRESSED));

    ui.set_enabled(container, true);
    assert!(ui.is_focusable(button));
}

#[test]
fn focus_navigation_skips_disabled_subtree_and_restores_it_in_place() {
    use crate::{Button, Panel};

    let mut ui = Ui::new();
    let root = ui.root();
    ui.set_layout(root, Layout::flex().logical_size(300.0, 50.0));
    let before = ui.append(root, Button::new("Before"));
    let container = ui.append(root, Panel::new().disabled());
    let nested = ui.append(container, Button::new("Nested"));
    let after = ui.append(root, Button::new("After"));
    ui.compute_layout(Size::new(300.0, 50.0));

    assert!(ui.set_focus(Some(before)));
    assert_eq!(ui.focus_navigate(Navigation::Next), Some(after));

    ui.set_enabled(container, true);
    assert!(ui.set_focus(Some(before)));
    assert_eq!(ui.focus_navigate(Navigation::Next), Some(nested));
}

#[test]
fn ancestor_visibility_controls_focus_eligibility_and_restores_preference() {
    let mut ui = Ui::new();
    let root = ui.root();
    let container = ui.insert_child(root);
    let button = ui.append(container, crate::Button::new("Run"));
    assert!(ui.set_focus(Some(button)));

    ui.set_visibility(container, crate::Visibility::Hidden);

    assert_eq!(ui.focused(), None);
    assert!(!ui.is_focusable(button));
    assert!(!ui.set_focus(Some(button)));

    ui.set_visibility(container, crate::Visibility::Visible);

    assert!(ui.is_focusable(button));
    assert!(ui.set_focus(Some(button)));
}

#[test]
fn collapsed_subtree_clears_every_active_interaction_target() {
    use crate::Button;

    let mut ui = Ui::new();
    let root = ui.root();
    ui.set_layout(root, Layout::flex().logical_size(200.0, 80.0));
    let container = ui.insert_child(root);
    let button = ui.append(container, Button::new("Run"));
    ui.compute_layout(Size::new(200.0, 80.0));

    let center = ui.effective_bounds(button).center();
    assert!(
        ui.dispatch_pointer_event(&pointer_down(center, 1))
            .changed()
    );
    assert_eq!(ui.focused(), Some(button));
    assert!(ui.hovered().is_some());
    assert!(ui.pointer_capture().is_some());
    assert_eq!(ui.events.press_target(), Some(button));

    ui.set_visibility(container, crate::Visibility::Collapsed);

    assert_eq!(ui.focused(), None);
    assert_eq!(ui.hovered(), None);
    assert_eq!(ui.pointer_capture(), None);
    assert_eq!(ui.events.press_target(), None);
    assert!(!ui.get(button).unwrap().pseudos().contains(&PSEUDO_PRESSED));
}

#[test]
fn collapsed_focused_subtree_cannot_receive_later_keyboard_input() {
    use alloc::rc::Rc;
    use core::cell::Cell;
    use ui_events::keyboard::{Code, Key, KeyboardEvent};

    let mut ui = Ui::new();
    let root = ui.root();
    let container = ui.insert_child(root);
    let input = ui.insert_child(container);
    ui.set_focusable(input, true);

    let received = Rc::new(Cell::new(0_u32));
    let received_for_handler = Rc::clone(&received);
    ui.events(input).key(move |_ui, _event| {
        received_for_handler.set(received_for_handler.get() + 1);
    });
    assert!(ui.set_focus(Some(input)));

    ui.set_visibility(container, crate::Visibility::Collapsed);
    let result = ui.dispatch_key(&KeyboardEvent::key_down(
        Key::Character(String::from("x")),
        Code::KeyX,
    ));

    assert_eq!(ui.focused(), None);
    assert!(!result.handled);
    assert_eq!(received.get(), 0);
}

#[test]
fn disabled_control_drops_hover_from_its_template_part() {
    use crate::Button;

    let mut ui = Ui::new();
    let root = ui.root();
    ui.set_layout(root, Layout::flex().logical_size(200.0, 80.0));
    let button = ui.append(root, Button::new("Run"));
    ui.compute_layout(Size::new(200.0, 80.0));

    let center = ui.effective_bounds(button).center();
    assert!(
        ui.dispatch_pointer_event(&pointer_move(center, 1, false))
            .changed()
    );
    assert!(ui.hovered().is_some());

    ui.set_enabled(button, false);

    assert_eq!(ui.hovered(), None);
}

#[test]
fn collapsed_element_rejects_explicit_pointer_capture() {
    let mut ui = Ui::new();
    let root = ui.root();
    let child = ui.insert_child(root);

    ui.set_visibility(child, crate::Visibility::Collapsed);

    assert!(!ui.capture_pointer(child));
    assert_eq!(ui.pointer_capture(), None);
}

#[test]
fn direct_is_checked_write_updates_checked_pseudo() {
    use crate::CheckBox;

    let mut ui = Ui::new();
    let root = ui.root();
    let checkbox = ui.append(root, CheckBox::new("Enabled"));

    ui.set_local(checkbox, ui.properties().is_checked, true);

    assert!(
        ui.get(checkbox)
            .unwrap()
            .pseudos()
            .contains(&PSEUDO_CHECKED)
    );
}

#[test]
fn direct_is_enabled_write_clears_focus_and_pressed_state() {
    use crate::Button;

    let mut ui = Ui::new();
    let root = ui.root();
    let button = ui.append(root, Button::new("Run"));

    assert!(ui.set_focus(Some(button)));
    ui.set_press_target(Some(button));
    ui.set_pointer_capture(Some(button));
    ui.set_local(button, ui.properties().is_enabled, false);

    assert!(!ui.is_enabled(button));
    assert_eq!(ui.focused(), None);
    assert_eq!(ui.events.press_target(), None);
    assert_eq!(ui.pointer_capture(), None);
    let pseudos = ui.get(button).unwrap().pseudos();
    assert!(pseudos.contains(&PSEUDO_DISABLED));
    assert!(!pseudos.contains(&PSEUDO_FOCUSED));
    assert!(!pseudos.contains(&PSEUDO_FOCUS_VISIBLE));
    assert!(!pseudos.contains(&PSEUDO_PRESSED));
}

#[test]
fn disabled_toggle_and_slider_share_control_state_policy() {
    use alloc::rc::Rc;
    use core::cell::Cell;

    use crate::{Slider, ToggleSwitch};

    let mut ui = Ui::new();
    let root = ui.root();

    let toggle = ui.append(root, ToggleSwitch::new().disabled());
    assert!(!ui.is_enabled(toggle));
    assert!(!ui.is_focusable(toggle));
    assert!(ui.get(toggle).unwrap().pseudos().contains(&PSEUDO_DISABLED));
    ui.synthesize_click(toggle, Point::ZERO);
    let checked = ui
        .get(toggle)
        .and_then(|el| el.get_local_value(ui.properties().is_checked).copied())
        .unwrap_or(false);
    assert!(!checked, "disabled toggle should ignore user activation");

    let fired = Rc::new(Cell::new(false));
    let fired_for_handler = Rc::clone(&fired);
    let slider = ui.append(root, Slider::new().disabled());
    ui.events(slider)
        .click(move |_ui, _event| fired_for_handler.set(true));
    assert!(!ui.is_enabled(slider));
    assert!(!ui.is_focusable(slider));
    assert!(ui.get(slider).unwrap().pseudos().contains(&PSEUDO_DISABLED));
    ui.synthesize_click(slider, Point::ZERO);
    assert!(
        !fired.get(),
        "disabled slider should suppress click dispatch"
    );
}

#[test]
fn pointer_leave_clears_hover() {
    // Move events require constructing a PointerUpdate with platform
    // position types; we exercise that end-to-end via the demo. Here we
    // verify the dispatch shape: a Leave event clears whatever was
    // currently hovered.

    let mut ui = Ui::new();
    let root = ui.root();
    // Manually mark something hovered (this is what dispatch_pointer_event
    // does internally via add_pseudo on a Move).
    ui.add_pseudo(root, PSEUDO_HOVER);
    // Match the internal state. (Phase 1d's dispatch is the only writer
    // of `hovered` in real code, so this is a deliberate test-only nudge.)
    // We test the Leave path which clears via the public API.
    // Even if hovered is None (we never set it via dispatch), Leave
    // should be a no-op rather than panic.
    let _ = ui.dispatch_pointer_event(&pointer_leave());
    assert_eq!(ui.hovered(), None);
}

#[test]
fn add_class_restyles_subtree() {
    let mut ui = Ui::new();
    let root = ui.root();
    ui.add_class(root, ClassId(1));
    // `add_class` restyles synchronously — the class is on the
    // element afterward and any cascade-driven channel changes
    // are already marked via `restyle_subtree`. With an empty
    // cascade (this test's case) no channels move.
    assert!(ui.get(root).unwrap().classes().contains(&ClassId(1)));
}

#[test]
fn add_and_remove_class_by_name_use_style_vocabulary() {
    let mut ui = Ui::new();
    let root = ui.root();

    ui.add_class(root, ".runtime-class");
    let class = ui
        .style_vocabulary()
        .class_id_by_name(".runtime-class")
        .expect("adding by name should intern the class");
    assert!(ui.get(root).unwrap().classes().contains(&class));

    ui.remove_class(root, ".runtime-class");
    assert!(!ui.get(root).unwrap().classes().contains(&class));
    ui.remove_class(root, ".not-registered");
    assert_eq!(
        ui.style_vocabulary().class_id_by_name(".not-registered"),
        None,
        "removing an unknown name should not intern it",
    );
}

#[test]
fn text_builder_attaches_classes() {
    let mut ui = Ui::new();
    let root = ui.root();
    let text = ui.append(root, crate::Text::new("Styled").class(ClassId(42)));

    assert!(ui.get(text).unwrap().classes().contains(&ClassId(42)));
}

#[test]
fn text_builder_resolves_named_classes() {
    let mut ui = Ui::new();
    let root = ui.root();
    let text = ui.append(root, crate::Text::new("Styled").class(".named-label"));

    let class = ui
        .style_vocabulary()
        .class_id_by_name(".named-label")
        .expect("appending a named class should intern it");
    assert!(ui.get(text).unwrap().classes().contains(&class));
}

#[test]
fn element_spec_ext_applies_shared_settings() {
    use crate::ElementSpecExt;

    let mut ui = Ui::new();
    let root = ui.root();
    let button = ui.append(
        root,
        crate::Button::new("Run")
            .class(ClassId(77))
            .layout(Layout::new().logical_size(80.0, 30.0))
            .disabled(),
    );

    assert!(ui.get(button).unwrap().classes().contains(&ClassId(77)));
    assert!(!ui.is_enabled(button));
    assert!(!ui.is_focusable(button));
    assert_eq!(
        ui.effective_layout(button),
        Layout::new()
            .container(crate::layouts::LayoutContainer::row())
            .logical_size(80.0, 30.0)
            .align_center()
            .justify_center()
    );
    assert_eq!(
        ui.resolve_value_for(
            ui.get(button).unwrap(),
            ui.properties().surface.padding_widths.top
        ),
        18.0
    );
    assert_eq!(
        ui.resolve_value_for(
            ui.get(button).unwrap(),
            ui.properties().surface.padding_widths.left
        ),
        32.0
    );
}

#[test]
fn inspection_snapshot_reports_effective_property_summaries() {
    use crate::inspection::{
        ElementPropertyInspectionGroup, ElementPropertyInspectionOrigin,
        ElementPropertyInspectionValue,
    };
    use crate::{Language, SurfaceSpecExt};

    let mut ui = Ui::new();
    let root = ui.root();
    ui.set_layout_direction(root, crate::LayoutDirection::Rtl);
    let background = Color::from_rgba8(0x20, 0x40, 0x80, 0xff);
    let language = Language::parse("AR-arab-sa").unwrap();
    let panel = ui.append(
        root,
        crate::Panel::new()
            .background(Some(background.into()))
            .padding_xy(12.0, 6.0)
            .font_size(18.0)
            .text_language(language)
            .layout(Layout::row(8.0).logical_size(120.0, 64.0))
            .opacity(0.75),
    );

    let snapshot = ui.inspection_snapshot();
    let row = snapshot
        .elements
        .iter()
        .find(|row| row.id == panel)
        .expect("configured panel should be inspectable");

    assert!(
        row.properties.iter().any(|property| {
            property.name == "LayoutDirection"
                && property.group == ElementPropertyInspectionGroup::Layout
                && property.origin == ElementPropertyInspectionOrigin::Inherited
                && property.value == ElementPropertyInspectionValue::Token(String::from("rtl"))
        }),
        "snapshot should expose inherited application direction and provenance"
    );
    assert!(
        row.properties.iter().any(|property| {
            property.name == "ParagraphDirection"
                && property.group == ElementPropertyInspectionGroup::Text
                && matches!(
                    &property.value,
                    ElementPropertyInspectionValue::Record { summary, .. }
                        if summary == "match-layout → rtl"
                )
        }),
        "snapshot should expose both paragraph policy and its resolved direction"
    );
    assert!(
        row.properties.iter().any(|property| {
            property.name == "Background"
                && property.group == ElementPropertyInspectionGroup::Appearance
                && property.value == ElementPropertyInspectionValue::Color(background)
        }),
        "snapshot should expose effective appearance properties"
    );
    assert!(
        row.properties.iter().any(|property| {
            property.name == "Padding left"
                && property.group == ElementPropertyInspectionGroup::Box
                && property.value == ElementPropertyInspectionValue::Number(12.0)
        }),
        "snapshot should expose box model properties separately from appearance"
    );
    assert!(
        row.properties.iter().any(|property| {
            property.name == "FontSize"
                && property.group == ElementPropertyInspectionGroup::Text
                && property.value == ElementPropertyInspectionValue::Number(18.0)
        }),
        "snapshot should expose effective text properties"
    );
    assert!(
        row.properties.iter().any(|property| {
            property.name == "TextLanguage"
                && property.group == ElementPropertyInspectionGroup::Text
                && property.value
                    == ElementPropertyInspectionValue::Token(String::from("ar-Arab-SA"))
        }),
        "snapshot should expose the canonical content-language tag"
    );
    assert!(
        row.properties.iter().any(|property| {
            property.name == "Opacity"
                && property.group == ElementPropertyInspectionGroup::Motion
                && property.value == ElementPropertyInspectionValue::Number(0.75)
        }),
        "snapshot should expose effective motion properties"
    );
    assert!(
        row.properties.iter().any(|property| {
            property.name == "LayoutContainer"
                && property.group == ElementPropertyInspectionGroup::Layout
                && matches!(
                    &property.value,
                    ElementPropertyInspectionValue::Record { summary, fields }
                        if summary == "display flex, direction row"
                            && fields.iter().any(|field| field.name == "Display"
                                && field.value == ElementPropertyInspectionValue::Token(String::from("flex")))
                            && fields.iter().any(|field| field.name == "Direction"
                                && field.value == ElementPropertyInspectionValue::Token(String::from("row")))
                )
        }),
        "snapshot should expose readable container layout properties"
    );
    assert!(
        row.properties.iter().any(|property| {
            property.name == "LayoutSize"
                && property.group == ElementPropertyInspectionGroup::Layout
                && matches!(
                    &property.value,
                    ElementPropertyInspectionValue::Record { summary, fields }
                        if summary == "width 120px, height 64px"
                            && fields.iter().any(|field| field.name == "Width"
                                && field.value == ElementPropertyInspectionValue::Token(String::from("120px")))
                            && fields.iter().any(|field| field.name == "Height"
                                && field.value == ElementPropertyInspectionValue::Token(String::from("64px")))
                )
        }),
        "snapshot should expose readable size layout properties"
    );
    assert!(
        row.properties.iter().any(|property| {
            property.name == "LayoutSpacing"
                && property.group == ElementPropertyInspectionGroup::Layout
                && matches!(
                    &property.value,
                    ElementPropertyInspectionValue::Record { summary, fields }
                        if summary == "gap 8px"
                            && fields.iter().any(|field| field.name == "Gap"
                                && field.value == ElementPropertyInspectionValue::Token(String::from("8px")))
                )
        }),
        "snapshot should expose readable spacing layout properties"
    );
}

#[test]
fn inspection_snapshot_reports_style_vocabulary_names() {
    let mut ui = Ui::new();
    assert_eq!(
        ui.style_vocabulary().resource_name(crate::theme::ACCENT_BG),
        Some("accent.bg")
    );
    let class = ui.class_id(".named-class");
    let pseudo = ui.pseudo_class_id(":named-pseudo");
    let type_tag = ui.type_tag("NamedWidget");
    let resource = ui.resource_key("named.resource");
    let part_tag = ui.part_tag(type_tag, "NamedWidget.Part");

    let snapshot = ui.inspection_snapshot();

    assert_eq!(
        snapshot.style_vocabulary.class_name(class),
        Some(".named-class")
    );
    assert_eq!(
        snapshot.style_vocabulary.pseudo_name(pseudo),
        Some(":named-pseudo")
    );
    assert_eq!(
        snapshot.style_vocabulary.type_name(type_tag),
        Some("NamedWidget")
    );
    assert_eq!(
        snapshot.style_vocabulary.resource_name(resource),
        Some("named.resource")
    );
    assert_eq!(
        snapshot.style_vocabulary.part_name(type_tag, part_tag),
        Some("NamedWidget.Part")
    );
}

#[test]
fn ui_resolves_style_token_sets() {
    struct TestTokens;

    #[derive(Clone, Copy, Debug, Eq, PartialEq)]
    struct TestClasses {
        class: ClassId,
        resource: ResourceKey,
    }

    impl StyleTokenSet for TestTokens {
        type Resolved = TestClasses;

        fn resolve(vocabulary: &mut StyleVocabulary) -> Self::Resolved {
            TestClasses {
                class: vocabulary.class_id(".ui-token"),
                resource: vocabulary.resource_key("ui.token.resource"),
            }
        }
    }

    let mut ui = Ui::new();

    let tokens = ui.style_tokens::<TestTokens>();

    assert_eq!(
        ui.style_vocabulary().class_name(tokens.class),
        Some(".ui-token")
    );
    assert_eq!(
        ui.style_vocabulary().resource_name(tokens.resource),
        Some("ui.token.resource")
    );
    assert_eq!(ui.style_tokens::<TestTokens>(), tokens);
}

#[test]
fn element_spec_ext_applies_initial_local_properties() {
    use crate::SurfaceSpecExt;

    let mut ui = Ui::new();
    let root = ui.root();
    let background = Brush::from(Color::from_rgba8(0x22, 0x33, 0x44, 0xff));
    let foreground = Brush::from(Color::from_rgba8(0xee, 0xdd, 0xcc, 0xff));
    let corner_radius = crate::CornerRadius::circular(6.0);
    let panel = ui.append(
        root,
        crate::Panel::new()
            .background(background.clone())
            .foreground(foreground.clone())
            .border_width(2.0)
            .corner_radius(6.0)
            .padding_xy(14.0, 8.0)
            .opacity(0.5)
            .local(ui.properties().content, String::from("Configured")),
    );
    let element = ui.get(panel).unwrap();

    assert_eq!(
        element.get_local_value(ui.properties().surface.background),
        Some(&Some(background))
    );
    assert_eq!(
        element.get_local_value(ui.properties().foreground),
        Some(&foreground)
    );
    assert_eq!(
        element.get_local_value(ui.properties().surface.border_widths.top),
        Some(&2.0)
    );
    assert_eq!(
        element.get_local_value(ui.properties().surface.border_widths.right),
        Some(&2.0)
    );
    assert_eq!(
        element.get_local_value(ui.properties().surface.border_styles.top),
        Some(&crate::BorderStyle::Solid)
    );
    assert_eq!(
        element.get_local_value(ui.properties().surface.corner_radii.top_left),
        Some(&corner_radius)
    );
    assert_eq!(
        element.get_local_value(ui.properties().surface.corner_radii.bottom_right),
        Some(&corner_radius)
    );
    assert_eq!(
        element.get_local_value(ui.properties().surface.padding_widths.top),
        Some(&8.0)
    );
    assert_eq!(
        element.get_local_value(ui.properties().surface.padding_widths.left),
        Some(&14.0)
    );
    assert_eq!(element.get_local_value(ui.properties().opacity), Some(&0.5));
    assert_eq!(
        element.get_local_value(ui.properties().content),
        Some(&String::from("Configured"))
    );
}

#[test]
fn surface_border_style_shorthand_writes_surface_border_styles() {
    use crate::SurfaceSpecExt;

    let mut ui = Ui::new();
    let root = ui.root();
    let panel = ui.append(
        root,
        crate::Panel::new()
            .border_style(crate::BorderStyle::Dashed)
            .border_width(2.0)
            .border_brush(Brush::from(Color::from_rgba8(0x22, 0x33, 0x44, 0xff))),
    );
    let element = ui.get(panel).unwrap();

    assert_eq!(
        element.get_local_value(ui.properties().surface.border_styles.top),
        Some(&crate::BorderStyle::Dashed)
    );
    assert_eq!(
        element.get_local_value(ui.properties().surface.border_styles.bottom),
        Some(&crate::BorderStyle::Dashed)
    );

    let panel = ui.append(
        root,
        crate::Panel::new().border_styles(understory_presentation::Edges::new(
            crate::BorderStyle::Dotted,
            crate::BorderStyle::Double,
            crate::BorderStyle::Groove,
            crate::BorderStyle::Ridge,
        )),
    );
    let element = ui.get(panel).unwrap();

    assert_eq!(
        element.get_local_value(ui.properties().surface.border_styles.top),
        Some(&crate::BorderStyle::Dotted)
    );
    assert_eq!(
        element.get_local_value(ui.properties().surface.border_styles.right),
        Some(&crate::BorderStyle::Double)
    );
    assert_eq!(
        element.get_local_value(ui.properties().surface.border_styles.bottom),
        Some(&crate::BorderStyle::Groove)
    );
    assert_eq!(
        element.get_local_value(ui.properties().surface.border_styles.left),
        Some(&crate::BorderStyle::Ridge)
    );
}

#[test]
fn surface_padding_shorthand_writes_surface_padding() {
    let mut ui = Ui::new();
    let root = ui.root();
    let panel = ui.append(
        root,
        crate::Panel::new()
            .padding_xy(12.0, 8.0)
            .layout(Layout::row(4.0)),
    );
    let element = ui.get(panel).unwrap();

    assert_eq!(
        element.get_local_value(ui.properties().surface.padding_widths.top),
        Some(&8.0)
    );
    assert_eq!(
        element.get_local_value(ui.properties().surface.padding_widths.right),
        Some(&12.0)
    );
    assert_eq!(
        element.get_local_value(ui.properties().surface.padding_widths.bottom),
        Some(&8.0)
    );
    assert_eq!(
        element.get_local_value(ui.properties().surface.padding_widths.left),
        Some(&12.0)
    );
    assert_eq!(
        element.get_local_value(ui.properties().layout_spacing),
        Some(&crate::layouts::LayoutSpacing::gap(4.0))
    );
}

#[test]
fn element_spec_ext_applies_text_and_range_property_helpers() {
    let mut ui = Ui::new();
    let root = ui.root();
    let feature = parley::FontFeature::parse_css_list("\"tnum\" on")
        .next()
        .expect("feature should parse")
        .expect("feature should be valid");
    let text = ui.append(
        root,
        crate::Text::new("1234")
            .font_features(Box::from([feature]))
            .letter_spacing(1.25)
            .text_wrap_mode(crate::TextWrapMode::Wrap),
    );
    let slider = ui.append(
        root,
        crate::Slider::new()
            .range(-1.0, 1.0)
            .value(0.25)
            .small_change(0.1)
            .large_change(0.5),
    );

    assert_eq!(
        ui.get(text).unwrap().get_local_value(ui.properties().text),
        Some(&String::from("1234"))
    );
    assert_eq!(
        ui.get(text)
            .unwrap()
            .get_local_value(ui.properties().font_features)
            .map(|features| features.as_ref()),
        Some(&[feature][..])
    );
    assert_eq!(
        ui.get(text)
            .unwrap()
            .get_local_value(ui.properties().letter_spacing),
        Some(&1.25)
    );
    assert_eq!(
        ui.get(text)
            .unwrap()
            .get_local_value(ui.properties().text_wrap_mode),
        Some(&crate::TextWrapMode::Wrap)
    );
    assert_eq!(
        ui.get(slider)
            .unwrap()
            .get_local_value(ui.properties().minimum),
        Some(&-1.0)
    );
    assert_eq!(
        ui.get(slider)
            .unwrap()
            .get_local_value(ui.properties().maximum),
        Some(&1.0)
    );
    assert_eq!(
        ui.get(slider)
            .unwrap()
            .get_local_value(ui.properties().value),
        Some(&0.25)
    );
    assert_eq!(
        ui.get(slider)
            .unwrap()
            .get_local_value(ui.properties().small_change),
        Some(&0.1)
    );
    assert_eq!(
        ui.get(slider)
            .unwrap()
            .get_local_value(ui.properties().large_change),
        Some(&0.5)
    );
}

#[test]
fn element_spec_ext_local_property_accepts_registered_property_handles() {
    use crate::ElementSpecExt;

    let mut ui = Ui::new();
    let root = ui.root();
    let letter_spacing = ui.properties().letter_spacing;
    let text = ui.append(root, crate::Text::new("Tracked").local(letter_spacing, 2.5));

    assert_eq!(
        ui.get(text)
            .unwrap()
            .get_local_value(ui.properties().letter_spacing),
        Some(&2.5)
    );
}

#[test]
fn element_spec_ext_replaces_repeated_initial_property_writes() {
    use crate::SurfaceSpecExt;

    let mut ui = Ui::new();
    let root = ui.root();
    let panel = ui.append(root, crate::Panel::new().opacity(0.25).opacity(0.75));

    assert_eq!(
        ui.get(panel)
            .unwrap()
            .get_local_value(ui.properties().opacity),
        Some(&0.75)
    );
}

#[test]
fn more_control_specs_share_element_settings() {
    use crate::ElementSpecExt;

    let mut ui = Ui::new();
    let root = ui.root();
    let class = ClassId(88);
    let layout_size = crate::layouts::LayoutSize::logical(72.0, 24.0);
    let layout = Layout::new().size(layout_size);

    let divider = ui.append(
        root,
        crate::Divider::horizontal()
            .class(class)
            .layout(layout.clone())
            .disabled(),
    );
    let spinner = ui.append(
        root,
        crate::Spinner::new()
            .class(class)
            .layout(layout.clone())
            .disabled(),
    );
    let viewport = ui.append(
        root,
        crate::Viewport::new()
            .class(class)
            .layout(layout.clone())
            .disabled(),
    );
    let splitter = ui.append(
        root,
        crate::Splitter::vertical()
            .class(class)
            .layout(layout.clone())
            .disabled(),
    );
    let list = ui.append(
        root,
        crate::ListBox::new()
            .items(["A", "B"])
            .class(class)
            .layout(layout.clone())
            .disabled(),
    );
    let select = ui.append(
        root,
        crate::Select::new()
            .items(["A", "B"])
            .class(class)
            .layout(layout.clone())
            .disabled(),
    );
    let outline = ui.append(
        root,
        crate::OutlineView::new()
            .class(class)
            .layout(layout.clone())
            .disabled(),
    );
    let scroll_view = ui.append(
        root,
        crate::ScrollView::new()
            .class(class)
            .layout(layout.clone())
            .disabled(),
    );
    let scroll_area = ui.append(
        root,
        crate::ScrollArea::new()
            .class(class)
            .layout(layout.clone())
            .disabled(),
    );
    let scroll_bar = ui.append(
        root,
        crate::ScrollBar::vertical(scroll_view)
            .class(class)
            .layout(layout.clone())
            .disabled(),
    );
    let popup = ui.append(
        root,
        crate::Popup::new()
            .class(class)
            .layout(layout.clone())
            .disabled(),
    );
    let tooltip = ui.append(
        root,
        crate::Tooltip::new("Details")
            .class(class)
            .layout(layout.clone())
            .disabled(),
    );

    for id in [
        divider,
        spinner,
        viewport,
        splitter,
        list,
        select,
        outline,
        scroll_view,
        scroll_area,
        scroll_bar,
        popup,
        tooltip,
    ] {
        assert!(ui.get(id).unwrap().classes().contains(&class));
        assert!(!ui.is_enabled(id));
        assert_eq!(
            ui.get(id)
                .unwrap()
                .get_local_value(ui.properties().layout_size),
            Some(&layout_size)
        );
    }
}

#[test]
fn numeric_specs_apply_the_final_limits_before_the_value() {
    fn configure<S: RangeSpecExt>(spec: S) -> S {
        spec.range(0.0, 100.0).value(42.0)
    }
    let mut ui = Ui::new();
    let root = ui.root();
    let value = ui.properties().value;
    let maximum = ui.properties().maximum;
    for id in [
        ui.append(root, configure(crate::Slider::new())),
        ui.append(
            root,
            crate::Slider::new().value(42.0).minimum(0.0).maximum(100.0),
        ),
        ui.append(root, crate::Slider::new().range(100.0, 0.0).value(42.0)),
        ui.append(root, configure(crate::ProgressBar::new())),
        ui.append(
            root,
            crate::ProgressBar::new().value(42.0).local(maximum, 100.0),
        ),
        ui.append(
            root,
            crate::Slider::new()
                .value(1.0)
                .local(value, 2.0)
                .value(42.0)
                .maximum(100.0),
        ),
    ] {
        assert_eq!(ui.resolved_value(id, value), Some(42.0));
    }
    let clamped = ui.append(root, crate::Slider::new().value(42.0).range(20.0, 10.0));
    assert_eq!(ui.resolved_value(clamped, value), Some(20.0));
}

#[test]
fn initial_text_properties_follow_the_last_builder_call() {
    use crate::{
        AccordionSection, Button, CheckBox, Expander, RadioButton, Text, TextInput, Tooltip,
    };
    let mut ui = Ui::new();
    let root = ui.root();
    let size = ui.properties().font_size;
    let fg = ui.properties().foreground;
    let red = Brush::from(Color::from_rgba8(255, 0, 0, 255));
    let blue = Brush::from(Color::from_rgba8(0, 0, 255, 255));
    for id in [
        ui.append(root, Text::new("Label").local(size, 12.0).font_size(24.0)),
        ui.append(root, Button::new("Save").local(size, 12.0).font_size(24.0)),
        ui.append(
            root,
            CheckBox::new("Auto").local(size, 12.0).font_size(24.0),
        ),
        ui.append(
            root,
            RadioButton::new("Manual").local(size, 12.0).font_size(24.0),
        ),
        ui.append(
            root,
            Expander::new("More").local(size, 12.0).font_size(24.0),
        ),
        ui.append(
            root,
            AccordionSection::new("More")
                .local(size, 12.0)
                .font_size(24.0),
        ),
        ui.append(root, TextInput::new().local(size, 12.0).font_size(24.0)),
        ui.append(
            root,
            Tooltip::new("Help")
                .font_size(30.0)
                .local(size, 12.0)
                .font_size(24.0),
        ),
        ui.append(root, Text::new("Label").font_size(12.0).local(size, 24.0)),
    ] {
        assert_eq!(ui.resolved_value(id, size), Some(24.0));
    }
    let label = ui.append(
        root,
        Text::new("Label")
            .local(fg, red.clone())
            .foreground(blue.clone()),
    );
    let button = ui.append(
        root,
        Button::new("Save")
            .foreground(blue.clone())
            .local(fg, red.clone()),
    );
    assert_eq!(ui.resolved_value(label, fg), Some(blue));
    assert_eq!(ui.resolved_value(button, fg), Some(red));
}

#[test]
fn initial_editor_content_agrees_with_the_last_local_write() {
    use crate::controls::text_input::{TextInput, text_input_text};

    let mut ui = Ui::new();
    let root = ui.root();
    let content = ui.properties().content;
    for spec in [
        TextInput::new()
            .local(content, String::from("before"))
            .text("after"),
        TextInput::new()
            .text("before")
            .local(content, String::from("after")),
    ] {
        let id = ui.append(root, spec);
        assert_eq!(ui.resolved_value(id, content).as_deref(), Some("after"));
        assert_eq!(text_input_text(&ui, id).as_deref(), Some("after"));
    }
}

#[test]
fn checked_and_expanded_state_follow_the_last_initial_write() {
    use crate::controls::{
        accordion::accordion_section_expanded, checkbox::SLOT_CHECK_BOX_MARK,
        expander::expander_expanded,
    };
    use crate::{AccordionSection, CheckBox, Expander, RadioButton, ToggleSwitch};
    let mut ui = Ui::new();
    let root = ui.root();
    let checked = ui.properties().is_checked;
    let expanded = ui.properties().is_expanded;
    let checkbox = ui.append(root, CheckBox::new("A").checked(false).local(checked, true));
    let radio = ui.append(
        root,
        RadioButton::new("B").checked(false).local(checked, true),
    );
    let toggle = ui.append(
        root,
        ToggleSwitch::new().checked(true).local(checked, false),
    );
    let expander = ui.append(
        root,
        Expander::new("E").expanded(false).local(expanded, true),
    );
    let section = ui.append(
        root,
        AccordionSection::new("S")
            .local(expanded, true)
            .expanded(false),
    );

    assert_eq!(ui.resolved_value(checkbox, checked), Some(true));
    let mark = ui.slot(checkbox, SLOT_CHECK_BOX_MARK).unwrap();
    assert_eq!(
        ui.resolved_value(mark, ui.properties().text).as_deref(),
        Some("✓")
    );
    assert_eq!(ui.resolved_value(radio, checked), Some(true));
    assert_eq!(ui.resolved_value(toggle, checked), Some(false));
    assert_eq!(expander_expanded(&ui, expander), Some(true));
    assert_eq!(accordion_section_expanded(&ui, section), Some(false));
    assert_eq!(ui.resolved_value(expander, expanded), Some(true));
    assert_eq!(ui.resolved_value(section, expanded), Some(false));
}

#[test]
fn retained_selection_uses_the_last_initial_index() {
    use crate::controls::{
        indexed_stack::indexed_stack_visible_index, radio::selected_radio_group_index,
        segmented::selected_segmented_index, select::selected_select_index,
    };
    use crate::{IndexedStack, RadioGroup, SegmentedControl, Select};

    let mut ui = Ui::new();
    let root = ui.root();
    let index = ui.properties().selected_index;
    let radio = ui.append(
        root,
        RadioGroup::new()
            .items(["A", "B"])
            .selected_index(0)
            .local(index, Some(1)),
    );
    let segments = ui.append(
        root,
        SegmentedControl::new()
            .items(["A", "B"])
            .local(index, Some(0))
            .selected_index(1),
    );
    let select = ui.append(
        root,
        Select::new()
            .items(["A", "B"])
            .selected_index(0)
            .local(index, Some(1)),
    );
    let stack = ui.append(
        root,
        IndexedStack::new().visible_index(0).local(index, Some(1)),
    );
    assert_eq!(selected_radio_group_index(&ui, radio), Some(1));
    assert_eq!(selected_segmented_index(&ui, segments), Some(1));
    assert_eq!(selected_select_index(&ui, select), Some(1));
    assert_eq!(
        ui.resolved_value(select, ui.properties().content)
            .as_deref(),
        Some("B")
    );
    assert_eq!(indexed_stack_visible_index(&ui, stack), Some(1));
    for id in [radio, segments, select, stack] {
        assert_eq!(ui.resolved_value(id, index), Some(Some(1)));
    }
}

#[test]
fn enabled_preference_obeys_builder_order_and_internal_children_inherit_it() {
    use crate::controls::{
        scroll::{scroll_area_vertical_bar, scroll_area_viewport},
        segmented::segmented_item,
    };
    use crate::{ChoiceOption, Panel, RadioGroup, ScrollArea, SegmentedControl};

    let mut ui = Ui::new();
    let root = ui.root();
    let enabled = ui.properties().is_enabled;
    let panel = ui.append(root, Panel::new().disabled().local(enabled, true));
    assert!(ui.is_enabled(panel));
    let options = [ChoiceOption::new("A"), ChoiceOption::new("B").disabled()];
    let radio = ui.append(root, RadioGroup::new().items(options.clone()).disabled());
    let segments = ui.append(root, SegmentedControl::new().items(options).disabled());
    let area = ui.append(root, ScrollArea::new().local(enabled, true).disabled());
    for group in [radio, segments, area] {
        assert!(!ui.is_enabled(group));
        ui.set_enabled(group, true);
    }
    let radios = ui.get(radio).unwrap().children();
    assert!(ui.is_enabled(radios[0]));
    assert!(!ui.is_enabled(radios[1]));
    assert!(ui.is_enabled(segmented_item(&ui, segments, 0).unwrap()));
    assert!(!ui.is_enabled(segmented_item(&ui, segments, 1).unwrap()));
    assert!(ui.is_enabled(scroll_area_viewport(&ui, area).unwrap()));
    assert!(ui.is_enabled(scroll_area_vertical_bar(&ui, area).unwrap()));
}

#[test]
fn reserved_bar_uses_its_sibling_list_preference_without_copying_ancestor_state() {
    use crate::controls::list::list_box_scroll_area_scrollbar;
    use crate::{ListBox, Panel};

    let mut ui = Ui::new();
    let parent = ui.append(ui.root(), Panel::new().disabled());
    let enabled = ui.properties().is_enabled;
    let frame = ui.append(
        parent,
        ListBox::new()
            .disabled()
            .local(enabled, true)
            .with_vertical_scrollbar(),
    );
    let bar = list_box_scroll_area_scrollbar(&ui, frame).unwrap();
    assert!(!ui.is_enabled(bar));
    ui.set_enabled(parent, true);
    assert!(ui.is_enabled(bar));
    let frame = ui.append(
        parent,
        ListBox::new()
            .local(enabled, false)
            .with_vertical_scrollbar(),
    );
    let bar = list_box_scroll_area_scrollbar(&ui, frame).unwrap();
    assert!(!ui.is_enabled(bar));
}
