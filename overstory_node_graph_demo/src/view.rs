// Copyright 2026 the Overstory Authors
// SPDX-License-Identifier: Apache-2.0 OR MIT

use std::collections::BTreeMap;

use kurbo::BezPath;
use overstory::{
    BindingSpecExt, Button, LocalState, PathPrimitive, PathStroke, Tooltip, VectorPath,
    layouts::LayoutPlacement,
};
use understory_node_graph::EdgePreviewTarget;

use super::*;

struct NodeElements {
    body: ElementId,
    title: ElementId,
    subtitle: ElementId,
}

/// The document owns geometry. Retain the elements which project it so that
/// gestures never replace their own event targets.
pub(super) struct GraphView {
    grid: [ElementId; 2],
    wires: ElementId,
    edges: BTreeMap<EdgeId, ElementId>,
    nodes: BTreeMap<NodeId, NodeElements>,
    ports: BTreeMap<PortId, ElementId>,
    preview: ElementId,
    inspector: Inspector,
}

fn canvas() -> Layout {
    Layout::new()
        .absolute_at(0., 0.)
        .logical_size(GRAPH_VIEW.width(), GRAPH_VIEW.height())
}

fn path(ui: &mut Ui, parent: ElementId) -> ElementId {
    ui.append(parent, VectorPath::new(BezPath::new()).layout(canvas()))
}

impl GraphView {
    pub(super) fn new(ui: &mut Ui, host: ElementId, sidebar: ElementId, graph: &DemoGraph) -> Self {
        let grid = [path(ui, host), path(ui, host)];
        // New connections must stay behind the nodes.
        let wires = ui.append(host, Panel::new().layout(canvas()));
        let edges = graph
            .doc
            .iter_edges()
            .map(|(edge, _)| (edge, path(ui, wires)))
            .collect();
        let mut nodes = BTreeMap::new();
        for (node, data) in graph.doc.iter_nodes() {
            let meta = data.meta;
            let id = ui.append(host, Panel::column(8.).padding_all(14.));
            style_node(
                ui,
                id,
                meta.accent,
                graph.selected() == GraphElementId::Node(node),
            );
            ui.set_tooltip(id, Tooltip::new(format!("GraphDoc node: {}", meta.title)));
            let title = ui.append(
                id,
                Text::new(meta.title)
                    .font_size(15.)
                    .foreground(Color::from_rgba8(0xf8, 0xf7, 0xff, 0xff)),
            );
            let subtitle = ui.append(
                id,
                Text::new(meta.subtitle)
                    .font_size(11.)
                    .foreground(Color::from_rgba8(0xb9, 0xbb, 0xca, 0xff)),
            );
            nodes.insert(
                node,
                NodeElements {
                    body: id,
                    title,
                    subtitle,
                },
            );
        }
        let mut ports = BTreeMap::new();
        for (port, data) in graph.doc.iter_ports() {
            let id = ui.append(
                host,
                Panel::new().layout(Layout::new().logical_size(2. * PORT_RADIUS, 2. * PORT_RADIUS)),
            );
            style_surface(ui, id, Some(data.meta.kind.color()), None, 0., PORT_RADIUS);
            ui.set_tooltip(
                id,
                Tooltip::new(format!("{} {}", data.meta.kind, data.meta.label)),
            );
            ports.insert(port, id);
        }
        let view = Self {
            grid,
            wires,
            edges,
            nodes,
            ports,
            preview: path(ui, host),
            inspector: Inspector::new(ui, sidebar, graph),
        };
        view.viewport(ui, graph);
        view
    }

    pub(super) fn select(
        &mut self,
        ui: &mut Ui,
        graph: &DemoGraph,
        old: GraphElementId,
        actions: &ActionSender<Action>,
    ) {
        if let Some(button) = self.inspector.disconnect.take() {
            ui.remove(button);
        }
        for target in [old, graph.selected()] {
            match target {
                GraphElementId::Node(node) => style_node(
                    ui,
                    self.nodes[&node].body,
                    graph.doc.node(node).unwrap().meta.accent,
                    target == graph.selected(),
                ),
                GraphElementId::Edge(edge) => self.route(ui, graph, edge),
                GraphElementId::Port(_) => unreachable!("ports initiate connections"),
            }
        }
        self.inspector.title.set(ui, selection_title(graph));
        if let GraphElementId::Edge(edge) = graph.selected() {
            let button = Button::new("Disconnect")
                .on_activate(actions.callback(move |_| Action::Disconnect(edge)));
            self.inspector.disconnect = Some(ui.append(self.inspector.sidebar, button));
        }
    }

