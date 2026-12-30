// Copyright 2026 the Overstory Authors
// SPDX-License-Identifier: Apache-2.0 OR MIT

use super::{LAYOUT, PAINT};
use crate::{Panel, Text, Ui, style::TYPE_GENERIC};
use peniko::{Brush, Color};
use understory_property::PropertyMetadataBuilder;
use understory_style::{
    ClassId, SelectorBuilder, SelectorStep, StyleBuilder, StyleCascadeBuilder, StyleOrigin, expr,
};

#[test]
fn inherited_paint_property_write_invalidates_descendants() {
    let mut ui = Ui::new();
    let root = ui.root();
    let panel = ui.append(root, Panel::column(0.0));
    let label = ui.append(panel, Text::new("Inherited"));

    ui.invalidation.clear(PAINT);

    ui.set_local(
        panel,
        ui.properties().foreground,
        Brush::Solid(Color::from_rgba8(0x20, 0x80, 0xff, 0xff)),
    );

    assert!(ui.invalidation().is_invalidated(panel, PAINT));
    assert!(ui.invalidation().is_invalidated(label, PAINT));
}

#[test]
fn inherited_layout_property_write_invalidates_descendants() {
    let mut ui = Ui::new();
    let root = ui.root();
    let panel = ui.append(root, Panel::column(0.0));
    let label = ui.append(panel, Text::new("Inherited"));

    ui.invalidation.clear(LAYOUT);

    ui.set_local(panel, ui.properties().font_size, 22.0);

    assert!(ui.invalidation().is_invalidated(panel, LAYOUT));
    assert!(ui.invalidation().is_invalidated(label, LAYOUT));
}

#[test]
fn inherited_styled_property_change_invalidates_descendants() {
    const EMPHASIS: ClassId = ClassId(0x1A);

    let mut ui = Ui::new();
    let foreground = ui.properties().foreground;
    let style = StyleBuilder::new()
        .set(
            foreground,
            Brush::Solid(Color::from_rgba8(0xff, 0x40, 0x70, 0xff)),
        )
        .build();
    let selector =
        SelectorBuilder::new(SelectorStep::type_tag(TYPE_GENERIC).with_class(EMPHASIS)).build();
    let cascade = StyleCascadeBuilder::new()
        .push_rule(StyleOrigin::Base, selector, style)
        .build();
    ui.set_cascade(cascade);

    let root = ui.root();
    let panel = ui.append(root, Panel::column(0.0));
    let label = ui.append(panel, Text::new("Inherited"));

    ui.invalidation.clear(PAINT);

    ui.add_class(panel, EMPHASIS);

    assert!(ui.invalidation().is_invalidated(panel, PAINT));
    assert!(ui.invalidation().is_invalidated(label, PAINT));
}

#[test]
fn expression_dependency_write_invalidates_transitive_target_channels() {
    let mut ui = Ui::new();
    let driver = ui.registry_mut().register(
        "Test.ExpressionDriver",
        PropertyMetadataBuilder::new(0.0_f64).build(),
    );
    let derived = ui.registry_mut().register(
        "Test.ExpressionDerived",
        PropertyMetadataBuilder::new(0.0_f64).build(),
    );
    let background = ui.properties().surface.background;
    let low = Some(Brush::Solid(Color::from_rgba8(0x20, 0x40, 0x80, 0xff)));
    let high = Some(Brush::Solid(Color::from_rgba8(0xff, 0x70, 0x20, 0xff)));

    let style = StyleBuilder::new()
        .set_expr(derived, expr::prop(driver) * 2.0)
        .set_expr(
            background,
            expr::cond(
                expr::gt(expr::prop(derived), expr::lit(1.0)),
                expr::lit(high.clone()),
                expr::lit(low),
            ),
        )
        .build();
    let selector = SelectorBuilder::new(SelectorStep::type_tag(TYPE_GENERIC)).build();
    let cascade = StyleCascadeBuilder::new()
        .push_rule(StyleOrigin::Base, selector, style)
        .build();
    ui.set_cascade(cascade);

    let root = ui.root();
    let panel = ui.append(root, Panel::new());
    ui.invalidation.clear(PAINT);

    ui.set_local(panel, driver, 0.75);

    assert!(ui.invalidation().is_invalidated(panel, PAINT));
    assert_eq!(
        ui.resolve_value_for(ui.get(panel).unwrap(), background),
        high,
    );
}

#[test]
fn inherited_expression_input_invalidates_paint_only_where_consumed() {
    let mut ui = Ui::new();
    let driver = ui.registry_mut().register(
        "Test.InheritedDriver",
        PropertyMetadataBuilder::new(0.0_f64).inherits(true).build(),
    );
    let background = ui.properties().surface.background;
    let high = Some(Brush::Solid(Color::from_rgba8(0xff, 0x70, 0x20, 0xff)));
    let style = StyleBuilder::new()
        .set_expr(
            background,
            expr::cond(
                expr::gt(expr::prop(driver), expr::lit(1.0)),
                expr::lit(high.clone()),
                expr::lit(None),
            ),
        )
        .build();
    ui.set_cascade(
        StyleCascadeBuilder::new()
            .push_rule(
                StyleOrigin::Sheet,
                crate::selectors::type_tag(TYPE_GENERIC),
                style,
            )
            .build(),
    );
    let root = ui.root();
    let parent = ui.append(root, Panel::new());
    let child = ui.append(parent, Panel::new());
    let shadowed = ui.append(parent, Panel::new());
    ui.set_local(shadowed, driver, 0.0);
    ui.invalidation.clear(PAINT);

    ui.set_local(root, driver, 2.0);
    assert_eq!(ui.resolved_value(child, background), Some(high));
    assert!(ui.invalidation().is_invalidated(child, PAINT));
    assert!(!ui.invalidation().is_invalidated(root, PAINT));
    assert!(!ui.invalidation().is_invalidated(shadowed, PAINT));

    ui.invalidation.clear(PAINT);
    ui.clear_local(root, driver);
    assert_eq!(ui.resolved_value(child, background), Some(None));
    assert!(ui.invalidation().is_invalidated(child, PAINT));
}

#[test]
fn a_painted_value_can_still_drive_layout_through_an_expression() {
    let mut ui = Ui::new();
    let props = *ui.properties();
    let style = StyleBuilder::new()
        .set_expr(props.font_size, expr::prop(props.value) * 8.0 + 12.0)
        .build();
    let selector = SelectorBuilder::new(SelectorStep::type_tag(TYPE_GENERIC)).build();
    ui.set_cascade(
        StyleCascadeBuilder::new()
            .push_rule(StyleOrigin::Base, selector, style)
            .build(),
    );
    let panel = ui.append(ui.root(), Panel::column(0.0));
    let label = ui.append(panel, Text::new("Level"));
    ui.invalidation.clear(LAYOUT);
    ui.set_local(panel, props.value, 0.5);
    assert_eq!(ui.resolved_value(label, props.font_size), Some(16.0));
    assert!(ui.invalidation().is_invalidated(label, LAYOUT));
}
