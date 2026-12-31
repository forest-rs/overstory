// Copyright 2026 the Overstory Authors
// SPDX-License-Identifier: Apache-2.0 OR MIT

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use understory_presentation::Edges;

use super::LayoutDimension;
use super::inspection::{join_summary_parts, push_labeled_summary_part, scalar_summary};
use super::taffy_scalar;

/// Child layout strategy for an element.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LayoutDisplay {
    /// Flexbox layout.
    Flex,
    /// Two-dimensional grid layout.
    Grid,
    /// The element and its descendants do not generate layout boxes.
    None,
}

impl LayoutDisplay {
    fn inspection_summary(self) -> &'static str {
        match self {
            Self::Flex => "flex",
            Self::Grid => "grid",
            Self::None => "none",
        }
    }

    fn to_taffy(self) -> taffy::Display {
        match self {
            Self::Flex => taffy::Display::Flex,
            Self::Grid => taffy::Display::Grid,
            Self::None => taffy::Display::None,
        }
    }
}

/// Main-axis flow for flex layout.
///
/// Horizontal flow is relative to the element's inherited
/// [`LayoutDirection`](crate::LayoutDirection): `Row` advances from inline
/// start to inline end, while `RowReverse` advances in the opposite direction.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FlexDirection {
    /// Children flow horizontally from inline start to inline end.
    Row,
    /// Children flow horizontally from inline end to inline start.
    RowReverse,
    /// Children flow vertically from top to bottom.
    Column,
    /// Children flow vertically from bottom to top.
    ColumnReverse,
}

impl FlexDirection {
    fn inspection_summary(self) -> &'static str {
        match self {
            Self::Row => "row",
            Self::RowReverse => "row-reverse",
            Self::Column => "column",
            Self::ColumnReverse => "column-reverse",
        }
    }

    fn to_taffy(self) -> taffy::FlexDirection {
        match self {
            Self::Row => taffy::FlexDirection::Row,
            Self::RowReverse => taffy::FlexDirection::RowReverse,
            Self::Column => taffy::FlexDirection::Column,
            Self::ColumnReverse => taffy::FlexDirection::ColumnReverse,
        }
    }
}

/// Flex line-wrapping behavior for a container.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LayoutWrap {
    /// Keep all flex items on one line.
    NoWrap,
    /// Wrap items onto additional lines in the container's cross-axis
    /// direction.
    Wrap,
    /// Wrap items onto additional lines in the reverse cross-axis direction.
    WrapReverse,
}

impl LayoutWrap {
    fn inspection_summary(self) -> &'static str {
        match self {
            Self::NoWrap => "nowrap",
            Self::Wrap => "wrap",
            Self::WrapReverse => "wrap-reverse",
        }
    }

    fn to_taffy(self) -> taffy::FlexWrap {
        match self {
            Self::NoWrap => taffy::FlexWrap::NoWrap,
            Self::Wrap => taffy::FlexWrap::Wrap,
            Self::WrapReverse => taffy::FlexWrap::WrapReverse,
        }
    }
}

/// Cross-axis alignment mode.
///
/// When updating exhaustive matches, include [`Self::Baseline`] for text rows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LayoutAlign {
    /// Pack toward the start of the axis.
    Start,
    /// Pack at the center of the axis.
    Center,
    /// Pack toward the end of the axis.
    End,
    /// Align children on their first text baseline where supported.
    Baseline,
    /// Stretch to fill the available cross-axis space.
    Stretch,
}

impl LayoutAlign {
    fn inspection_summary(self) -> &'static str {
        match self {
            Self::Start => "start",
            Self::Center => "center",
            Self::End => "end",
            Self::Baseline => "baseline",
            Self::Stretch => "stretch",
        }
    }

    fn to_taffy(self) -> taffy::AlignItems {
        match self {
            Self::Start => taffy::AlignItems::START,
            Self::Center => taffy::AlignItems::CENTER,
            Self::End => taffy::AlignItems::END,
            Self::Baseline => taffy::AlignItems::BASELINE,
            Self::Stretch => taffy::AlignItems::STRETCH,
        }
    }
}

