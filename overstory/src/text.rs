// Copyright 2026 the Overstory Authors
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Text shaping and rendering via parley + imaging.
//!
//! This module owns the parley `FontContext` + `LayoutContext` that Ui
//! holds, caches shaped text layouts, and provides a helper that walks a
//! built parley `Layout` and emits glyph runs through imaging's `Painter`.
//!
//! Roadmap:
//! - Keep Parley as the shaping and editing core while Overstory owns layout
//!   cache policy, style-key construction, and presentation lowering.
//! - Let repeated labels share shaped layouts across controls when text, style,
//!   and compatible width inputs match.
//! - Keep prepared editable text in its editor, outside the label cache.
//! - Grow toward richer text through spans, locale, bidi, font fallback,
//!   wrapping, overflow, and accessibility without making simple labels slow.
//! - Keep font discovery host-explicit where possible so no-std and browser
//!   targets can choose their own font story.

use alloc::{collections::VecDeque, rc::Rc, string::String, vec::Vec};
use hashbrown::{Equivalent, HashMap};
use imaging::{GlyphPixelSnap, PaintSink, Painter, record::Glyph};
use kurbo::{Affine, Size};
use parley::{
    Alignment, AlignmentOptions, FontContext, FontFeatures, FontVariations, Layout, LayoutContext,
    LineHeight, PlainEditor, PlainEditorDriver, PositionedLayoutItem, StyleProperty,
    fontique::{Blob, Collection, CollectionOptions, SourceCache},
};
use peniko::Brush;
use understory_presentation::{
    BaseDirection, TextAlign, TextLayout as PresentationTextLayout, TextLineHeight,
    TextStyle as PresentationTextStyle,
};

use crate::{MeasureResult, MeasureSpace};

// Indices are local to a paint call. Plain text has one entry, the
// current foreground, so cached geometry never owns a paint resource.
pub(crate) type BrushIndex = u16;
pub(crate) const FOREGROUND: BrushIndex = 0;

const DEFAULT_LAYOUT_CACHE_CAPACITY: usize = 512;
const MAX_ADVANCE_COMPATIBILITY_EPSILON: f32 = 0.01;

/// Failure to register application-provided font data.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum FontRegistrationError {
    /// The data contains no usable font faces with discoverable family names.
    InvalidData,
}

impl core::fmt::Display for FontRegistrationError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::InvalidData => f.write_str("font data contains no usable font faces"),
        }
    }
}

impl core::error::Error for FontRegistrationError {}

/// Lowers an Overstory logical scalar to Parley's `f32` coordinate space.
///
/// Keep Parley precision choices inside the text module so controls can work
/// in Overstory's logical `f64` space until they call into text editing or
/// shaping APIs.
#[expect(
    clippy::cast_possible_truncation,
    reason = "Parley stores text coordinates and font sizes as f32"
)]
pub(crate) fn parley_scalar(value: f64) -> f32 {
    value as f32
}

/// Shared font discovery and source-cache state for text engines.
///
/// Hosts that create many [`crate::Ui`] instances should keep one
/// `TextResources` and pass it to [`crate::Ui::with_text_resources`]. Each
/// UI still gets its own mutable layout context, while font discovery and
/// source data are shared by cloning Parley's shared font context internals.
pub struct TextResources {
    font_context: FontContext,
    registered_font_families: Vec<String>,
}

impl TextResources {
    /// Starts configuring reusable text resources without system fonts.
    ///
    /// System discovery is opt-in through [`TextResourcesBuilder::system_fonts`]
    /// so applications can construct deterministic embedded-font sets on every
    /// target. Each [`TextResourcesBuilder::register_font`] call validates and
    /// copies the supplied data before returning.
    ///
    /// ```no_run
    /// # use overstory::{FontRegistrationError, TextResources};
    /// # fn resources(font: &[u8]) -> Result<TextResources, FontRegistrationError> {
    /// let resources = TextResources::builder()
    ///     .system_fonts()
    ///     .register_font(font)?
    ///     .build();
    /// # Ok(resources)
    /// # }
    /// ```
    #[must_use]
    pub fn builder() -> TextResourcesBuilder {
        TextResourcesBuilder::default()
    }

    /// Constructs reusable text resources from an existing Parley font context.
    ///
    /// The context is converted to Parley's shared backing stores before being
    /// retained so that cloned [`TextEngine`] instances can share discovered
    /// font collection and source-cache data.
    #[must_use]
    pub fn from_font_context(font_context: FontContext) -> Self {
        Self::from_parts(font_context, Vec::new())
    }

