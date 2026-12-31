// Copyright 2026 the Overstory Authors
// SPDX-License-Identifier: Apache-2.0 OR MIT

use super::*;

#[test]
fn theme_variant_switches_resource_lookup_without_rebuilding_theme() {
    use understory_style::{ResourceKey, ThemeBuilder, ThemeVariant, VariantThemeBuilder};

    const TOKEN: ResourceKey = ResourceKey::new(500);
    let variants = VariantThemeBuilder::new()
        .base(ThemeBuilder::new().set(TOKEN, 1_u32).build())
        .variant(
            ThemeVariant::DARK,
            ThemeBuilder::new().set(TOKEN, 2_u32).build(),
        )
        .build();
    let mut ui = Ui::new();
    ui.set_theme(variants);

    assert_eq!(ui.theme().get::<u32>(TOKEN), Some(&1));
    ui.set_theme_variant(Some(ThemeVariant::DARK));
    assert_eq!(ui.theme().get::<u32>(TOKEN), Some(&2));
}

#[test]
fn styled_background_resolves_through_cascade() {
    // A style for `Type(TYPE_ROOT)` should supply the
    // background value for elements that don't have a local override.
    let mut ui = Ui::new();
    let root = ui.root();
    let layout_prop = ui.properties().layout;
    let background = ui.properties().surface.background;

    // Build a cascade with one rule.
    let red = Some(Brush::Solid(Color::from_rgba8(0xff, 0x00, 0x00, 0xff)));
    let style = StyleBuilder::new().set(background, red).build();
    let selector = SelectorBuilder::new(SelectorStep::type_tag(TYPE_ROOT)).build();
    let cascade = StyleCascadeBuilder::new()
        .push_rule(StyleOrigin::Base, selector, style)
        .build();
    ui.set_cascade(cascade);

    ui.set_local(root, layout_prop, Layout::new().logical_size(10.0, 10.0));
    ui.compute_layout(Size::new(100.0, 100.0));

    let mut output = Scene::new();
    ui.paint(&mut output);
    // Resolution should have surfaced the styled red brush, so the scene
    // is non-empty.
    assert!(
        !output.is_empty(),
        "cascade should supply the background and produce paint output"
    );
}

#[test]
fn three_rule_cascade_picks_class_over_type() {
    // Mirror the demo: rules at Base origin keyed on TYPE_GENERIC.
    use understory_style::{ClassId, ExpressionLayer, SelectorBuilder, SelectorStep};

    const CLASS_FG: ClassId = ClassId(1);

    let mut ui = Ui::new();
    let root = ui.root();
    // Two generic children: `plain` exercises the type-only rule, `fg` the
    // class-over-type specificity. The root itself is `TYPE_ROOT`, so it is not
    // a generic styling subject.
    let plain = ui.insert_child(root);
    let fg = ui.insert_child(root);
    ui.add_class(fg, CLASS_FG);

    let dark = Some(Brush::Solid(Color::from_rgba8(0x1e, 0x1e, 0x24, 0xff)));
    let blue = Some(Brush::Solid(Color::from_rgba8(0x6b, 0x9d, 0xff, 0xff)));
    let bg_prop = ui.properties().surface.background;

    let generic = StyleBuilder::new().set(bg_prop, dark.clone()).build();
    let foreground = StyleBuilder::new().set(bg_prop, blue.clone()).build();

    let cascade = StyleCascadeBuilder::new()
        .push_rule(
            StyleOrigin::Base,
            SelectorBuilder::new(SelectorStep::type_tag(TYPE_GENERIC)).build(),
            generic,
        )
        .push_rule(
            StyleOrigin::Base,
            SelectorBuilder::new(SelectorStep::type_tag(TYPE_GENERIC).with_class(CLASS_FG)).build(),
            foreground,
        )
        .build();
    ui.set_cascade(cascade);

    // Confirm the class survived set_cascade (which clears match_states).
    assert_eq!(
        ui.get(fg).unwrap().classes(),
        &[CLASS_FG],
        "class should survive set_cascade"
    );

    let lookup = UiResolveLookup::new(&ui);
    let expressions = ExpressionLayer::new();
    let cx = ResolveCx::new(ui.registry(), ui.theme(), &expressions, lookup);

    // Plain generic child: only the generic rule matches → dark.
    let plain_el = ui.get(plain).unwrap();
    let resolved_plain: Option<Brush> = cx.get_value(
        plain_el,
        bg_prop,
        Some((ui.cascade(), ui.match_state(plain))),
    );
    assert_eq!(
        resolved_plain, dark,
        "plain generic child should resolve to dark"
    );

    // Foreground: both rules match; the class-bearing rule has higher
    // specificity → blue.
    let fg_el = ui.get(fg).unwrap();
    let resolved_fg: Option<Brush> =
        cx.get_value(fg_el, bg_prop, Some((ui.cascade(), ui.match_state(fg))));
    assert_eq!(resolved_fg, blue, "foreground should resolve to blue");

    // The class survived set_cascade (which clears match_states).
    assert_eq!(
        ui.get(fg).unwrap().classes(),
        &[CLASS_FG],
        "class should survive set_cascade"
    );
}

