// Copyright 2026 the Overstory Authors
// SPDX-License-Identifier: Apache-2.0 OR MIT

use super::*;

#[test]
fn numeric_value_writes_use_property_metadata_coercion() {
    let mut ui = Ui::new();
    let root = ui.root();

    ui.set_local(root, ui.properties().minimum, 10.0);
    ui.set_local(root, ui.properties().maximum, 20.0);
    ui.set_local(root, ui.properties().value, 30.0);

    assert_eq!(
        ui.get(root)
            .and_then(|element| element.get_local_value(ui.properties().value)),
        Some(&20.0),
    );
}

#[test]
fn changing_a_range_bound_recoerces_the_stored_value() {
    let mut ui = Ui::new();
    let root = ui.root();

    ui.set_local(root, ui.properties().maximum, 10.0);
    ui.set_local(root, ui.properties().value, 8.0);
    ui.set_local(root, ui.properties().minimum, 9.0);

    assert_eq!(
        ui.get(root)
            .and_then(|element| element.get_local_value(ui.properties().value)),
        Some(&9.0),
    );
}

#[test]
fn set_local_marks_paint_dirty() {
    let mut ui = Ui::new();
    let root = ui.root();
    let bounds = ui.properties().bounds;
    let background = ui.properties().surface.background;

    let _ = ui
        .invalidation
        .drain_sorted(PAINT)
        .collect::<Vec<ElementId>>();

    ui.set_local(root, bounds, Rect::new(0.0, 0.0, 100.0, 50.0));
    assert!(ui.invalidation().is_invalidated(root, PAINT));

    ui.invalidation.clear(PAINT);
    ui.set_local(root, bounds, Rect::new(0.0, 0.0, 100.0, 50.0));
    assert!(!ui.invalidation().is_invalidated(root, PAINT));

    ui.set_local(
        root,
        background,
        Some(Brush::Solid(Color::from_rgba8(0, 0, 0, 0xff))),
    );
    assert!(ui.invalidation().is_invalidated(root, PAINT));
}

#[test]
fn clear_local_removes_override_and_reveals_styled_value() {
    let mut ui = Ui::new();
    let root = ui.root();
    let background = ui.properties().surface.background;
    let styled = Some(Brush::Solid(Color::from_rgba8(0x24, 0x78, 0xff, 0xff)));
    let local = Some(Brush::Solid(Color::from_rgba8(0xff, 0x44, 0x55, 0xff)));
    let style = StyleBuilder::new().set(background, styled.clone()).build();
    let selector = SelectorBuilder::new(SelectorStep::type_tag(TYPE_ROOT)).build();
    let cascade = StyleCascadeBuilder::new()
        .push_rule(StyleOrigin::Base, selector, style)
        .build();
    ui.set_cascade(cascade);
    ui.set_local(root, background, local.clone());
    assert_eq!(
        ui.resolve_value_for(ui.get(root).unwrap(), background),
        local
    );

    ui.invalidation.clear(PAINT);
    assert!(ui.clear_local(root, background));

    assert_eq!(ui.get(root).unwrap().get_local_value(background), None);
    assert_eq!(
        ui.resolve_value_for(ui.get(root).unwrap(), background),
        styled
    );
    assert!(ui.invalidation().is_invalidated(root, PAINT));
}

#[test]
fn surface_background_only_invalidates_paint() {
    let mut ui = Ui::new();
    let root = ui.root();
    ui.invalidation.clear(LAYOUT);
    ui.invalidation.clear(GEOMETRY);
    ui.invalidation.clear(PAINT);

    ui.set_local(
        root,
        ui.properties().surface.background,
        Some(Brush::Solid(Color::from_rgba8(0x22, 0x33, 0x44, 0xff))),
    );

    assert!(!ui.invalidation().is_invalidated(root, LAYOUT));
    assert!(!ui.invalidation().is_invalidated(root, GEOMETRY));
    assert!(ui.invalidation().is_invalidated(root, PAINT));
}

