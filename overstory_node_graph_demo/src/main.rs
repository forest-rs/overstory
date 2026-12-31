// Copyright 2026 the Overstory Authors
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Element-based node graph showcase.

mod view;
use view::GraphView;

use kurbo::{Point, Rect, Size, Vec2};
use overstory::{
    ActionSender, CursorIcon, ElementId, ElementSpecExt, Layout, Panel, Phase, PointerEventKind,
    SurfaceSpecExt, Text, TextSpecExt, Ui, Viewport, theme,
};
use overstory_host_winit::WindowOptions;
use peniko::{Brush, Color};
use understory_node_graph::{
    EdgeId, EdgeRouter, GraphComputed, GraphDoc, GraphElementId, GraphInvalidation,
    GraphProjection, GraphSession, HitTarget, InteractionState, NodeData, NodeId, NodeView,
    NoopGraphDeriveObserver, OrthogonalEdgeRouter, PortDirection, PortId, PortView,
    RejectDuplicateConnections, RouteContext, RoutedEdge, ViewHitTestOptions,
};
use understory_view2d::{ClampMode, FitMode, Viewport2DPose};

const INITIAL_SIZE: (u32, u32) = (1480, 820);
const GRAPH_VIEW: Rect = Rect::new(0.0, 0.0, 1040.0, 640.0);
const EDGE_THICKNESS: f64 = 4.0;
const GRID_LINE_LIMIT: usize = 240;
const PORT_RADIUS: f64 = 7.0;
const ZOOM_SENSITIVITY: f64 = 0.0015;

enum Action {
    Select(Point),
    Disconnect(EdgeId),
    Drag { press: Point, point: Point },
    Release(Point),
    Cancel,
    Zoom { anchor: Point, factor: f64 },
}

#[derive(Clone, Copy, Debug)]
struct Drag {
    gesture: Gesture,
    press: Point,
    last: Point,
}

#[derive(Clone, Copy, Debug)]
enum Gesture {
    Move { node: NodeId, origin: Point },
    Connect(PortId),
    Pan(Viewport2DPose),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ValueKind {
    Event,
    State,
    Geometry,
    Primitive,
    Layer,
    Frame,
}

impl ValueKind {
    fn color(self) -> Color {
        match self {
            Self::Event => Color::from_rgba8(0xff, 0xd1, 0x66, 0xff),
            Self::State => Color::from_rgba8(0x70, 0xe2, 0x9a, 0xff),
            Self::Geometry => Color::from_rgba8(0x69, 0xd2, 0xff, 0xff),
            Self::Primitive => Color::from_rgba8(0x9d, 0x7d, 0xff, 0xff),
            Self::Layer => Color::from_rgba8(0xff, 0x6d, 0xb1, 0xff),
            Self::Frame => Color::from_rgba8(0xff, 0xd1, 0x66, 0xff),
        }
    }
}

impl core::fmt::Display for ValueKind {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::Event => f.write_str("event"),
            Self::State => f.write_str("state"),
            Self::Geometry => f.write_str("geometry"),
            Self::Primitive => f.write_str("primitive"),
            Self::Layer => f.write_str("layer"),
            Self::Frame => f.write_str("frame"),
        }
    }
}

#[derive(Clone, Copy, Debug)]
struct NodeMeta {
    title: &'static str,
    subtitle: &'static str,
    accent: Color,
}

#[derive(Clone, Copy, Debug)]
struct PortMeta {
    label: &'static str,
    kind: ValueKind,
}

type DemoDoc = GraphDoc<NodeMeta, PortMeta, ()>;
type DemoProjection = GraphProjection<(), (), ()>;

#[derive(Debug)]
struct DemoGraph {
    doc: DemoDoc,
    projection: DemoProjection,
    session: GraphSession,
    computed: GraphComputed,
    drag: Option<Drag>,
}

impl DemoGraph {
    fn rebuild_computed(&mut self) {
        let mut invalidation = GraphInvalidation::new();
        let mut observer = NoopGraphDeriveObserver;
        self.computed.rebuild_with_compatibility(
            &self.doc,
            &self.projection,
            &self.session,
            &mut invalidation,
            &FrameRouter,
            &RejectDuplicateConnections,
            &mut observer,
        );
    }
}

// A backward connection must leave the right side and approach from the
// left. Routing through a single shared column would hide both ends.
struct FrameRouter;