#[test]
fn styled_button_foreground_reaches_template_label() {
    use crate::{
        Button,
        controls::button::{PART_BUTTON_LABEL, TYPE_BUTTON},
        theme,
    };

    let mut ui = Ui::new();
    ui.set_theme(theme::default_theme());
    let root = ui.root();
    let button = ui.append(root, Button::new("Run"));
    let label = ui.part(button, PART_BUTTON_LABEL).unwrap();

    let white = Brush::Solid(Color::from_rgba8(0xff, 0xff, 0xff, 0xff));
    let style = StyleBuilder::new()
        .set_resource(ui.properties().foreground, theme::ON_ACCENT_FG)
        .build();
    let cascade = StyleCascadeBuilder::new()
        .push_rule(
            StyleOrigin::Base,
            SelectorBuilder::new(SelectorStep::type_tag(TYPE_BUTTON)).build(),
            style,
        )
        .build();
    ui.set_cascade(cascade);

    let button_fg = ui.resolve_value_for(ui.get(button).unwrap(), ui.properties().foreground);
    assert_eq!(
        button_fg, white,
        "button itself should resolve styled foreground"
    );
    let label_fg = ui.resolve_value_for(ui.get(label).unwrap(), ui.properties().foreground);
    assert_eq!(
        label_fg, white,
        "label should inherit the button's styled foreground"
    );

    ui.compute_layout(Size::new(400.0, 120.0));
    let mut output = Scene::new();
    ui.paint(&mut output);

    let foreground = recorded_text_brush(&ui, label);
    assert_eq!(foreground, Some(&imaging::Brush::from(white)));
}

#[test]
fn default_cascade_supplies_control_font_sizes() {
    use crate::controls::list::realized_list_item;
    use crate::{
        Button, CheckBox, ListBox, TextInput, Tooltip, controls::button::PART_BUTTON_LABEL,
        controls::checkbox::PART_CHECK_BOX_LABEL, controls::list::SLOT_LIST_ITEM_CONTENT,
        controls::text_input::SLOT_TEXT_INPUT_TEXT, controls::tooltip::SLOT_TOOLTIP_CONTENT, theme,
    };

    let mut ui = Ui::new();
    ui.set_theme(theme::default_theme());
    ui.set_cascade(theme::default_cascade(ui.properties()));
    let root = ui.root();
    let font_size = ui.properties().font_size;

    let button = ui.append(root, Button::new("Run"));
    let button_label = ui.part(button, PART_BUTTON_LABEL).unwrap();
    let checkbox = ui.append(root, CheckBox::new("Enabled"));
    let checkbox_label = ui.part(checkbox, PART_CHECK_BOX_LABEL).unwrap();
    let listbox = ui.append(root, ListBox::new().item("Row").size(120.0, 40.0));
    ui.compute_layout(Size::new(400.0, 200.0));
    let list_item = realized_list_item(&ui, listbox, 0).unwrap();
    let list_item_label = ui.slot(list_item, SLOT_LIST_ITEM_CONTENT).unwrap();
    let text_input = ui.append(root, TextInput::new());
    let text_input_label = ui.slot(text_input, SLOT_TEXT_INPUT_TEXT).unwrap();
    let tooltip = ui.append(root, Tooltip::new("Tip"));
    let tooltip_label = ui.slot(tooltip, SLOT_TOOLTIP_CONTENT).unwrap();

    for id in [button, checkbox, listbox, list_item, text_input, tooltip] {
        assert!(
            ui.get(id).unwrap().get_local_value(font_size).is_none(),
            "default builder should leave font size to styling"
        );
    }

    assert_eq!(
        ui.resolve_value_for(ui.get(button_label).unwrap(), font_size),
        22.0
    );
    assert_eq!(
        ui.resolve_value_for(ui.get(checkbox_label).unwrap(), font_size),
        15.0
    );
    assert_eq!(
        ui.resolve_value_for(ui.get(list_item_label).unwrap(), font_size),
        14.0
    );
    assert_eq!(
        ui.resolve_value_for(ui.get(text_input_label).unwrap(), font_size),
        15.0
    );
    assert_eq!(
        ui.resolve_value_for(ui.get(tooltip_label).unwrap(), font_size),
        13.0
    );

    let explicit = ui.append(root, Button::new("Small").font_size(12.0));
    assert_eq!(
        ui.get(explicit)
            .unwrap()
            .get_local_value(font_size)
            .copied(),
        Some(12.0)
    );
}

