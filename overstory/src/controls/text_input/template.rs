// Copyright 2026 the Overstory Authors
// SPDX-License-Identifier: Apache-2.0 OR MIT

use alloc::{boxed::Box, vec::Vec};
use kurbo::Rect;
use understory_style::TypeTag;

use crate::behavior::PaintContext;
use crate::element::Element;
use crate::layouts::{Layout, LayoutSize};
use crate::template::{TemplateNode, TemplateSpec, TemplateSpecRecipe};
use crate::widget::{SurfacePartWidget, Widget};
use crate::{ElementId, Ui};

use super::editor::text_top;
use super::ids::{
    DEFAULT_FONT_SIZE, SLOT_TEXT_INPUT_CARET, SLOT_TEXT_INPUT_SELECTION, SLOT_TEXT_INPUT_TEXT,
    TEXT_INPUT_PADDING_X,
};

static TEXT_INPUT_TEMPLATE: TemplateSpecRecipe = TemplateSpecRecipe::new(text_input_template_spec);

pub(crate) fn default_text_input_template() -> crate::template::ControlTemplate {
    crate::template::ControlTemplate::from_static(&TEXT_INPUT_TEMPLATE)
}

fn text_input_template_spec() -> TemplateSpec {
    TemplateSpec::from_nodes([
        TemplateNode::surface_slot(SLOT_TEXT_INPUT_SELECTION)
            .with_layout(text_input_selection_layout()),
        TemplateNode::text_slot(SLOT_TEXT_INPUT_TEXT),
        TemplateNode::surface_slot(SLOT_TEXT_INPUT_CARET).with_layout(text_input_caret_layout()),
    ])
}

fn text_input_selection_layout() -> Layout {
    Layout::new()
        .absolute_at(TEXT_INPUT_PADDING_X, text_top(DEFAULT_FONT_SIZE))
        .size(LayoutSize::logical(0.0, 0.0))
}

fn text_input_caret_layout() -> Layout {
    Layout::new()
        .absolute_at(TEXT_INPUT_PADDING_X, text_top(DEFAULT_FONT_SIZE))
        .size(LayoutSize::logical(
            1.5,
            f64::from(DEFAULT_FONT_SIZE) * 1.25,
        ))
}

// A logical range can cover disjoint visual spans. Keep one template
// part for styling and placement, with extra geometry only for split ranges.
#[derive(Debug)]
struct SelectionHighlight {
    fragments: Vec<Rect>,
}

pub(super) fn set_selection_fragments(ui: &mut Ui, part: ElementId, fragments: &[Rect]) {
    // Only specialize a plain surface the first time a selection splits.
    // Custom templates may supply their own widget in this slot.
    if let Some(highlight) = ui.widget_state_mut::<SelectionHighlight>(part) {
        if highlight.fragments == fragments {
            return;
        }
        highlight.fragments.clear();
        highlight.fragments.extend_from_slice(fragments);
    } else if !fragments.is_empty()
        && let Some(element) = ui.get_mut(part)
        && element
            .widget()
            .and_then(|widget| widget.downcast_ref::<SurfacePartWidget>())
            .is_some()
    {
        element.take_widget();
        element.restore_widget(Box::new(SelectionHighlight {
            fragments: fragments.to_vec(),
        }));
    } else {
        return;
    }
    // Interior edges can move without changing the slot bounds.
    ui.mark_channels(part, crate::channels::PAINT.into_set());
}

impl Widget for SelectionHighlight {
    fn type_tag(&self) -> Option<TypeTag> {
        None
    }

    fn paint(&self, element: &Element, ctx: &PaintContext<'_>, painter: &mut imaging::Painter<'_>) {
        if self.fragments.is_empty() {
            ctx.paint_surface(element, painter);
        } else {
            ctx.paint_surface_fragments(element, painter, &self.fragments);
        }
    }
}
