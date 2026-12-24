// Copyright 2026 the Overstory Authors
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Keyed multi-select filters built from canonical checkbox behavior.
//!
//! Each filter chip is an ordinary [`overstory::CheckBox`] with compact
//! presentation. Pointer, keyboard, focus, enabled, checked-state, and
//! accessibility mechanics therefore remain canonical while the group owns
//! stable keys, selection policy, and group-level change events.

use alloc::boxed::Box;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use overstory::accesskit::Role;
use overstory::{
    AccessibilityContext, AppendSpec, CheckBox, Element, ElementConfig, ElementId, ElementSpec,
    ElementSpecExt, Layout, Ui, Widget,
    controls::checkbox::set_check_box_checked,
    layouts::{LayoutAlign, LayoutAlignment},
    style::{StyleTokenSet, StyleVocabulary, TypeTag},
};
use understory_filter_selection::{FilterSelection, SelectionMutation};

pub use understory_filter_selection::EmptySelectionPolicy as FilterChipEmptySelectionPolicy;

const TYPE_NAME: &str = "OverstoryControls.FilterChipGroup";
const CHIP_CLASS_NAME: &str = ".filter-chip";

/// Marker type that registers [`FilterChipGroup`] styling vocabulary.
#[derive(Clone, Copy, Debug, Default)]
pub struct FilterChipGroupStyleTokens;

/// Resolved styling vocabulary for [`FilterChipGroup`].
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct FilterChipGroupTokens {
    /// Global selector identity for a filter chip group.
    pub type_tag: TypeTag,
    /// Class attached to each canonical checkbox used as a filter chip.
    pub chip: overstory::style::ClassId,
}

impl StyleTokenSet for FilterChipGroupStyleTokens {
    type Resolved = FilterChipGroupTokens;

    fn resolve(vocabulary: &mut StyleVocabulary) -> Self::Resolved {
        FilterChipGroupTokens {
            type_tag: vocabulary.type_tag(TYPE_NAME),
            chip: vocabulary.class_id(CHIP_CLASS_NAME),
        }
    }
}

/// One keyed option authored into a [`FilterChipGroup`].
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct FilterChipOption {
    key: String,
    label: String,
    selected: bool,
    enabled: bool,
}

impl FilterChipOption {
    /// Creates an enabled, initially unselected option.
    #[must_use]
    pub fn new(key: impl Into<String>, label: impl Into<String>) -> Self {
        Self {
            key: key.into(),
            label: label.into(),
            selected: false,
            enabled: true,
        }
    }

    /// Sets whether the option starts selected.
    #[must_use]
    pub const fn selected(mut self, selected: bool) -> Self {
        self.selected = selected;
        self
    }

    /// Sets whether users can interact with the option.
    #[must_use]
    pub const fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }

    /// Convenience for [`Self::enabled`] with `false`.
    #[must_use]
    pub const fn disabled(self) -> Self {
        self.enabled(false)
    }

    /// Returns the stable option key.
    #[must_use]
    pub fn key(&self) -> &str {
        &self.key
    }

    /// Returns the visible option label.
    #[must_use]
    pub fn label(&self) -> &str {
        &self.label
    }

    /// Returns whether the option starts selected.
    #[must_use]
    pub const fn is_selected(&self) -> bool {
        self.selected
    }

    /// Returns whether the option is individually enabled.
    #[must_use]
    pub const fn is_enabled(&self) -> bool {
        self.enabled
    }
}

impl<K: Into<String>, L: Into<String>> From<(K, L)> for FilterChipOption {
    fn from((key, label): (K, L)) -> Self {
        Self::new(key, label)
    }
}

/// Event delivered after user interaction changes a group's selection.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct FilterChipSelectionChangedEvent {
    /// The filter chip group whose selection changed.
    pub group: ElementId,
    /// The checkbox element presented as the changed filter chip.
    pub chip: ElementId,
    /// Stable key of the changed option.
    pub key: String,
    /// Whether the changed option is now selected.
    pub selected: bool,
    /// All selected keys in authored display order.
    pub selected_keys: Vec<String>,
}