impl EdgeRouter for FrameRouter {
    fn route(&self, edge: Option<EdgeId>, cx: &RouteContext) -> RoutedEdge {
        let (a, b) = (cx.output_anchor, cx.input_anchor);
        if a.x < b.x {
            return OrthogonalEdgeRouter {
                min_horizontal_run: 0.,
            }
            .route(edge, cx);
        }
        let y = if (a.y - b.y).abs() < 1. {
            a.y - 100.
        } else {
            a.y.midpoint(b.y)
        };
        let right = a.x + 44.;
        let left = b.x - 44.;
        RoutedEdge::from_points(vec![
            a,
            Point::new(right, a.y),
            Point::new(right, y),
            Point::new(left, y),
            Point::new(left, b.y),
            b,
        ])
    }
}

fn main() -> overstory_host_winit::HostResult<()> {
    overstory_host_winit::run(
        WindowOptions::new("overstory_node_graph_demo")
            .initial_size(INITIAL_SIZE.0, INITIAL_SIZE.1),
        build_ui,
    )
}

fn build_ui() -> Ui {
    let mut ui = Ui::new();
    ui.set_theme(theme::default_theme());
    let root = ui.root();
    ui.set_layout(root, Layout::new().relative().percent_size(1.0, 1.0));
    style_surface(
        &mut ui,
        root,
        Some(Color::from_rgba8(0x14, 0x14, 0x1c, 0xff)),
        None,
        0.0,
        0.0,
    );

    let title_panel = ui.append(
        root,
        Panel::column(8.0).layout(
            Layout::column(8.0)
                .absolute_at(36.0, 28.0)
                .logical_size(640.0, 72.0),
        ),
    );
    ui.append(
        title_panel,
        Text::new("Overstory Frame Graph")
            .font_size(30.0)
            .foreground(Color::from_rgba8(0xf7, 0xf3, 0xff, 0xff)),
    );
    ui.append(
        title_panel,
        Text::new("Input, layout, presentation, layers, and final frame")
            .font_size(13.0)
            .foreground(Color::from_rgba8(0xb7, 0xb8, 0xc8, 0xff)),
    );

    let graph_host = ui.append(root, Viewport::new().cursor_icon(CursorIcon::Grab));
    ui.set_layout(
        graph_host,
        Layout::new()
            .relative()
            .absolute_at(36.0, 128.0)
            .logical_size(GRAPH_VIEW.width(), GRAPH_VIEW.height()),
    );
    style_surface(
        &mut ui,
        graph_host,
        Some(Color::from_rgba8(0x1d, 0x1d, 0x28, 0xff)),
        Some(Color::from_rgba8(0x43, 0x44, 0x52, 0xff)),
        1.0,
        18.0,
    );

    let sidebar = ui.append(
        root,
        Panel::column(14.0).padding_all(18.0).layout(
            Layout::column(14.0)
                .absolute_at(1110.0, 128.0)
                .logical_size(322.0, 640.0),
        ),
    );
    style_surface(
        &mut ui,
        sidebar,
        Some(Color::from_rgba8(0x25, 0x25, 0x30, 0xff)),
        Some(Color::from_rgba8(0x45, 0x46, 0x54, 0xff)),
        1.0,
        14.0,
    );

    let mut graph = build_demo_graph();
    let mut view = GraphView::new(&mut ui, graph_host, sidebar, &graph);
    let actions =
        ui.action_handler(move |ui, action, sender| graph.update(ui, &mut view, action, sender));
    install_viewport_interaction(&mut ui, graph_host, actions);
    ui
}

