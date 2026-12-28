// Copyright 2026 the Overstory Authors
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Presentation collection and lowering into an imaging scene.

use alloc::vec::Vec;
use core::cell::RefCell;

use imaging::record::Scene;
use kurbo::{Affine, BezPath, Cap, Point, Rect, Stroke};
use peniko::{Brush, Color, Fill};
use understory_box_tree::NodeId;
use understory_layer_tree::layer::SurfaceId;
use understory_presentation::{
    BaseDirection, BorderSide, BorderSideGeometry, BorderStyle, BoxContour, BoxDecorationGeometry,
    PathPaintOrder, PathPrimitive, PresentationStore, Primitive, Side, SurfacePrimitive, TextAlign,
    TextPrimitive, TextWrapMode,
};

use crate::behavior::PresentContext;
use crate::channels::{COMPOSE, GEOMETRY, PAINT};
use crate::element::ElementId;
use crate::lookup::UiResolveLookup;
use crate::text::{BrushIndex, TextEngine};

use super::Ui;

fn text_paint_width(
    plain: &understory_presentation::PlainTextPrimitive,
    width: f64,
) -> Option<f64> {
    // Reuse the natural measurement for ordinary left-aligned labels. Even
    // unwrapped text needs the box width for centering or right alignment.
    // Auto can resolve to RTL, including when the application is LTR.
    match (
        plain.style.text_wrap_mode,
        plain.layout.align,
        plain.layout.base_direction,
    ) {
        (TextWrapMode::NoWrap, TextAlign::Start, BaseDirection::Ltr) => None,
        _ => Some(width),
    }
}

fn lower_path<S: imaging::PaintSink + ?Sized>(
    path: &PathPrimitive,
    painter: &mut imaging::Painter<'_, S>,
) {
    match path.paint_order {
        PathPaintOrder::FillThenStroke => {
            lower_path_fill(path, painter);
            lower_path_stroke(path, painter);
        }
        PathPaintOrder::StrokeThenFill => {
            lower_path_stroke(path, painter);
            lower_path_fill(path, painter);
        }
    }
}

fn lower_path_fill<S: imaging::PaintSink + ?Sized>(
    path: &PathPrimitive,
    painter: &mut imaging::Painter<'_, S>,
) {
    if let Some(fill) = path.fill.as_ref() {
        painter
            .fill(&path.path, &fill.brush)
            .transform(path.transform)
            .fill_rule(fill.rule)
            .draw();
    }
}

fn lower_path_stroke<S: imaging::PaintSink + ?Sized>(
    path: &PathPrimitive,
    painter: &mut imaging::Painter<'_, S>,
) {
    if let Some(stroke) = path.stroke.as_ref() {
        painter
            .stroke(&path.path, &stroke.stroke, &stroke.brush)
            .transform(path.transform)
            .draw();
    }
}

fn fill_contour<S: imaging::PaintSink + ?Sized>(
    contour: BoxContour,
    brush: &Brush,
    brush_transform: Option<Affine>,
    painter: &mut imaging::Painter<'_, S>,
) {
    if let Some(rounded) = contour.rounded_rect() {
        painter
            .fill(rounded, brush)
            .brush_transform(brush_transform)
            .draw();
    } else {
        let path = contour.to_path();
        painter
            .fill(&path, brush)
            .brush_transform(brush_transform)
            .draw();
    }
}

/// Surface gradient and image background brushes are authored in the unit
/// square `[0, 1]²`; this maps that square onto the element bounds so one brush
/// fits any control size. Solid brushes need no transform.
///
/// This is the static form of bounds-fitted brushes; making the transform an
/// explicit, animatable value is tracked as a follow-up (see the
/// `overstory_look_signature` GAPS log).
fn bounds_fitted_brush_transform(brush: &Brush, bounds: Rect) -> Option<Affine> {
    match brush {
        Brush::Gradient(_) | Brush::Image(_) => Some(
            Affine::translate((bounds.x0, bounds.y0))
                * Affine::scale_non_uniform(bounds.width(), bounds.height()),
        ),
        _ => None,
    }
}

