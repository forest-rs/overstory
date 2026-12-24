// Copyright 2026 the Overstory Authors
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Default slider template and tick projection.

use alloc::{format, string::String};

use understory_axis::{
    AxisMapping1D, AxisRuler1D, AxisRulerMark, AxisRulerOptions, AxisScale1D, AxisScaleOptions,
    AxisSubdivisionPolicy, AxisTickKind,
};

use crate::controls::support::{control_size, read_local_or};
use crate::element::ElementId;
use crate::layouts::{LayoutPlacement, LayoutSize};
use crate::template::{Template, TemplateContext, TemplateItemKey};
use crate::ui::Ui;

use super::behavior::thumb_left_for_value;
use super::ids::{
    CLASS_SLIDER_MAJOR_TICK, CLASS_SLIDER_MINOR_TICK, LABEL_CHAR_WIDTH, LABEL_MIN_WIDTH, LABEL_TOP,
    MAJOR_TICK_HEIGHT, MINOR_TICK_HEIGHT, SLIDER_HEIGHT, SLIDER_WIDTH, SLOT_SLIDER_AXIS,
    SLOT_SLIDER_THUMB, SLOT_SLIDER_TICK, SLOT_SLIDER_TICK_LABEL, SLOT_SLIDER_TRACK, THUMB_DIAMETER,
    TICK_TOP, TICK_WIDTH, TRACK_HEIGHT,
};

static SLIDER_TEMPLATE: SliderTemplate = SliderTemplate;

pub(crate) fn default_slider_template() -> crate::template::ControlTemplate {
    crate::template::ControlTemplate::from_static(&SLIDER_TEMPLATE)
}

#[derive(Debug, Default)]
struct SliderTemplate;

impl Template for SliderTemplate {
    fn instantiate(&self, cx: &mut TemplateContext<'_>) {
        let owner = cx.owner();
        let value_prop = cx.properties().value;
        let min_prop = cx.properties().minimum;
        let max_prop = cx.properties().maximum;
        let text_prop = cx.properties().text;

        // Track: full width, vertically centered.
        let track = cx.surface_slot(SLOT_SLIDER_TRACK);
        let track_inset_y = (SLIDER_HEIGHT - TRACK_HEIGHT) / 2.0;
        cx.set_layout_placement(track, LayoutPlacement::absolute_at(0.0, track_inset_y));
        cx.set_layout_size(track, control_size(true, SLIDER_WIDTH, TRACK_HEIGHT));

        let axis = cx.surface_slot(SLOT_SLIDER_AXIS);
        cx.set_layout_placement(axis, LayoutPlacement::absolute());
        cx.set_layout_size(axis, control_size(true, SLIDER_WIDTH, SLIDER_HEIGHT));
        let initial = RulerLayout {
            axis,
            width: SLIDER_WIDTH,
            rtl: false,
        };
        let min = cx.read_local_or(owner, min_prop, 0.0);
        let max = cx.read_local_or(owner, max_prop, 1.0);
        let ruler = slider_ruler(min, max);
        for (index, mark) in ruler
            .marks()
            .iter()
            .copied()
            .filter(|mark| ruler_mark_in_view(&ruler, *mark))
            .enumerate()
        {
            let key = tick_key(index);
            let class = tick_class(mark.kind);
            let tick = cx.keyed_surface_slot(SLOT_SLIDER_TICK, key);
            cx.add_class(tick, class);
            cx.set_layout_placement(tick, initial.placement(mark, TICK_WIDTH, TICK_TOP));
            cx.set_layout_size(tick, tick_size(mark));

            if mark.labeled {
                let label = cx.keyed_text_slot(SLOT_SLIDER_TICK_LABEL, key);
                cx.add_class(label, class);
                let content = format_tick_value(mark.value);
                cx.set_layout_placement(
                    label,
                    initial.placement(mark, label_width(&content), LABEL_TOP),
                );
                cx.set_layout_size(label, tick_label_size(&content));
                cx.set_local(label, text_prop, content);
            }
        }

        // Thumb: absolute, recomputed left whenever Value changes.
        let thumb = cx.surface_slot(SLOT_SLIDER_THUMB);
        let thumb_top = (SLIDER_HEIGHT - THUMB_DIAMETER) / 2.0;
        let initial_left = thumb_left_for_value(
            cx.read_local_or(owner, value_prop, 0.0),
            cx.read_local_or(owner, min_prop, 0.0),
            cx.read_local_or(owner, max_prop, 1.0),
        );
        cx.set_layout_placement(thumb, LayoutPlacement::absolute_at(initial_left, thumb_top));
        cx.set_layout_size(thumb, LayoutSize::logical(THUMB_DIAMETER, THUMB_DIAMETER));
    }
}