fn build_demo_graph() -> DemoGraph {
    let mut doc = DemoDoc::new();
    let events = add_node(
        &mut doc,
        NodeMeta {
            title: "Winit Input",
            subtitle: "pointer, key, wheel",
            accent: Color::from_rgba8(0xff, 0xd1, 0x66, 0xff),
        },
    );
    let ui_state = add_node(
        &mut doc,
        NodeMeta {
            title: "Ui State",
            subtitle: "tree, focus, timers",
            accent: Color::from_rgba8(0x7a, 0xf1, 0xa8, 0xff),
        },
    );
    let layout = add_node(
        &mut doc,
        NodeMeta {
            title: "Style + Layout",
            subtitle: "cascade and boxes",
            accent: Color::from_rgba8(0x61, 0xd5, 0xff, 0xff),
        },
    );
    let presentation = add_node(
        &mut doc,
        NodeMeta {
            title: "Presentation",
            subtitle: "surfaces and text",
            accent: Color::from_rgba8(0xa6, 0x7b, 0xff, 0xff),
        },
    );
    let layers = add_node(
        &mut doc,
        NodeMeta {
            title: "Layer Plan",
            subtitle: "root, popups, clips",
            accent: Color::from_rgba8(0xff, 0x70, 0xb8, 0xff),
        },
    );
    let present = add_node(
        &mut doc,
        NodeMeta {
            title: "GPU Present",
            subtitle: "cached scene surfaces",
            accent: Color::from_rgba8(0xff, 0xd5, 0x70, 0xff),
        },
    );

    let _platform_events = input(&mut doc, events, "platform", ValueKind::Event);
    let routed_events = output(&mut doc, events, "routed", ValueKind::Event);
    let state_events = input(&mut doc, ui_state, "events", ValueKind::Event);
    let ui_tree = output(&mut doc, ui_state, "tree", ValueKind::State);
    let layout_tree = input(&mut doc, layout, "tree", ValueKind::State);
    let boxes = output(&mut doc, layout, "boxes", ValueKind::Geometry);
    let presentation_boxes = input(&mut doc, presentation, "boxes", ValueKind::Geometry);
    let primitives = output(&mut doc, presentation, "primitives", ValueKind::Primitive);
    let layer_primitives = input(&mut doc, layers, "primitives", ValueKind::Primitive);
    let layer_tree = output(&mut doc, layers, "layers", ValueKind::Layer);
    let present_layers = input(&mut doc, present, "layers", ValueKind::Layer);
    let _frame = output(&mut doc, present, "frame", ValueKind::Frame);

    doc.add_edge(routed_events, state_events, ()).unwrap();
    doc.add_edge(ui_tree, layout_tree, ()).unwrap();
    doc.add_edge(boxes, presentation_boxes, ()).unwrap();
    doc.add_edge(primitives, layer_primitives, ()).unwrap();
    doc.add_edge(layer_tree, present_layers, ()).unwrap();

    let mut projection = DemoProjection::new();
    projection.set_node_view(
        events,
        NodeView::new(Point::new(0.0, 170.0), Size::new(196.0, 118.0), ()),
    );
    projection.set_node_view(
        ui_state,
        NodeView::new(Point::new(286.0, 104.0), Size::new(216.0, 136.0), ()),
    );
    projection.set_node_view(
        layout,
        NodeView::new(Point::new(600.0, 48.0), Size::new(218.0, 132.0), ()),
    );
    projection.set_node_view(
        presentation,
        NodeView::new(Point::new(600.0, 282.0), Size::new(224.0, 132.0), ()),
    );
    projection.set_node_view(
        layers,
        NodeView::new(Point::new(930.0, 124.0), Size::new(216.0, 142.0), ()),
    );
    projection.set_node_view(
        present,
        NodeView::new(Point::new(1236.0, 172.0), Size::new(222.0, 126.0), ()),
    );
    for port in doc.iter_ports().map(|(port, _)| port).collect::<Vec<_>>() {
        let mut view = PortView::new(());
        view.hit_radius = 10.0;
        projection.set_port_view(port, view);
    }

    let mut session = GraphSession::new(GRAPH_VIEW);
    let world_bounds = projection_bounds(&projection).inflate(72.0, 72.0);
    session.update_viewport(|viewport| {
        viewport.set_zoom_limits(0.25, 3.);
        viewport.set_fit_mode(FitMode::Center);
        viewport.set_clamp_mode(ClampMode::KeepSomeVisible);
        viewport.set_world_bounds(Some(world_bounds.inflate(220.0, 180.0)));
        viewport.fit_rect(world_bounds);
    });
    session.update_selection(|selection| {
        let _ = selection.select_only(GraphElementId::Node(presentation));
    });

    let mut graph = DemoGraph {
        doc,
        projection,
        session,
        computed: GraphComputed::new(),
        drag: None,
    };
    graph.rebuild_computed();
    graph
}

fn add_node(doc: &mut DemoDoc, meta: NodeMeta) -> NodeId {
    doc.add_node(NodeData { meta })
}

fn input(doc: &mut DemoDoc, node: NodeId, label: &'static str, kind: ValueKind) -> PortId {
    doc.add_port(node, PortDirection::Input, PortMeta { label, kind })
        .expect("node exists")
}

fn output(doc: &mut DemoDoc, node: NodeId, label: &'static str, kind: ValueKind) -> PortId {
    doc.add_port(node, PortDirection::Output, PortMeta { label, kind })
        .expect("node exists")
}

