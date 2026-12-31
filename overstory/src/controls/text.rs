// Copyright 2026 the Overstory Authors
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! `Text`: leaf widget that displays a shaped string.
//!
//! ```ignore
//! ui.append(parent, Text::new("Loading…").font_size(13.0));
//! ```
//!
//! Roadmap:
//! - Keep `Text` as the simple label / run-of-text primitive, distinct from
//!   editable text and future rich document controls.
//! - Grow style coverage deliberately: spans, weight, style, line height,
//!   alignment, locale, bidi, overflow, ellipsis, and max-lines all need a
//!   coherent layout-style key.
//! - Share shaped text across repeated labels through the UI text engine.

use alloc::boxed::Box;
use alloc::string::String;

use peniko::Brush;
use understory_presentation::{BaseDirection, TextAlign, TextLayout, TextStyle, TextWrapMode};
use understory_style::TypeTag;

use crate::AccessibilityContext;
use crate::TextSpecExt;
use crate::behavior::{MeasureConstraints, MeasureContext, MeasureResult, PaintContext};
use crate::element::{Element, ElementId};
use crate::paragraph_direction::paragraph_base_direction;
use crate::resolved_properties::ResolvedPropertySource;
use crate::text::{parley_scalar, text_measurement};
use crate::ui::Ui;
use crate::widget::{AppendSpec, ElementConfig, ElementSpec, Widget};

/// Selector identity for `Text`.
pub const TYPE_TEXT: TypeTag = TypeTag(1);

/// Builder + spec for a text element.
///
/// Text defaults to single-line label behavior. Use [`Self::wrap`] for body
/// text that should flow inside a chosen layout width.
pub struct Text {
    text: String,
    element: ElementConfig,
}

impl core::fmt::Debug for Text {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("Text")
            .field("text", &self.text)
            .finish_non_exhaustive()
    }
}

impl Text {
    /// Starts a new `Text` builder with the given rendered text.
    #[must_use]
    pub fn new(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            element: ElementConfig::default(),
        }
    }

    /// Enables soft line wrapping for this text element.
    #[must_use]
    pub fn wrap(self) -> Self {
        self.text_wrap_mode(TextWrapMode::Wrap)
    }
}

impl AppendSpec for Text {
    fn append_to(self, ui: &mut Ui, parent: ElementId) -> ElementId {
        let id = ui.append_widget(parent, Box::new(TextWidget));
        let text_prop = ui.properties().text;
        // Skip writing `Local` for empty text so `Text::new("")` can be a
        // placeholder for bound text without an initial local value.
        if !self.text.is_empty() {
            ui.set_local(id, text_prop, self.text);
        }
        self.element.apply_to(ui, id);
        id
    }
}

impl ElementSpec for Text {
    fn element_config_mut(&mut self) -> &mut ElementConfig {
        &mut self.element
    }
}

/// Per-element widget for `Text`. Stateless — the text / size /
/// foreground all live in the property store.
#[derive(Debug, Default)]
pub struct TextWidget;

impl Widget for TextWidget {
    fn type_tag(&self) -> Option<TypeTag> {
        Some(TYPE_TEXT)
    }

    fn accessibility_role(
        &self,
        _element: &Element,
        _ctx: &AccessibilityContext<'_>,
    ) -> Option<accesskit::Role> {
        Some(accesskit::Role::Label)
    }

    fn paint(&self, element: &Element, ctx: &PaintContext<'_>, painter: &mut imaging::Painter<'_>) {
        let rendered_text: String = ctx.get_value(element, ctx.properties.text);
        if let Some(layout) = super::text_input::prepared_layout(element, ctx, &rendered_text) {
            let brush = ctx.get_value(element, ctx.properties.foreground);
            // The editor positions the whole text slot at the field inset.
            // Its glyphs, caret and selection share that origin and scroll
            // offset. Applying label padding here would separate them.
            crate::text::render_text(
                painter,
                kurbo::Affine::IDENTITY,
                layout,
                core::slice::from_ref(&brush),
                imaging::GlyphPixelSnap::Hinted,
            );
        } else {
            paint_plain_text(element, ctx, painter, &rendered_text);
        }
    }

    fn measure(
        &self,
        element: &Element,
        ctx: &MeasureContext<'_>,
        constraints: MeasureConstraints,
    ) -> MeasureResult {
        let text: String = ctx.get_value(element, ctx.properties.text);
        if let Some(layout) = super::text_input::prepared_layout(element, ctx, &text) {
            return text_measurement(layout);
        }
        measure_plain_text(element, ctx, constraints, &text)
    }
}

/// Template-generated content part that presents its templated owner's content.
///
/// The current presenter has two modes. When it has no authored children, it
/// presents the templated owner's `Content` string as a text fallback. When
/// app code adds retained children into the slot, the presenter becomes a
/// transparent host and lets that subtree provide the content. Future data
/// templates and non-text content should grow this widget instead of bringing
/// back template-local copies of owner properties or bindings.
#[derive(Debug, Default)]
pub(crate) struct ContentPresenterWidget;

impl Widget for ContentPresenterWidget {
    fn type_tag(&self) -> Option<TypeTag> {
        Some(TYPE_TEXT)
    }

    fn paint(&self, element: &Element, ctx: &PaintContext<'_>, painter: &mut imaging::Painter<'_>) {
        if !ctx.child_ids(element).is_empty() {
            return;
        }

        let content = content_presenter_text(element, ctx);
        paint_plain_text(element, ctx, painter, &content);
    }