fn lower_surface_border<S: imaging::PaintSink + ?Sized>(
    surface: &SurfacePrimitive,
    geometry: BoxDecorationGeometry,
    painter: &mut imaging::Painter<'_, S>,
) {
    if let Some(side) = surface.border.uniform_visible_side()
        && side.style == BorderStyle::Solid
    {
        let Some(brush) = side.brush.as_ref() else {
            return;
        };
        let path = geometry.to_border_ring_path();
        painter
            .fill(&path, brush)
            .brush_transform(side.brush_transform)
            .fill_rule(Fill::EvenOdd)
            .draw();
        return;
    }

    for side in Side::ALL {
        let border_side = match side {
            Side::Top => &surface.border.top,
            Side::Right => &surface.border.right,
            Side::Bottom => &surface.border.bottom,
            Side::Left => &surface.border.left,
        };
        lower_border_side(geometry.border_side_region(side), border_side, painter);
    }
}

fn lower_border_side<S: imaging::PaintSink + ?Sized>(
    geometry: BorderSideGeometry,
    side: &BorderSide,
    painter: &mut imaging::Painter<'_, S>,
) {
    if geometry.is_empty() {
        return;
    }
    let Some(brush) = side.brush.as_ref() else {
        return;
    };

    match geometry.style {
        BorderStyle::None | BorderStyle::Hidden => {}
        BorderStyle::Solid => {
            fill_border_side_region(geometry, brush, side.brush_transform, painter);
        }
        BorderStyle::Dotted | BorderStyle::Dashed => {
            stroke_border_side_centerline(geometry, brush, side.brush_transform, painter);
        }
        BorderStyle::Double => {
            fill_border_side_band(
                geometry,
                0.0,
                1.0 / 3.0,
                brush,
                side.brush_transform,
                painter,
            );
            fill_border_side_band(
                geometry,
                2.0 / 3.0,
                1.0,
                brush,
                side.brush_transform,
                painter,
            );
        }
        BorderStyle::Groove | BorderStyle::Ridge | BorderStyle::Inset | BorderStyle::Outset => {
            lower_relief_border_side(geometry, brush, side.brush_transform, painter);
        }
    }
}

fn fill_border_side_region<S: imaging::PaintSink + ?Sized>(
    geometry: BorderSideGeometry,
    brush: &Brush,
    brush_transform: Option<Affine>,
    painter: &mut imaging::Painter<'_, S>,
) {
    let mut path = BezPath::new();
    geometry.write_path(&mut path);
    painter
        .fill(&path, brush)
        .brush_transform(brush_transform)
        .draw();
}

fn fill_border_side_band<S: imaging::PaintSink + ?Sized>(
    geometry: BorderSideGeometry,
    outer_t: f64,
    inner_t: f64,
    brush: &Brush,
    brush_transform: Option<Affine>,
    painter: &mut imaging::Painter<'_, S>,
) {
    let path = border_side_band_path(geometry, outer_t, inner_t);
    painter
        .fill(&path, brush)
        .brush_transform(brush_transform)
        .draw();
}

fn stroke_border_side_centerline<S: imaging::PaintSink + ?Sized>(
    geometry: BorderSideGeometry,
    brush: &Brush,
    brush_transform: Option<Affine>,
    painter: &mut imaging::Painter<'_, S>,
) {
    let start = lerp_point(geometry.outer_start, geometry.inner_start, 0.5);
    let end = lerp_point(geometry.outer_end, geometry.inner_end, 0.5);
    let mut path = BezPath::new();
    path.move_to(start);
    path.line_to(end);

    let stroke = match geometry.style {
        BorderStyle::Dotted => Stroke::new(geometry.width)
            .with_caps(Cap::Round)
            .with_dashes(0.0, [0.01, (geometry.width * 1.8).max(1.0)]),
        BorderStyle::Dashed => Stroke::new(geometry.width)
            .with_caps(Cap::Butt)
            .with_dashes(
                0.0,
                [
                    (geometry.width * 3.0).max(1.0),
                    (geometry.width * 2.0).max(1.0),
                ],
            ),
        _ => Stroke::new(geometry.width),
    };

    painter
        .stroke(&path, &stroke, brush)
        .brush_transform(brush_transform)
        .draw();
}

