// Copyright 2026 the Overstory Authors
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Theme-aware default presentation for this crate's controls.

use overstory::pseudos::{
    PSEUDO_CHECKED, PSEUDO_DISABLED, PSEUDO_FOCUS_VISIBLE, PSEUDO_HOVER, PSEUDO_PRESSED,
};
use overstory::{
    BuiltInProperties, FontWeight, TextAlign, Ui,
    controls::button::TYPE_BUTTON,
    controls::checkbox::{
        PART_CHECK_BOX_BOX, PART_CHECK_BOX_LABEL, PART_CHECK_BOX_MARK, TYPE_CHECK_BOX,
    },
    controls::text::TYPE_TEXT,
    layouts::{
        LayoutAlign, LayoutAlignment, LayoutContainer, LayoutJustify, LayoutSize, LayoutSpacing,
    },
    style::{
        PartTag, PseudoClassId, Selector, SelectorStep, StyleBuilder, StyleCascade,
        StyleCascadeBuilder, StyleOrigin, SurfaceStyleExt,
    },
    theme,
};

use crate::{
    ActionChipStyleTokens, ActionChipTokens, EmptyStateStyleTokens, EmptyStateTokens,
    FilterChipGroupStyleTokens, FilterChipGroupTokens, StatusIndicatorStyleTokens,
    StatusIndicatorTokens, StructuredRowStyleTokens, StructuredRowTokens,
};

#[derive(Debug)]
struct OverstoryControlsStyleLibrary;

/// Installs this crate's theme-aware default control styles.
///
/// The installation is idempotent. Defaults sit after Overstory's built-in
/// control styles and before the application cascade installed with
/// [`Ui::set_cascade`], so ordinary app rules remain authoritative.
///
/// Call this once while setting up a [`Ui`]:
///
/// ```
/// use overstory::{TextResources, Ui};
/// use overstory_controls::install_default_styles;
///
/// let mut ui = Ui::with_text_resources(&TextResources::empty());
/// install_default_styles(&mut ui);
/// ```
pub fn install_default_styles(ui: &mut Ui) {
    if ui.has_library_cascade::<OverstoryControlsStyleLibrary>() {
        return;
    }
    let cascade = default_style_cascade(ui);
    ui.set_library_cascade::<OverstoryControlsStyleLibrary>(cascade);
}

/// Removes this crate's installed default styles.
///
/// Returns `false` when [`install_default_styles`] has not been called or the
/// styles were already removed.
pub fn remove_default_styles(ui: &mut Ui) -> bool {
    ui.remove_library_cascade::<OverstoryControlsStyleLibrary>()
}

/// Builds this crate's default style cascade using `ui`'s style vocabulary.
///
/// Most applications should use [`install_default_styles`]. This lower-level
/// function is available for tools and design systems that need to inspect or
/// compose the rules themselves.
#[must_use]
pub fn default_style_cascade(ui: &mut Ui) -> StyleCascade {
    let action_chip = ui.style_tokens::<ActionChipStyleTokens>();
    let empty_state = ui.style_tokens::<EmptyStateStyleTokens>();
    let filter_chip = ui.style_tokens::<FilterChipGroupStyleTokens>();
    let status = ui.style_tokens::<StatusIndicatorStyleTokens>();
    let row = ui.style_tokens::<StructuredRowStyleTokens>();
    build_default_style_cascade(
        ui.properties(),
        action_chip,
        empty_state,
        filter_chip,
        status,
        row,
    )
}