fn slider_ruler(min: f64, max: f64) -> AxisRuler1D {
    // Keep the keyed marks stable across resizes. Project these normalized
    // positions onto the thumb travel when the track is arranged.
    let mapping = AxisMapping1D::linear(0.0..1.0, min..max);
    let scale = AxisScale1D::from_mapping(&mapping, slider_scale_options());
    AxisRuler1D::from_mapping(&mapping, &scale, slider_ruler_options())
}

fn slider_scale_options() -> AxisScaleOptions {
    AxisScaleOptions {
        target_major_spacing_px: 0.5,
        medium_label_min_spacing_px: 0.0,
        subdivision_policy: AxisSubdivisionPolicy::Fixed(2),
        ..AxisScaleOptions::default()
    }
}

fn slider_ruler_options() -> AxisRulerOptions {
    AxisRulerOptions {
        major_mark_extent: MAJOR_TICK_HEIGHT,
        medium_mark_extent: MINOR_TICK_HEIGHT,
        minor_mark_extent: MINOR_TICK_HEIGHT,
    }
}

fn ruler_mark_in_view(ruler: &AxisRuler1D, mark: AxisRulerMark) -> bool {
    let span = ruler.view_span();
    const EPSILON: f64 = 1e-6;
    mark.view_position >= span.start - EPSILON && mark.view_position <= span.end + EPSILON
}

fn tick_size(mark: AxisRulerMark) -> LayoutSize {
    LayoutSize::logical(TICK_WIDTH, mark.mark_extent)
}

fn tick_label_size(label: &str) -> LayoutSize {
    LayoutSize::logical(label_width(label), SLIDER_HEIGHT - LABEL_TOP)
}

fn label_width(label: &str) -> f64 {
    let chars = u16::try_from(label.chars().count()).unwrap_or(u16::MAX);
    (f64::from(chars) * LABEL_CHAR_WIDTH).max(LABEL_MIN_WIDTH)
}

fn tick_class(kind: AxisTickKind) -> understory_style::ClassId {
    match kind {
        AxisTickKind::Major => CLASS_SLIDER_MAJOR_TICK,
        AxisTickKind::Medium | AxisTickKind::Minor => CLASS_SLIDER_MINOR_TICK,
    }
}

pub(super) fn format_tick_value(value: f64) -> String {
    let mut label = format!("{value:.2}");
    while label.contains('.') && label.ends_with('0') {
        label.pop();
    }
    if label.ends_with('.') {
        label.pop();
    }
    label
}

/// The axis ID changes when the template expands again at the same size.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct RulerLayout {
    axis: ElementId,
    width: f64,
    rtl: bool,
}

impl RulerLayout {
    pub(super) fn for_slider(ui: &Ui, slider: ElementId) -> Option<Self> {
        let instance = ui.template_instance(slider)?;
        if instance.template_id() != default_slider_template().id() {
            return None;
        }
        let axis = ui.slot(slider, SLOT_SLIDER_AXIS)?;
        Some(Self {
            axis,
            width: ui.effective_bounds(axis).width(),
            rtl: ui.layout_direction(slider)?.is_rtl(),
        })
    }

    fn placement(self, mark: AxisRulerMark, width: f64, top: f64) -> LayoutPlacement {
        let fraction = if self.rtl {
            1.0 - mark.view_position
        } else {
            mark.view_position
        };
        let center = THUMB_DIAMETER / 2.0 + fraction * (self.width - THUMB_DIAMETER).max(0.0);
        let left = (center - width / 2.0).clamp(0.0, (self.width - width).max(0.0));
        LayoutPlacement::absolute_at(left, top)
    }

    pub(super) fn arrange(self, ui: &mut Ui, slider: ElementId) -> bool {
        let min = read_local_or(ui, slider, ui.properties().minimum, 0.0);
        let max = read_local_or(ui, slider, ui.properties().maximum, 1.0);
        let ruler = slider_ruler(min, max);
        let mut changed = false;
        for (index, mark) in ruler
            .marks()
            .iter()
            .copied()
            .filter(|mark| ruler_mark_in_view(&ruler, *mark))
            .enumerate()
        {
            for (slot, top) in [
                (SLOT_SLIDER_TICK, TICK_TOP),
                (SLOT_SLIDER_TICK_LABEL, LABEL_TOP),
            ] {
                let Some(part) = ui
                    .template_instance(slider)
                    .and_then(|instance| instance.keyed_slot(slot, tick_key(index)))
                else {
                    continue;
                };
                let placement = self.placement(mark, ui.effective_bounds(part).width(), top);
                if ui.effective_layout_placement(part) != placement {
                    ui.set_layout_placement_without_motion(part, placement);
                    changed = true;
                }
            }
        }
        changed
    }
}

fn tick_key(index: usize) -> TemplateItemKey {
    let value = u64::try_from(index).expect("slider tick index should fit u64");
    TemplateItemKey::new(value)
}
