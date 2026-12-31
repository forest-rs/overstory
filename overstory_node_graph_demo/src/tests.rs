// Copyright 2026 the Overstory Authors
// SPDX-License-Identifier: Apache-2.0 OR MIT

use super::*;
use ui_events::pointer::{
    PointerButton, PointerButtonEvent, PointerButtons, PointerEvent, PointerId, PointerInfo,
    PointerState, PointerType, PointerUpdate,
};

const MOUSE: PointerInfo = PointerInfo {
    pointer_id: Some(PointerId::PRIMARY),
    persistent_device_id: None,
    pointer_type: PointerType::Mouse,
};

struct Rig {
    ui: Ui,
    host: ElementId,
    graph: DemoGraph,
    time: u64,
}

impl Rig {
    fn new() -> Self {
        let mut ui = build_ui();
        let host = ui.child_ids(ui.root()).unwrap()[1];
        frame(&mut ui);
        Self {
            ui,
            host,
            graph: build_demo_graph(),
            time: 0,
        }
    }

    fn selected_node(&self) -> NodeId {
        let GraphElementId::Node(node) = self.graph.selected() else {
            unreachable!()
        };
        node
    }

    fn point(&self, world: Point) -> Point {
        self.graph.session.viewport().world_to_view_point(world)
            + self.ui.effective_bounds(self.host).origin().to_vec2()
    }

    fn at(&self, point: Point) -> ElementId {
        self.ui
            .child_ids(self.host)
            .unwrap()
            .iter()
            .copied()
            .find(|&id| self.ui.effective_bounds(id).center().distance(point) < 1.)
            .unwrap()
    }

    fn state(&mut self, point: Point, pressed: bool) -> PointerState {
        self.time += 10_000_000;
        let mut buttons = PointerButtons::new();
        if pressed {
            buttons.insert(PointerButton::Primary);
        }
        let mut state = PointerState {
            time: self.time,
            buttons,
            count: 1,
            ..Default::default()
        };
        state.position.x = point.x;
        state.position.y = point.y;
        state
    }

    fn button(&mut self, point: Point, down: bool) {
        let event = PointerButtonEvent {
            pointer: MOUSE,
            button: Some(PointerButton::Primary),
            state: self.state(point, down),
        };
        self.ui.dispatch_pointer_event(&if down {
            PointerEvent::Down(event)
        } else {
            PointerEvent::Up(event)
        });
    }

    fn drag(&mut self, point: Point) {
        let current = self.state(point, true);
        self.ui
            .dispatch_pointer_event(&PointerEvent::Move(PointerUpdate {
                pointer: MOUSE,
                current,
                coalesced: Vec::new(),
                predicted: Vec::new(),
            }));
        assert_eq!(self.ui.pointer_capture(), Some(self.host));
    }

    fn cancel(&mut self) {
        self.ui.dispatch_pointer_event(&PointerEvent::Cancel(MOUSE));
        assert_eq!(self.ui.pointer_capture(), None);
    }
}

fn frame(ui: &mut Ui) {
    ui.compute_layout(Size::new(INITIAL_SIZE.0.into(), INITIAL_SIZE.1.into()));
    ui.refresh_presentation_surfaces();
}

#[test]
fn moving_a_node_preserves_elements_and_cancel_restores_its_ports() {
    let mut r = Rig::new();
    let node = r.selected_node();
    let port = r.graph.doc.node_ports(node).unwrap()[0];
    let press = r.point(r.graph.computed.node_bounds(node).unwrap().center());
    let anchor = r.point(r.graph.computed.port_anchor(port).unwrap());
    let body = r.at(press);
    let socket = r.at(anchor);
    let children = r.ui.child_ids(r.host).unwrap().to_vec();
    let wires = children[2];
    let paths = r.ui.child_ids(wires).unwrap().to_vec();
    let incident = r.graph.doc.node_edges(node).collect::<Vec<_>>();
    r.button(press, true);
    for dy in [12., 35.] {
        let offset = Vec2::new(30., dy);
        r.drag(press + offset);
        for ((id, _), &path) in r.graph.doc.iter_edges().zip(&paths) {
            assert_eq!(
                r.ui.invalidation()
                    .is_invalidated(path, overstory::channels::PAINT),
                incident.contains(&id)
            );
        }
        frame(&mut r.ui);
        assert_eq!(r.ui.child_ids(r.host).unwrap(), children);
        assert_eq!(r.ui.child_ids(wires).unwrap(), paths);
        assert_eq!(r.at(press + offset), body);
        assert_eq!(r.at(anchor + offset), socket);
    }
    r.cancel();
    frame(&mut r.ui);
    assert_eq!(r.at(press), body);
    assert_eq!(r.at(anchor), socket);
    r.button(press, true);
    let moved = press + Vec2::new(45., 50.);
    r.drag(moved);
    let release = moved + Vec2::new(4., 5.);
    r.button(release, false);
    frame(&mut r.ui);
    assert_eq!(r.at(release), body);
}