fn build_default_style_cascade(
    properties: &BuiltInProperties,
    action_chip: ActionChipTokens,
    empty_state: EmptyStateTokens,
    filter_chip: FilterChipGroupTokens,
    status: StatusIndicatorTokens,
    row: StructuredRowTokens,
) -> StyleCascade {
    let action_chip_idle = StyleBuilder::new()
        .background_resource(properties, theme::CONTROL_BG)
        .border_brush_resource(properties, theme::CONTROL_BORDER)
        .border_width(properties, 1.0)
        .corner_radius(properties, 14.0)
        .padding_xy(properties, 14.0, 7.0)
        .set_resource(properties.foreground, theme::ON_SURFACE_FG)
        .set(properties.font_size, 13.0_f64)
        .set(properties.font_weight, FontWeight::BOLD)
        .build();
    let action_chip_hover = StyleBuilder::new()
        .background_resource(properties, theme::CONTROL_HOVER_BG)
        .border_brush_resource(properties, theme::CONTROL_HOVER_BORDER)
        .build();
    let action_chip_pressed = StyleBuilder::new()
        .background_resource(properties, theme::ACCENT_PRESSED_BG)
        .border_brush_resource(properties, theme::ACCENT_PRESSED_BG)
        .set_resource(properties.foreground, theme::ON_ACCENT_FG)
        .build();
    let action_chip_focused = StyleBuilder::new()
        .border_brush_resource(properties, theme::FOCUS_RING_BORDER)
        .border_width(properties, 2.0)
        .build();
    let action_chip_disabled = StyleBuilder::new()
        .background_resource(properties, theme::TRACK_BG)
        .border_brush_resource(properties, theme::CONTROL_BORDER)
        .set_resource(properties.foreground, theme::ON_SURFACE_MUTED_FG)
        .build();

    let empty_state_root = StyleBuilder::new()
        .background_resource(properties, theme::CONTROL_BG)
        .border_brush_resource(properties, theme::CONTROL_BORDER)
        .border_width(properties, 1.0)
        .corner_radius(properties, 16.0)
        .padding_xy(properties, 24.0, 22.0)
        .set_resource(properties.foreground, theme::ON_SURFACE_FG)
        .build();
    let empty_state_emblem = StyleBuilder::new()
        .background_resource(properties, theme::ACCENT_BG)
        .corner_radius(properties, 28.0)
        .build();
    let empty_state_emblem_text = StyleBuilder::new()
        .set_resource(properties.foreground, theme::ON_ACCENT_FG)
        .set(properties.font_size, 24.0_f64)
        .set(properties.font_weight, FontWeight::BOLD)
        .build();
    let empty_state_title = StyleBuilder::new()
        .set_resource(properties.foreground, theme::ON_SURFACE_FG)
        .set(properties.font_size, 20.0_f64)
        .set(properties.font_weight, FontWeight::BOLD)
        .set(properties.text_align, TextAlign::Center)
        .build();
    let empty_state_description = StyleBuilder::new()
        .set_resource(properties.foreground, theme::ON_SURFACE_MUTED_FG)
        .set(properties.font_size, 14.0_f64)
        .set(properties.text_align, TextAlign::Center)
        .build();

    let filter_chip_idle = StyleBuilder::new()
        .background_resource(properties, theme::CONTROL_BG)
        .border_brush_resource(properties, theme::CONTROL_BORDER)
        .border_width(properties, 1.0)
        .corner_radius(properties, 16.0)
        .padding_xy(properties, 12.0, 7.0)
        .set_resource(properties.foreground, theme::ON_SURFACE_FG)
        .set(properties.font_size, 13.0_f64)
        .set(properties.font_weight, FontWeight::BOLD)
        .set(properties.layout_container, LayoutContainer::row())
        .set(properties.layout_spacing, LayoutSpacing::gap(6.0))
        .set(
            properties.layout_alignment,
            LayoutAlignment::new().align_items(LayoutAlign::Center),
        )
        .build();
    let filter_chip_hover = StyleBuilder::new()
        .background_resource(properties, theme::CONTROL_HOVER_BG)
        .border_brush_resource(properties, theme::CONTROL_HOVER_BORDER)
        .build();
    let filter_chip_checked = StyleBuilder::new()
        .background_resource(properties, theme::ACCENT_BG)
        .border_brush_resource(properties, theme::ACCENT_BG)
        .set_resource(properties.foreground, theme::ON_ACCENT_FG)
        .build();
    let filter_chip_checked_hover = StyleBuilder::new()
        .background_resource(properties, theme::ACCENT_PRESSED_BG)
        .border_brush_resource(properties, theme::ACCENT_PRESSED_BG)
        .build();
    let filter_chip_focused = StyleBuilder::new()
        .border_brush_resource(properties, theme::FOCUS_RING_BORDER)
        .border_width(properties, 2.0)
        .build();
    let filter_chip_disabled = StyleBuilder::new()
        .background_resource(properties, theme::TRACK_BG)
        .border_brush_resource(properties, theme::CONTROL_BORDER)
        .set_resource(properties.foreground, theme::ON_SURFACE_MUTED_FG)
        .build();
    let filter_chip_box = StyleBuilder::new()
        .background_resource(properties, theme::CONTROL_BG)
        .border_brush_resource(properties, theme::CONTROL_BORDER)
        .border_width(properties, 1.0)
        .corner_radius(properties, 8.0)
        .set(properties.layout_size, LayoutSize::logical(16.0, 16.0))
        .build();
    let filter_chip_box_checked = StyleBuilder::new()
        .background_resource(properties, theme::CONTROL_BG)
        .border_brush_resource(properties, theme::CONTROL_BG)
        .build();
    let filter_chip_mark = StyleBuilder::new()
        .set(properties.font_size, 11.0_f64)
        .set(properties.font_weight, FontWeight::BOLD)
        .build();
    let filter_chip_mark_checked = StyleBuilder::new()
        .set_resource(properties.foreground, theme::ON_SURFACE_FG)
        .build();
    let filter_chip_label = StyleBuilder::new()
        .set_resource(properties.foreground, theme::ON_SURFACE_FG)
        .build();
    let filter_chip_label_checked = StyleBuilder::new()
        .set_resource(properties.foreground, theme::ON_ACCENT_FG)
        .build();
    let filter_chip_label_disabled = StyleBuilder::new()
        .set_resource(properties.foreground, theme::ON_SURFACE_MUTED_FG)
        .build();

    let status_root = StyleBuilder::new()
        .set_resource(properties.foreground, theme::ON_SURFACE_FG)
        .set(properties.font_size, 14.0_f64)
        .build();
    let status_marker = StyleBuilder::new()
        .background_resource(properties, theme::TRACK_BG)
        .set_resource(properties.foreground, theme::ON_SURFACE_FG)
        .corner_radius(properties, 10.0)
        .set(properties.layout_container, LayoutContainer::row())
        .set(properties.layout_size, LayoutSize::logical(20.0, 20.0))
        .set(properties.layout_alignment, centered_alignment())
        .build();
    let status_marker_label = StyleBuilder::new()
        .set(properties.font_size, 12.0_f64)
        .set(properties.font_weight, FontWeight::BOLD)
        .build();
    let status_label = StyleBuilder::new()
        .set_resource(properties.foreground, theme::ON_SURFACE_FG)
        .set(properties.font_size, 14.0_f64)
        .build();

    let row_root = StyleBuilder::new()
        .background_resource(properties, theme::CONTROL_BG)
        .border_brush_resource(properties, theme::CONTROL_BORDER)
        .border_width(properties, 1.0)
        .corner_radius(properties, 12.0)
        .set_resource(properties.foreground, theme::ON_SURFACE_FG)
        .set(properties.font_size, 14.0_f64)
        .build();
    let comfortable_row = StyleBuilder::new()
        .padding_xy(properties, 14.0, 12.0)
        .build();
    let compact_row = StyleBuilder::new()
        .padding_xy(properties, 12.0, 9.0)
        .build();
    let row_primary = StyleBuilder::new()
        .set_resource(properties.foreground, theme::ON_SURFACE_FG)
        .set(properties.font_size, 15.0_f64)
        .set(properties.font_weight, FontWeight::BOLD)
        .build();
    let row_secondary = StyleBuilder::new()
        .set_resource(properties.foreground, theme::ON_SURFACE_MUTED_FG)
        .set(properties.font_size, 13.0_f64)
        .build();
    let row_metadata = StyleBuilder::new()
        .set_resource(properties.foreground, theme::ON_SURFACE_MUTED_FG)
        .set(properties.font_size, 12.0_f64)
        .build();
    let row_status = StyleBuilder::new()
        .set(properties.font_size, 13.0_f64)
        .build();

    let mut builder = StyleCascadeBuilder::new()
        .push_rule(
            StyleOrigin::Base,
            action_chip_selector(action_chip, None),
            action_chip_idle,
        )
        .push_rule(
            StyleOrigin::Base,
            action_chip_selector(action_chip, Some(PSEUDO_HOVER)),
            action_chip_hover,
        )
        .push_rule(
            StyleOrigin::Base,
            action_chip_selector(action_chip, Some(PSEUDO_PRESSED)),
            action_chip_pressed,
        )
        .push_rule(
            StyleOrigin::Base,
            action_chip_selector(action_chip, Some(PSEUDO_FOCUS_VISIBLE)),
            action_chip_focused,
        )
        .push_rule(
            StyleOrigin::Base,
            action_chip_selector(action_chip, Some(PSEUDO_DISABLED)),
            action_chip_disabled,
        )
        .push_rule(
            StyleOrigin::Base,
            Selector::single(SelectorStep::type_tag(empty_state.type_tag)),
            empty_state_root,
        )
        .push_rule(
            StyleOrigin::Base,
            Selector::single(
                SelectorStep::type_tag(empty_state.emblem_type).with_class(empty_state.emblem),
            ),
            empty_state_emblem,
        )
        .push_rule(
            StyleOrigin::Base,
            text_class_selector(empty_state.emblem_text),
            empty_state_emblem_text,
        )
        .push_rule(
            StyleOrigin::Base,
            text_class_selector(empty_state.title),
            empty_state_title,
        )
        .push_rule(
            StyleOrigin::Base,
            text_class_selector(empty_state.description),
            empty_state_description,
        )
        .push_rule(
            StyleOrigin::Base,
            filter_chip_selector(filter_chip, &[]),
            filter_chip_idle,
        )
        .push_rule(
            StyleOrigin::Base,
            filter_chip_selector(filter_chip, &[PSEUDO_HOVER]),
            filter_chip_hover,
        )
        .push_rule(
            StyleOrigin::Base,
            filter_chip_selector(filter_chip, &[PSEUDO_CHECKED]),
            filter_chip_checked,
        )
        .push_rule(
            StyleOrigin::Base,
            filter_chip_selector(filter_chip, &[PSEUDO_CHECKED, PSEUDO_HOVER]),
            filter_chip_checked_hover,
        )
        .push_rule(
            StyleOrigin::Base,
            filter_chip_selector(filter_chip, &[PSEUDO_FOCUS_VISIBLE]),
            filter_chip_focused,
        )
        .push_rule(
            StyleOrigin::Base,
            filter_chip_selector(filter_chip, &[PSEUDO_DISABLED]),
            filter_chip_disabled,
        )
        .push_rule(
            StyleOrigin::Base,
            filter_chip_part_selector(filter_chip, &[], PART_CHECK_BOX_BOX),
            filter_chip_box,
        )
        .push_rule(
            StyleOrigin::Base,
            filter_chip_part_selector(filter_chip, &[PSEUDO_CHECKED], PART_CHECK_BOX_BOX),
            filter_chip_box_checked,
        )
        .push_rule(
            StyleOrigin::Base,
            filter_chip_nested_part_selector(
                filter_chip,
                &[],
                PART_CHECK_BOX_BOX,
                PART_CHECK_BOX_MARK,
            ),
            filter_chip_mark,
        )
        .push_rule(
            StyleOrigin::Base,
            filter_chip_nested_part_selector(
                filter_chip,
                &[PSEUDO_CHECKED],
                PART_CHECK_BOX_BOX,
                PART_CHECK_BOX_MARK,
            ),
            filter_chip_mark_checked,
        )
        .push_rule(
            StyleOrigin::Base,
            filter_chip_part_selector(filter_chip, &[], PART_CHECK_BOX_LABEL),
            filter_chip_label,
        )
        .push_rule(
            StyleOrigin::Base,
            filter_chip_part_selector(filter_chip, &[PSEUDO_CHECKED], PART_CHECK_BOX_LABEL),
            filter_chip_label_checked,
        )
        .push_rule(
            StyleOrigin::Base,
            filter_chip_part_selector(filter_chip, &[PSEUDO_DISABLED], PART_CHECK_BOX_LABEL),
            filter_chip_label_disabled,
        )
        .push_rule(
            StyleOrigin::Base,
            Selector::single(SelectorStep::type_tag(status.type_tag)),
            status_root,
        )
        .push_rule(
            StyleOrigin::Base,
            Selector::single(SelectorStep::type_tag(status.marker_type).with_class(status.marker)),
            status_marker,
        )
        .push_rule(
            StyleOrigin::Base,
            text_class_selector(status.marker_label),
            status_marker_label,
        )
        .push_rule(
            StyleOrigin::Base,
            text_class_selector(status.label),
            status_label,
        )
        .push_rule(
            StyleOrigin::Base,
            Selector::single(SelectorStep::type_tag(row.type_tag)),
            row_root,
        )
        .push_rule(
            StyleOrigin::Base,
            Selector::single(SelectorStep::type_tag(row.type_tag).with_pseudo(row.comfortable)),
            comfortable_row,
        )
        .push_rule(
            StyleOrigin::Base,
            Selector::single(SelectorStep::type_tag(row.type_tag).with_pseudo(row.compact)),
            compact_row,
        )
        .push_rule(
            StyleOrigin::Base,
            Selector::single(SelectorStep::class(row.primary)),
            row_primary,
        )
        .push_rule(
            StyleOrigin::Base,
            Selector::single(SelectorStep::class(row.secondary)),
            row_secondary,
        )
        .push_rule(
            StyleOrigin::Base,
            Selector::single(SelectorStep::class(row.metadata)),
            row_metadata,
        )
        .push_rule(
            StyleOrigin::Base,
            Selector::single(SelectorStep::class(row.status)),
            row_status,
        );

    for (pseudo, background) in [
        (status.info, theme::ACCENT_BG),
        (status.busy, theme::ACCENT_BG),
        (status.success, theme::SUCCESS_BG),
        (status.warning, theme::WARNING_BG),
        (status.error, theme::ERROR_BG),
    ] {
        builder = builder.push_rule(
            StyleOrigin::Base,
            status_marker_selector(status, pseudo),
            StyleBuilder::new()
                .background_resource(properties, background)
                .set_resource(properties.foreground, theme::ON_ACCENT_FG)
                .build(),
        );
    }

    builder.build()
}