fn lower_relief_border_side<S: imaging::PaintSink + ?Sized>(
    geometry: BorderSideGeometry,
    brush: &Brush,
    brush_transform: Option<Affine>,
    painter: &mut imaging::Painter<'_, S>,
) {
    fill_border_side_region(geometry, brush, brush_transform, painter);

    match geometry.style {
        BorderStyle::Inset | BorderStyle::Outset => {
            let overlay = inset_outset_overlay(geometry.side, geometry.style);
            fill_border_side_region(geometry, &overlay, None, painter);
        }
        BorderStyle::Groove | BorderStyle::Ridge => {
            let (outer, inner) = groove_ridge_overlays(geometry.side, geometry.style);
            fill_border_side_band(geometry, 0.0, 0.5, &outer, None, painter);
            fill_border_side_band(geometry, 0.5, 1.0, &inner, None, painter);
        }
        _ => {}
    }
}

fn border_side_band_path(geometry: BorderSideGeometry, outer_t: f64, inner_t: f64) -> BezPath {
    let outer_t = outer_t.clamp(0.0, 1.0);
    let inner_t = inner_t.clamp(outer_t, 1.0);
    let outer_start = lerp_point(geometry.outer_start, geometry.inner_start, outer_t);
    let outer_end = lerp_point(geometry.outer_end, geometry.inner_end, outer_t);
    let inner_start = lerp_point(geometry.outer_start, geometry.inner_start, inner_t);
    let inner_end = lerp_point(geometry.outer_end, geometry.inner_end, inner_t);

    let mut path = BezPath::new();
    path.move_to(outer_start);
    path.line_to(outer_end);
    path.line_to(inner_end);
    path.line_to(inner_start);
    path.close_path();
    path
}

fn lerp_point(start: Point, end: Point, t: f64) -> Point {
    Point::new(
        start.x + (end.x - start.x) * t,
        start.y + (end.y - start.y) * t,
    )
}

fn inset_outset_overlay(side: Side, style: BorderStyle) -> Brush {
    let before_edge = matches!(side, Side::Top | Side::Left);
    let highlight = match style {
        BorderStyle::Outset => before_edge,
        BorderStyle::Inset => !before_edge,
        _ => false,
    };
    relief_overlay(highlight)
}

fn groove_ridge_overlays(side: Side, style: BorderStyle) -> (Brush, Brush) {
    let before_edge = matches!(side, Side::Top | Side::Left);
    let outer_highlight = match style {
        BorderStyle::Ridge => before_edge,
        BorderStyle::Groove => !before_edge,
        _ => false,
    };
    (
        relief_overlay(outer_highlight),
        relief_overlay(!outer_highlight),
    )
}

fn relief_overlay(highlight: bool) -> Brush {
    if highlight {
        Brush::Solid(Color::from_rgba8(255, 255, 255, 72))
    } else {
        Brush::Solid(Color::from_rgba8(0, 0, 0, 72))
    }
}