#[test]
fn text_measure_uses_styled_text_and_font_size() {
    use crate::{Text, controls::text::TYPE_TEXT};
    use alloc::string::String;

    let mut ui = Ui::new();
    let root = ui.root();
    ui.set_local(
        root,
        ui.properties().layout,
        Layout::flex().logical_size(200.0, 100.0),
    );
    let text = ui.append(root, Text::new(""));

    let style = StyleBuilder::new()
        .set(ui.properties().text, String::from("Styled text"))
        .set(ui.properties().font_size, 40.0_f64)
        .build();
    let cascade = StyleCascadeBuilder::new()
        .push_rule(
            StyleOrigin::Base,
            SelectorBuilder::new(SelectorStep::type_tag(TYPE_TEXT)).build(),
            style,
        )
        .build();
    ui.set_cascade(cascade);

    ui.compute_layout(Size::new(200.0, 100.0));

    let bounds = ui.effective_bounds(text);
    assert!(
        bounds.width() > 0.0 && bounds.height() > 30.0,
        "styled text and font size should participate in measure; got {bounds:?}"
    );
}

#[test]
fn text_measure_uses_inherited_styled_font_size() {
    use crate::Text;

    let mut ui = Ui::new();
    let root = ui.root();
    ui.set_local(
        root,
        ui.properties().layout,
        Layout::flex().logical_size(200.0, 100.0),
    );
    let text = ui.append(root, Text::new("Inherited font"));

    let style = StyleBuilder::new()
        .set(ui.properties().font_size, 40.0_f64)
        .build();
    let cascade = StyleCascadeBuilder::new()
        .push_rule(
            StyleOrigin::Base,
            SelectorBuilder::new(SelectorStep::type_tag(TYPE_GENERIC)).build(),
            style,
        )
        .build();
    ui.set_cascade(cascade);

    ui.compute_layout(Size::new(200.0, 100.0));

    let bounds = ui.effective_bounds(text);
    assert!(
        bounds.height() > 30.0,
        "inherited styled font size should participate in measure; got {bounds:?}"
    );
}

#[test]
fn repeated_text_widgets_share_shaped_layout_cache() {
    use crate::Text;

    let mut ui = Ui::new();
    let root = ui.root();
    ui.set_layout(root, Layout::column(4.0).logical_size(240.0, 120.0));

    ui.append(root, Text::new("Shared label").font_size(14.0));
    ui.append(root, Text::new("Shared label").font_size(14.0));
    ui.append(root, Text::new("Shared label").font_size(14.0));

    ui.compute_layout(Size::new(240.0, 120.0));

    let stats = ui.text_layout_cache_stats();
    assert_eq!(stats.misses, 1);
    assert!(
        stats.hits >= 2,
        "expected repeated labels to hit cache: {stats:?}"
    );
    assert_eq!(ui.text_layout_cache_len(), 1);
}

#[test]
fn text_foreground_repaint_reuses_shaped_layout() {
    use crate::Text;
    use imaging::record::{Command, Draw};

    let mut ui = Ui::new();
    let root = ui.root();
    ui.set_layout(root, Layout::column(4.0).logical_size(240.0, 120.0));
    let text = ui.append(root, Text::new("Shared label").font_size(14.0));

    ui.compute_layout(Size::new(240.0, 120.0));
    let mut first = Scene::new();
    ui.paint(&mut first);
    let before = ui.text_layout_cache_stats();

    let red = Brush::Solid(Color::from_rgba8(0xff, 0x00, 0x00, 0xff));
    ui.set_local(text, ui.properties().foreground, red.clone());
    assert!(!ui.invalidation().has_invalidated(LAYOUT));
    assert!(ui.invalidation().has_invalidated(PAINT));

    let mut second = Scene::new();
    ui.paint(&mut second);
    let after = ui.text_layout_cache_stats();

    let red = imaging::Brush::from(red);
    let mut saw_text = false;
    for command in second.commands() {
        if let Command::Draw(id) = command
            && let Draw::GlyphRun(run) = second.draw_op(*id)
        {
            saw_text = true;
            assert_eq!(run.brush, red);
        }
    }
    assert!(saw_text);
    assert_eq!(after.misses, before.misses);
    assert!(after.hits > before.hits);
}

