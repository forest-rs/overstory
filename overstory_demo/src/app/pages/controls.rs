// Copyright 2026 the Overstory Authors
// SPDX-License-Identifier: Apache-2.0 OR MIT

use super::super::*;

#[derive(Clone, Copy, Debug)]
pub(super) struct ControlsPage;

impl View for ControlsPage {
    type Output = ();

    fn build(self, stage: &mut ChildUi<'_>) -> Self::Output {
        stage.with_child(
            Panel::new().layout(
                Layout::row(18.0)
                    .wrap()
                    .fill_width()
                    .alignment(LayoutAlignment::new().align_items(LayoutAlign::Start)),
            ),
            |row| {
                row.demo_responsive_card("LIVE STATUS", PAGE_CARD_WIDTH, |card| {
                    card.add(caption(
                        "The control owns status and live-region semantics; the application owns \
                         the work being reported.",
                    ));
                    let indicator = card.add(StatusIndicator::in_progress("Indexing workspace"));
                    card.add(Button::new("Advance status").font_size(14.0).on_activate(
                        move |ui, _event| {
                            let next = match status_indicator_state(ui, indicator) {
                                Some(StatusIndicatorState::InProgress) => {
                                    StatusIndicatorState::Success
                                }
                                _ => StatusIndicatorState::InProgress,
                            };
                            let text = match next {
                                StatusIndicatorState::Success => "Index complete",
                                _ => "Indexing workspace",
                            };
                            let _ = set_status_indicator_state(ui, indicator, next);
                            let _ = set_status_indicator_text(ui, indicator, text);
                        },
                    ));
                });

                row.demo_responsive_card("SEMANTIC STATES", PAGE_CARD_WIDTH, |card| {
                    card.add(StatusIndicator::new("Waiting for work"));
                    card.add(StatusIndicator::info("3 updates available"));
                    card.add(StatusIndicator::in_progress("Uploading artifacts"));
                    card.add(StatusIndicator::success("Checks passed"));
                    card.add(StatusIndicator::warning("Storage is nearly full"));
                    card.add(StatusIndicator::error("Deployment failed"));
                    card.add(caption(
                        "Each state has a useful themed default. Application styles can override \
                         it without changing control behavior.",
                    ));
                });
            },
        );

        stage.with_child(
            Panel::new().layout(
                Layout::row(18.0)
                    .wrap()
                    .fill_width()
                    .alignment(LayoutAlignment::new().align_items(LayoutAlign::Start)),
            ),
            |row| {
                row.demo_responsive_card("ACTION CHIPS", PAGE_CARD_WIDTH, |card| {
                    card.add(caption(
                        "Short contextual commands use the same focus, keyboard, disabled, and \
                         accessibility behavior as ordinary buttons.",
                    ));
                    let result = card.add(StatusIndicator::new("Choose an action"));
                    card.with_child(
                        Panel::new().layout(Layout::row(10.0).wrap().fill_width().align_center()),
                        |chips| {
                            chips.add(ActionChip::new("Retry").on_activate(move |ui, _event| {
                                let _ = set_status_indicator_state(
                                    ui,
                                    result,
                                    StatusIndicatorState::InProgress,
                                );
                                let _ = set_status_indicator_text(ui, result, "Retry requested");
                            }));
                            chips.add(ActionChip::new("Open logs").on_activate(
                                move |ui, _event| {
                                    let _ = set_status_indicator_state(
                                        ui,
                                        result,
                                        StatusIndicatorState::Info,
                                    );
                                    let _ = set_status_indicator_text(ui, result, "Opening logs");
                                },
                            ));
                            chips.add(ActionChip::new("Unavailable").disabled());
                        },
                    );
                });

                row.demo_responsive_card("FILTER CHIPS", PAGE_CARD_WIDTH, |card| {
                    card.add(caption(
                        "Each chip remains a real checkbox while the group owns stable keys and \
                         selected-filter policy.",
                    ));
                    let result = card.add(StatusIndicator::info("Active filters: Backend"));
                    card.add(
                        FilterChipGroup::new("Filter build work by area")
                            .item(FilterChipOption::new("backend", "Backend").selected(true))
                            .item(("ui", "UI"))
                            .item(("docs", "Docs"))
                            .item(FilterChipOption::new("archived", "Archived").disabled())
                            .on_selection_changed(move |ui, event| {
                                let text = if event.selected_keys.is_empty() {
                                    String::from("No active filters")
                                } else {
                                    let labels: Vec<_> = event
                                        .selected_keys
                                        .iter()
                                        .map(|key| match key.as_str() {
                                            "backend" => "Backend",
                                            "ui" => "UI",
                                            "docs" => "Docs",
                                            "archived" => "Archived",
                                            _ => "Other",
                                        })
                                        .collect();
                                    format!("Active filters: {}", labels.join(", "))
                                };
                                let state = if event.selected_keys.is_empty() {
                                    StatusIndicatorState::Neutral
                                } else {
                                    StatusIndicatorState::Info
                                };
                                let _ = set_status_indicator_state(ui, result, state);
                                let _ = set_status_indicator_text(ui, result, text);
                            }),
                    );
                });
            },
        );

        stage.with_child(
            Panel::new().layout(
                Layout::row(18.0)
                    .wrap()
                    .fill_width()
                    .alignment(LayoutAlignment::new().align_items(LayoutAlign::Start)),
            ),
            |row| {
                row.demo_responsive_card("STRUCTURED ROWS", PAGE_CARD_WIDTH, |card| {
                    card.with_child(StructuredRow::new(), |row| {
                        row.leading(|leading| {
                            leading.add(Badge::with_text("CI"));
                        });
                        row.primary(|primary| {
                            primary.add(control_label("Build release artifacts"));
                        });
                        row.secondary(|secondary| {
                            secondary.add(caption("linux-x64 · 18 of 24 packages"));
                        });
                        row.metadata(|metadata| {
                            metadata.add(caption("2m 14s"));
                        });
                        row.status(|status| {
                            status.add(StatusIndicator::in_progress("Running"));
                        });
                        row.trailing(|trailing| {
                            trailing.add(
                                Button::new("Details")
                                    .font_size(13.0)
                                    .padding_xy(14.0, 8.0)
                                    .corner_radius(8.0),
                            );
                        });
                    });

                    card.with_child(
                        StructuredRow::new().density(StructuredRowDensity::Compact),
                        |row| {
                            row.primary(|primary| {
                                primary.add(control_label("Cache"));
                            });
                            row.secondary(|secondary| {
                                secondary.add(caption("Shared build cache"));
                            });
                            row.status(|status| {
                                status.add(StatusIndicator::success("Healthy"));
                            });
                            row.metadata(|metadata| {
                                metadata.add(caption("84% hit"));
                            });
                        },
                    );
                    card.add(caption(
                        "Each region accepts ordinary retained content; the row owns only stable \
                         structure and density.",
                    ));
                });
            },
        );

        stage.with_child(
            Panel::new().layout(
                Layout::row(18.0)
                    .wrap()
                    .fill_width()
                    .alignment(LayoutAlignment::new().align_items(LayoutAlign::Start)),
            ),
            |row| {
                row.demo_responsive_card("EMPTY STATE", PAGE_CARD_WIDTH, |card| {
                    card.with_child(
                        EmptyState::new("No deployments")
                            .description("Create a deployment to see its status and history here."),
                        |empty| {
                            let state = empty.parent();
                            empty.actions(|actions| {
                                actions.add(ActionChip::new("Check again").on_activate(
                                    move |ui, _event| {
                                        let _ = set_empty_state_title(
                                            ui,
                                            state,
                                            "Still no deployments",
                                        );
                                        let _ = set_empty_state_description(
                                            ui,
                                            state,
                                            "Checked again just now. Nothing is waiting to ship.",
                                        );
                                    },
                                ));
                            });
                        },
                    );
                    card.add(caption(
                        "The control owns empty-content structure and copy; ordinary retained \
                         controls own recovery actions.",
                    ));
                });
            },
        );
    }
}