/// Lowers a node's resolved presentation primitives into `output`,
/// positioned at `bounds`. Stand-in for a future `imaging`-side
/// renderer that consumes `understory_presentation` directly.
fn lower_presentation(
    primitives: &[Primitive<u64>],
    bounds: Rect,
    output: &mut Scene,
    text: &RefCell<TextEngine>,
) {
    use imaging::Painter;

    let mut painter = Painter::new(output);
    for primitive in primitives {
        match primitive {
            Primitive::Surface(surface) => {
                let geometry = surface.decoration_geometry(bounds);
                for layer in &surface.backgrounds {
                    let brush_transform = bounds_fitted_brush_transform(&layer.brush, bounds);
                    fill_contour(
                        geometry.border_edge,
                        &layer.brush,
                        brush_transform,
                        &mut painter,
                    );
                }
                lower_surface_border(surface, geometry, &mut painter);
                // Shadow lowering — TODO when controls need it.
            }
            Primitive::Text(boxed) => {
                if let TextPrimitive::Plain(plain) = boxed.as_ref() {
                    if plain.content.is_empty() {
                        continue;
                    }
                    let Some(fg) = plain.foreground.as_ref() else {
                        continue;
                    };
                    let layout = text.borrow_mut().shape(
                        plain.content.as_str(),
                        &plain.style,
                        plain.layout,
                        text_paint_width(plain, bounds.width()),
                    );
                    let origin = bounds.origin();
                    crate::text::render_text(
                        &mut painter,
                        Affine::translate((origin.x, origin.y)),
                        &layout,
                        core::slice::from_ref(fg),
                    );
                }
            }
            Primitive::Path(path) => {
                lower_path(path, &mut painter);
            }
            // Image / future primitives land when controls need them.
            _ => {}
        }
    }
}

impl Ui {
    pub(crate) fn with_plain_editor<R>(
        &self,
        editor: &mut parley::PlainEditor<BrushIndex>,
        f: impl FnOnce(&mut parley::PlainEditorDriver<'_, BrushIndex>) -> R,
    ) -> R {
        self.text.borrow_mut().with_plain_editor(editor, f)
    }

    /// Runs the present pass, rebuilds composition surface contents, and
    /// composites the layer tree into `output`.
    ///
    /// Steps:
    ///
    /// 1. Flush any pending STYLE work (it may dirty PAINT).
    /// 2. Drain GEOMETRY work so shape-only invalidations do not stay
    ///    live after the downstream paint work has refreshed.
    /// 3. For every PAINT-dirty element, call its behavior's `present`
    ///    so it resolves properties through the cascade and writes
    ///    primitives into [`PresentationStore`].
    /// 4. Drain the presentation store's dirty set (callers can hook
    ///    in here later for damage-driven re-lowering).
    /// 5. Rebuild each PAINT-dirty element's composition surface in
    ///    layer-local coordinates, lowering only the element's own
    ///    presentation primitives.
    /// 6. Clear COMPOSE.
    /// 7. Traverse the layer tree, appending attached scene
    ///    surfaces into `output` through layer transforms and clips.
    pub fn paint(&mut self, output: &mut Scene) {
        self.refresh_presentation_surfaces();
        self.render_composition(output);
    }

    /// Runs the present pass and rebuilds owned composition surface contents
    /// without composing the layer tree into an output scene.
    ///
    /// Call [`Self::render_composition`] next to draw the retained scenes, or
    /// [`Self::render_composition_with`] to supply scenes from a backend.
    /// This clears `COMPOSE` and replaces [`Self::composition_surface_updates`].
    pub fn refresh_presentation_surfaces(&mut self) {
        self.flush_bindings();
        self.flush_style();
        // Make sure the box tree's world-space data and spatial index
        // reflect any structural / bounds changes since the last
        // commit. `compute_layout` already commits at the end, so
        // when paint follows layout this is a cheap no-op; tests
        // that paint without layout (or callers exploring partial
        // pipelines) get a correct commit on demand.
        self.geometry.commit();
        let geometry_dirty = self.invalidation.drain_sorted(GEOMETRY).count();
        self.frame_stats.geometry_elements += geometry_dirty;
        let dirty: Vec<ElementId> = self.invalidation.drain_sorted(PAINT).collect();
        self.frame_stats.painted_elements += dirty.len();
        for &id in &dirty {
            self.present_element(id);
        }
        // We don't yet drive incremental re-lowering off this, but
        // draining keeps the dirty set bounded.
        let dirty_presentation: Vec<NodeId> = self.presentation.drain_dirty();
        self.frame_stats.presentation_dirty_nodes += dirty_presentation.len();

        self.composition.clear_surface_updates();
        // Each dirty element occurs once and owns at most one scene, so
        // surface updates need no separate deduplication pass.
        for id in dirty {
            let attached = self.composition.record_surface(id, |size, scene| {
                if size.width <= 0.0 || size.height <= 0.0 {
                    return;
                }
                let Some(node) = self.geometry.box_for(id) else {
                    return;
                };
                let Some(presentation) = self.presentation.presentation(node) else {
                    return;
                };
                let bounds = Rect::from_origin_size((0.0, 0.0), size);
                lower_presentation(presentation.primitives(), bounds, scene, &self.text);
            });
            if attached {
                self.record_element_tree_update(id);
            }
        }
        // Evaluate once, including surfaces attached during this refresh.
        self.flush_composition();
        self.frame_stats.rebuilt_surfaces += self.composition.surface_update_count();
        self.invalidation.clear(COMPOSE);
        self.inspection_changes.record_change();
    }

    /// Replaces `output` with the current layer tree composed from the UI's
    /// retained scenes. Layers without an owned scene still draw their children.
    ///
    /// This reads the last evaluated layers and recorded scenes without
    /// refreshing dirty elements. Use [`Self::paint`] to refresh and compose
    /// in one call, or [`Self::refresh_presentation_surfaces`] to refresh first.
    pub fn render_composition(&self, output: &mut Scene) {
        self.composition.render_into(output);
    }

    /// Composes the current layer tree into `output` using caller-owned
    /// surface scenes.
    ///
    /// Hosts use this after [`Self::paint`] or
    /// [`Self::refresh_presentation_surfaces`] has refreshed
    /// [`Self::composition_surface_updates`]. The lookup is called for each
    /// `SurfaceId` attached to a visible composition layer; returning `None`
    /// skips that layer's content while preserving descendants.
    pub fn render_composition_with<'a>(
        &self,
        output: &mut Scene,
        surface_scene: impl FnMut(SurfaceId) -> Option<&'a Scene>,
    ) {
        self.composition.render_into_with(output, surface_scene);
    }