/// Main-axis content distribution.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LayoutJustify {
    /// Pack children at the start of the main axis.
    Start,
    /// Center children on the main axis.
    Center,
    /// Pack children at the end of the main axis.
    End,
}

impl LayoutJustify {
    fn inspection_summary(self) -> &'static str {
        match self {
            Self::Start => "start",
            Self::Center => "center",
            Self::End => "end",
        }
    }

    fn to_taffy(self) -> taffy::JustifyContent {
        match self {
            Self::Start => taffy::JustifyContent::START,
            Self::Center => taffy::JustifyContent::CENTER,
            Self::End => taffy::JustifyContent::END,
        }
    }
}

/// Overflow contribution for one axis.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LayoutOverflowMode {
    /// Overflow contributes normally.
    Visible,
    /// Clip overflow without becoming a scroll container.
    Clip,
    /// Hide overflow and use zero automatic minimum size.
    Hidden,
    /// Reserve scrollbar layout space and use zero automatic minimum size.
    Scroll,
}

impl LayoutOverflowMode {
    fn inspection_summary(self) -> &'static str {
        match self {
            Self::Visible => "visible",
            Self::Clip => "clip",
            Self::Hidden => "hidden",
            Self::Scroll => "scroll",
        }
    }

    fn to_taffy(self) -> taffy::Overflow {
        match self {
            Self::Visible => taffy::Overflow::Visible,
            Self::Clip => taffy::Overflow::Clip,
            Self::Hidden => taffy::Overflow::Hidden,
            Self::Scroll => taffy::Overflow::Scroll,
        }
    }
}

/// Container-layout contribution for an element.
///
/// This covers the layout algorithm, main-axis direction, and line wrapping.
/// Size, spacing, placement, alignment, and overflow are separate longhands.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct LayoutContainer {
    display: Option<LayoutDisplay>,
    direction: Option<FlexDirection>,
    wrap: Option<LayoutWrap>,
}

impl LayoutContainer {
    /// Creates an empty container contribution.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            display: None,
            direction: None,
            wrap: None,
        }
    }

    /// Creates a flex container contribution.
    #[must_use]
    pub const fn flex() -> Self {
        Self::new().display(LayoutDisplay::Flex)
    }

    /// Creates a grid container contribution.
    #[must_use]
    pub const fn grid() -> Self {
        Self::new().display(LayoutDisplay::Grid)
    }

    /// Creates a horizontal flex-row contribution.
    #[must_use]
    pub const fn row() -> Self {
        Self::flex().direction(FlexDirection::Row)
    }

    /// Creates a horizontal flex row flowing from inline end to inline start.
    #[must_use]
    pub const fn row_reverse() -> Self {
        Self::flex().direction(FlexDirection::RowReverse)
    }

    /// Creates a vertical flex-column contribution.
    #[must_use]
    pub const fn column() -> Self {
        Self::flex().direction(FlexDirection::Column)
    }

    /// Creates a vertical flex column flowing from bottom to top.
    #[must_use]
    pub const fn column_reverse() -> Self {
        Self::flex().direction(FlexDirection::ColumnReverse)
    }

    /// Sets the child layout strategy.
    #[must_use]
    pub const fn display(mut self, display: LayoutDisplay) -> Self {
        self.display = Some(display);
        self
    }

    /// Sets the flex main-axis direction.
    #[must_use]
    pub const fn direction(mut self, direction: FlexDirection) -> Self {
        self.direction = Some(direction);
        self
    }

    /// Sets whether flex items wrap onto additional lines.
    #[must_use]
    pub const fn wrap(mut self, wrap: LayoutWrap) -> Self {
        self.wrap = Some(wrap);
        self
    }

    pub(super) fn is_empty(&self) -> bool {
        self == &Self::default()
    }

    pub(crate) fn inspection_summary(&self) -> String {
        let mut parts = Vec::new();
        if let Some(display) = self.display {
            push_labeled_summary_part(&mut parts, "display", display.inspection_summary());
        }
        if let Some(direction) = self.direction {
            push_labeled_summary_part(&mut parts, "direction", direction.inspection_summary());
        }
        if let Some(wrap) = self.wrap {
            push_labeled_summary_part(&mut parts, "wrap", wrap.inspection_summary());
        }
        join_summary_parts(parts, ", ")
    }

    pub(crate) fn inspection_fields(&self) -> Vec<(&'static str, String)> {
        let mut fields = Vec::new();
        if let Some(display) = self.display {
            fields.push(("Display", String::from(display.inspection_summary())));
        }
        if let Some(direction) = self.direction {
            fields.push(("Direction", String::from(direction.inspection_summary())));
        }
        if let Some(wrap) = self.wrap {
            fields.push(("Wrap", String::from(wrap.inspection_summary())));
        }
        fields
    }

    pub(super) fn merge_from(&mut self, other: Self) {
        if other.display.is_some() {
            self.display = other.display;
        }
        if other.direction.is_some() {
            self.direction = other.direction;
        }
        if other.wrap.is_some() {
            self.wrap = other.wrap;
        }
    }

    pub(super) fn apply_to(&self, style: &mut taffy::Style) {
        if let Some(display) = self.display {
            style.display = display.to_taffy();
        }
        if let Some(direction) = self.direction {
            style.flex_direction = direction.to_taffy();
        }
        if let Some(wrap) = self.wrap {
            style.flex_wrap = wrap.to_taffy();
        }
    }
}