#[test]
fn surface_corner_shape_invalidates_geometry_without_layout() {
    let mut ui = Ui::new();
    let root = ui.root();
    ui.invalidation.clear(LAYOUT);
    ui.invalidation.clear(GEOMETRY);
    ui.invalidation.clear(PAINT);

    ui.set_local(
        root,
        ui.properties().surface.corner_shapes.top_left,
        crate::CornerShape::Bevel,
    );

    assert!(!ui.invalidation().is_invalidated(root, LAYOUT));
    assert!(ui.invalidation().is_invalidated(root, GEOMETRY));
    assert!(ui.invalidation().is_invalidated(root, PAINT));
}

#[test]
fn surface_inset_properties_invalidate_layout() {
    let mut ui = Ui::new();
    let root = ui.root();
    ui.invalidation.clear(LAYOUT);
    ui.invalidation.clear(GEOMETRY);
    ui.invalidation.clear(PAINT);

    ui.set_local(root, ui.properties().surface.padding_widths.left, 12.0);

    assert!(ui.invalidation().is_invalidated(root, LAYOUT));
    assert!(ui.invalidation().is_invalidated(root, GEOMETRY));
    assert!(ui.invalidation().is_invalidated(root, PAINT));
}

#[test]
fn surface_border_style_invalidates_layout() {
    let mut ui = Ui::new();
    let root = ui.root();
    ui.invalidation.clear(LAYOUT);
    ui.invalidation.clear(GEOMETRY);
    ui.invalidation.clear(PAINT);

    ui.set_local(
        root,
        ui.properties().surface.border_styles.left,
        crate::BorderStyle::Solid,
    );

    assert!(ui.invalidation().is_invalidated(root, LAYOUT));
    assert!(ui.invalidation().is_invalidated(root, GEOMETRY));
    assert!(ui.invalidation().is_invalidated(root, PAINT));
}

#[test]
fn styled_surface_inset_properties_invalidate_layout() {
    const PADDED: ClassId = ClassId(0xB0D);

    let mut ui = Ui::new();
    let root = ui.root();
    let style = StyleBuilder::new()
        .set(ui.properties().surface.padding_widths.left, 12.0_f64)
        .build();
    let selector =
        SelectorBuilder::new(SelectorStep::type_tag(TYPE_ROOT).with_class(PADDED)).build();
    let cascade = StyleCascadeBuilder::new()
        .push_rule(StyleOrigin::Base, selector, style)
        .build();
    ui.set_cascade(cascade);
    ui.invalidation.clear(LAYOUT);
    ui.invalidation.clear(GEOMETRY);
    ui.invalidation.clear(PAINT);

    ui.add_class(root, PADDED);

    assert!(ui.invalidation().is_invalidated(root, LAYOUT));
    assert!(ui.invalidation().is_invalidated(root, GEOMETRY));
    assert!(ui.invalidation().is_invalidated(root, PAINT));
}

#[test]
fn styled_surface_corner_shape_invalidates_geometry_without_layout() {
    const SHAPED: ClassId = ClassId(0xB0E);

    let mut ui = Ui::new();
    let root = ui.root();
    let style = StyleBuilder::new()
        .set(
            ui.properties().surface.corner_shapes.top_left,
            crate::CornerShape::Bevel,
        )
        .build();
    let selector =
        SelectorBuilder::new(SelectorStep::type_tag(TYPE_ROOT).with_class(SHAPED)).build();
    let cascade = StyleCascadeBuilder::new()
        .push_rule(StyleOrigin::Base, selector, style)
        .build();
    ui.set_cascade(cascade);
    ui.invalidation.clear(LAYOUT);
    ui.invalidation.clear(GEOMETRY);
    ui.invalidation.clear(PAINT);

    ui.add_class(root, SHAPED);

    assert!(!ui.invalidation().is_invalidated(root, LAYOUT));
    assert!(ui.invalidation().is_invalidated(root, GEOMETRY));
    assert!(ui.invalidation().is_invalidated(root, PAINT));
}

#[test]
fn geometry_channel_cascades_to_paint_and_drains_during_refresh() {
    let mut ui = Ui::new();
    let root = ui.root();

    ui.mark_channels(root, GEOMETRY.into());

    assert!(ui.invalidation().is_invalidated(root, GEOMETRY));
    assert!(ui.invalidation().is_invalidated(root, PAINT));
    assert!(ui.invalidation().is_invalidated(root, COMPOSE));

    ui.refresh_presentation_surfaces();

    assert!(!ui.invalidation().is_invalidated(root, GEOMETRY));
    assert!(!ui.invalidation().is_invalidated(root, PAINT));
    assert_eq!(ui.frame_stats().geometry_elements, 1);
}