fn install_viewport_interaction(ui: &mut Ui, host: ElementId, actions: ActionSender<Action>) {
    let click = actions.clone();
    ui.events(host).click(move |ui, event| {
        click.send(ui, Action::Select(local_point(ui, host, event.position)));
    });
    let drag = actions.clone();
    ui.events(host).drag(move |ui, event| {
        if !matches!(event.phase(), Phase::Capture | Phase::Target) || event.delta == Vec2::ZERO {
            return;
        }
        ui.capture_pointer(host);
        drag.send(
            ui,
            Action::Drag {
                press: local_point(ui, host, event.press_position),
                point: local_point(ui, host, event.position),
            },
        );
        event.mark_handled();
        event.stop_propagation();
    });
    for kind in [PointerEventKind::Up, PointerEventKind::Cancel] {
        let end = actions.clone();
        ui.events(host).pointer(kind, move |ui, event| {
            if event.phase() == Phase::Target {
                let action = match (kind, event.position) {
                    (PointerEventKind::Up, Some(point)) => {
                        Action::Release(local_point(ui, host, point))
                    }
                    _ => Action::Cancel,
                };
                end.send(ui, action);
            }
        });
    }
    ui.events(host).scroll(move |ui, event| {
        if !matches!(event.phase(), Phase::Capture | Phase::Target)
            || ui.pointer_capture().is_some()
        {
            return;
        }
        let delta = event.logical_delta(Vec2::new(48.0, 48.0), Vec2::new(260.0, 260.0));
        let amount = if delta.y.abs() >= delta.x.abs() {
            delta.y
        } else {
            delta.x
        };
        if amount.abs() <= 0.01 {
            return;
        }
        let anchor = local_point(ui, host, event.position);
        let factor = (-amount * ZOOM_SENSITIVITY).exp().clamp(0.2, 5.0);
        actions.send(ui, Action::Zoom { anchor, factor });
        event.mark_handled();
        event.stop_propagation();
    });
}

impl DemoGraph {
    fn hit(&self, point: Point) -> Option<HitTarget> {
        self.computed.hit_test_view_with_options(
            &self.doc,
            &self.projection,
            &self.session,
            point,
            ViewHitTestOptions {
                port_radius: PORT_RADIUS,
                ..Default::default()
            },
        )
    }

    fn selected(&self) -> GraphElementId {
        *self
            .session
            .selection()
            .primary()
            .expect("the graph always selects a node or wire")
    }

    fn select(
        &mut self,
        ui: &mut Ui,
        view: &mut GraphView,
        target: GraphElementId,
        actions: &ActionSender<Action>,
    ) {
        let old = self.selected();
        if target != old {
            self.session
                .update_selection(|selection| selection.select_only(target));
            view.select(ui, self, old, actions);
        }
    }

    fn begin(
        &mut self,
        ui: &mut Ui,
        view: &mut GraphView,
        press: Point,
        actions: &ActionSender<Action>,
    ) -> Gesture {
        match self.hit(press) {
            Some(HitTarget::Node(node)) => {
                self.select(ui, view, node.into(), actions);
                self.session.set_interaction(InteractionState::DragNode {
                    node,
                    pointer_origin: press,
                });
                Gesture::Move {
                    node,
                    origin: self.projection.node_view(node).unwrap().origin,
                }
            }
            Some(HitTarget::Port(port))
                if self.doc.port(port).unwrap().direction == PortDirection::Output =>
            {
                Gesture::Connect(port)
            }
            _ => Gesture::Pan(self.session.viewport().pose()),
        }
    }