/// Size contribution for an element.
///
/// This covers explicit dimensions, min/max constraints, flex basis, and flex
/// grow/shrink factors.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct LayoutSize {
    width: Option<LayoutDimension>,
    height: Option<LayoutDimension>,
    min_width: Option<LayoutDimension>,
    min_height: Option<LayoutDimension>,
    max_width: Option<LayoutDimension>,
    max_height: Option<LayoutDimension>,
    flex_basis: Option<LayoutDimension>,
    flex_grow: Option<f64>,
    flex_shrink: Option<f64>,
}

impl LayoutSize {
    /// Creates an empty size contribution.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            width: None,
            height: None,
            min_width: None,
            min_height: None,
            max_width: None,
            max_height: None,
            flex_basis: None,
            flex_grow: None,
            flex_shrink: None,
        }
    }

    /// Creates a fixed logical-pixel size contribution.
    #[must_use]
    pub const fn logical(width: f64, height: f64) -> Self {
        Self::new()
            .width(LayoutDimension::Logical(width))
            .height(LayoutDimension::Logical(height))
    }

    /// Creates a percent-of-containing-block size contribution.
    #[must_use]
    pub const fn percent(width: f64, height: f64) -> Self {
        Self::new()
            .width(LayoutDimension::Percent(width))
            .height(LayoutDimension::Percent(height))
    }

    /// Creates a fixed logical-pixel minimum-size contribution.
    #[must_use]
    pub const fn min_logical(width: f64, height: f64) -> Self {
        Self::new()
            .min_width(LayoutDimension::Logical(width))
            .min_height(LayoutDimension::Logical(height))
    }

    /// Creates a fixed logical-pixel maximum-size contribution.
    #[must_use]
    pub const fn max_logical(width: f64, height: f64) -> Self {
        Self::new()
            .max_width(LayoutDimension::Logical(width))
            .max_height(LayoutDimension::Logical(height))
    }

    /// Sets the width contribution.
    #[must_use]
    pub const fn width(mut self, width: LayoutDimension) -> Self {
        self.width = Some(width);
        self
    }

    /// Sets the height contribution.
    #[must_use]
    pub const fn height(mut self, height: LayoutDimension) -> Self {
        self.height = Some(height);
        self
    }

    /// Sets the minimum width contribution.
    #[must_use]
    pub const fn min_width(mut self, min_width: LayoutDimension) -> Self {
        self.min_width = Some(min_width);
        self
    }

    /// Sets the minimum height contribution.
    #[must_use]
    pub const fn min_height(mut self, min_height: LayoutDimension) -> Self {
        self.min_height = Some(min_height);
        self
    }

    /// Sets the maximum width contribution.
    #[must_use]
    pub const fn max_width(mut self, max_width: LayoutDimension) -> Self {
        self.max_width = Some(max_width);
        self
    }

    /// Sets the maximum height contribution.
    #[must_use]
    pub const fn max_height(mut self, max_height: LayoutDimension) -> Self {
        self.max_height = Some(max_height);
        self
    }

    /// Sets the flex basis contribution.
    #[must_use]
    pub const fn flex_basis(mut self, basis: LayoutDimension) -> Self {
        self.flex_basis = Some(basis);
        self
    }

    /// Sets the flex grow factor contribution.
    #[must_use]
    pub const fn flex_grow(mut self, grow: f64) -> Self {
        self.flex_grow = Some(grow);
        self
    }

    /// Sets the flex shrink factor contribution.
    #[must_use]
    pub const fn flex_shrink(mut self, shrink: f64) -> Self {
        self.flex_shrink = Some(shrink);
        self
    }

    pub(super) fn is_empty(&self) -> bool {
        self == &Self::default()
    }

    pub(crate) fn inspection_summary(&self) -> String {
        let mut parts = Vec::new();
        if let Some(width) = self.width {
            push_labeled_summary_part(&mut parts, "width", width.inspection_summary());
        }
        if let Some(height) = self.height {
            push_labeled_summary_part(&mut parts, "height", height.inspection_summary());
        }
        if let Some(min_width) = self.min_width {
            push_labeled_summary_part(&mut parts, "min width", min_width.inspection_summary());
        }
        if let Some(min_height) = self.min_height {
            push_labeled_summary_part(&mut parts, "min height", min_height.inspection_summary());
        }
        if let Some(max_width) = self.max_width {
            push_labeled_summary_part(&mut parts, "max width", max_width.inspection_summary());
        }
        if let Some(max_height) = self.max_height {
            push_labeled_summary_part(&mut parts, "max height", max_height.inspection_summary());
        }
        if let Some(flex_basis) = self.flex_basis {
            push_labeled_summary_part(&mut parts, "basis", flex_basis.inspection_summary());
        }
        if let Some(flex_grow) = self.flex_grow {
            push_labeled_summary_part(&mut parts, "grow", scalar_summary(flex_grow));
        }
        if let Some(flex_shrink) = self.flex_shrink {
            push_labeled_summary_part(&mut parts, "shrink", scalar_summary(flex_shrink));
        }
        join_summary_parts(parts, ", ")
    }

    pub(crate) fn inspection_fields(&self) -> Vec<(&'static str, String)> {
        let mut fields = Vec::new();
        if let Some(width) = self.width {
            fields.push(("Width", width.inspection_summary()));
        }
        if let Some(height) = self.height {
            fields.push(("Height", height.inspection_summary()));
        }
        if let Some(min_width) = self.min_width {
            fields.push(("Min width", min_width.inspection_summary()));
        }
        if let Some(min_height) = self.min_height {
            fields.push(("Min height", min_height.inspection_summary()));
        }
        if let Some(max_width) = self.max_width {
            fields.push(("Max width", max_width.inspection_summary()));
        }
        if let Some(max_height) = self.max_height {
            fields.push(("Max height", max_height.inspection_summary()));
        }
        if let Some(flex_basis) = self.flex_basis {
            fields.push(("Flex basis", flex_basis.inspection_summary()));
        }
        if let Some(flex_grow) = self.flex_grow {
            fields.push(("Flex grow", scalar_summary(flex_grow)));
        }
        if let Some(flex_shrink) = self.flex_shrink {
            fields.push(("Flex shrink", scalar_summary(flex_shrink)));
        }
        fields
    }

    pub(super) fn merge_from(&mut self, other: Self) {
        if other.width.is_some() {
            self.width = other.width;
        }
        if other.height.is_some() {
            self.height = other.height;
        }
        if other.min_width.is_some() {
            self.min_width = other.min_width;
        }
        if other.min_height.is_some() {
            self.min_height = other.min_height;
        }
        if other.max_width.is_some() {
            self.max_width = other.max_width;
        }
        if other.max_height.is_some() {
            self.max_height = other.max_height;
        }
        if other.flex_basis.is_some() {
            self.flex_basis = other.flex_basis;
        }
        if other.flex_grow.is_some() {
            self.flex_grow = other.flex_grow;
        }
        if other.flex_shrink.is_some() {
            self.flex_shrink = other.flex_shrink;
        }
    }

    pub(super) fn apply_to(&self, style: &mut taffy::Style) {
        if let Some(width) = self.width {
            style.size.width = width.to_taffy().into();
        }
        if let Some(height) = self.height {
            style.size.height = height.to_taffy().into();
        }
        if let Some(min_width) = self.min_width {
            style.min_size.width = min_width.to_taffy();
        }
        if let Some(min_height) = self.min_height {
            style.min_size.height = min_height.to_taffy();
        }
        if let Some(max_width) = self.max_width {
            style.max_size.width = max_width.to_taffy();
        }
        if let Some(max_height) = self.max_height {
            style.max_size.height = max_height.to_taffy();
        }
        if let Some(flex_basis) = self.flex_basis {
            style.flex_basis = flex_basis.to_taffy().into();
        }
        if let Some(flex_grow) = self.flex_grow {
            style.flex_grow = taffy_scalar(flex_grow);
        }
        if let Some(flex_shrink) = self.flex_shrink {
            style.flex_shrink = taffy_scalar(flex_shrink);
        }
    }
}