/// Result of a programmatic filter-chip selection request.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum FilterChipSelectionUpdate {
    /// The requested key became selected.
    Selected,
    /// The requested key became deselected.
    Deselected,
    /// The key was already in the requested state.
    Unchanged,
    /// The final selection could not be removed.
    RejectedRequiredSelection,
    /// The group or key does not exist.
    UnknownChip,
}

impl FilterChipSelectionUpdate {
    /// Returns whether the selected-key set changed.
    #[must_use]
    pub const fn changed(self) -> bool {
        matches!(self, Self::Selected | Self::Deselected)
    }
}

impl From<SelectionMutation> for FilterChipSelectionUpdate {
    fn from(mutation: SelectionMutation) -> Self {
        match mutation {
            SelectionMutation::Selected => Self::Selected,
            SelectionMutation::Deselected => Self::Deselected,
            SelectionMutation::Unchanged => Self::Unchanged,
            SelectionMutation::RejectedRequiredSelection => Self::RejectedRequiredSelection,
        }
    }
}

type FilterChipSelectionChangedHandler =
    Box<dyn FnMut(&mut Ui, FilterChipSelectionChangedEvent) + 'static>;

/// Builder for an accessible group of independently toggled filters.
///
/// `label` names the group for assistive technology; applications can place a
/// visible heading nearby when one is useful. Keys are retained separately
/// from visible labels and must be unique within the group.
///
/// ```
/// use overstory::{TextResources, Ui};
/// use overstory_controls::{
///     FilterChipGroup, FilterChipOption, filter_chip_selected_keys,
///     install_default_styles,
/// };
///
/// let mut ui = Ui::with_text_resources(&TextResources::empty());
/// install_default_styles(&mut ui);
/// let root = ui.root();
/// let filters = ui.append(
///     root,
///     FilterChipGroup::new("Filter by area")
///         .item(FilterChipOption::new("backend", "Backend").selected(true))
///         .item(("ui", "UI")),
/// );
/// assert_eq!(filter_chip_selected_keys(&ui, filters).unwrap(), ["backend"]);
/// ```
pub struct FilterChipGroup {
    label: String,
    options: Vec<FilterChipOption>,
    empty_policy: FilterChipEmptySelectionPolicy,
    element: ElementConfig,
    on_selection_changed: Option<FilterChipSelectionChangedHandler>,
}

impl core::fmt::Debug for FilterChipGroup {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("FilterChipGroup")
            .field("label", &self.label)
            .field("options", &self.options)
            .field("empty_policy", &self.empty_policy)
            .finish_non_exhaustive()
    }
}

impl FilterChipGroup {
    /// Creates an empty group named `label` for assistive technology.
    #[must_use]
    pub fn new(label: impl Into<String>) -> Self {
        let mut element = ElementConfig::default();
        element.set_layout(
            Layout::row(8.0)
                .wrap()
                .fill_width()
                .alignment(LayoutAlignment::new().align_items(LayoutAlign::Center)),
        );
        Self {
            label: label.into(),
            options: Vec::new(),
            empty_policy: FilterChipEmptySelectionPolicy::AllowEmpty,
            element,
            on_selection_changed: None,
        }
    }

    /// Replaces the group's options with key/label pairs or [`FilterChipOption`]s.
    #[must_use]
    pub fn items<I, O>(mut self, items: I) -> Self
    where
        I: IntoIterator<Item = O>,
        O: Into<FilterChipOption>,
    {
        self.options = items.into_iter().map(Into::into).collect();
        self
    }

    /// Appends one key/label pair or [`FilterChipOption`].
    #[must_use]
    pub fn item(mut self, item: impl Into<FilterChipOption>) -> Self {
        self.options.push(item.into());
        self
    }

    /// Sets the policy governing whether the selection may become empty.
    #[must_use]
    pub const fn empty_selection_policy(mut self, policy: FilterChipEmptySelectionPolicy) -> Self {
        self.empty_policy = policy;
        self
    }

    /// Requires at least one selection whenever the group has options.
    ///
    /// If no option is initially selected, construction selects the first
    /// enabled option, or the first option when every option is disabled.
    #[must_use]
    pub const fn require_selection(self) -> Self {
        self.empty_selection_policy(FilterChipEmptySelectionPolicy::RequireSelection)
    }

