// Copyright 2026 the Overstory Authors
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! A single retained element. Values and accessibility use Hz throughout.
//! Only pointer movement and the dial face use logarithmic coordinates.

use std::f64::consts::PI;

use overstory::accesskit::{
    Action as AccessAction, ActionData, ActionRequest, Node, Orientation, Role,
};
use overstory::controls::edit::{NumericEditor, ValueEdit};
use overstory::{
    AccessibilityContext, Affine, AppendSpec, ClickEvent, Color, CursorIcon, DragEvent, Element,
    ElementId, ElementRef, GlyphPixelSnap, KeyEvent, Layout, PaintContext, Painter, Slider, Stroke,
    TextAlign, Ui, Widget, WidgetEventContext,
};
use peniko::kurbo::{Arc, BezPath, Circle, Line, Vec2};
use ui_events::keyboard::{Key, KeyState, NamedKey};

use super::{GOLD, MINT, frequency};

const FACE: f64 = 206.;
const READOUT: f64 = 46.;
pub(super) const MIN: f64 = 20.;
pub(super) const MAX: f64 = 20_000.;
pub(super) const DEFAULT_HZ: f64 = 800.;

fn position(hz: f64) -> f64 {
    (hz / MIN).log10() / 3.
}

fn hz_at(t: f64) -> f64 {
    MIN * (MAX / MIN).powf(t.clamp(0., 1.))
}

#[derive(Debug)]
pub(super) struct Knob {
    editor: NumericEditor,
    movement: f64,
    depth: ElementRef<Slider>,
}

impl AppendSpec for Knob {
    fn append_to(self, ui: &mut Ui, parent: ElementId) -> ElementId {
        let id = ui.append_widget(parent, Box::new(self));
        ui.set_layout(id, Layout::new().logical_size(FACE, FACE + READOUT));
        ui.set_focusable(id, true);
        let props = *ui.properties();
        ui.set_local(id, props.font_size, 30.);
        ui.set_local(id, props.text_align, TextAlign::Center);
        ui.set_local(id, props.minimum, MIN);
        ui.set_local(id, props.maximum, MAX);
        ui.set_local(id, props.value, DEFAULT_HZ);
        id
    }
}

impl Knob {
    pub(super) fn new(
        depth: ElementRef<Slider>,
        on_edit: impl FnMut(&mut Ui, ValueEdit<f64>) + 'static,
    ) -> Self {
        Self {
            editor: NumericEditor::new(on_edit),
            movement: 0.,
            depth,
        }
    }
}

fn current(ctx: &WidgetEventContext<'_>) -> f64 {
    ctx.resolved_value(ctx.id(), ctx.properties().value)
        .unwrap_or(DEFAULT_HZ)
}

impl Widget for Knob {
    fn cursor_icon(&self, _: &Element) -> Option<CursorIcon> {
        Some(CursorIcon::NsResize)
    }

    fn handle_drag(&mut self, ctx: &mut WidgetEventContext<'_>, event: DragEvent<'_>) {
        if !event.is_target() || !ctx.is_enabled(ctx.id()) {
            return;
        }
        let initial = self.editor.drag_start(ctx).unwrap_or_else(|| {
            self.movement = 0.;
            current(ctx)
        });
        let distance = if event.modifiers.shift() { 1800. } else { 180. };
        let origin = position(initial);
        self.movement = (self.movement - event.delta.y / distance).clamp(-origin, 1. - origin);
        // Return exactly to the start, even after a change in sensitivity.
        let next = if self.movement.abs() < 1e-12 {
            initial
        } else {
            hz_at(origin + self.movement)
        };
        self.editor.preview(ctx, event, next);
    }

    fn handle_click(&mut self, ctx: &mut WidgetEventContext<'_>, event: ClickEvent<'_>) {
        if event.is_target() && event.count() == 2 && ctx.is_enabled(ctx.id()) {
            self.editor.commit(ctx, DEFAULT_HZ);
            event.mark_handled();
        }
    }

    fn handle_key(&mut self, ctx: &mut WidgetEventContext<'_>, event: KeyEvent<'_>) {
        if !event.is_target() || !ctx.is_enabled(ctx.id()) || event.key.state != KeyState::Down {
            return;
        }
        let step = if event.key.modifiers.shift() {
            0.001
        } else {
            0.01
        };
        let t = position(current(ctx));
        let next = match event.key.key {
            Key::Named(NamedKey::ArrowUp | NamedKey::ArrowRight) => hz_at(t + step),
            Key::Named(NamedKey::ArrowDown | NamedKey::ArrowLeft) => hz_at(t - step),
            Key::Named(NamedKey::Home) => MIN,
            Key::Named(NamedKey::End) => MAX,
            _ => return,
        };
        self.editor.commit(ctx, next);
        event.mark_handled();
    }