    /// Constructs text resources with an initially empty font context.
    ///
    /// This is the no-std-friendly constructor. Hosts that want platform font
    /// discovery should use [`Self::system_fonts`] when the `system-fonts`
    /// feature is enabled, or pass their own populated [`FontContext`] through
    /// [`Self::from_font_context`].
    #[must_use]
    pub fn empty() -> Self {
        Self::builder().build()
    }

    /// Constructs text resources backed by Parley's platform font discovery.
    #[cfg(feature = "system-fonts")]
    #[must_use]
    pub fn system_fonts() -> Self {
        Self::builder().system_fonts().build()
    }

    /// Returns family names discovered from fonts registered through the builder.
    ///
    /// Names are sorted and deduplicated. Fonts supplied through
    /// [`Self::from_font_context`] are not included because their registration
    /// history is not available to Overstory.
    #[must_use]
    pub fn registered_font_families(&self) -> &[String] {
        &self.registered_font_families
    }

    fn from_parts(font_context: FontContext, registered_font_families: Vec<String>) -> Self {
        Self {
            font_context: make_shared_font_context(font_context),
            registered_font_families,
        }
    }
}

/// Builder for application font sources used by [`TextResources`].
///
/// The builder owns backend-specific registration state so applications only
/// exchange font bytes, discovered family names, and Overstory error types.
pub struct TextResourcesBuilder {
    font_context: FontContext,
    registered_font_families: Vec<String>,
}

impl TextResourcesBuilder {
    /// Enables platform font discovery in addition to registered fonts.
    #[cfg(feature = "system-fonts")]
    #[must_use]
    pub fn system_fonts(mut self) -> Self {
        self.font_context.collection.load_system_fonts();
        self
    }

    /// Registers every usable face in one font file or collection.
    ///
    /// The data is copied into shared text resources. The returned builder can
    /// be chained to register additional fonts. Malformed, unsupported, or
    /// metadata-free data returns [`FontRegistrationError::InvalidData`].
    pub fn register_font(mut self, data: impl AsRef<[u8]>) -> Result<Self, FontRegistrationError> {
        let registered = self
            .font_context
            .collection
            .register_fonts(Blob::from(data.as_ref().to_vec()), None);
        let mut discovered = registered
            .into_iter()
            .filter(|(_, fonts)| !fonts.is_empty())
            .filter_map(|(family, _)| {
                self.font_context
                    .collection
                    .family_name(family)
                    .map(String::from)
            })
            .collect::<Vec<_>>();
        if discovered.is_empty() {
            return Err(FontRegistrationError::InvalidData);
        }

        self.registered_font_families.append(&mut discovered);
        self.registered_font_families.sort_unstable();
        self.registered_font_families.dedup();
        Ok(self)
    }

    /// Returns family names discovered from fonts registered so far.
    #[must_use]
    pub fn registered_font_families(&self) -> &[String] {
        &self.registered_font_families
    }

    /// Finishes the configuration and shares its font collection and caches.
    #[must_use]
    pub fn build(self) -> TextResources {
        TextResources::from_parts(self.font_context, self.registered_font_families)
    }
}

impl Default for TextResourcesBuilder {
    fn default() -> Self {
        Self {
            font_context: FontContext {
                collection: Collection::new(CollectionOptions {
                    shared: false,
                    system_fonts: false,
                }),
                source_cache: SourceCache::default(),
            },
            registered_font_families: Vec::new(),
        }
    }
}

impl core::fmt::Debug for TextResourcesBuilder {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("TextResourcesBuilder")
            .field("registered_font_families", &self.registered_font_families)
            .finish_non_exhaustive()
    }
}

#[cfg(feature = "std")]
fn make_shared_font_context(mut font_context: FontContext) -> FontContext {
    font_context.collection.make_shared();
    font_context.source_cache.make_shared();
    font_context
}

#[cfg(not(feature = "std"))]
fn make_shared_font_context(font_context: FontContext) -> FontContext {
    font_context
}

impl core::fmt::Debug for TextResources {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("TextResources")
            .field("registered_font_families", &self.registered_font_families)
            .finish_non_exhaustive()
    }
}

/// Owns parley's font and layout context state. One per [`crate::Ui`].
pub struct TextEngine {
    /// Font discovery + source cache.
    pub font_context: FontContext,
    /// Working context for building text layouts.
    pub layout_context: LayoutContext<BrushIndex>,
    layout_cache: TextLayoutCache,
}

impl TextEngine {
    /// Constructs a new text engine backed by platform font discovery.
    ///
    /// Prefer [`Self::from_resources`] when constructing many UIs; that keeps
    /// platform font discovery explicit and reusable.
    #[cfg(feature = "system-fonts")]
    #[must_use]
    pub fn new() -> Self {
        Self::from_resources(&TextResources::system_fonts())
    }