/// Logical rectangle edge values.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LayoutEdges {
    left: f64,
    right: f64,
    top: f64,
    bottom: f64,
}

impl LayoutEdges {
    /// Creates edge values with every side set to `value`.
    #[must_use]
    pub const fn all(value: f64) -> Self {
        Self {
            left: value,
            right: value,
            top: value,
            bottom: value,
        }
    }

    /// Creates edge values from horizontal and vertical pairs.
    #[must_use]
    pub const fn xy(horizontal: f64, vertical: f64) -> Self {
        Self {
            left: horizontal,
            right: horizontal,
            top: vertical,
            bottom: vertical,
        }
    }

    const fn new(top: f64, right: f64, bottom: f64, left: f64) -> Self {
        Self {
            left,
            right,
            top,
            bottom,
        }
    }

    pub(crate) fn from_surface_edges(edges: Edges<f64>) -> Self {
        Self::new(edges.top, edges.right, edges.bottom, edges.left)
    }

    pub(crate) fn is_zero(&self) -> bool {
        self.left == 0.0 && self.right == 0.0 && self.top == 0.0 && self.bottom == 0.0
    }

    fn to_taffy_length_percentage(self) -> taffy::Rect<taffy::LengthPercentage> {
        taffy::Rect {
            left: taffy::LengthPercentage::length(taffy_scalar(self.left)),
            right: taffy::LengthPercentage::length(taffy_scalar(self.right)),
            top: taffy::LengthPercentage::length(taffy_scalar(self.top)),
            bottom: taffy::LengthPercentage::length(taffy_scalar(self.bottom)),
        }
    }