#[test]
fn paint_keeps_default_text_on_one_line() {
    use crate::Text;
    use imaging::record::{Command, Draw};

    let mut ui = Ui::new();
    let root = ui.root();
    ui.set_local(
        root,
        ui.properties().layout,
        Layout::flex().logical_size(80.0, 200.0),
    );
    let text = ui.append(
        root,
        Text::new("alpha beta gamma delta epsilon").font_size(20.0),
    );
    ui.set_layout(text, Layout::new().logical_size(80.0, 200.0));

    ui.compute_layout(Size::new(80.0, 200.0));

    let mut output = Scene::new();
    ui.paint(&mut output);

    let mut saw_glyph_run = false;
    let mut min_y = f32::INFINITY;
    let mut max_y = f32::NEG_INFINITY;
    for command in output.commands() {
        let Command::Draw(id) = command else {
            continue;
        };
        let Draw::GlyphRun(run) = output.draw_op(*id) else {
            continue;
        };
        saw_glyph_run = true;
        assert!(
            run.pixel_snap.hints(),
            "UI text glyph runs should enable hinting"
        );
        for glyph in &run.glyphs {
            min_y = min_y.min(glyph.y);
            max_y = max_y.max(glyph.y);
        }
    }

    assert!(saw_glyph_run, "text should paint at least one glyph run");
    assert!(
        max_y - min_y < 20.0,
        "default text should paint on one line; glyph y span was {}",
        max_y - min_y
    );
}

#[test]
fn paint_wraps_opted_in_text_to_element_bounds() {
    use crate::Text;
    use imaging::record::{Command, Draw};

    let mut ui = Ui::new();
    let root = ui.root();
    ui.set_local(
        root,
        ui.properties().layout,
        Layout::flex().logical_size(80.0, 200.0),
    );
    let text = ui.append(
        root,
        Text::new("alpha beta gamma delta epsilon")
            .font_size(20.0)
            .wrap(),
    );
    ui.set_layout(text, Layout::new().logical_size(80.0, 200.0));

    ui.compute_layout(Size::new(80.0, 200.0));

    let bounds = ui.effective_bounds(text);
    assert!(
        bounds.width() <= 80.0,
        "text should be laid out within the constrained width; got {bounds:?}"
    );

    let mut output = Scene::new();
    ui.paint(&mut output);

    let mut min_y = f32::INFINITY;
    let mut max_y = f32::NEG_INFINITY;
    for command in output.commands() {
        let Command::Draw(id) = command else {
            continue;
        };
        let Draw::GlyphRun(run) = output.draw_op(*id) else {
            continue;
        };
        for glyph in &run.glyphs {
            min_y = min_y.min(glyph.y);
            max_y = max_y.max(glyph.y);
        }
    }

    assert!(
        max_y - min_y > 20.0,
        "paint should render wrapped text lines; glyph y span was {}",
        max_y - min_y
    );
}

#[test]
fn row_text_uses_natural_width_until_width_is_chosen() {
    use crate::{Panel, Text};
    use imaging::record::{Command, Draw};

    let mut ui = Ui::new();
    let root = ui.root();
    ui.set_layout(root, Layout::row(12.0).logical_size(284.0, 80.0));

    let spacer = ui.append(root, Panel::new());
    ui.set_layout(spacer, Layout::new().logical_size(64.0, 32.0));
    let label = ui.append(root, Text::new("Live rendering").font_size(15.0));

    ui.compute_layout(Size::new(284.0, 80.0));

    let label_bounds = ui.effective_bounds(label);
    assert!(
        label_bounds.width() > 75.0,
        "row label should keep its natural width instead of measuring wrapped; got {label_bounds:?}"
    );

    let mut output = Scene::new();
    ui.paint(&mut output);

    let mut min_y = f32::INFINITY;
    let mut max_y = f32::NEG_INFINITY;
    for command in output.commands() {
        let Command::Draw(id) = command else {
            continue;
        };
        let Draw::GlyphRun(run) = output.draw_op(*id) else {
            continue;
        };
        for glyph in &run.glyphs {
            min_y = min_y.min(glyph.y);
            max_y = max_y.max(glyph.y);
        }
    }

    assert!(
        max_y - min_y < 20.0,
        "row label should paint on one line; glyph y span was {}",
        max_y - min_y
    );
}