    fn measure(
        &self,
        element: &Element,
        ctx: &MeasureContext<'_>,
        constraints: MeasureConstraints,
    ) -> MeasureResult {
        if !ctx.child_ids(element).is_empty() {
            return MeasureResult::default();
        }

        let content = content_presenter_text(element, ctx);
        measure_plain_text(element, ctx, constraints, &content)
    }

    fn routes_descendants_to_template_owner(&self, _element: &Element) -> bool {
        true
    }
}

fn paint_plain_text(
    element: &Element,
    ctx: &PaintContext<'_>,
    painter: &mut imaging::Painter<'_>,
    content: &str,
) {
    if content.is_empty() {
        return;
    }
    let foreground: Brush = ctx.get_value(element, ctx.properties.foreground);
    let bounds = ctx.content_bounds();
    let shaped = ctx.shape_text(element, content, bounds.width());
    shaped.draw(
        painter,
        kurbo::Affine::translate(bounds.origin().to_vec2()),
        &foreground,
        imaging::GlyphPixelSnap::Hinted,
    );
}

impl PaintContext<'_> {
    /// Shapes a label with this element's resolved typography, paragraph
    /// direction, alignment and wrapping, using the same cache as [`Text`].
    ///
    /// `width` is the available line width in logical pixels. Zero now means
    /// zero available width. Use `f64::INFINITY` for unconstrained text.
    /// Negative and non-finite widths are unconstrained. Use the layout's
    /// metrics to position it, then [draw](crate::TextLayout::draw) it into
    /// the widget's scene. Drawing alone creates no accessibility node.
    /// Report meaningful content in [`Widget::configure_accessibility`].
    ///
    /// ```
    /// use overstory::{Affine, Element, GlyphPixelSnap, PaintContext, Painter, Widget};
    ///
    /// #[derive(Debug)]
    /// struct Readout;
    /// impl Widget for Readout {
    ///     fn paint(&self, element: &Element, ctx: &PaintContext<'_>, painter: &mut Painter<'_>) {
    ///         let label = ctx.shape_text(element, "440 Hz", ctx.bounds.width());
    ///         let brush = ctx.get_value(element, ctx.properties.foreground);
    ///         let y = (ctx.bounds.height() - f64::from(label.height())) * 0.5;
    ///         label.draw(painter, Affine::translate((0., y)), &brush, GlyphPixelSnap::Hinted);
    ///     }
    /// }
    /// ```
    #[must_use]
    pub fn shape_text(&self, element: &Element, text: &str, width: f64) -> crate::TextLayout {
        let style = text_style(element, self);
        let layout = text_layout(element, self);
        // Unwrapped left-aligned labels can reuse the natural measurement.
        let width = match (style.text_wrap_mode, layout.align, layout.base_direction) {
            (TextWrapMode::NoWrap, TextAlign::Start, BaseDirection::Ltr) => None,
            _ => Some(width),
        };
        self.text.borrow_mut().shape(text, &style, layout, width)
    }
}

fn measure_plain_text(
    element: &Element,
    ctx: &MeasureContext<'_>,
    constraints: MeasureConstraints,
    content: &str,
) -> MeasureResult {
    if content.is_empty() {
        return MeasureResult::default();
    }
    let style = text_style(element, ctx);
    let text_layout = text_layout(element, ctx);
    ctx.text
        .borrow_mut()
        .measure(content, &style, text_layout, constraints.width)
}

fn content_presenter_text(element: &Element, source: &impl ResolvedPropertySource) -> String {
    let content = source.properties().content;
    element
        .templated_parent()
        .and_then(|owner| source.element(owner))
        .map_or_else(
            || source.resolve_value(element, content),
            |owner| source.resolve_value(owner, content),
        )
}

pub(crate) fn text_style(element: &Element, source: &impl ResolvedPropertySource) -> TextStyle {
    text_style_from_source(element, source)
}

pub(crate) fn text_layout(element: &Element, source: &impl ResolvedPropertySource) -> TextLayout {
    let properties = source.properties();
    TextLayout {
        align: source.resolve_value(element, properties.text_align),
        base_direction: paragraph_base_direction(element, source),
        ..TextLayout::default()
    }
}

fn text_style_from_source(element: &Element, source: &impl ResolvedPropertySource) -> TextStyle {
    let properties = source.properties();
    TextStyle {
        font_size: parley_scalar(source.resolve_value::<f64>(element, properties.font_size)),
        font_family: source.resolve_value(element, properties.font_family),
        font_width: source.resolve_value(element, properties.font_width),
        font_weight: source.resolve_value(element, properties.font_weight),
        font_style: source.resolve_value(element, properties.font_style),
        font_variations: source.resolve_value(element, properties.font_variations),
        font_features: source.resolve_value(element, properties.font_features),
        language: source.resolve_value(element, properties.text_language),
        line_height: source.resolve_value(element, properties.line_height),
        letter_spacing: source.resolve_value(element, properties.letter_spacing),
        word_spacing: source.resolve_value(element, properties.word_spacing),
        word_break: source.resolve_value(element, properties.word_break),
        overflow_wrap: source.resolve_value(element, properties.overflow_wrap),
        text_wrap_mode: source.resolve_value(element, properties.text_wrap_mode),
    }
}