    fn to_taffy_length_percentage_auto(self) -> taffy::Rect<taffy::LengthPercentageAuto> {
        taffy::Rect {
            left: taffy::LengthPercentageAuto::length(taffy_scalar(self.left)),
            right: taffy::LengthPercentageAuto::length(taffy_scalar(self.right)),
            top: taffy::LengthPercentageAuto::length(taffy_scalar(self.top)),
            bottom: taffy::LengthPercentageAuto::length(taffy_scalar(self.bottom)),
        }
    }

    fn inspection_summary(self) -> String {
        if self.left == self.right && self.left == self.top && self.left == self.bottom {
            return format!("{}px", scalar_summary(self.left));
        }
        if self.left == self.right && self.top == self.bottom {
            return format!(
                "x {}px, y {}px",
                scalar_summary(self.left),
                scalar_summary(self.top)
            );
        }
        format!(
            "left {}px, right {}px, top {}px, bottom {}px",
            scalar_summary(self.left),
            scalar_summary(self.right),
            scalar_summary(self.top),
            scalar_summary(self.bottom)
        )
    }
}

/// Row and column gap contribution.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LayoutGap {
    horizontal: f64,
    vertical: f64,
}

impl LayoutGap {
    /// Creates equal horizontal and vertical gaps.
    #[must_use]
    pub const fn all(value: f64) -> Self {
        Self {
            horizontal: value,
            vertical: value,
        }
    }