#[test]
fn control_row_labels_keep_single_line_widths() {
    use crate::{Spinner, Text, ToggleSwitch, theme};

    let mut ui = Ui::new();
    ui.set_theme(theme::default_theme());
    let root = ui.root();
    ui.set_layout(root, Layout::column(14.0).logical_size(320.0, 350.0));
    ui.set_box_padding(root, understory_presentation::Edges::all(18.0));

    let toggle_row = ui.append(root, crate::Panel::row(12.0).align_center());
    ui.append(toggle_row, ToggleSwitch::new().checked(true));
    let toggle_label = ui.append(toggle_row, Text::new("Live rendering").font_size(15.0));

    let spinner_row = ui.append(root, crate::Panel::row(12.0).align_center());
    ui.append(spinner_row, Spinner::new());
    let spinner_label = ui.append(spinner_row, Text::new("Streaming updates").font_size(13.0));

    ui.compute_layout(Size::new(320.0, 350.0));

    let toggle_style = understory_presentation::TextStyle {
        font_size: 15.0,
        ..understory_presentation::TextStyle::default()
    };
    let spinner_style = understory_presentation::TextStyle {
        font_size: 13.0,
        ..understory_presentation::TextStyle::default()
    };
    let toggle_natural_width = f64::from(
        ui.text
            .borrow_mut()
            .shape(
                "Live rendering",
                &toggle_style,
                understory_presentation::TextLayout::default(),
                None,
            )
            .width(),
    );
    let spinner_natural_width = f64::from(
        ui.text
            .borrow_mut()
            .shape(
                "Streaming updates",
                &spinner_style,
                understory_presentation::TextLayout::default(),
                None,
            )
            .width(),
    );

    let toggle_bounds = ui.effective_bounds(toggle_label);
    let spinner_bounds = ui.effective_bounds(spinner_label);
    assert!(
        toggle_bounds.width() >= toggle_natural_width - 1.0,
        "toggle label should retain natural width; natural={toggle_natural_width}, bounds={toggle_bounds:?}"
    );
    assert!(
        spinner_bounds.width() >= spinner_natural_width - 1.0,
        "spinner label should retain natural width; natural={spinner_natural_width}, bounds={spinner_bounds:?}"
    );

    let mut output = Scene::new();
    ui.paint(&mut output);

    let mut max_span = 0.0_f32;
    for command in output.commands() {
        let Command::Draw(id) = command else {
            continue;
        };
        let imaging::record::Draw::GlyphRun(run) = output.draw_op(*id) else {
            continue;
        };
        let mut min_y = f32::INFINITY;
        let mut max_y = f32::NEG_INFINITY;
        for glyph in &run.glyphs {
            min_y = min_y.min(glyph.y);
            max_y = max_y.max(glyph.y);
        }
        if min_y.is_finite() && max_y.is_finite() {
            max_span = max_span.max(max_y - min_y);
        }
    }
    assert!(
        max_span < 20.0,
        "control row labels should paint on one line; max glyph y span was {max_span}"
    );
}

#[test]
fn default_cascade_styles_root_surface_and_text_foreground() {
    use crate::{Text, theme};

    // The default cascade gives the root the themed window background and seeds
    // the inherited default foreground; a bare text element should pick up that
    // foreground without any per-element styling. Values are the dark theme's
    // `SURFACE_BG` / `ON_SURFACE_FG`.
    let mut ui = Ui::new();
    ui.set_theme(theme::default_theme());
    let root = ui.root();
    let text = ui.append(root, Text::new("hello"));

    let surface_bg = Some(Brush::Solid(Color::from_rgba8(0x1e, 0x1e, 0x24, 0xff)));
    let on_surface_fg = Brush::Solid(Color::from_rgba8(0xf4, 0xf4, 0xf7, 0xff));

    let background = ui.properties().surface.background;
    let foreground = ui.properties().foreground;

    assert_eq!(
        ui.resolve_value_for(ui.get(root).unwrap(), background),
        surface_bg,
        "root should resolve the themed surface background by default"
    );
    assert_eq!(
        ui.resolve_value_for(ui.get(text).unwrap(), foreground),
        on_surface_fg,
        "a bare text element should inherit the default on-surface foreground"
    );
}

#[test]
fn library_cascade_layers_between_framework_and_application_styles() {
    use crate::{Text, controls::text::TYPE_TEXT};
    use understory_style::Selector;
    use understory_style::{SelectorStep, StyleBuilder, StyleCascadeBuilder};

    struct TestLibrary;

    let mut ui = Ui::new();
    let root = ui.root();
    let text = ui.append(root, Text::new("library styled").class(".library-text"));
    let class = ui
        .style_vocabulary()
        .class_id_by_name(".library-text")
        .expect("class should be registered by element authoring");
    let selector = Selector::single(SelectorStep::type_tag(TYPE_TEXT).with_class(class));
    let font_size = ui.properties().font_size;
    let library = StyleCascadeBuilder::new()
        .push_rule(
            StyleOrigin::Base,
            selector.clone(),
            StyleBuilder::new().set(font_size, 17.0_f64).build(),
        )
        .build();
    ui.set_library_cascade::<TestLibrary>(library);

    assert!(ui.has_library_cascade::<TestLibrary>());
    assert_eq!(ui.resolved_value(text, font_size), Some(17.0));

    let app = StyleCascadeBuilder::new()
        .push_rule(
            StyleOrigin::Base,
            selector,
            StyleBuilder::new().set(font_size, 19.0_f64).build(),
        )
        .build();
    ui.set_cascade(app);
    assert_eq!(ui.resolved_value(text, font_size), Some(19.0));

    ui.set_cascade(StyleCascadeBuilder::new().build());
    assert_eq!(ui.resolved_value(text, font_size), Some(17.0));
    assert!(ui.remove_library_cascade::<TestLibrary>());
    assert!(!ui.has_library_cascade::<TestLibrary>());
    assert_ne!(ui.resolved_value(text, font_size), Some(17.0));
}