    /// Runs `behavior.present` for one element, updating its
    /// presentation node in the store. If the element or its behavior
    /// is gone we drop silently; the presentation entry is removed in
    /// `remove_subtree` separately.
    fn present_element(&mut self, id: ElementId) {
        // Take the presentation store out first so we can later hold
        // both a `&Ui` borrow (for `UiResolveLookup`) and a
        // `&mut PresentationStore` simultaneously. Always put it back
        // before returning.
        let mut presentation = self.presentation.take_presentation();
        self.present_element_inner(id, &mut presentation);
        self.presentation.restore_presentation(presentation);
    }

    fn present_element_inner(
        &self,
        id: ElementId,
        presentation: &mut PresentationStore<NodeId, ElementId>,
    ) {
        let Some(element) = self.get(id) else {
            return;
        };
        let Some(node) = self.box_for(id) else {
            return;
        };
        let match_state = self.style.match_state(id);
        let ctx = PresentContext {
            registry: &self.registry,
            properties: &self.properties,
            theme: self.style.theme(),
            expressions: self.style.expressions(),
            cascade: self.style.cascade(),
            match_state,
            lookup: UiResolveLookup::new(self),
        };
        if let Some(widget) = element.widget() {
            widget.present(element, &ctx, presentation, node);
        } else {
            // Anonymous container: still render its surface from the
            // cascade so panels with `Surface.Background` rules paint.
            crate::generic::present_surface(element, &ctx, presentation, node);
        }
    }
}