#[test]
fn arrange_channel_cascades_to_geometry_without_layout() {
    let mut ui = Ui::new();
    let root = ui.root();

    ui.mark_channels(root, ARRANGE.into());

    assert!(!ui.invalidation().is_invalidated(root, LAYOUT));
    assert!(ui.invalidation().is_invalidated(root, ARRANGE));
    assert!(ui.invalidation().is_invalidated(root, GEOMETRY));
    assert!(ui.invalidation().is_invalidated(root, PAINT));
    assert!(ui.invalidation().is_invalidated(root, COMPOSE));
}

#[test]
fn layout_channel_cascades_to_arrange() {
    let mut ui = Ui::new();
    let root = ui.root();

    ui.mark_channels(root, LAYOUT.into());

    assert!(ui.invalidation().is_invalidated(root, LAYOUT));
    assert!(ui.invalidation().is_invalidated(root, ARRANGE));
    assert!(ui.invalidation().is_invalidated(root, GEOMETRY));
    assert!(ui.invalidation().is_invalidated(root, PAINT));
    assert!(ui.invalidation().is_invalidated(root, COMPOSE));
}

#[test]
fn paint_drains_dirty_and_emits_output() {
    let mut ui = Ui::new();
    let root = ui.root();
    let layout_prop = ui.properties().layout;
    let background = ui.properties().surface.background;

    ui.set_local(root, layout_prop, Layout::new().logical_size(10.0, 10.0));
    ui.set_local(
        root,
        background,
        Some(Brush::Solid(Color::from_rgba8(0xff, 0, 0, 0xff))),
    );
    ui.compute_layout(Size::new(100.0, 100.0));

    let mut output = Scene::new();
    ui.paint(&mut output);

    assert!(!ui.invalidation().has_invalidated(PAINT));
    assert!(!output.is_empty());
}

#[test]
fn paint_skips_zero_area_elements() {
    let mut ui = Ui::new();
    let root = ui.root();
    let background = ui.properties().surface.background;

    ui.set_local(
        root,
        background,
        Some(Brush::Solid(Color::from_rgba8(0xff, 0, 0, 0xff))),
    );

    let mut output = Scene::new();
    ui.paint(&mut output);
    assert!(output.is_empty(), "zero-area element should record nothing");
}

#[test]
fn bound_range_changes_notify_bindings_of_the_coerced_value() {
    let mut ui = Ui::new();
    let root = ui.root();
    let target = ui.append(root, crate::Panel::new());
    ui.set_local(target, ui.properties().maximum, 10.0);
    let value = ui.properties().value;
    ui.set_local(root, ui.properties().maximum, 10.0);
    ui.set_local(root, value, 3.0);
    let minimum = ui.local_state(1.0);
    ui.bind(
        minimum.endpoint(),
        Ui::element_endpoint(root, ui.properties().minimum),
    )
    .unwrap();
    ui.bind(
        Ui::element_endpoint(root, value),
        Ui::element_endpoint(target, value),
    )
    .unwrap();
    ui.try_flush_bindings().unwrap();
    assert_eq!(ui.resolved_value(target, value), Some(3.0));

    ui.set_local_state(minimum, 5.0);
    ui.try_flush_bindings().unwrap();
    assert_eq!(ui.resolved_value(root, value), Some(5.0));
    ui.try_flush_bindings().unwrap();
    assert_eq!(ui.resolved_value(target, value), Some(5.0));
    assert_eq!(
        ui.try_flush_bindings()
            .unwrap()
            .forward()
            .evaluated_bindings(),
        0
    );
}

