// Copyright 2026 the Overstory Authors
// SPDX-License-Identifier: Apache-2.0 OR MIT

#![allow(
    missing_docs,
    reason = "criterion bench targets are executable experiments"
)]

use criterion::{BatchSize, Criterion, criterion_group, criterion_main};
use imaging::record::Scene;
use overstory::controls::list::{list_scroll_offset_y, set_list_scroll_offset_y};
use overstory_wind_tunnel::scenarios::{
    DASHBOARD_ROWS, LIST_ITEMS, REPEATED_TEXT_LABELS, VIEWPORT, build_dashboard,
    build_virtual_list, layout_repeated_text_labels, paint_repeated_text_labels,
};
use std::hint::black_box;

fn bench_ui_pipeline(c: &mut Criterion) {
    let mut group = c.benchmark_group("ui_pipeline");

    group.bench_function("build_dashboard", |b| {
        b.iter(|| black_box(build_dashboard(black_box(DASHBOARD_ROWS))));
    });

    group.bench_function("layout_dashboard", |b| {
        b.iter_batched(
            || build_dashboard(DASHBOARD_ROWS),
            |mut ui| {
                ui.compute_layout(VIEWPORT);
                black_box(ui.len());
            },
            BatchSize::SmallInput,
        );
    });

    group.bench_function("paint_dashboard", |b| {
        b.iter_batched(
            || {
                let mut ui = build_dashboard(DASHBOARD_ROWS);
                ui.compute_layout(VIEWPORT);
                ui
            },
            |mut ui| {
                let mut scene = Scene::new();
                ui.paint(&mut scene);
                black_box(scene.is_empty());
            },
            BatchSize::SmallInput,
        );
    });

    group.bench_function("scroll_virtual_list", |b| {
        b.iter_batched(
            || build_virtual_list(LIST_ITEMS),
            |(mut ui, listbox)| {
                for step in 0..16 {
                    let offset = f64::from(step) * 192.0;
                    let _ = set_list_scroll_offset_y(&mut ui, listbox, offset);
                    ui.compute_layout(VIEWPORT);
                }
                black_box(list_scroll_offset_y(&ui, listbox));
            },
            BatchSize::SmallInput,
        );
    });

    group.bench_function("scroll_virtual_list_small_deltas", |b| {
        b.iter_batched(
            || {
                let (mut ui, listbox) = build_virtual_list(LIST_ITEMS);
                ui.compute_layout(VIEWPORT);
                (ui, listbox)
            },
            |(mut ui, listbox)| {
                for _ in 0..32 {
                    let offset = list_scroll_offset_y(&ui, listbox).unwrap_or(0.0) + 4.0;
                    let _ = set_list_scroll_offset_y(&mut ui, listbox, offset);
                    ui.compute_layout(VIEWPORT);
                }
                black_box(list_scroll_offset_y(&ui, listbox));
            },
            BatchSize::SmallInput,
        );
    });

    group.bench_function("layout_repeated_text_labels", |b| {
        b.iter(|| black_box(layout_repeated_text_labels(black_box(REPEATED_TEXT_LABELS))));
    });

    group.bench_function("paint_repeated_text_labels", |b| {
        b.iter(|| black_box(paint_repeated_text_labels(black_box(REPEATED_TEXT_LABELS))));
    });

    group.finish();
}

criterion_group!(benches, bench_ui_pipeline, bench_parameters);
criterion_main!(benches);

// Isolate one automated parameter update, through retained scene recording.
// The inactive controls stay mounted and keep their original surfaces.
#[derive(Debug)]
struct Dial;

impl overstory::Widget for Dial {
    fn paint(
        &self,
        element: &overstory::Element,
        ctx: &overstory::PaintContext<'_>,
        painter: &mut overstory::Painter<'_>,
    ) {
        use overstory::{Color, Stroke, Vec2};
        let center = ctx.bounds.center();
        let t = ctx.get_value(element, ctx.properties.value);
        let end = center + Vec2::from_angle(t * 4.7 + 2.36) * 8.;
        painter
            .fill(
                kurbo::Circle::new(center, 10.),
                Color::from_rgb8(38, 50, 66),
            )
            .draw();
        painter
            .stroke(
                kurbo::Line::new(center, end),
                &Stroke::new(2.),
                Color::from_rgb8(103, 235, 192),
            )
            .draw();
    }
}

fn bench_parameters(c: &mut Criterion) {
    use overstory::{Layout, Ui};
    let mut group = c.benchmark_group("parameter_bank");
    for count in [1_u32, 256, 1024] {
        let mut ui = Ui::new();
        let root = ui.root();
        let mut active = root;
        for i in 0..count {
            active = ui.append_widget(root, Box::new(Dial));
            ui.set_layout(
                active,
                Layout::new()
                    .logical_size(22., 22.)
                    .absolute_at(f64::from(i % 32) * 22., f64::from(i / 32) * 22.),
            );
        }
        ui.compute_layout(VIEWPORT);
        ui.refresh_presentation_surfaces();
        let value = ui.properties().value;
        let mut next = 0.25;
        let mut frame = || {
            ui.reset_frame_stats();
            ui.set_local(active, value, next);
            next = 1. - next;
            ui.compute_layout(VIEWPORT);
            ui.refresh_presentation_surfaces();
            ui.frame_stats()
        };
        let stats = frame();
        eprintln!(
            "work: dials={count} layout={} bounds={} paint={} surfaces={}",
            stats.layout_passes,
            stats.bounds_written,
            stats.painted_elements,
            stats.composition_surface_updates
        );
        assert_eq!(
            stats.composition_surface_updates, 1,
            "only the last dial should repaint"
        );
        group.bench_function(format!("parameter_change/{count}"), |b| b.iter(&mut frame));
    }
    group.finish();
}