    /// Constructs a text engine by cloning shared font resources.
    ///
    /// The returned engine owns an independent Parley layout context while
    /// sharing font collection and source-cache backing stores with
    /// `resources`.
    #[must_use]
    pub fn from_resources(resources: &TextResources) -> Self {
        Self {
            font_context: resources.font_context.clone(),
            layout_context: LayoutContext::new(),
            layout_cache: TextLayoutCache::with_capacity(DEFAULT_LAYOUT_CACHE_CAPACITY),
        }
    }

    /// Shapes `text` with the given single-run style and layout policy.
    ///
    /// If `wrap_width` is `Some`, it is treated as a logical-pixel line width.
    /// The conversion to Parley's `f32` max advance stays inside the text
    /// engine so layout callers do not have to depend on Parley's coordinate
    /// details. Returns the built parley [`Layout`] ready for rendering or
    /// measuring.
    ///
    /// The cache key includes geometry-affecting typography so repeated labels
    /// share work without reusing a layout shaped for a different style.
    pub fn shape(
        &mut self,
        text: &str,
        style: &PresentationTextStyle,
        text_layout: PresentationTextLayout,
        wrap_width: Option<f64>,
    ) -> TextLayout {
        let max_advance = parley_max_advance(wrap_width, style.text_wrap_mode);
        let policy = TextLayoutPolicyKey::new(text_layout);
        let lookup = TextLayoutLookupKey::new(text, style, policy, max_advance);
        if let Some(layout) = self.layout_cache.get(&lookup) {
            return layout;
        }
        let layout = self.build_layout(text, style, text_layout, max_advance);
        let key = TextLayoutKey::new(text, style, policy, max_advance);
        self.layout_cache.insert(key, layout)
    }

    /// Measures a label for [`Widget::measure`](crate::Widget::measure).
    ///
    /// Pass [`MeasureConstraints::width`](crate::MeasureConstraints::width)
    /// to compute the size and first and last baselines. Soft breaks follow
    /// the style's wrap mode. Explicit newlines always break a line.
    pub fn measure(
        &mut self,
        text: &str,
        style: &PresentationTextStyle,
        text_layout: PresentationTextLayout,
        width: MeasureSpace,
    ) -> MeasureResult {
        if text.is_empty() {
            return MeasureResult::default();
        }
        let wrap_width = match (style.text_wrap_mode, width) {
            (parley::TextWrapMode::NoWrap, _) | (_, MeasureSpace::MaxContent) => None,
            (_, MeasureSpace::MinContent) => {
                let natural = self.shape(text, style, text_layout, None);
                Some(f64::from(natural.calculate_content_widths().min))
            }
            (_, MeasureSpace::Exact(width) | MeasureSpace::AtMost(width)) => Some(width),
        };
        text_measurement(&self.shape(text, style, text_layout, wrap_width))
    }

    /// Clears all cached text layouts.
    pub fn clear_layout_cache(&mut self) {
        self.layout_cache.clear();
    }

    /// Returns the number of cached text layouts.
    #[must_use]
    pub fn layout_cache_len(&self) -> usize {
        self.layout_cache.len()
    }

    /// Returns cache hit/miss counters for shaped text layouts.
    #[must_use]
    pub fn layout_cache_stats(&self) -> TextLayoutCacheStats {
        self.layout_cache.stats()
    }

    fn build_layout(
        &mut self,
        text: &str,
        style: &PresentationTextStyle,
        text_layout: PresentationTextLayout,
        max_advance: Option<f32>,
    ) -> Layout<BrushIndex> {
        let mut builder =
            self.layout_context
                .ranged_builder(&mut self.font_context, text, 1.0, true);
        builder.set_base_direction(text_layout.base_direction);
        builder.push_default(style.font_family.clone());
        builder.push_default(StyleProperty::FontSize(style.font_size));
        builder.push_default(StyleProperty::FontWidth(style.font_width));
        builder.push_default(StyleProperty::FontStyle(style.font_style));
        builder.push_default(StyleProperty::FontWeight(style.font_weight));
        builder.push_default(StyleProperty::FontVariations(FontVariations::from(
            style.font_variations.as_ref(),
        )));
        builder.push_default(StyleProperty::FontFeatures(FontFeatures::from(
            style.font_features.as_ref(),
        )));
        builder.push_default(StyleProperty::Locale(style.language));
        builder.push_default(StyleProperty::LineHeight(parley_line_height(
            style.line_height,
        )));
        builder.push_default(StyleProperty::LetterSpacing(style.letter_spacing));
        builder.push_default(StyleProperty::WordSpacing(style.word_spacing));
        builder.push_default(StyleProperty::WordBreak(style.word_break));
        builder.push_default(StyleProperty::OverflowWrap(style.overflow_wrap));
        builder.push_default(StyleProperty::TextWrapMode(style.text_wrap_mode));
        builder.push_default(StyleProperty::Brush(FOREGROUND));
        let mut layout = builder.build(text);
        // Parley applies alignment as each line is broken.
        layout.set_alignment(
            parley_alignment(text_layout.align),
            AlignmentOptions::default(),
        );
        layout.break_all_lines(max_advance);
        layout
    }