#[test]
fn numeric_value_only_runs_measure_for_widgets_that_need_it() {
    #[derive(Debug)]
    struct Gauge;

    impl Widget for Gauge {
        fn measure(
            &self,
            element: &Element,
            ctx: &crate::MeasureContext<'_>,
            _: crate::MeasureConstraints,
        ) -> Option<Size> {
            Some(Size::new(
                100. * ctx.get_value(element, ctx.properties.value),
                8.,
            ))
        }
    }

    let mut ui = Ui::new();
    let viewport = Size::new(200., 80.);
    let root = ui.root();
    ui.set_layout(root, Layout::row(0.).logical_size(200., 80.));
    let gauge = ui.append_widget(root, Box::new(Gauge));
    let source = ui.local_state(0.25);
    let value = ui.properties().value;
    ui.bind(source.endpoint(), Ui::element_endpoint(gauge, value))
        .unwrap();
    ui.compute_layout(viewport);
    assert_eq!(ui.effective_bounds(gauge).width(), 25.);
    source.set(&mut ui, 0.75);
    ui.compute_layout(viewport);
    assert_eq!(ui.effective_bounds(gauge).width(), 75.);
    ui.set_local(gauge, value, 0.75);
    assert!(!ui.invalidation().has_invalidated(LAYOUT));
}

#[test]
fn arrange_and_realization_track_separate_conditional_reads() {
    use crate::inspection::PropertyReadPhase::{Arrange, Realize};

    #[derive(Debug)]
    struct Probe(ElementId, ElementId);
    impl Widget for Probe {
        fn arrange(&mut self, ctx: &mut crate::ArrangeContext<'_>) -> crate::ArrangeResult {
            let ui = ctx.ui();
            let value = ui.properties().value;
            let source = if ui.resolved_value(ctx.id(), value) == Some(0.) {
                self.0
            } else {
                self.1
            };
            let _ = ui.resolved_value(source, value);
            crate::ArrangeResult::UNCHANGED
        }
        fn realize_elements(
            &mut self,
            ctx: &mut crate::ElementRealizeContext<'_>,
        ) -> crate::ElementRealizeResult {
            let ui = ctx.ui();
            let _ = ui.resolved_value(self.0, ui.properties().opacity);
            crate::ElementRealizeResult::UNCHANGED
        }
    }
    let mut ui = Ui::new();
    let a = ui.insert_child(ui.root());
    let b = ui.insert_child(ui.root());
    let reader = ui.append_widget(ui.root(), Box::new(Probe(a, b)));
    let viewport = Size::new(100., 80.);
    let value = ui.properties().value;
    ui.compute_layout(viewport);
    let opacity = ui.properties().opacity;
    assert_eq!(ui.property_readers(a, value), [(reader, Arrange)]);
    assert_eq!(ui.property_readers(a, opacity), [(reader, Realize)]);
    assert!(ui.property_readers(b, value).is_empty());
    ui.set_local(reader, value, 1.);
    ui.compute_layout(viewport);
    assert!(ui.property_readers(a, value).is_empty());
    assert_eq!(ui.property_readers(a, opacity), [(reader, Realize)]);
    assert_eq!(ui.property_readers(b, value), [(reader, Arrange)]);
    ui.set_local(a, value, 0.7);
    assert!(!ui.invalidation().is_invalidated(reader, LAYOUT));
    ui.set_local(a, opacity, 0.5);
    assert!(ui.invalidation().is_invalidated(reader, LAYOUT));
    assert!(!ui.invalidation().is_invalidated(a, LAYOUT));
}