#[test]
fn text_style_resolution_carries_font_feature_settings() {
    let mut ui = Ui::new();
    let root = ui.root();
    let text = ui.append(root, crate::Text::new("Variable"));
    let variations: Box<[parley::FontVariation]> = Box::from([parley::FontVariation::new(
        parley::setting::Tag::new(b"opsz"),
        12.0,
    )]);
    let features: Box<[parley::FontFeature]> = Box::from([parley::FontFeature::new(
        parley::setting::Tag::new(b"kern"),
        0,
    )]);

    ui.set_local(text, ui.properties().font_variations, variations.clone());
    ui.set_local(text, ui.properties().font_features, features.clone());

    let element = ui.get(text).unwrap();
    let style = crate::controls::text::text_style(element, &ui);

    assert_eq!(style.font_variations.as_ref(), variations.as_ref());
    assert_eq!(style.font_features.as_ref(), features.as_ref());
}

#[test]
fn editing_and_repainting_use_the_prepared_editor_layout() {
    use crate::{LayoutDirection, TextInput, controls::text_input::SLOT_TEXT_INPUT_TEXT};
    use imaging::record::Draw;
    use ui_events::text::{CompositionState, TextInputEvent, TextRange};
    let mut ui = Ui::new();
    let input = ui.append(ui.root(), TextInput::new().text("abc"));
    assert!(ui.set_focus(Some(input)));
    let part = ui.slot(input, SLOT_TEXT_INPUT_TEXT).unwrap();
    let cache = ui.text_layout_cache_stats();
    let paint = |ui: &mut Ui| {
        ui.compute_layout(Size::new(320.0, 80.0));
        ui.refresh_presentation_surfaces();
        let scene = ui
            .composition
            .surface(ui.composition.surface_for(part).unwrap())
            .unwrap();
        let mut glyphs = 0;
        let mut strokes = 0;
        for command in scene.commands() {
            if let Command::Draw(id) = command {
                match scene.draw_op(*id) {
                    Draw::GlyphRun(run) => glyphs += run.glyphs.len(),
                    Draw::Stroke { .. } => strokes += 1,
                    _ => {}
                }
            }
        }
        assert_eq!(
            ui.text_layout_cache_stats(),
            cache,
            "editable text entered the label cache"
        );
        (glyphs, strokes)
    };
    assert_eq!(paint(&mut ui), (3, 0));
    assert!(
        ui.dispatch_text_input_event(&TextInputEvent::CompositionUpdate(
            CompositionState::new("ni").with_selection(TextRange::new(2, 2)),
        ))
        .handled
    );
    assert_eq!(paint(&mut ui), (5, 1));
    assert!(
        ui.dispatch_text_input_event(&TextInputEvent::insert("ni"))
            .handled
    );
    assert_eq!(
        paint(&mut ui),
        (5, 0),
        "accepting unchanged marked text removes its underline"
    );
    ui.set_layout_direction(input, LayoutDirection::Rtl);
    assert_eq!(paint(&mut ui), (5, 0));
}

#[test]
fn template_text_slot_drives_editor_typography_without_a_selection_slot() {
    use crate::{
        TextInput,
        controls::text_input::{SLOT_TEXT_INPUT_CARET, SLOT_TEXT_INPUT_TEXT, set_text_input_text},
        template::{TemplateNode, TemplateSpec},
    };
    let mut ui = Ui::new();
    let template = TemplateSpec::from_nodes([
        TemplateNode::text_slot(SLOT_TEXT_INPUT_TEXT),
        TemplateNode::surface_slot(SLOT_TEXT_INPUT_CARET),
    ]);
    let input = ui.append(
        ui.root(),
        TextInput::new().placeholder("Search").template(template),
    );
    let part = ui.slot(input, SLOT_TEXT_INPUT_TEXT).unwrap();
    let paint = |ui: &mut Ui| {
        ui.compute_layout(Size::new(320.0, 80.0));
        ui.refresh_presentation_surfaces();
        recorded_draws(ui, part)
            .find_map(|draw| match draw {
                imaging::record::Draw::GlyphRun(run) => Some(run.font_size),
                _ => None,
            })
            .expect("expected visible text")
    };
    paint(&mut ui);
    assert!(set_text_input_text(&mut ui, input, "Input"));
    let cache = ui.text_layout_cache_stats();
    paint(&mut ui);
    ui.set_local(part, ui.properties().font_size, 23.0);
    assert_eq!(paint(&mut ui), 23.0);
    assert_eq!(ui.text_layout_cache_stats(), cache);
}