    /// Registers a handler for user-driven selection changes.
    ///
    /// Programmatic mutation functions do not invoke this callback.
    #[must_use]
    pub fn on_selection_changed<F>(mut self, handler: F) -> Self
    where
        F: FnMut(&mut Ui, FilterChipSelectionChangedEvent) + 'static,
    {
        self.on_selection_changed = Some(Box::new(handler));
        self
    }
}

impl AppendSpec for FilterChipGroup {
    fn append_to(self, ui: &mut Ui, parent: ElementId) -> ElementId {
        assert_unique_keys(&self.options);

        let tokens = ui.style_tokens::<FilterChipGroupStyleTokens>();
        let mut selection = FilterSelection::new(self.empty_policy);
        for option in &self.options {
            if option.selected {
                let _ = selection.select(option.key.clone());
            }
        }
        if selection.is_empty()
            && self.empty_policy == FilterChipEmptySelectionPolicy::RequireSelection
        {
            let initial = self
                .options
                .iter()
                .find(|option| option.enabled)
                .or_else(|| self.options.first());
            if let Some(initial) = initial {
                let _ = selection.select(initial.key.clone());
            }
        }

        let group = ui.append_widget(
            parent,
            Box::new(FilterChipGroupWidget {
                tokens,
                selection,
                chips: Vec::new(),
                on_selection_changed: self.on_selection_changed,
            }),
        );
        self.element.apply_to(ui, group);
        ui.set_local(group, ui.properties().content, self.label);

        let mut retained = Vec::with_capacity(self.options.len());
        for option in self.options {
            let key = option.key;
            let selected = ui
                .widget_state::<FilterChipGroupWidget>(group)
                .is_some_and(|widget| widget.selection.is_selected(&key));
            let event_key = key.clone();
            let chip = ui.append(
                group,
                CheckBox::new(option.label)
                    .checked(selected)
                    .enabled(option.enabled)
                    .class(CHIP_CLASS_NAME)
                    .on_checked_changed(move |ui, event| {
                        handle_checked_changed(ui, group, &event_key, event.element, event.checked);
                    }),
            );
            retained.push(RetainedFilterChip { key, chip });
        }

        ui.widget_state_mut::<FilterChipGroupWidget>(group)
            .expect("filter chip group widget was just appended")
            .chips = retained;
        group
    }
}

impl ElementSpec for FilterChipGroup {
    fn element_config_mut(&mut self) -> &mut ElementConfig {
        &mut self.element
    }
}