    fn accessibility_role(&self, _: &Element, _: &AccessibilityContext<'_>) -> Option<Role> {
        Some(Role::Slider)
    }

    fn configure_accessibility(
        &self,
        element: &Element,
        ctx: &AccessibilityContext<'_>,
        node: &mut Node,
    ) {
        ctx.apply_numeric_range(element, node);
        node.set_label("Filter cutoff");
        node.set_value(frequency(ctx.numeric_value(element)));
        node.set_orientation(Orientation::Vertical);
        if ctx.is_enabled(element.id()) {
            node.add_action(AccessAction::Increment);
            node.add_action(AccessAction::Decrement);
            node.add_action(AccessAction::SetValue);
        }
    }

    fn handle_accessibility_action(
        &mut self,
        ctx: &mut WidgetEventContext<'_>,
        request: &ActionRequest,
    ) -> bool {
        if !ctx.is_enabled(ctx.id()) {
            return false;
        }
        let t = position(current(ctx));
        let next = match (&request.action, &request.data) {
            (AccessAction::Increment, _) => hz_at(t + 0.01),
            (AccessAction::Decrement, _) => hz_at(t - 0.01),
            (AccessAction::SetValue, Some(ActionData::NumericValue(v))) if v.is_finite() => *v,
            _ => return false,
        };
        self.editor.commit(ctx, next);
        true
    }

    fn paint(&self, element: &Element, ctx: &PaintContext<'_>, painter: &mut Painter<'_>) {
        let center = ctx.bounds.center() - Vec2::new(0., READOUT / 2.);
        let hz = ctx.get_value(element, ctx.properties.value);
        let t = position(hz);
        let readout = ctx.shape_text(element, &frequency(hz), ctx.bounds.width());
        let y = ctx.bounds.height() - f64::from(readout.height());
        readout.draw(
            painter,
            Affine::translate((0., y)),
            &MINT.into(),
            GlyphPixelSnap::Hinted,
        );
        let angle = |v: f64| PI * (0.75 + 1.5 * v);
        let at = |v: f64, r: f64| center + Vec2::from_angle(angle(v)) * r;
        let arc = |a: f64, b: f64, r: f64| {
            Arc::new(center, Vec2::new(r, r), angle(a), angle(b) - angle(a), 0.)
        };
        let mut ticks = BezPath::new();
        for i in 0..=40 {
            let v = f64::from(i) / 40.;
            ticks.move_to(at(v, 87.));
            ticks.line_to(at(v, if i % 5 == 0 { 96. } else { 91. }));
        }
        painter
            .stroke(&ticks, &Stroke::new(1.5), Color::from_rgb8(123, 139, 158))
            .draw();
        painter
            .stroke(
                arc(0., 1., 75.),
                &Stroke::new(7.),
                Color::from_rgb8(46, 58, 73),
            )
            .draw();
        if t > 0. {
            painter
                .stroke(arc(0., t, 75.), &Stroke::new(7.), MINT)
                .draw();
        }
        // Reading another widget's resolved value subscribes this scene
        // to changes, including automation and undo.
        let depth = self
            .depth
            .current_id()
            .and_then(|id| ctx.element(id))
            .map_or(0., |slider| ctx.get_value(slider, ctx.properties.value));
        if depth > 0. {
            painter
                .stroke(
                    arc((t - depth).max(0.), (t + depth).min(1.), 82.),
                    &Stroke::new(2.5),
                    GOLD,
                )
                .draw();
        }
        painter
            .fill(Circle::new(center, 62.), Color::from_rgb8(12, 17, 25))
            .draw();
        painter
            .fill(Circle::new(center, 57.), Color::from_rgb8(47, 58, 72))
            .draw();
        painter
            .stroke(
                Circle::new(center, 57.),
                &Stroke::new(1.5),
                Color::from_rgb8(74, 88, 104),
            )
            .draw();
        painter
            .stroke(Line::new(at(t, 27.), at(t, 52.)), &Stroke::new(4.), MINT)
            .draw();
        painter.fill(Circle::new(at(t, 75.), 5.), MINT).draw();
        if element
            .pseudos()
            .contains(&overstory::pseudos::PSEUDO_FOCUS_VISIBLE)
        {
            painter
                .stroke(Circle::new(center, 101.), &Stroke::new(2.), MINT)
                .draw();
        }
    }
}