    fn update(
        &mut self,
        ui: &mut Ui,
        view: &mut GraphView,
        action: Action,
        actions: &ActionSender<Action>,
    ) {
        match action {
            Action::Select(point) => {
                if let Some(hit @ (HitTarget::Node(_) | HitTarget::Edge(_))) = self.hit(point) {
                    self.select(ui, view, hit.element_id(), actions);
                }
            }
            Action::Disconnect(edge) => {
                if self.selected() != GraphElementId::Edge(edge) {
                    return;
                }
                let output = self.doc.edge(edge).unwrap().output;
                let owner = self.doc.port(output).unwrap().owner;
                self.select(ui, view, owner.into(), actions);
                self.doc.remove_edge(edge);
                self.rebuild_computed();
                view.remove_edge(ui, self, edge);
            }
            Action::Zoom { anchor, factor } => {
                self.session
                    .update_viewport(|viewport| viewport.zoom_about_view_point(anchor, factor));
                self.rebuild_computed();
                view.viewport(ui, self);
            }
            Action::Drag { press, point } => {
                let gesture = self
                    .drag
                    .map_or_else(|| self.begin(ui, view, press, actions), |drag| drag.gesture);
                let drag = Drag {
                    gesture,
                    press,
                    last: point,
                };
                self.drag = Some(drag);
                self.apply_drag(ui, view, drag, point);
            }
            Action::Release(_) | Action::Cancel => {
                // Other contacts and buttons leave the primary capture in place.
                if ui.pointer_capture().is_some() {
                    return;
                }
                let Some(drag) = self.drag.take() else { return };
                self.session.set_hover(None);
                self.session.set_interaction(InteractionState::Idle);
                if let Gesture::Connect(from) = drag.gesture {
                    let mut added = None;
                    if let Action::Release(point) = action
                        && GRAPH_VIEW.contains(point)
                        && let Some(HitTarget::Port(to)) = self.hit(point)
                    {
                        added = self
                            .doc
                            .add_edge_with(from, to, (), &RejectDuplicateConnections)
                            .ok()
                            .flatten();
                    }
                    self.rebuild_computed();
                    view.preview(ui, self);
                    if let Some(edge) = added {
                        view.add_edge(ui, self, edge);
                    }
                } else {
                    // A release can carry a newer position than the last move.
                    let point = if let Action::Release(p) = action {
                        p
                    } else {
                        drag.press
                    };
                    if point != drag.last {
                        self.apply_drag(ui, view, drag, point);
                    }
                }
            }
        }
    }

    fn apply_drag(&mut self, ui: &mut Ui, view: &GraphView, drag: Drag, point: Point) {
        let delta = point - drag.press;
        match drag.gesture {
            Gesture::Move { node, origin } => {
                let offset = self.session.viewport().view_to_world_vec(delta);
                self.projection
                    .update_node_view(node, |v| v.origin = origin + offset);
                self.rebuild_computed();
                view.moved(ui, self, node);
            }
            Gesture::Pan(initial) => {
                self.session.update_viewport(|viewport| {
                    viewport.set_pose(initial);
                    viewport.pan_by_view(delta);
                });
                self.rebuild_computed();
                view.viewport(ui, self);
            }
            Gesture::Connect(from) => {
                self.session.set_hover(self.hit(point));
                self.session.set_interaction(InteractionState::CreateEdge {
                    from,
                    pointer: point,
                });
                self.rebuild_computed();
                view.preview(ui, self);
            }
        }
    }
}

fn local_point(ui: &Ui, parent: ElementId, position: Point) -> Point {
    let bounds = ui.effective_bounds(parent);
    Point::new(position.x - bounds.x0, position.y - bounds.y0)
}

fn style_node(ui: &mut Ui, element: ElementId, accent: Color, selected: bool) {
    let bg = if selected {
        Color::from_rgba8(0x31, 0x33, 0x42, 0xff)
    } else {
        Color::from_rgba8(0x27, 0x28, 0x35, 0xff)
    };
    style_surface(ui, element, Some(bg), Some(accent), 1.4, 12.0);
}

fn style_surface(
    ui: &mut Ui,
    element: ElementId,
    background: Option<Color>,
    border: Option<Color>,
    border_width: f64,
    radius: f64,
) {
    let surface = ui.properties().surface;
    if let Some(background) = background {
        ui.set_local(element, surface.background, Some(background.into()));
    }
    let border = border.map(Brush::from);
    ui.set_local(element, surface.border_brushes.top, border.clone());
    ui.set_local(element, surface.border_brushes.right, border.clone());
    ui.set_local(element, surface.border_brushes.bottom, border.clone());
    ui.set_local(element, surface.border_brushes.left, border);
    ui.set_local(element, surface.border_widths.top, border_width);
    ui.set_local(element, surface.border_widths.right, border_width);
    ui.set_local(element, surface.border_widths.bottom, border_width);
    ui.set_local(element, surface.border_widths.left, border_width);

    let radius = overstory::CornerRadius::circular(radius);
    ui.set_local(element, surface.corner_radii.top_left, radius);
    ui.set_local(element, surface.corner_radii.top_right, radius);
    ui.set_local(element, surface.corner_radii.bottom_right, radius);
    ui.set_local(element, surface.corner_radii.bottom_left, radius);
}

fn projection_bounds(projection: &DemoProjection) -> Rect {
    let mut bounds: Option<Rect> = None;
    for (_, view) in projection.iter_node_views() {
        bounds = Some(match bounds {
            Some(existing) => existing.union(view.rect()),
            None => view.rect(),
        });
    }
    bounds.unwrap_or(Rect::new(0.0, 0.0, 1.0, 1.0))
}

#[cfg(test)]
mod tests;