fn assert_unique_keys(options: &[FilterChipOption]) {
    for (index, option) in options.iter().enumerate() {
        assert!(
            !options[..index]
                .iter()
                .any(|existing| existing.key == option.key),
            "FilterChipGroup keys must be unique; duplicate key {:?}",
            option.key,
        );
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct RetainedFilterChip {
    key: String,
    chip: ElementId,
}

struct FilterChipGroupWidget {
    tokens: FilterChipGroupTokens,
    selection: FilterSelection<String>,
    chips: Vec<RetainedFilterChip>,
    on_selection_changed: Option<FilterChipSelectionChangedHandler>,
}

impl FilterChipGroupWidget {
    fn chip(&self, key: &str) -> Option<ElementId> {
        self.chips
            .iter()
            .find(|entry| entry.key == key)
            .map(|entry| entry.chip)
    }

    fn selected_keys_in_display_order(&self) -> Vec<String> {
        self.chips
            .iter()
            .filter(|entry| self.is_selected(&entry.key))
            .map(|entry| entry.key.clone())
            .collect()
    }

    fn is_selected(&self, key: &str) -> bool {
        self.selection
            .selected_keys()
            .iter()
            .any(|selected| selected == key)
    }
}

impl core::fmt::Debug for FilterChipGroupWidget {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("FilterChipGroupWidget")
            .field("selection", &self.selection)
            .field("chips", &self.chips)
            .finish_non_exhaustive()
    }
}

impl Widget for FilterChipGroupWidget {
    fn type_tag(&self) -> Option<TypeTag> {
        Some(self.tokens.type_tag)
    }

    fn accessibility_role(
        &self,
        _element: &Element,
        _ctx: &AccessibilityContext<'_>,
    ) -> Option<Role> {
        Some(Role::Group)
    }

    fn is_hit_test_visible(&self, _element: &Element) -> bool {
        false
    }
}

fn handle_checked_changed(
    ui: &mut Ui,
    group: ElementId,
    key: &str,
    chip: ElementId,
    checked: bool,
) {
    let Some((mutation, event, mut handler)) = (|| {
        let widget = ui.widget_state_mut::<FilterChipGroupWidget>(group)?;
        if widget.chip(key) != Some(chip) {
            return None;
        }
        let mutation = widget.selection.set_selected(key.to_string(), checked);
        let event = mutation.changed().then(|| FilterChipSelectionChangedEvent {
            group,
            chip,
            key: key.to_string(),
            selected: checked,
            selected_keys: widget.selected_keys_in_display_order(),
        });
        let handler = event
            .as_ref()
            .and_then(|_| widget.on_selection_changed.take());
        Some((mutation, event, handler))
    })() else {
        return;
    };

    if mutation == SelectionMutation::RejectedRequiredSelection {
        set_check_box_checked(ui, chip, true);
        return;
    }

    let (Some(event), Some(callback)) = (event, handler.as_mut()) else {
        return;
    };
    callback(ui, event);

    if let Some(widget) = ui.widget_state_mut::<FilterChipGroupWidget>(group)
        && widget.on_selection_changed.is_none()
    {
        widget.on_selection_changed = handler;
    }
}

/// Returns whether `element` is a [`FilterChipGroup`].
#[must_use]
pub fn is_filter_chip_group(ui: &Ui, element: ElementId) -> bool {
    ui.widget_state::<FilterChipGroupWidget>(element).is_some()
}

/// Returns the checkbox element retained for `key`.
///
/// Returns `None` when the group is stale, has another runtime type, or has no
/// option with `key`.
#[must_use]
pub fn filter_chip(ui: &Ui, group: ElementId, key: &str) -> Option<ElementId> {
    let chip = ui.widget_state::<FilterChipGroupWidget>(group)?.chip(key)?;
    ui.get(chip).map(|_| chip)
}

/// Returns whether the option at `key` is selected.
///
/// Returns `None` when the group or key does not exist.
#[must_use]
pub fn filter_chip_is_selected(ui: &Ui, group: ElementId, key: &str) -> Option<bool> {
    filter_chip(ui, group, key)?;
    let widget = ui.widget_state::<FilterChipGroupWidget>(group)?;
    Some(widget.is_selected(key))
}

/// Returns selected keys in authored display order.
///
/// Returns `None` when `group` is stale or has another runtime type.
#[must_use]
pub fn filter_chip_selected_keys(ui: &Ui, group: ElementId) -> Option<Vec<String>> {
    Some(
        ui.widget_state::<FilterChipGroupWidget>(group)?
            .selected_keys_in_display_order(),
    )
}

/// Sets whether the option at `key` is selected.
///
/// This preserves the group's empty-selection invariant and does not invoke
/// the user-interaction callback.
pub fn set_filter_chip_selected(
    ui: &mut Ui,
    group: ElementId,
    key: &str,
    selected: bool,
) -> FilterChipSelectionUpdate {
    let Some(chip) = filter_chip(ui, group, key) else {
        return FilterChipSelectionUpdate::UnknownChip;
    };
    let Some(mutation) = (|| {
        let widget = ui.widget_state_mut::<FilterChipGroupWidget>(group)?;
        let mutation = widget.selection.set_selected(key.to_string(), selected);
        Some(mutation)
    })() else {
        return FilterChipSelectionUpdate::UnknownChip;
    };

    if mutation.changed() {
        set_check_box_checked(ui, chip, selected);
    }
    mutation.into()
}

/// Toggles the option at `key`.
///
/// This preserves the group's empty-selection invariant and does not invoke
/// the user-interaction callback.
pub fn toggle_filter_chip(ui: &mut Ui, group: ElementId, key: &str) -> FilterChipSelectionUpdate {
    let Some(selected) = filter_chip_is_selected(ui, group, key) else {
        return FilterChipSelectionUpdate::UnknownChip;
    };
    set_filter_chip_selected(ui, group, key, !selected)
}

#[cfg(test)]
mod tests {
    use alloc::rc::Rc;
    use core::cell::RefCell;

    use overstory::accesskit::{Role, Toggled};
    use overstory::{Rect, TextResources};

    use super::*;

    #[test]
    fn items_replace_and_item_appends_filter_options() {
        let mut ui = test_ui();
        let root = ui.root();
        let group = ui.append(
            root,
            FilterChipGroup::new("Filter")
                .item(("old", "Old"))
                .items([("ui", "UI"), ("docs", "Docs")])
                .item(FilterChipOption::new("api", "API").selected(true)),
        );
        assert!(filter_chip(&ui, group, "old").is_none());
        assert!(filter_chip(&ui, group, "ui").is_some());
        assert!(filter_chip(&ui, group, "docs").is_some());
        assert_eq!(filter_chip_selected_keys(&ui, group).unwrap(), ["api"]);
    }

    #[test]
    fn interaction_updates_keyed_selection_and_reports_display_order() {
        let observed = Rc::new(RefCell::new(Vec::new()));
        let observed_for_handler = Rc::clone(&observed);
        let mut ui = test_ui();
        let root = ui.root();
        let group = ui.append(
            root,
            FilterChipGroup::new("Filter by area")
                .item(FilterChipOption::new("backend", "Backend").selected(true))
                .item(("ui", "UI"))
                .item(("docs", "Docs"))
                .on_selection_changed(move |_ui, event| {
                    observed_for_handler.borrow_mut().push(event);
                }),
        );

        assert!(is_filter_chip_group(&ui, group));
        assert_eq!(
            filter_chip_selected_keys(&ui, group).as_deref(),
            Some(&[String::from("backend")][..]),
        );

        let docs = filter_chip(&ui, group, "docs").expect("docs chip should exist");
        assert!(ui.synthesize_click(docs, Rect::ZERO.center()).handled);
        assert_eq!(
            filter_chip_selected_keys(&ui, group).expect("group should exist"),
            ["backend", "docs"],
        );
        assert_eq!(observed.borrow().len(), 1);
        assert_eq!(observed.borrow()[0].key, "docs");
        assert_eq!(observed.borrow()[0].selected_keys, ["backend", "docs"]);
    }

    #[test]
    fn required_selection_rolls_back_user_and_programmatic_deselection() {
        let mut ui = test_ui();
        let root = ui.root();
        let group = ui.append(
            root,
            FilterChipGroup::new("Required filter")
                .require_selection()
                .item(("all", "All"))
                .item(("open", "Open")),
        );
        let all = filter_chip(&ui, group, "all").expect("first chip should exist");

        assert_eq!(filter_chip_is_selected(&ui, group, "all"), Some(true));
        assert!(ui.synthesize_click(all, Rect::ZERO.center()).handled);
        assert_eq!(filter_chip_is_selected(&ui, group, "all"), Some(true));
        assert_eq!(
            set_filter_chip_selected(&mut ui, group, "all", false),
            FilterChipSelectionUpdate::RejectedRequiredSelection,
        );
        assert_eq!(
            toggle_filter_chip(&mut ui, group, "missing"),
            FilterChipSelectionUpdate::UnknownChip,
        );
    }

    #[test]
    fn group_and_chips_expose_grouped_checkbox_accessibility() {
        let mut ui = test_ui();
        let root = ui.root();
        ui.append(
            root,
            FilterChipGroup::new("Filter by area")
                .item(FilterChipOption::new("backend", "Backend").selected(true))
                .item(("ui", "UI")),
        );

        let update = ui.accesskit_tree_update();
        let group = update
            .nodes
            .iter()
            .find(|(_, node)| node.role() == Role::Group)
            .map(|(_, node)| node)
            .expect("filter group should expose a group node");
        assert_eq!(group.label(), Some("Filter by area"));

        let backend = update
            .nodes
            .iter()
            .find(|(_, node)| node.role() == Role::CheckBox && node.label() == Some("Backend"))
            .map(|(_, node)| node)
            .expect("filter option should remain a checkbox");
        assert_eq!(backend.toggled(), Some(Toggled::True));
    }

    #[test]
    #[should_panic(expected = "FilterChipGroup keys must be unique")]
    fn duplicate_keys_are_rejected_at_construction() {
        let mut ui = test_ui();
        let root = ui.root();
        ui.append(
            root,
            FilterChipGroup::new("Duplicate filters")
                .item(("same", "First"))
                .item(("same", "Second")),
        );
    }

    fn test_ui() -> Ui {
        Ui::with_text_resources(&TextResources::empty())
    }
}