    pub(super) fn viewport(&self, ui: &mut Ui, graph: &DemoGraph) {
        let viewport = graph.session.viewport();
        let visible = graph.session.visible_world_rect();
        let spacing = viewport.suggest_grid_spacing(48.).max(1.);
        let mut lines = [BezPath::new(), BezPath::new()];
        for (start, end, vertical) in [
            (visible.x0, visible.x1, true),
            (visible.y0, visible.y1, false),
        ] {
            let mut index = (start / spacing).ceil();
            for _ in 0..GRID_LINE_LIMIT {
                let world = index * spacing;
                if world > end {
                    break;
                }
                let line = &mut lines[usize::from(index % 5. == 0.)];
                let point = viewport.world_to_view_point(Point::new(world, world));
                if vertical {
                    line.move_to((point.x, GRAPH_VIEW.y0));
                    line.line_to((point.x, GRAPH_VIEW.y1));
                } else {
                    line.move_to((GRAPH_VIEW.x0, point.y));
                    line.line_to((GRAPH_VIEW.x1, point.y));
                }
                index += 1.;
            }
        }
        let colors = [
            Color::from_rgba8(0x31, 0x31, 0x3d, 0x72),
            Color::from_rgba8(0x46, 0x48, 0x58, 0x92),
        ];
        for ((id, line), color) in self.grid.into_iter().zip(lines).zip(colors) {
            ui.set_vector_path_primitive(
                id,
                PathPrimitive::new(line).stroke(PathStroke::new(color, 1.)),
            );
        }
        let zoom = viewport.zoom();
        let level_changed = self.inspector.zoom.set(ui, zoom);
        for (&node, labels) in &self.nodes {
            self.place_node(ui, graph, node);
            if level_changed {
                for (id, min_zoom) in [(labels.title, 0.55), (labels.subtitle, 0.64)] {
                    ui.set_visibility(
                        id,
                        if zoom >= min_zoom {
                            overstory::Visibility::Visible
                        } else {
                            overstory::Visibility::Collapsed
                        },
                    );
                }
            }
        }
        for &edge in self.edges.keys() {
            self.route(ui, graph, edge);
        }
        self.inspector.world.set(ui, visible);
        self.inspector.visibility(ui, graph);
    }

    fn place_node(&self, ui: &mut Ui, graph: &DemoGraph, node: NodeId) {
        let viewport = graph.session.viewport();
        let rect = viewport.world_to_view_rect(graph.computed.node_bounds(node).unwrap());
        ui.set_layout(
            self.nodes[&node].body,
            Layout::new()
                .absolute_at(rect.x0, rect.y0)
                .logical_size(rect.width(), rect.height()),
        );
        for port in graph.doc.node_ports(node).unwrap() {
            let center = viewport.world_to_view_point(graph.computed.port_anchor(*port).unwrap());
            ui.set_layout_placement(
                self.ports[port],
                LayoutPlacement::absolute_at(center.x - PORT_RADIUS, center.y - PORT_RADIUS),
            );
        }
    }

    pub(super) fn moved(&self, ui: &mut Ui, graph: &DemoGraph, node: NodeId) {
        self.place_node(ui, graph, node);
        for edge in graph.doc.node_edges(node) {
            self.route(ui, graph, edge);
        }
        self.inspector.visibility(ui, graph);
    }

    pub(super) fn add_edge(&mut self, ui: &mut Ui, graph: &DemoGraph, edge: EdgeId) {
        self.edges.insert(edge, path(ui, self.wires));
        self.route(ui, graph, edge);
        self.inspector.edges.set(ui, graph.doc.edge_count());
        self.inspector.visibility(ui, graph);
    }

    pub(super) fn remove_edge(&mut self, ui: &mut Ui, graph: &DemoGraph, edge: EdgeId) {
        ui.remove(self.edges.remove(&edge).unwrap());
        self.inspector.edges.set(ui, graph.doc.edge_count());
        self.inspector.visibility(ui, graph);
    }

    fn route(&self, ui: &mut Ui, graph: &DemoGraph, edge: EdgeId) {
        let points = &graph.computed.edge_route(edge).unwrap().points;
        let color = if graph.selected() == GraphElementId::Edge(edge) {
            Color::from_rgba8(0xff, 0xd1, 0x66, 0xff)
        } else {
            Color::from_rgba8(0x62, 0xd8, 0xff, 0xff)
        };
        ui.set_vector_path_primitive(self.edges[&edge], wire(graph, points, color));
    }