    fn to_taffy(self) -> taffy::Size<taffy::LengthPercentage> {
        taffy::Size {
            width: taffy::LengthPercentage::length(taffy_scalar(self.horizontal)),
            height: taffy::LengthPercentage::length(taffy_scalar(self.vertical)),
        }
    }

    fn inspection_summary(self) -> String {
        if self.horizontal == self.vertical {
            return format!("{}px", scalar_summary(self.horizontal));
        }
        format!(
            "x {}px, y {}px",
            scalar_summary(self.horizontal),
            scalar_summary(self.vertical)
        )
    }
}

/// Spacing contribution for an element.
///
/// This covers margins and child gaps. Layout receives resolved box padding
/// internally after the cascade has combined `Surface.Padding*` and border
/// widths; app code should author padding through surface/box properties.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct LayoutSpacing {
    margin: Option<LayoutEdges>,
    padding: Option<LayoutEdges>,
    gap: Option<LayoutGap>,
}

impl LayoutSpacing {
    /// Creates an empty spacing contribution.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            margin: None,
            padding: None,
            gap: None,
        }
    }

    /// Creates a uniform margin contribution.
    #[must_use]
    pub const fn margin_all(value: f64) -> Self {
        Self::new().margin(LayoutEdges::all(value))
    }

    /// Creates a horizontal/vertical margin contribution.
    #[must_use]
    pub const fn margin_xy(horizontal: f64, vertical: f64) -> Self {
        Self::new().margin(LayoutEdges::xy(horizontal, vertical))
    }

    /// Creates a uniform child-gap contribution.
    #[must_use]
    pub const fn gap(value: f64) -> Self {
        Self::new().with_gap(LayoutGap::all(value))
    }

    /// Sets the margin contribution.
    #[must_use]
    pub const fn margin(mut self, margin: LayoutEdges) -> Self {
        self.margin = Some(margin);
        self
    }

    pub(crate) const fn padding(mut self, padding: LayoutEdges) -> Self {
        self.padding = Some(padding);
        self
    }

    /// Sets the child-gap contribution.
    #[must_use]
    pub const fn with_gap(mut self, gap: LayoutGap) -> Self {
        self.gap = Some(gap);
        self
    }

    pub(super) fn is_empty(&self) -> bool {
        self == &Self::default()
    }

    pub(crate) fn inspection_summary(&self) -> String {
        let mut parts = Vec::new();
        if let Some(margin) = self.margin {
            push_labeled_summary_part(&mut parts, "margin", margin.inspection_summary());
        }
        if let Some(gap) = self.gap {
            push_labeled_summary_part(&mut parts, "gap", gap.inspection_summary());
        }
        join_summary_parts(parts, ", ")
    }

    pub(crate) fn inspection_fields(&self) -> Vec<(&'static str, String)> {
        let mut fields = Vec::new();
        if let Some(margin) = self.margin {
            fields.push(("Margin", margin.inspection_summary()));
        }
        if let Some(gap) = self.gap {
            fields.push(("Gap", gap.inspection_summary()));
        }
        fields
    }

    pub(super) fn merge_from(&mut self, other: Self) {
        if other.margin.is_some() {
            self.margin = other.margin;
        }
        if other.padding.is_some() {
            self.padding = other.padding;
        }
        if other.gap.is_some() {
            self.gap = other.gap;
        }
    }

    pub(super) fn apply_to(&self, style: &mut taffy::Style) {
        if let Some(margin) = self.margin {
            style.margin = margin.to_taffy_length_percentage_auto();
        }
        if let Some(padding) = self.padding {
            style.padding = padding.to_taffy_length_percentage();
        }
        if let Some(gap) = self.gap {
            style.gap = gap.to_taffy();
        }
    }
}