#[test]
fn replacing_widget_retires_measurement_inputs() {
    use crate::inspection::PropertyReadPhase::{Measure, Paint};
    #[derive(Debug)]
    struct Gauge;
    impl Widget for Gauge {
        fn measure(
            &self,
            element: &Element,
            ctx: &crate::MeasureContext<'_>,
            _: crate::MeasureConstraints,
        ) -> Option<Size> {
            Some(Size::new(
                100. * ctx.get_value(element, ctx.properties.value),
                8.,
            ))
        }
    }
    #[derive(Debug)]
    struct Empty;
    impl Widget for Empty {}
    #[derive(Debug)]
    struct Meter(ElementId);
    impl Widget for Meter {
        fn paint(&self, _: &Element, ctx: &crate::PaintContext<'_>, _: &mut crate::Painter<'_>) {
            let _ = ctx.get_value(ctx.element(self.0).unwrap(), ctx.properties.value);
        }
    }
    let mut ui = Ui::new();
    let root = ui.root();
    let size = Size::new(200., 80.);
    ui.set_layout(root, Layout::row(0.).logical_size(200., 80.));
    let id = ui.append_widget(root, Box::new(Gauge));
    let value = ui.properties().value;
    ui.set_local(id, value, 0.5);
    let meter = ui.append_widget(root, Box::new(Meter(id)));
    ui.set_layout(meter, Layout::new().logical_size(20., 20.));
    ui.compute_layout(size);
    ui.refresh_presentation_surfaces();
    assert_eq!(
        ui.property_readers(id, value),
        [(id, Measure), (meter, Paint)]
    );
    ui.replace_widget(id, Box::new(Empty), LAYOUT.into());
    assert_eq!(ui.property_readers(id, value), [(meter, Paint)]);
    ui.compute_layout(size);
    ui.refresh_presentation_surfaces();
    ui.set_local(id, value, 0.3);
    assert!(
        !ui.invalidation().has_invalidated(LAYOUT),
        "Stale layout work after replacement: {:?}",
        ui.property_readers(id, value)
    );
    assert!(ui.invalidation().is_invalidated(meter, PAINT));
}

#[test]
fn channel_free_property_wakes_only_its_readers_on_change() {
    use crate::inspection::PropertyReadPhase::Paint;
    use understory_property::{Property, PropertyMetadataBuilder};
    #[derive(Debug)]
    struct Meter(ElementId, Property<f64>);
    impl Widget for Meter {
        fn paint(&self, _: &Element, ctx: &crate::PaintContext<'_>, _: &mut crate::Painter<'_>) {
            let _ = ctx.get_value(ctx.element(self.0).unwrap(), self.1);
        }
    }

    let mut ui = Ui::new();
    let signal = ui
        .registry_mut()
        .register("Signal", PropertyMetadataBuilder::new(0.0).build());
    let root = ui.root();
    let source = ui.append(root, crate::Panel::new());
    let meter = ui.append_widget(root, Box::new(Meter(source, signal)));
    ui.set_layout(meter, Layout::new().logical_size(20., 20.));
    ui.compute_layout(Size::new(200., 80.));
    ui.refresh_presentation_surfaces();
    ui.set_local(source, signal, 0.5);
    assert!(ui.invalidation().is_invalidated(meter, PAINT));
    assert_eq!(ui.property_readers(source, signal), [(meter, Paint)]);
    assert_eq!(ui.property_inputs(meter, Paint), [(source, signal.id())]);
    assert!(!ui.invalidation().is_invalidated(source, PAINT));
    assert!(!ui.invalidation().has_invalidated(LAYOUT));
    ui.refresh_presentation_surfaces();
    ui.set_local(source, signal, 0.5);
    assert!(!ui.invalidation().has_invalidated(PAINT));
    assert!(ui.clear_local(source, signal));
    assert!(ui.invalidation().is_invalidated(meter, PAINT));
}

#[test]
fn default_valued_override_masks_and_reveals_styled_opacity() {
    use crate::channels::COMPOSE;
    let mut ui = Ui::new();
    let root = ui.root();
    let opacity = ui.properties().opacity;
    let style = StyleBuilder::new().set(opacity, 0.5).build();
    let selector = SelectorBuilder::new(SelectorStep::type_tag(TYPE_ROOT)).build();
    ui.set_cascade(
        StyleCascadeBuilder::new()
            .push_rule(StyleOrigin::Base, selector, style)
            .build(),
    );
    assert_eq!(ui.resolved_value(root, opacity), Some(0.5));
    ui.invalidation.clear(COMPOSE);
    ui.set_local(root, opacity, 1.0);
    assert_eq!(ui.resolved_value(root, opacity), Some(1.0));
    assert!(ui.invalidation().is_invalidated(root, COMPOSE));
    ui.invalidation.clear(COMPOSE);
    ui.set_local(root, opacity, 1.0);
    assert!(!ui.invalidation().is_invalidated(root, COMPOSE));
    assert!(ui.clear_local(root, opacity));
    assert_eq!(ui.resolved_value(root, opacity), Some(0.5));
    assert!(ui.invalidation().is_invalidated(root, COMPOSE));
}