    pub(super) fn preview(&self, ui: &mut Ui, graph: &DemoGraph) {
        let Some(preview) = graph.computed.preview() else {
            ui.set_vector_path_primitive(self.preview, PathPrimitive::new(BezPath::new()));
            return;
        };
        let color = match preview.target {
            EdgePreviewTarget::Port {
                compatible: true, ..
            } => Color::from_rgba8(0x70, 0xe2, 0x9a, 0xff),
            EdgePreviewTarget::Port {
                compatible: false, ..
            } => Color::from_rgba8(0xff, 0x66, 0x78, 0xff),
            EdgePreviewTarget::Pointer(_) => Color::from_rgba8(0xf2, 0xf4, 0xff, 0xc8),
        };
        ui.set_vector_path_primitive(self.preview, wire(graph, &preview.route.points, color));
    }
}

fn wire(graph: &DemoGraph, points: &[Point], color: Color) -> PathPrimitive {
    let mut path = BezPath::new();
    let mut points = points
        .iter()
        .map(|p| graph.session.viewport().world_to_view_point(*p));
    if let Some(start) = points.next() {
        path.move_to(start);
        for point in points {
            path.line_to(point);
        }
    }
    PathPrimitive::new(path).stroke(PathStroke::new(color, EDGE_THICKNESS))
}

fn selection_title(graph: &DemoGraph) -> String {
    match graph.selected() {
        GraphElementId::Node(node) => graph.doc.node(node).unwrap().meta.title.into(),
        GraphElementId::Edge(id) => {
            let edge = graph.doc.edge(id).unwrap();
            let title = |port| {
                graph
                    .doc
                    .node(graph.doc.port(port).unwrap().owner)
                    .unwrap()
                    .meta
                    .title
            };
            format!("{} → {}", title(edge.output), title(edge.input))
        }
        GraphElementId::Port(_) => unreachable!("ports initiate connections"),
    }
}

struct Inspector {
    sidebar: ElementId,
    disconnect: Option<ElementId>,
    title: LocalState<String>,
    edges: LocalState<usize>,
    visible_nodes: LocalState<usize>,
    visible_edges: LocalState<usize>,
    zoom: LocalState<f64>,
    world: LocalState<Rect>,
}

impl Inspector {
    fn new(ui: &mut Ui, sidebar: ElementId, graph: &DemoGraph) -> Self {
        let inspector = Self {
            sidebar,
            disconnect: None,
            title: ui.local_state(selection_title(graph)),
            edges: ui.local_state(graph.doc.edge_count()),
            visible_nodes: ui.local_state(graph.computed.visible_nodes().len()),
            visible_edges: ui.local_state(graph.computed.visible_edges().len()),
            zoom: ui.local_state(0.),
            world: ui.local_state(graph.session.visible_world_rect()),
        };
        ui.append(
            sidebar,
            Text::new("Frame Inspector")
                .font_size(20.)
                .foreground(Color::from_rgba8(0xf7, 0xf3, 0xff, 0xff)),
        );
        let line = || {
            Text::new("")
                .font_size(13.)
                .foreground(Color::from_rgba8(0xc8, 0xca, 0xd8, 0xff))
        };
        ui.append(
            sidebar,
            line().bind_text(inspector.title.map(|v| format!("selected: {v}"))),
        );
        ui.append(
            sidebar,
            Text::new(format!(
                "{} nodes, {} ports",
                graph.doc.node_count(),
                graph.doc.port_count()
            ))
            .font_size(13.),
        );
        ui.append(
            sidebar,
            line().bind_text(inspector.edges.map(|v| format!("edges: {v}"))),
        );
        ui.append(
            sidebar,
            line().bind_text(
                inspector
                    .visible_nodes
                    .map(|v| format!("visible nodes: {v}")),
            ),
        );
        ui.append(
            sidebar,
            line().bind_text(
                inspector
                    .visible_edges
                    .map(|v| format!("visible edges: {v}")),
            ),
        );
        ui.append(
            sidebar,
            line().bind_text(inspector.zoom.map(|v| format!("viewport zoom: {v:.2}"))),
        );
        ui.append(
            sidebar,
            line().bind_text(inspector.world.map(|r| {
                format!(
                    "world rect: {:.0},{:.0} - {:.0},{:.0}",
                    r.x0, r.y0, r.x1, r.y1
                )
            })),
        );
        ui.append(sidebar, Text::new("Drag a node to move it. Drag an output to an input to connect. Select a wire to disconnect it.")
            .wrap().layout(Layout::new().fill_width()).font_size(13.).foreground(Color::from_rgba8(0xb7,0xb8,0xc8,0xff)));
        inspector
    }

    fn visibility(&self, ui: &mut Ui, graph: &DemoGraph) {
        self.visible_nodes
            .set(ui, graph.computed.visible_nodes().len());
        self.visible_edges
            .set(ui, graph.computed.visible_edges().len());
    }
}