#[test]
fn preview_is_paint_only_and_only_a_new_connection_adds_a_path() {
    let mut r = Rig::new();
    let host = r.ui.child_ids(r.host).unwrap().to_vec();
    let wires = host[2];
    let edges = r.ui.child_ids(wires).unwrap().to_vec();
    let port = |direction| {
        let (id, _) = r
            .graph
            .doc
            .iter_ports()
            .find(|(_, data)| data.direction == direction)
            .unwrap();
        r.point(r.graph.computed.port_anchor(id).unwrap())
    };
    let from = port(PortDirection::Output);
    let to = port(PortDirection::Input);
    for (cancel, expected) in [(true, 0), (false, 1), (false, 1)] {
        r.button(from, true);
        r.drag(from + Vec2::new(16., 0.));
        frame(&mut r.ui);
        r.ui.reset_frame_stats();
        r.drag(to);
        frame(&mut r.ui);
        assert_eq!(r.ui.frame_stats().layout_passes, 0);
        assert_eq!(
            r.ui.inspection_snapshot()
                .composition
                .updated_surfaces
                .len(),
            1
        );
        if cancel {
            r.cancel();
        } else {
            r.button(to, false);
        }
        frame(&mut r.ui);
        assert_eq!(r.ui.child_ids(r.host).unwrap(), host);
        let current = r.ui.child_ids(wires).unwrap();
        assert!(current.starts_with(&edges));
        assert_eq!(current.len(), edges.len() + expected);
    }
}

#[test]
fn dragging_the_background_pans_and_cancel_restores_the_viewport() {
    let mut r = Rig::new();
    let press = r.ui.effective_bounds(r.host).origin() + Vec2::new(50., 50.);
    let center = r.point(
        r.graph
            .computed
            .node_bounds(r.selected_node())
            .unwrap()
            .center(),
    );
    let body = r.at(center);
    let delta = Vec2::new(40., 16.);
    r.button(press, true);
    r.drag(press + delta);
    frame(&mut r.ui);
    assert_eq!(r.at(center + delta), body);
    r.cancel();
    frame(&mut r.ui);
    assert_eq!(r.at(center), body);
}

#[test]
fn clicking_a_backward_wire_creates_a_working_disconnect_control() {
    let mut r = Rig::new();
    let sidebar = r.ui.child_ids(r.ui.root()).unwrap()[2];
    let lines = r.ui.child_ids(sidebar).unwrap().to_vec();
    let wires = r.ui.child_ids(r.host).unwrap()[2];
    let paths = r.ui.child_ids(wires).unwrap().to_vec();
    let (index, route) = r
        .graph
        .doc
        .iter_edges()
        .enumerate()
        .find_map(|(i, (id, _))| {
            let route = &r.graph.computed.edge_route(id)?.points;
            (route.first()?.x > route.last()?.x).then_some((i, route))
        })
        .unwrap();
    // The first segment must leave the output instead of crossing the node.
    assert!(route[1].x > route[0].x);
    let point = r.point(route[0].midpoint(route[1]));
    r.button(point, true);
    r.button(point, false);
    frame(&mut r.ui);
    let children = r.ui.child_ids(sidebar).unwrap();
    assert_eq!(children.len(), lines.len() + 1);
    let button = *children.last().unwrap();
    let activate = r.ui.effective_bounds(button).center();
    r.button(activate, true);
    r.button(activate, false);
    frame(&mut r.ui);
    assert_eq!(r.ui.child_ids(sidebar).unwrap(), lines);
    let mut remaining = paths;
    remaining.remove(index);
    assert_eq!(r.ui.child_ids(wires).unwrap(), remaining);
}

#[test]
fn zoom_keeps_the_anchor_and_picking_aligned() {
    let mut r = Rig::new();
    let center = r.point(
        r.graph
            .computed
            .node_bounds(r.selected_node())
            .unwrap()
            .center(),
    );
    let body = r.at(center);
    let before = r.ui.effective_bounds(body);
    let title = r.ui.child_ids(body).unwrap()[0];
    r.ui.synthesize_scroll(body, center, ui_events::ScrollDelta::LineDelta(0., 5.));
    frame(&mut r.ui);
    assert_eq!(r.at(center), body);
    assert!(r.ui.effective_bounds(body).width() < before.width());
    assert_eq!(
        r.ui.visibility(title),
        Some(overstory::Visibility::Collapsed)
    );
    let moved = center + Vec2::new(25., 45.);
    r.button(center, true);
    r.drag(moved);
    r.button(moved, false);
    frame(&mut r.ui);
    assert_eq!(r.at(moved), body);
}