/// Alignment contribution for an element.
///
/// This covers child alignment and this element's cross-axis alignment within
/// its parent.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct LayoutAlignment {
    align_items: Option<LayoutAlign>,
    align_self: Option<LayoutAlign>,
    justify_items: Option<LayoutAlign>,
    justify_self: Option<LayoutAlign>,
    justify_content: Option<LayoutJustify>,
}

impl LayoutAlignment {
    /// Creates an empty alignment contribution.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            align_items: None,
            align_self: None,
            justify_items: None,
            justify_self: None,
            justify_content: None,
        }
    }

    /// Sets child cross-axis alignment.
    #[must_use]
    pub const fn align_items(mut self, align: LayoutAlign) -> Self {
        self.align_items = Some(align);
        self
    }

    /// Sets this element's cross-axis alignment in its parent.
    #[must_use]
    pub const fn align_self(mut self, align: LayoutAlign) -> Self {
        self.align_self = Some(align);
        self
    }

    /// Sets child alignment in a grid container's inline axis.
    #[must_use]
    pub const fn justify_items(mut self, align: LayoutAlign) -> Self {
        self.justify_items = Some(align);
        self
    }

    /// Sets this grid item's alignment in its parent's inline axis.
    #[must_use]
    pub const fn justify_self(mut self, align: LayoutAlign) -> Self {
        self.justify_self = Some(align);
        self
    }

    /// Sets child main-axis distribution.
    #[must_use]
    pub const fn justify_content(mut self, justify: LayoutJustify) -> Self {
        self.justify_content = Some(justify);
        self
    }

    pub(super) fn is_empty(&self) -> bool {
        self == &Self::default()
    }

    pub(crate) fn inspection_summary(&self) -> String {
        let mut parts = Vec::new();
        if let Some(align_items) = self.align_items {
            push_labeled_summary_part(&mut parts, "items", align_items.inspection_summary());
        }
        if let Some(align_self) = self.align_self {
            push_labeled_summary_part(&mut parts, "self", align_self.inspection_summary());
        }
        if let Some(justify_items) = self.justify_items {
            push_labeled_summary_part(
                &mut parts,
                "inline items",
                justify_items.inspection_summary(),
            );
        }
        if let Some(justify_self) = self.justify_self {
            push_labeled_summary_part(&mut parts, "inline self", justify_self.inspection_summary());
        }
        if let Some(justify_content) = self.justify_content {
            push_labeled_summary_part(&mut parts, "content", justify_content.inspection_summary());
        }
        join_summary_parts(parts, ", ")
    }

    pub(crate) fn inspection_fields(&self) -> Vec<(&'static str, String)> {
        let mut fields = Vec::new();
        if let Some(align_items) = self.align_items {
            fields.push((
                "Align items",
                String::from(align_items.inspection_summary()),
            ));
        }
        if let Some(align_self) = self.align_self {
            fields.push(("Align self", String::from(align_self.inspection_summary())));
        }
        if let Some(justify_items) = self.justify_items {
            fields.push((
                "Justify items",
                String::from(justify_items.inspection_summary()),
            ));
        }
        if let Some(justify_self) = self.justify_self {
            fields.push((
                "Justify self",
                String::from(justify_self.inspection_summary()),
            ));
        }
        if let Some(justify_content) = self.justify_content {
            fields.push((
                "Justify content",
                String::from(justify_content.inspection_summary()),
            ));
        }
        fields
    }

    pub(super) fn merge_from(&mut self, other: Self) {
        if other.align_items.is_some() {
            self.align_items = other.align_items;
        }
        if other.align_self.is_some() {
            self.align_self = other.align_self;
        }
        if other.justify_items.is_some() {
            self.justify_items = other.justify_items;
        }
        if other.justify_self.is_some() {
            self.justify_self = other.justify_self;
        }
        if other.justify_content.is_some() {
            self.justify_content = other.justify_content;
        }
    }

    pub(super) fn apply_to(&self, style: &mut taffy::Style) {
        if let Some(align_items) = self.align_items {
            style.align_items = align_items.to_taffy();
        }
        if let Some(align_self) = self.align_self {
            style.align_self = Some(align_self.to_taffy());
        }
        if let Some(justify_items) = self.justify_items {
            style.justify_items = justify_items.to_taffy();
        }
        if let Some(justify_self) = self.justify_self {
            style.justify_self = Some(justify_self.to_taffy());
        }
        if let Some(justify_content) = self.justify_content {
            style.justify_content = justify_content.to_taffy();
        }
    }
}