    pub(crate) fn with_plain_editor<R>(
        &mut self,
        editor: &mut PlainEditor<BrushIndex>,
        f: impl FnOnce(&mut PlainEditorDriver<'_, BrushIndex>) -> R,
    ) -> R {
        let mut driver = editor.driver(&mut self.font_context, &mut self.layout_context);
        f(&mut driver)
    }
}

pub(crate) fn text_measurement(layout: &Layout<BrushIndex>) -> MeasureResult {
    MeasureResult {
        size: Size::new(f64::from(layout.width()), f64::from(layout.height())),
        first_baseline: layout.first_baseline().map(f64::from),
        last_baseline: layout.last_baseline().map(f64::from),
    }
}

pub(crate) const fn parley_alignment(align: TextAlign) -> Alignment {
    match align {
        TextAlign::Start => Alignment::Start,
        TextAlign::End => Alignment::End,
        TextAlign::Center => Alignment::Center,
    }
}

pub(crate) fn parley_line_height(line_height: TextLineHeight) -> LineHeight {
    match line_height {
        TextLineHeight::MetricsRelative(value) => LineHeight::MetricsRelative(value),
        TextLineHeight::FontSizeRelative(value) => LineHeight::FontSizeRelative(value),
        TextLineHeight::Absolute(value) => LineHeight::Absolute(value),
    }
}

impl core::fmt::Debug for TextEngine {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("TextEngine").finish_non_exhaustive()
    }
}

#[cfg(feature = "system-fonts")]
impl Default for TextEngine {
    fn default() -> Self {
        Self::new()
    }
}

/// Shared shaped text layout returned by [`TextEngine::shape`].
///
/// Cloning this handle is cheap. The underlying parley layout may be shared by
/// multiple widgets with the same text and geometry-affecting style.
#[derive(Clone)]
pub struct TextLayout {
    layout: Rc<Layout<BrushIndex>>,
}

impl TextLayout {
    fn new(layout: Rc<Layout<BrushIndex>>) -> Self {
        Self { layout }
    }

    /// Records this shaped label with a paint-time brush and local transform.
    ///
    /// Use [`GlyphPixelSnap::Hinted`] for a stationary readout, or
    /// [`GlyphPixelSnap::None`] for fractional motion during zoom. Neither
    /// the brush nor pixel snapping participates in the shaping cache key.
    pub fn draw(
        &self,
        painter: &mut Painter<'_>,
        transform: Affine,
        brush: &Brush,
        pixel_snap: GlyphPixelSnap,
    ) {
        render_text(
            painter,
            transform,
            &self.layout,
            core::slice::from_ref(brush),
            pixel_snap,
        );
    }

    /// Returns the shaped Parley layout.
    ///
    /// Brush indices refer to paint-time resources. For plain text, index
    /// zero denotes the foreground supplied by the element being painted.
    #[must_use]
    pub fn layout(&self) -> &Layout<BrushIndex> {
        self.layout.as_ref()
    }
}

impl core::ops::Deref for TextLayout {
    type Target = Layout<BrushIndex>;

    fn deref(&self) -> &Self::Target {
        self.layout()
    }
}

impl core::fmt::Debug for TextLayout {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("TextLayout")
            .field("width", &self.width())
            .field("height", &self.height())
            .finish_non_exhaustive()
    }
}

/// Runtime counters for shaped text layout caching.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct TextLayoutCacheStats {
    /// Number of cached layout hits.
    pub hits: usize,
    /// Number of uncached layout builds.
    pub misses: usize,
    /// Number of layouts evicted after the cache reached capacity.
    pub evictions: usize,
}

struct TextLayoutCache {
    entries: HashMap<TextLayoutKey, Rc<Layout<BrushIndex>>>,
    insertion_order: VecDeque<TextLayoutKey>,
    capacity: usize,
    stats: TextLayoutCacheStats,
}