fn action_chip_selector(tokens: ActionChipTokens, pseudo: Option<PseudoClassId>) -> Selector {
    let mut step = SelectorStep::type_tag(TYPE_BUTTON).with_class(tokens.class);
    if let Some(pseudo) = pseudo {
        step = step.with_pseudo(pseudo);
    }
    Selector::single(step)
}

fn filter_chip_selector(tokens: FilterChipGroupTokens, pseudos: &[PseudoClassId]) -> Selector {
    let mut step = SelectorStep::type_tag(TYPE_CHECK_BOX).with_class(tokens.chip);
    for pseudo in pseudos {
        step = step.with_pseudo(*pseudo);
    }
    Selector::single(step)
}

fn filter_chip_part_selector(
    tokens: FilterChipGroupTokens,
    pseudos: &[PseudoClassId],
    part: PartTag,
) -> Selector {
    let mut owner = SelectorStep::type_tag(TYPE_CHECK_BOX).with_class(tokens.chip);
    for pseudo in pseudos {
        owner = owner.with_pseudo(*pseudo);
    }
    Selector::from([owner, SelectorStep::part_tag(part)])
}

fn filter_chip_nested_part_selector(
    tokens: FilterChipGroupTokens,
    pseudos: &[PseudoClassId],
    parent: PartTag,
    child: PartTag,
) -> Selector {
    let mut owner = SelectorStep::type_tag(TYPE_CHECK_BOX).with_class(tokens.chip);
    for pseudo in pseudos {
        owner = owner.with_pseudo(*pseudo);
    }
    Selector::from([
        owner,
        SelectorStep::part_tag(parent),
        SelectorStep::part_tag(child),
    ])
}