/// Overflow contribution for an element.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct LayoutOverflow {
    x: Option<LayoutOverflowMode>,
    y: Option<LayoutOverflowMode>,
}

impl LayoutOverflow {
    /// Creates an empty overflow contribution.
    #[must_use]
    pub const fn new() -> Self {
        Self { x: None, y: None }
    }

    /// Creates an overflow contribution that applies to both axes.
    #[must_use]
    pub const fn all(mode: LayoutOverflowMode) -> Self {
        Self::new().x(mode).y(mode)
    }

    /// Sets horizontal overflow.
    #[must_use]
    pub const fn x(mut self, mode: LayoutOverflowMode) -> Self {
        self.x = Some(mode);
        self
    }

    /// Sets vertical overflow.
    #[must_use]
    pub const fn y(mut self, mode: LayoutOverflowMode) -> Self {
        self.y = Some(mode);
        self
    }

    pub(super) fn is_empty(&self) -> bool {
        self == &Self::default()
    }

    pub(crate) fn inspection_summary(&self) -> String {
        match (self.x, self.y) {
            (Some(x), Some(y)) if x == y => String::from(x.inspection_summary()),
            _ => {
                let mut parts = Vec::new();
                if let Some(x) = self.x {
                    push_labeled_summary_part(&mut parts, "x", x.inspection_summary());
                }
                if let Some(y) = self.y {
                    push_labeled_summary_part(&mut parts, "y", y.inspection_summary());
                }
                join_summary_parts(parts, ", ")
            }
        }
    }

    pub(crate) fn inspection_fields(&self) -> Vec<(&'static str, String)> {
        let mut fields = Vec::new();
        if let Some(x) = self.x {
            fields.push(("X", String::from(x.inspection_summary())));
        }
        if let Some(y) = self.y {
            fields.push(("Y", String::from(y.inspection_summary())));
        }
        fields
    }

    pub(super) fn merge_from(&mut self, other: Self) {
        if other.x.is_some() {
            self.x = other.x;
        }
        if other.y.is_some() {
            self.y = other.y;
        }
    }

    pub(super) fn apply_to(&self, style: &mut taffy::Style) {
        if let Some(x) = self.x {
            style.overflow.x = x.to_taffy();
        }
        if let Some(y) = self.y {
            style.overflow.y = y.to_taffy();
        }
    }
}
