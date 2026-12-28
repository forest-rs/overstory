// Copyright 2026 the Overstory Authors
// SPDX-License-Identifier: Apache-2.0 OR MIT

use super::*;
use crate::channels::{ARRANGE, COMPOSE, GEOMETRY, LAYOUT, PAINT};
use crate::motion::{
    Animatable, AnimationTarget, ColorTransitionProperty, EffectClip, EffectKeyframe, EffectRule,
    EffectRules, EffectTriggerId, Interpolate, MotionSpec, PresentationSlot, PresentationTarget,
    PresentationValue, PresentationValueKind, TimingFunction, Transitions, millis,
};
use crate::pseudos::{
    PSEUDO_CHECKED, PSEUDO_DISABLED, PSEUDO_FOCUS_VISIBLE, PSEUDO_FOCUSED, PSEUDO_HOVER,
    PSEUDO_PRESSED, PSEUDO_SELECTED,
};
use crate::test_support::{
    pointer_down, pointer_leave, pointer_move, pointer_scroll, pointer_up, touch_cancel,
    touch_down, touch_up,
};
use crate::{
    CompositionPolicy, ElementRef, ElementRefSpecExt, ElementSpecExt, FocusChangeReason,
    KeyDispatchResult, Layout, Navigation, Phase, PointerEventKind, RangeSpecExt, RoutedEventKind,
    RoutedHandlerOptions, SurfaceSpecExt, TextSpecExt, TooltipSpecExt,
    binding::BindingOwner,
    layouts::LayoutPlacement,
    style::{
        StyleTokenSet, StyleVocabulary, SurfaceStyleExt, TYPE_GENERIC, TYPE_ROOT, UiResolveLookup,
    },
    template::{ControlTemplateSpecExt, TemplateContext, TemplateSlot},
};
use alloc::boxed::Box;
use alloc::string::String;
use core::time::Duration;
use frameclock::FrameDemand;
use imaging::record::{Command, Scene};
use kurbo::{Affine, Point, Rect, Size, Vec2};
use peniko::color::{ColorSpaceTag, DynamicColor, HueDirection, Srgb};
use peniko::{Brush, Color, InterpolationAlphaSpace};
use understory_property::{DependencyObject, DependencyObjectExt, PropertyMetadataBuilder};
use understory_style::{
    ClassId, PartTag, ResolveCx, ResourceKey, SelectorBuilder, SelectorStep, StyleBuilder,
    StyleCascadeBuilder, StyleOrigin, ThemeBuilder,
};

fn transition<T>(
    target: AnimationTarget<T>,
    duration: understory_timing::TimerDuration,
) -> Transitions
where
    T: Animatable,
{
    Transitions::new().target(target, MotionSpec::new(duration))
}

fn color_transition(
    property: impl ColorTransitionProperty,
    duration: understory_timing::TimerDuration,
) -> Transitions {
    Transitions::new().color(
        property,
        MotionSpec::new(duration).with_color_space(ColorSpaceTag::Srgb),
    )
}

mod content;
mod content_presenter;
mod direction;
mod events;
mod invalidation;
mod layout_composition;
mod layout_motion;
mod overlays;
mod presentation_motion;
mod properties;
mod runtime;
mod state_authoring;
mod style_text;
mod templates;
mod tree;

fn recorded_draws(ui: &Ui, element: ElementId) -> impl Iterator<Item = &imaging::record::Draw> {
    ui.composition
        .surface_for(element)
        .and_then(|id| ui.composition.surface(id))
        .into_iter()
        .flat_map(|scene| {
            scene.commands().iter().filter_map(move |command| {
                let Command::Draw(id) = command else {
                    return None;
                };
                Some(scene.draw_op(*id))
            })
        })
}

fn recorded_text_brush(ui: &Ui, element: ElementId) -> Option<&imaging::Brush> {
    recorded_draws(ui, element).find_map(|draw| match draw {
        imaging::record::Draw::GlyphRun(run) => Some(&run.brush),
        _ => None,
    })
}

fn assert_painted_text(ui: &mut Ui, element: ElementId, expected: &str) {
    use crate::controls::text::{text_layout, text_style};
    ui.compute_layout(Size::new(400.0, 120.0));
    ui.refresh_presentation_surfaces();
    let actual: Vec<_> = recorded_draws(ui, element)
        .filter_map(|draw| match draw {
            imaging::record::Draw::GlyphRun(run) => Some(&run.glyphs),
            _ => None,
        })
        .flatten()
        .map(|g| g.id)
        .collect();
    if expected.is_empty() {
        assert!(actual.is_empty());
        return;
    }
    let el = ui.get(element).unwrap();
    let layout =
        ui.text
            .borrow_mut()
            .shape(expected, &text_style(el, ui), text_layout(el, ui), None);
    let mut glyphs = Vec::new();
    for line in layout.lines() {
        for item in line.items() {
            if let parley::PositionedLayoutItem::GlyphRun(run) = item {
                glyphs.extend(run.glyphs().map(|g| g.id));
            }
        }
    }
    assert!(!glyphs.is_empty());
    assert_eq!(actual, glyphs, "expected painted text {expected:?}");
}

fn assert_button_text(ui: &mut Ui, button: ElementId, expected: &str) {
    let label = ui
        .part(button, crate::controls::button::PART_BUTTON_LABEL)
        .unwrap();
    assert_painted_text(ui, label, expected);
}

fn layer_x(ui: &Ui, thumb: ElementId) -> f64 {
    layer_origin(ui, thumb).x
}

fn layer_y(ui: &Ui, thumb: ElementId) -> f64 {
    layer_origin(ui, thumb).y
}

fn layer_origin(ui: &Ui, thumb: ElementId) -> Point {
    let layer = ui
        .composition
        .layer_for(thumb)
        .expect("element should have a composition layer");
    ui.composition_layers()
        .world_transform(layer)
        .transform_point(Point::ZERO)
        .expect("element layer transform should be affine")
}

fn assert_close(actual: f64, expected: f64) {
    assert!(
        (actual - expected).abs() < 0.001,
        "expected {expected}, got {actual}"
    );
}

fn assert_surface_padding(
    ui: &Ui,
    element: ElementId,
    top: f64,
    right: f64,
    bottom: f64,
    left: f64,
) {
    let element = ui.get(element).expect("element should be live");
    let padding = ui.properties().surface.padding_widths;
    assert_eq!(element.get_local_value(padding.top), Some(&top));
    assert_eq!(element.get_local_value(padding.right), Some(&right));
    assert_eq!(element.get_local_value(padding.bottom), Some(&bottom));
    assert_eq!(element.get_local_value(padding.left), Some(&left));
}

fn assert_layout_spacing_has_no_padding(ui: &Ui, element: ElementId) {
    let element = ui.get(element).expect("element should be live");
    if let Some(spacing) = element.get_local_value(ui.properties().layout_spacing) {
        assert!(
            !spacing.inspection_summary().contains("padding"),
            "layout spacing should not carry box padding"
        );
    }
}

fn slider_value(ui: &Ui, slider: ElementId) -> Option<f64> {
    ui.get(slider)
        .and_then(|el| el.get_local_value(ui.properties().value).copied())
}