#[test]
fn mixed_direction_selection_preserves_gaps_on_one_retained_surface() {
    use crate::{TextInput, controls::text_input::SLOT_TEXT_INPUT_SELECTION};
    use kurbo::Shape;
    use ui_events::text::{TextInputEvent, TextTargetRange};

    let mut ui = Ui::new();
    let input = ui.append(ui.root(), TextInput::new().text("abc אבג xyz"));
    let part = ui.slot(input, SLOT_TEXT_INPUT_SELECTION).unwrap();
    ui.set_local(
        part,
        ui.properties().surface.background,
        Some(Brush::Solid(Color::from_rgb8(10, 80, 150))),
    );
    assert!(ui.set_focus(Some(input)));
    let size = Size::new(320.0, 80.0);
    ui.compute_layout(size);
    let select = |ui: &mut Ui, end| {
        assert!(
            ui.dispatch_text_input_event(&TextInputEvent::set_selection(
                TextTargetRange::utf8_bytes(0, end)
            ))
            .handled
        );
        ui.compute_layout(size);
        ui.refresh_presentation_surfaces();
        recorded_draws(ui, part)
            .filter_map(|draw| match draw {
                imaging::record::Draw::Fill { shape, .. } => {
                    Some(shape.to_path(0.1).bounding_box())
                }
                _ => None,
            })
            .collect::<Vec<_>>()
    };

    // The first Hebrew letter is visually last. Extending the selection
    // fills the gap from the right without moving either outside edge.
    let first = select(&mut ui, 6);
    assert_eq!(first.len(), 2, "{first:?}");
    assert!(first[0].x1 < first[1].x0);
    let surface = ui.composition.surface_for(part).unwrap();
    let second = select(&mut ui, 8);
    assert_eq!(second.len(), 2);
    assert!(second[0].x1 < second[1].x0 && second[1].x0 < first[1].x0);
    assert_eq!(second[1].x1, first[1].x1);
    assert_eq!(select(&mut ui, 10).len(), 1);
    assert_eq!(ui.composition.surface_for(part), Some(surface));
    assert!(select(&mut ui, 0).is_empty());
}

#[test]
fn scrolling_text_clips_the_field_and_reuses_the_glyph_surface() {
    use crate::{TextInput, controls::text_input::SLOT_TEXT_INPUT_TEXT};
    let mut ui = Ui::new();
    let input = ui.append(
        ui.root(),
        TextInput::new().width(90.).text("long text ".repeat(8)),
    );
    let part = ui.slot(input, SLOT_TEXT_INPUT_TEXT).unwrap();
    assert!(ui.set_focus(Some(input)));
    let size = Size::new(360., 80.);
    ui.compute_layout(size);
    ui.refresh_presentation_surfaces();
    let surface = ui.composition.surface_for(part).unwrap();
    let layer = ui.composition.layer_for(input).unwrap();
    assert!(ui.composition_layers().clip(layer).is_some());
    let before = ui.effective_bounds(part);
    let glyph_x = |ui: &Ui| {
        let mut scene = Scene::new();
        ui.render_composition(&mut scene);
        scene
            .commands()
            .iter()
            .find_map(|cmd| {
                let Command::Draw(id) = cmd else { return None };
                let imaging::record::Draw::GlyphRun(run) = scene.draw_op(*id) else {
                    return None;
                };
                Some(run.transform.translation().x)
            })
            .unwrap()
    };
    let shifted = glyph_x(&ui);
    assert!(
        ui.dispatch_edit_command(ui_events::edit::EditCommandEvent::MoveToBeginningOfDocument)
            .handled
    );
    ui.compute_layout(size);
    ui.refresh_presentation_surfaces();
    assert_eq!(ui.effective_bounds(part), before);
    assert!(glyph_x(&ui) > shifted + 100.);
    assert!(
        !ui.composition_surface_updates()
            .any(|update| update.surface() == surface)
    );
}

#[test]
fn custom_labels_share_shaping_but_choose_their_own_transform_and_snapping() {
    use crate::{GlyphPixelSnap, PaintContext, Painter};
    #[derive(Debug)]
    struct Readout;
    impl Widget for Readout {
        fn paint(&self, element: &Element, ctx: &PaintContext<'_>, painter: &mut Painter<'_>) {
            let label = ctx.shape_text(element, "440 Hz", ctx.bounds.width());
            let brush = ctx.get_value(element, ctx.properties.foreground);
            label.draw(painter, Affine::IDENTITY, &brush, GlyphPixelSnap::Hinted);
            label.draw(
                painter,
                Affine::translate((4., 24.5)),
                &brush,
                GlyphPixelSnap::None,
            );
        }
    }

    let mut ui = Ui::new();
    let root = ui.root();
    ui.set_layout(root, Layout::column(0.).logical_size(240., 120.));
    ui.append(root, crate::Text::new("440 Hz").font_size(14.));
    let dial = ui.append_widget(root, Box::new(Readout));
    ui.set_layout(dial, Layout::new().logical_size(240., 60.));
    ui.set_local(dial, ui.properties().font_size, 14.);
    ui.compute_layout(Size::new(240., 120.));
    ui.refresh_presentation_surfaces();
    let stats = ui.text_layout_cache_stats();
    assert_eq!(stats.misses, 1);
    assert!(stats.hits >= 2);
    let runs: Vec<_> = recorded_draws(&ui, dial)
        .filter_map(|draw| match draw {
            imaging::record::Draw::GlyphRun(run) => Some((run.transform, run.pixel_snap)),
            _ => None,
        })
        .collect();
    assert!(runs.contains(&(Affine::IDENTITY, GlyphPixelSnap::Hinted)));
    assert!(runs.contains(&(Affine::translate((4., 24.5)), GlyphPixelSnap::None)));
}