impl TextLayoutCache {
    fn with_capacity(capacity: usize) -> Self {
        Self {
            entries: HashMap::new(),
            insertion_order: VecDeque::new(),
            capacity,
            stats: TextLayoutCacheStats::default(),
        }
    }

    fn get(&mut self, key: &TextLayoutLookupKey<'_>) -> Option<TextLayout> {
        let layout = self.entries.get(key).cloned().or_else(|| {
            self.entries
                .iter()
                .find(|(candidate, layout)| key.is_satisfied_by(candidate, layout))
                .map(|(_, layout)| Rc::clone(layout))
        })?;
        self.stats.hits += 1;
        Some(TextLayout::new(layout))
    }

    fn insert(&mut self, key: TextLayoutKey, layout: Layout<BrushIndex>) -> TextLayout {
        self.stats.misses += 1;
        let layout = Rc::new(layout);
        if self.capacity == 0 {
            return TextLayout::new(layout);
        }
        while self.entries.len() >= self.capacity {
            let Some(evicted) = self.insertion_order.pop_front() else {
                break;
            };
            if self.entries.remove(&evicted).is_some() {
                self.stats.evictions += 1;
            }
        }
        self.entries.insert(key.clone(), Rc::clone(&layout));
        self.insertion_order.push_back(key);
        TextLayout::new(layout)
    }

    fn clear(&mut self) {
        self.entries.clear();
        self.insertion_order.clear();
    }

    fn len(&self) -> usize {
        self.entries.len()
    }

    fn stats(&self) -> TextLayoutCacheStats {
        self.stats
    }
}

#[derive(Clone, Debug, Eq, Hash, PartialEq)]
struct TextLayoutKey {
    text: Rc<str>,
    style: PresentationTextStyle,
    policy: TextLayoutPolicyKey,
    max_advance: Option<ScalarKey>,
}

impl TextLayoutKey {
    fn new(
        text: &str,
        style: &PresentationTextStyle,
        policy: TextLayoutPolicyKey,
        max_advance: Option<f32>,
    ) -> Self {
        Self {
            text: Rc::from(text),
            style: style.clone(),
            policy,
            max_advance: max_advance.map(ScalarKey::new),
        }
    }
}

#[derive(Debug, Eq, Hash, PartialEq)]
struct TextLayoutLookupKey<'a> {
    text: &'a str,
    style: PresentationTextStyle,
    policy: TextLayoutPolicyKey,
    max_advance: Option<ScalarKey>,
}

impl<'a> TextLayoutLookupKey<'a> {
    fn new(
        text: &'a str,
        style: &PresentationTextStyle,
        policy: TextLayoutPolicyKey,
        max_advance: Option<f32>,
    ) -> Self {
        Self {
            text,
            style: style.clone(),
            policy,
            max_advance: max_advance.map(ScalarKey::new),
        }
    }
}

impl Equivalent<TextLayoutKey> for TextLayoutLookupKey<'_> {
    fn equivalent(&self, key: &TextLayoutKey) -> bool {
        self.text == key.text.as_ref()
            && self.style == key.style
            && self.policy == key.policy
            && self.max_advance == key.max_advance
    }
}