fn centered_alignment() -> LayoutAlignment {
    LayoutAlignment::new()
        .justify_content(LayoutJustify::Center)
        .align_items(LayoutAlign::Center)
}

fn text_class_selector(class: overstory::style::ClassId) -> Selector {
    Selector::single(SelectorStep::type_tag(TYPE_TEXT).with_class(class))
}

fn status_marker_selector(tokens: StatusIndicatorTokens, pseudo: PseudoClassId) -> Selector {
    Selector::from([
        SelectorStep::type_tag(tokens.type_tag).with_pseudo(pseudo),
        SelectorStep::type_tag(tokens.marker_type).with_class(tokens.marker),
    ])
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        ActionChip, EmptyState, EmptyStateRegion, FilterChipGroup, FilterChipOption,
        StatusIndicator, StatusIndicatorState, StructuredRow, empty_state_region, filter_chip,
        set_status_indicator_state, status_indicator_marker,
    };
    use overstory::{TextResources, theme};

    #[test]
    fn installation_is_idempotent_and_removable() {
        let mut ui = test_ui();

        install_default_styles(&mut ui);
        install_default_styles(&mut ui);
        assert!(ui.has_library_cascade::<OverstoryControlsStyleLibrary>());
        assert!(remove_default_styles(&mut ui));
        assert!(!remove_default_styles(&mut ui));
    }

    #[test]
    fn semantic_markers_and_rows_resolve_theme_aware_defaults() {
        let mut ui = test_ui();
        install_default_styles(&mut ui);
        let root = ui.root();
        let indicator = ui.append(root, StatusIndicator::warning("Storage is nearly full"));
        let marker =
            status_indicator_marker(&ui, indicator).expect("indicator should retain a marker");
        let background = ui.properties().surface.background;

        assert_eq!(
            ui.resolved_value(marker, background).as_ref(),
            ui.theme()
                .get::<Option<overstory::Brush>>(theme::WARNING_BG),
        );

        assert!(set_status_indicator_state(
            &mut ui,
            indicator,
            StatusIndicatorState::Error,
        ));
        assert_eq!(
            ui.resolved_value(marker, background).as_ref(),
            ui.theme().get::<Option<overstory::Brush>>(theme::ERROR_BG),
        );

        let row = ui.append(root, StructuredRow::new());
        assert_eq!(
            ui.resolved_value(row, background).as_ref(),
            ui.theme()
                .get::<Option<overstory::Brush>>(theme::CONTROL_BG),
        );

        let chip = ui.append(root, ActionChip::new("Retry"));
        assert_eq!(
            ui.resolved_value(chip, background).as_ref(),
            ui.theme()
                .get::<Option<overstory::Brush>>(theme::CONTROL_BG),
        );
        assert_eq!(
            ui.resolved_value(chip, ui.properties().surface.padding_widths.left),
            Some(14.0),
        );

        let filters = ui.append(
            root,
            FilterChipGroup::new("Filter by area")
                .option(FilterChipOption::new("backend", "Backend").selected(true)),
        );
        let backend = filter_chip(&ui, filters, "backend").expect("filter chip should be retained");
        let mark = ui
            .slot(backend, overstory::controls::checkbox::SLOT_CHECK_BOX_MARK)
            .expect("filter chip should retain the canonical check mark");
        assert_eq!(
            ui.resolved_value(backend, background).as_ref(),
            ui.theme().get::<Option<overstory::Brush>>(theme::ACCENT_BG),
        );
        assert_eq!(
            ui.resolved_value(backend, ui.properties().surface.padding_widths.left),
            Some(12.0),
        );
        assert_eq!(
            ui.resolved_value(mark, ui.properties().foreground).as_ref(),
            ui.theme().get::<overstory::Brush>(theme::ON_SURFACE_FG),
        );

        ui.set_theme(theme::light_theme());
        assert_eq!(
            ui.resolved_value(mark, ui.properties().foreground).as_ref(),
            ui.theme().get::<overstory::Brush>(theme::ON_SURFACE_FG),
        );

        let empty = ui.append(
            root,
            EmptyState::new("No deployments").description("Create one to get started."),
        );
        let illustration = empty_state_region(&ui, empty, EmptyStateRegion::Illustration)
            .expect("empty state should retain its illustration");
        let emblem = ui
            .get(illustration)
            .and_then(|element| element.children().first().copied())
            .expect("empty state should include its default emblem");
        assert_eq!(
            ui.resolved_value(empty, background).as_ref(),
            ui.theme()
                .get::<Option<overstory::Brush>>(theme::CONTROL_BG),
        );
        assert_eq!(
            ui.resolved_value(emblem, background).as_ref(),
            ui.theme().get::<Option<overstory::Brush>>(theme::ACCENT_BG),
        );
    }

    fn test_ui() -> Ui {
        let mut ui = Ui::with_text_resources(&TextResources::empty());
        ui.set_theme(theme::default_theme());
        ui
    }
}