#[test]
fn wrapping_label_can_shrink_below_its_unwrapped_width() {
    let mut ui = Ui::new();
    let root = ui.root();
    let viewport = Size::new(96., 300.);
    ui.set_layout(root, Layout::row(0.).align_center().logical_size(96., 300.));
    let label = ui.append(
        root,
        crate::Text::new("one two three four five six")
            .wrap()
            .font_size(16.),
    );
    ui.compute_layout(viewport);
    let wrapped = ui.effective_bounds(label);
    assert!(
        wrapped.width() <= viewport.width,
        "wrapped label escaped the row: {wrapped:?}"
    );
    ui.set_local(
        label,
        ui.properties().text_wrap_mode,
        crate::TextWrapMode::NoWrap,
    );
    ui.compute_layout(viewport);
    let natural = ui.effective_bounds(label);
    assert!(
        natural.width() > wrapped.width(),
        "expected the unwrapped intrinsic width: {natural:?}"
    );
    assert!(
        natural.height() < wrapped.height(),
        "expected more than one measured line: {wrapped:?}"
    );
}

#[test]
fn baseline_row_aligns_padded_presenter_with_first_line_of_text() {
    use crate::{
        Button,
        controls::button::SLOT_BUTTON_CONTENT,
        template::{TemplateNode, TemplateSpec},
    };
    use imaging::record::{Command, Draw};

    let mut ui = Ui::new();
    let root = ui.root();
    let viewport = Size::new(320., 160.);
    ui.set_layout(
        root,
        Layout::row(8.).align_baseline().logical_size(320., 160.),
    );
    ui.append(root, crate::Text::new("12\n34").font_size(32.));
    let template = TemplateSpec::from_nodes([TemplateNode::content_presenter(SLOT_BUTTON_CONTENT)]);
    let button = ui.append(root, Button::new("units").template(template));
    let label = ui.slot(button, SLOT_BUTTON_CONTENT).unwrap();
    ui.set_local(label, ui.properties().font_size, 14.);
    ui.set_box_padding(label, understory_presentation::Edges::all(7.));
    ui.compute_layout(viewport);

    let mut output = Scene::new();
    ui.paint(&mut output);
    let mut baselines = output.commands().iter().filter_map(|cmd| {
        let Command::Draw(id) = cmd else { return None };
        let Draw::GlyphRun(run) = output.draw_op(*id) else {
            return None;
        };
        Some(run.transform.translation().y + f64::from(run.glyphs.first()?.y))
    });
    let first = baselines.next().unwrap();
    let second = baselines.next().unwrap();
    let units = baselines.next().unwrap();
    assert!(
        second > first + 10.,
        "explicit newline must survive no-wrap"
    );
    assert!(
        (first - units).abs() <= 1.,
        "first line at {first}, label at {units}"
    );
}

#[test]
fn padding_repositions_retained_glyphs_at_fixed_outer_size() {
    let mut ui = Ui::new();
    let viewport = Size::new(200., 96.);
    let text = ui.append(
        ui.root(),
        crate::Text::new("label").layout(Layout::new().logical_size(120., 64.)),
    );
    let glyph_origin = |ui: &mut Ui| {
        ui.compute_layout(viewport);
        ui.refresh_presentation_surfaces();
        let mut scene = Scene::new();
        ui.render_composition(&mut scene);
        scene
            .commands()
            .iter()
            .find_map(|cmd| {
                let Command::Draw(id) = cmd else { return None };
                let imaging::record::Draw::GlyphRun(run) = scene.draw_op(*id) else {
                    return None;
                };
                Some(run.transform.translation())
            })
            .unwrap()
    };
    let initial = glyph_origin(&mut ui);
    let bounds = ui.effective_bounds(text);
    ui.set_box_padding(text, understory_presentation::Edges::all(8.));
    assert_eq!(glyph_origin(&mut ui), initial + Vec2::new(8., 8.));
    assert_eq!(ui.effective_bounds(text), bounds);
}