impl TextLayoutLookupKey<'_> {
    fn is_satisfied_by(&self, key: &TextLayoutKey, layout: &Layout<BrushIndex>) -> bool {
        self.text == key.text.as_ref()
            && self.style == key.style
            && self.policy == key.policy
            && (self.max_advance == key.max_advance
                || (self.policy.is_left_aligned(layout)
                    && max_advance_satisfies(self.max_advance, key.max_advance, layout.width())))
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct TextLayoutPolicyKey {
    align: TextAlign,
    base_direction: BaseDirection,
}

impl core::hash::Hash for TextLayoutPolicyKey {
    fn hash<H: core::hash::Hasher>(&self, state: &mut H) {
        core::mem::discriminant(&self.align).hash(state);
        core::mem::discriminant(&self.base_direction).hash(state);
    }
}

impl TextLayoutPolicyKey {
    const fn new(layout: PresentationTextLayout) -> Self {
        Self {
            align: layout.align,
            base_direction: layout.base_direction,
        }
    }

    // Only left-aligned lines keep their offsets when the container changes
    // width. Parley resolves automatic direction from the shaped paragraph.
    fn is_left_aligned(self, layout: &Layout<BrushIndex>) -> bool {
        match self.align {
            TextAlign::Start => !layout.is_rtl(),
            TextAlign::End => layout.is_rtl(),
            TextAlign::Center => false,
        }
    }
}

fn max_advance_satisfies(
    requested: Option<ScalarKey>,
    cached: Option<ScalarKey>,
    layout_width: f32,
) -> bool {
    cached.is_none_or(|cached| {
        requested.is_some_and(|requested| {
            cached.value() - requested.value() + MAX_ADVANCE_COMPATIBILITY_EPSILON >= 0.0
        })
    }) && requested.is_none_or(|requested| {
        requested.value() - layout_width + MAX_ADVANCE_COMPATIBILITY_EPSILON >= 0.0
    })
}

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
struct ScalarKey(u32);

impl ScalarKey {
    fn new(value: f32) -> Self {
        if value == 0.0 {
            Self(0)
        } else {
            Self(value.to_bits())
        }
    }

    fn value(self) -> f32 {
        f32::from_bits(self.0)
    }
}

/// Converts a logical wrap width into Parley's max advance.
///
/// Taffy stores measured widths as `f32`, then Overstory lowers them back
/// through `f64` bounds before painting. A text run measured at its natural
/// width can otherwise be re-shaped against a maximum advance that is a hair
/// smaller than Parley's own line width and wrap spuriously.
fn parley_max_advance(wrap_width: Option<f64>, mode: parley::TextWrapMode) -> Option<f32> {
    const WRAP_WIDTH_TOLERANCE: f32 = 0.5;

    let width = wrap_width?;
    if width.is_finite() && width >= 0.0 {
        let width = parley_scalar(width);
        Some(match mode {
            parley::TextWrapMode::Wrap => width + WRAP_WIDTH_TOLERANCE,
            // Match the exact width used by PlainEditor for caret geometry.
            parley::TextWrapMode::NoWrap => width,
        })
    } else {
        None
    }
}

/// Emits a built parley `Layout` as glyph runs through `painter`.
///
/// Parley supplies run-local underlines for marked text during composition.
pub(crate) fn render_text<S>(
    painter: &mut Painter<'_, S>,
    transform: Affine,
    layout: &Layout<BrushIndex>,
    brushes: &[Brush],
    pixel_snap: GlyphPixelSnap,
) where
    S: PaintSink + ?Sized,
{
    // Imaging consumes raw F2Dot14 bits. Keep common variable fonts inline
    // and reuse any spill storage across the whole layout.
    let mut coords = smallvec::SmallVec::<[i16; 8]>::new();
    for line in layout.lines() {
        for item in line.items() {
            let PositionedLayoutItem::GlyphRun(glyph_run) = item else {
                continue;
            };
            let run = glyph_run.run();
            let style = glyph_run.style();
            if let Some(underline) = &style.underline {
                let metrics = run.font_metrics();
                let width = underline.size.unwrap_or(metrics.underline_size);
                let offset = underline.offset.unwrap_or(metrics.underline_offset);
                let top = glyph_run.baseline() - offset;
                let x = f64::from(glyph_run.offset());
                let y = f64::from(top + width * 0.5);
                let line = kurbo::Line::new((x, y), (x + f64::from(glyph_run.advance()), y));
                painter
                    .stroke(
                        line,
                        &kurbo::Stroke::new(f64::from(width)),
                        &brushes[usize::from(underline.brush)],
                    )
                    .transform(transform)
                    .draw();
            }
            coords.clear();
            coords.extend(run.normalized_coords().iter().map(|coord| coord.to_bits()));
            painter
                .glyphs(run.font(), &brushes[usize::from(style.brush)])
                .transform(transform)
                .font_size(run.font_size())
                .pixel_snap(pixel_snap)
                .normalized_coords(&coords)
                .fill_glyphs(glyph_run.positioned_glyphs().map(|g| Glyph {
                    id: g.id,
                    x: g.x,
                    y: g.y,
                }));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{FontRegistrationError, TextEngine, TextResources};
    use understory_presentation::{BaseDirection, FontWeight, TextAlign, TextLayout, TextStyle};

    #[cfg(feature = "system-fonts")]
    #[test]
    fn intrinsic_text_sizes_follow_wrap_mode_and_report_both_baselines() {
        use crate::MeasureSpace::{AtMost, Exact, MaxContent, MinContent};

        let mut engine = TextEngine::new();
        let mut style = TextStyle {
            text_wrap_mode: parley::TextWrapMode::Wrap,
            ..TextStyle::default()
        };
        let layout = TextLayout::default();
        let text = "one two three four";
        let min = engine.measure(text, &style, layout, MinContent);
        let max = engine.measure(text, &style, layout, MaxContent);
        assert!(min.size.width < max.size.width);
        assert!(min.first_baseline.unwrap() < min.last_baseline.unwrap());
        assert_eq!(max.first_baseline, max.last_baseline);
        assert_eq!(
            engine.measure(text, &style, layout, Exact(min.size.width)),
            min
        );
        assert_eq!(
            engine.measure(text, &style, layout, AtMost(min.size.width)),
            min
        );
        assert!(engine.measure(text, &style, layout, Exact(0.)).size.height >= min.size.height);
        style.text_wrap_mode = parley::TextWrapMode::NoWrap;
        assert_eq!(engine.measure(text, &style, layout, MinContent), max);
        assert_eq!(engine.measure(text, &style, layout, Exact(0.)), max);
    }

    #[test]
    fn text_resources_reject_invalid_font_data() {
        let error = TextResources::builder().register_font(b"not a font").err();

        assert_eq!(error, Some(FontRegistrationError::InvalidData));
    }

    #[cfg(feature = "system-fonts")]
    #[test]
    fn glyph_runs_resolve_their_own_paint_time_brush_index() {
        use imaging::{
            Painter,
            record::{Command, Draw, Scene},
        };
        use kurbo::Affine;
        use parley::StyleProperty;
        use peniko::{Brush, Color};

        let mut engine = TextEngine::new();
        let mut builder =
            engine
                .layout_context
                .ranged_builder(&mut engine.font_context, "AB", 1.0, true);
        builder.push(StyleProperty::Brush(1), 0..1);
        let mut layout = builder.build("AB");
        layout.break_all_lines(None);
        let brushes = [
            Brush::Solid(Color::from_rgb8(255, 0, 0)),
            Brush::Solid(Color::from_rgb8(0, 0, 255)),
        ];
        let mut scene = Scene::new();
        super::render_text(
            &mut Painter::new(&mut scene),
            Affine::IDENTITY,
            &layout,
            &brushes,
            imaging::GlyphPixelSnap::Hinted,
        );
        let painted = scene.commands().iter().filter_map(|command| {
            if let Command::Draw(id) = command
                && let Draw::GlyphRun(run) = scene.draw_op(*id)
            {
                return Some(&run.brush);
            }
            None
        });
        let brushes = brushes.map(imaging::Brush::from);
        assert!(painted.eq([&brushes[1], &brushes[0]]));
    }

    #[test]
    fn shape_reuses_cached_layout_for_same_geometry_inputs() {
        let resources = TextResources::empty();
        let mut engine = TextEngine::from_resources(&resources);
        let style = TextStyle::default();

        let first = engine.shape("Shared label", &style, TextLayout::default(), None);
        let second = engine.shape("Shared label", &style, TextLayout::default(), None);

        assert_eq!(first.width(), second.width());
        assert_eq!(engine.layout_cache_len(), 1);
        assert_eq!(engine.layout_cache_stats().misses, 1);
        assert_eq!(engine.layout_cache_stats().hits, 1);
    }

    #[test]
    fn shape_wrap_width_participates_in_cache_key() {
        let resources = TextResources::empty();
        let mut engine = TextEngine::from_resources(&resources);
        let style = TextStyle::default();

        let _ = engine.shape("Shared label", &style, TextLayout::default(), Some(80.0));
        let _ = engine.shape("Shared label", &style, TextLayout::default(), Some(120.0));

        assert_eq!(engine.layout_cache_len(), 2);
        assert_eq!(engine.layout_cache_stats().misses, 2);
        assert_eq!(engine.layout_cache_stats().hits, 0);
    }

    #[test]
    fn aligned_text_recomputes_offsets_for_its_actual_container_width() {
        let resources = TextResources::empty();
        for align in [TextAlign::Center, TextAlign::End] {
            let mut engine = TextEngine::from_resources(&resources);
            let style = TextStyle::default();
            let policy = TextLayout {
                align,
                ..TextLayout::default()
            };
            let _ = engine.shape("12 mm", &style, policy, None);
            let wide = engine.shape("12 mm", &style, policy, Some(120.));
            let narrow = engine.shape("12 mm", &style, policy, Some(80.));
            let wide_offset = wide.lines().next().unwrap().metrics().offset;
            let narrow_offset = narrow.lines().next().unwrap().metrics().offset;
            assert!(wide_offset > narrow_offset);
            assert_eq!(engine.layout_cache_len(), 3);
        }
    }

    #[test]
    fn explicit_direction_overrides_the_first_strong_character() {
        let mut engine = TextEngine::from_resources(&TextResources::empty());
        for (text, base_direction, rtl) in [
            ("Label", BaseDirection::Rtl, true),
            ("العربية", BaseDirection::Ltr, false),
        ] {
            let layout = engine.shape(
                text,
                &TextStyle::default(),
                TextLayout {
                    base_direction,
                    ..TextLayout::default()
                },
                Some(180.0),
            );
            assert_eq!(layout.is_rtl(), rtl);
        }
    }

    #[test]
    fn cached_logical_alignment_matches_fresh_layout_across_widths() {
        let resources = TextResources::empty();
        let style = TextStyle::default();
        for (text, base_direction, align, can_reuse) in [
            ("العربية", BaseDirection::Auto, TextAlign::Start, false),
            ("العربية", BaseDirection::Auto, TextAlign::End, true),
            ("Label", BaseDirection::Auto, TextAlign::Start, true),
            ("Label", BaseDirection::Auto, TextAlign::End, false),
            ("Label", BaseDirection::Rtl, TextAlign::Start, false),
            ("Label", BaseDirection::Rtl, TextAlign::End, true),
        ] {
            let mut engine = TextEngine::from_resources(&resources);
            let policy = TextLayout {
                align,
                base_direction,
                ..TextLayout::default()
            };
            let _ = engine.shape(text, &style, policy, Some(180.0));
            let warm = engine.shape(text, &style, policy, Some(120.0));
            let cold =
                TextEngine::from_resources(&resources).shape(text, &style, policy, Some(120.0));
            assert_eq!(
                warm.lines().next().unwrap().metrics().offset,
                cold.lines().next().unwrap().metrics().offset,
                "{text} {base_direction:?} {align:?}",
            );
            assert_eq!(
                engine.layout_cache_stats().hits,
                if can_reuse { 1 } else { 0 }
            );
        }
    }

    #[test]
    fn shape_reuses_layout_for_compatible_narrower_wrap_width() {
        let resources = TextResources::empty();
        let mut engine = TextEngine::from_resources(&resources);
        let style = TextStyle::default();

        let wide = engine.shape("Label", &style, TextLayout::default(), Some(120.0));
        let narrower = engine.shape("Label", &style, TextLayout::default(), Some(80.0));

        assert_eq!(wide.width(), narrower.width());
        assert_eq!(engine.layout_cache_len(), 1);
        assert_eq!(engine.layout_cache_stats().misses, 1);
        assert_eq!(engine.layout_cache_stats().hits, 1);
    }

    #[test]
    fn shape_does_not_use_constrained_layout_for_unbounded_width() {
        let resources = TextResources::empty();
        let mut engine = TextEngine::from_resources(&resources);
        let style = TextStyle::default();

        let _ = engine.shape("Shared label", &style, TextLayout::default(), Some(120.0));
        let _ = engine.shape("Shared label", &style, TextLayout::default(), None);

        assert_eq!(engine.layout_cache_len(), 2);
        assert_eq!(engine.layout_cache_stats().misses, 2);
        assert_eq!(engine.layout_cache_stats().hits, 0);
    }

    #[test]
    fn shape_style_participates_in_cache_key() {
        let resources = TextResources::empty();
        let mut engine = TextEngine::from_resources(&resources);
        let normal = TextStyle::default();
        let bold = TextStyle {
            font_weight: FontWeight::BOLD,
            ..TextStyle::default()
        };

        let _ = engine.shape("Shared label", &normal, TextLayout::default(), None);
        let _ = engine.shape("Shared label", &bold, TextLayout::default(), None);

        assert_eq!(engine.layout_cache_len(), 2);
        assert_eq!(engine.layout_cache_stats().misses, 2);
        assert_eq!(engine.layout_cache_stats().hits, 0);
    }

    #[test]
    fn logical_text_layout_participates_in_cache_key() {
        let resources = TextResources::empty();
        let mut engine = TextEngine::from_resources(&resources);
        let style = TextStyle::default();
        let ltr = TextLayout {
            align: TextAlign::Start,
            base_direction: BaseDirection::Ltr,
            ..TextLayout::default()
        };
        let rtl = TextLayout {
            align: TextAlign::Start,
            base_direction: BaseDirection::Rtl,
            ..TextLayout::default()
        };
        let auto = TextLayout {
            align: TextAlign::Start,
            base_direction: BaseDirection::Auto,
            ..TextLayout::default()
        };

        engine.shape("mixed العربية", &style, ltr, Some(180.0));
        engine.shape("mixed العربية", &style, rtl, Some(180.0));
        engine.shape("mixed العربية", &style, auto, Some(180.0));

        assert_eq!(engine.layout_cache_len(), 3);
        assert_eq!(engine.layout_cache_stats().misses, 3);
    }
}
