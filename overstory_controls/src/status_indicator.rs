// Copyright 2026 the Overstory Authors
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Compact semantic status text.
//!
//! `StatusIndicator` owns status semantics, live-region behavior, and the
//! retained marker and label that present the status. It explicitly does not
//! own the operation whose status is shown, progress measurement, or retry
//! behavior.

use alloc::boxed::Box;
use alloc::string::String;

use overstory::accesskit::{Live, Node, Role};
use overstory::{
    AccessibilityContext, AppendSpec, Element, ElementConfig, ElementId, ElementSpec,
    ElementSpecExt, Layout, Text, Ui, Widget,
    style::{ClassId, PseudoClassId, StyleTokenSet, StyleVocabulary, TypeTag},
};

const TYPE_NAME: &str = "OverstoryControls.StatusIndicator";
const MARKER_TYPE_NAME: &str = "OverstoryControls.StatusIndicatorMarker";
const MARKER_CLASS_NAME: &str = ".status-indicator-marker";
const MARKER_LABEL_CLASS_NAME: &str = ".status-indicator-marker-label";
const LABEL_CLASS_NAME: &str = ".status-indicator-label";
const INFO_PSEUDO_NAME: &str = ":info";
const BUSY_PSEUDO_NAME: &str = ":busy";
const SUCCESS_PSEUDO_NAME: &str = ":success";
const WARNING_PSEUDO_NAME: &str = ":warning";
const ERROR_PSEUDO_NAME: &str = ":error";

/// Semantic state presented by a [`StatusIndicator`].
///
/// State is independent from the displayed text. For example, an application
/// can change from [`Self::InProgress`] to [`Self::Success`] while replacing
/// `"Indexing workspace"` with `"Index complete"`.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum StatusIndicatorState {
    /// Status without a stronger semantic classification.
    #[default]
    Neutral,
    /// Informational status that does not require action.
    Info,
    /// Work is currently in progress.
    InProgress,
    /// Work completed successfully.
    Success,
    /// Status that may require attention.
    Warning,
    /// Work failed or entered an error state.
    Error,
}

impl StatusIndicatorState {
    const fn marker_text(self) -> &'static str {
        match self {
            Self::Neutral => "•",
            Self::Info => "i",
            Self::InProgress => "↻",
            Self::Success => "✓",
            Self::Warning => "!",
            Self::Error => "×",
        }
    }
}

/// Accessibility announcement policy for a [`StatusIndicator`].
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum StatusAnnouncement {
    /// Do not expose the indicator as a live region.
    Off,
    /// Announce changes when assistive technology is not speaking something
    /// more important.
    #[default]
    Polite,
    /// Interrupt with changes that require immediate attention.
    Assertive,
}

impl StatusAnnouncement {
    const fn live(self) -> Live {
        match self {
            Self::Off => Live::Off,
            Self::Polite => Live::Polite,
            Self::Assertive => Live::Assertive,
        }
    }
}

/// Marker type that registers [`StatusIndicator`] styling vocabulary.
#[derive(Clone, Copy, Debug, Default)]
pub struct StatusIndicatorStyleTokens;

/// Resolved styling vocabulary for [`StatusIndicator`].
///
/// The semantic pseudoclasses are shared names that future controls can reuse.
/// [`StatusIndicatorState::Neutral`] is represented by the absence of the
/// stronger state pseudoclasses.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct StatusIndicatorTokens {
    /// Global selector identity for the status indicator.
    pub type_tag: TypeTag,
    /// Global selector identity for the retained visual marker.
    pub marker_type: TypeTag,
    /// Class attached to the retained visual marker.
    pub marker: ClassId,
    /// Class attached to the marker's decorative text.
    pub marker_label: ClassId,
    /// Class attached to the retained text label.
    pub label: ClassId,
    /// Pseudoclass for [`StatusIndicatorState::Info`].
    pub info: PseudoClassId,
    /// Pseudoclass for [`StatusIndicatorState::InProgress`].
    pub busy: PseudoClassId,
    /// Pseudoclass for [`StatusIndicatorState::Success`].
    pub success: PseudoClassId,
    /// Pseudoclass for [`StatusIndicatorState::Warning`].
    pub warning: PseudoClassId,
    /// Pseudoclass for [`StatusIndicatorState::Error`].
    pub error: PseudoClassId,
}

impl StyleTokenSet for StatusIndicatorStyleTokens {
    type Resolved = StatusIndicatorTokens;

    fn resolve(vocabulary: &mut StyleVocabulary) -> Self::Resolved {
        StatusIndicatorTokens {
            type_tag: vocabulary.type_tag(TYPE_NAME),
            marker_type: vocabulary.type_tag(MARKER_TYPE_NAME),
            marker: vocabulary.class_id(MARKER_CLASS_NAME),
            marker_label: vocabulary.class_id(MARKER_LABEL_CLASS_NAME),
            label: vocabulary.class_id(LABEL_CLASS_NAME),
            info: vocabulary.pseudo_class_id(INFO_PSEUDO_NAME),
            busy: vocabulary.pseudo_class_id(BUSY_PSEUDO_NAME),
            success: vocabulary.pseudo_class_id(SUCCESS_PSEUDO_NAME),
            warning: vocabulary.pseudo_class_id(WARNING_PSEUDO_NAME),
            error: vocabulary.pseudo_class_id(ERROR_PSEUDO_NAME),
        }
    }
}

impl StatusIndicatorTokens {
    fn from_existing(vocabulary: &StyleVocabulary) -> Option<Self> {
        Some(Self {
            type_tag: vocabulary.type_tag_by_name(TYPE_NAME)?,
            marker_type: vocabulary.type_tag_by_name(MARKER_TYPE_NAME)?,
            marker: vocabulary.class_id_by_name(MARKER_CLASS_NAME)?,
            marker_label: vocabulary.class_id_by_name(MARKER_LABEL_CLASS_NAME)?,
            label: vocabulary.class_id_by_name(LABEL_CLASS_NAME)?,
            info: vocabulary.pseudo_class_id_by_name(INFO_PSEUDO_NAME)?,
            busy: vocabulary.pseudo_class_id_by_name(BUSY_PSEUDO_NAME)?,
            success: vocabulary.pseudo_class_id_by_name(SUCCESS_PSEUDO_NAME)?,
            warning: vocabulary.pseudo_class_id_by_name(WARNING_PSEUDO_NAME)?,
            error: vocabulary.pseudo_class_id_by_name(ERROR_PSEUDO_NAME)?,
        })
    }

    const fn pseudo_for(self, state: StatusIndicatorState) -> Option<PseudoClassId> {
        match state {
            StatusIndicatorState::Neutral => None,
            StatusIndicatorState::Info => Some(self.info),
            StatusIndicatorState::InProgress => Some(self.busy),
            StatusIndicatorState::Success => Some(self.success),
            StatusIndicatorState::Warning => Some(self.warning),
            StatusIndicatorState::Error => Some(self.error),
        }
    }

    const fn state_pseudos(self) -> [PseudoClassId; 5] {
        [self.info, self.busy, self.success, self.warning, self.error]
    }
}

/// Builder for a compact semantic status.
///
/// [`crate::install_default_styles`] gives the retained marker and label a
/// theme-aware default presentation. Stable type tags, classes, and semantic
/// state pseudoclasses let application styles override that presentation
/// without changing control behavior.
pub struct StatusIndicator {
    text: String,
    state: StatusIndicatorState,
    announcement: StatusAnnouncement,
    element: ElementConfig,
}

impl core::fmt::Debug for StatusIndicator {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("StatusIndicator")
            .field("text", &self.text)
            .field("state", &self.state)
            .field("announcement", &self.announcement)
            .finish_non_exhaustive()
    }
}

impl StatusIndicator {
    /// Creates a neutral status indicator.
    #[must_use]
    pub fn new(text: impl Into<String>) -> Self {
        let mut element = ElementConfig::default();
        element.set_layout(Layout::row(8.0).align_center());
        Self {
            text: text.into(),
            state: StatusIndicatorState::Neutral,
            announcement: StatusAnnouncement::Polite,
            element,
        }
    }

    /// Creates an informational status indicator.
    #[must_use]
    pub fn info(text: impl Into<String>) -> Self {
        Self::new(text).state(StatusIndicatorState::Info)
    }

    /// Creates an in-progress status indicator.
    #[must_use]
    pub fn in_progress(text: impl Into<String>) -> Self {
        Self::new(text).state(StatusIndicatorState::InProgress)
    }

    /// Creates a successful status indicator.
    #[must_use]
    pub fn success(text: impl Into<String>) -> Self {
        Self::new(text).state(StatusIndicatorState::Success)
    }

    /// Creates a warning status indicator.
    #[must_use]
    pub fn warning(text: impl Into<String>) -> Self {
        Self::new(text).state(StatusIndicatorState::Warning)
    }

    /// Creates an error status indicator.
    #[must_use]
    pub fn error(text: impl Into<String>) -> Self {
        Self::new(text).state(StatusIndicatorState::Error)
    }

    /// Sets the semantic status state.
    #[must_use]
    pub const fn state(mut self, state: StatusIndicatorState) -> Self {
        self.state = state;
        self
    }

    /// Sets how text changes are announced to assistive technology.
    #[must_use]
    pub const fn announcement(mut self, announcement: StatusAnnouncement) -> Self {
        self.announcement = announcement;
        self
    }
}

impl AppendSpec for StatusIndicator {
    fn append_to(self, ui: &mut Ui, parent: ElementId) -> ElementId {
        let tokens = ui.style_tokens::<StatusIndicatorStyleTokens>();
        let indicator = ui.append_widget(
            parent,
            Box::new(StatusIndicatorWidget {
                tokens,
                announcement: self.announcement,
            }),
        );
        self.element.apply_to(ui, indicator);
        if let Some(pseudo) = tokens.pseudo_for(self.state) {
            ui.add_pseudo(indicator, pseudo);
        }
        let marker = ui.append_widget(
            indicator,
            Box::new(StatusIndicatorMarkerWidget {
                type_tag: tokens.marker_type,
            }),
        );
        ui.add_class(marker, tokens.marker);
        ui.append(
            marker,
            Text::new(self.state.marker_text()).class(tokens.marker_label),
        );
        ui.append(indicator, Text::new(self.text).class(tokens.label));
        indicator
    }
}

impl ElementSpec for StatusIndicator {
    fn element_config_mut(&mut self) -> &mut ElementConfig {
        &mut self.element
    }
}

#[derive(Debug)]
struct StatusIndicatorWidget {
    tokens: StatusIndicatorTokens,
    announcement: StatusAnnouncement,
}

impl Widget for StatusIndicatorWidget {
    fn type_tag(&self) -> Option<TypeTag> {
        Some(self.tokens.type_tag)
    }

    fn accessibility_role(
        &self,
        _element: &Element,
        _ctx: &AccessibilityContext<'_>,
    ) -> Option<Role> {
        Some(Role::Status)
    }

    fn configure_accessibility(
        &self,
        element: &Element,
        _ctx: &AccessibilityContext<'_>,
        node: &mut Node,
    ) {
        let live = self.announcement.live();
        node.set_live(live);
        if live != Live::Off {
            node.set_live_atomic();
        }
        if element.pseudos().contains(&self.tokens.busy) {
            node.set_busy();
        }
    }

    fn is_hit_test_visible(&self, _element: &Element) -> bool {
        false
    }

    fn is_hit_test_subtree_visible(&self, _element: &Element) -> bool {
        false
    }
}

#[derive(Debug)]
struct StatusIndicatorMarkerWidget {
    type_tag: TypeTag,
}

impl Widget for StatusIndicatorMarkerWidget {
    fn type_tag(&self) -> Option<TypeTag> {
        Some(self.type_tag)
    }

    fn accessibility_role(
        &self,
        _element: &Element,
        _ctx: &AccessibilityContext<'_>,
    ) -> Option<Role> {
        Some(Role::GenericContainer)
    }

    fn configure_accessibility(
        &self,
        _element: &Element,
        _ctx: &AccessibilityContext<'_>,
        node: &mut Node,
    ) {
        node.set_hidden();
    }

    fn is_hit_test_visible(&self, _element: &Element) -> bool {
        false
    }

    fn is_hit_test_subtree_visible(&self, _element: &Element) -> bool {
        false
    }
}

/// Returns the current semantic state of `indicator`.
///
/// Returns `None` when the element is stale, is not a [`StatusIndicator`], or
/// carries conflicting state pseudoclasses.
#[must_use]
pub fn status_indicator_state(ui: &Ui, indicator: ElementId) -> Option<StatusIndicatorState> {
    let tokens = StatusIndicatorTokens::from_existing(ui.style_vocabulary())?;
    let element = status_indicator_element(ui, indicator, tokens)?;
    let states = [
        (tokens.info, StatusIndicatorState::Info),
        (tokens.busy, StatusIndicatorState::InProgress),
        (tokens.success, StatusIndicatorState::Success),
        (tokens.warning, StatusIndicatorState::Warning),
        (tokens.error, StatusIndicatorState::Error),
    ];
    let mut found = None;
    for (pseudo, state) in states {
        if element.pseudos().contains(&pseudo) {
            if found.is_some() {
                return None;
            }
            found = Some(state);
        }
    }
    Some(found.unwrap_or(StatusIndicatorState::Neutral))
}

/// Changes the semantic state of `indicator`.
///
/// Returns `false` if the element is stale, is not a [`StatusIndicator`], or
/// already has exactly `state`. Conflicting state pseudoclasses are repaired.
pub fn set_status_indicator_state(
    ui: &mut Ui,
    indicator: ElementId,
    state: StatusIndicatorState,
) -> bool {
    let tokens = ui.style_tokens::<StatusIndicatorStyleTokens>();
    let Some(element) = status_indicator_element(ui, indicator, tokens) else {
        return false;
    };
    let desired = tokens.pseudo_for(state);
    let active: [bool; 5] = tokens
        .state_pseudos()
        .map(|pseudo| element.pseudos().contains(&pseudo));
    let active_count = active.iter().filter(|active| **active).count();
    let already_set = match desired {
        Some(desired) => active_count == 1 && element.pseudos().contains(&desired),
        None => active_count == 0,
    };
    if already_set {
        return false;
    }

    for (pseudo, active) in tokens.state_pseudos().into_iter().zip(active) {
        if active {
            ui.remove_pseudo(indicator, pseudo);
        }
    }
    if let Some(pseudo) = desired {
        ui.add_pseudo(indicator, pseudo);
    }
    if let Some(marker) = status_indicator_marker(ui, indicator)
        && let Some(label) = ui
            .get(marker)
            .and_then(|element| element.children().first())
            .copied()
    {
        ui.set_local(
            label,
            ui.properties().text,
            String::from(state.marker_text()),
        );
    }
    true
}

/// Returns the retained visual marker inside `indicator`.
#[must_use]
pub fn status_indicator_marker(ui: &Ui, indicator: ElementId) -> Option<ElementId> {
    let tokens = StatusIndicatorTokens::from_existing(ui.style_vocabulary())?;
    status_indicator_element(ui, indicator, tokens)?
        .children()
        .iter()
        .copied()
        .find(|child| {
            ui.get(*child)
                .is_some_and(|element| element.classes().contains(&tokens.marker))
        })
}

/// Returns the retained label element inside `indicator`.
#[must_use]
pub fn status_indicator_label(ui: &Ui, indicator: ElementId) -> Option<ElementId> {
    let tokens = StatusIndicatorTokens::from_existing(ui.style_vocabulary())?;
    status_indicator_element(ui, indicator, tokens)?
        .children()
        .iter()
        .copied()
        .find(|child| {
            ui.get(*child)
                .is_some_and(|element| element.classes().contains(&tokens.label))
        })
}

/// Returns the resolved displayed text of `indicator`.
#[must_use]
pub fn status_indicator_text(ui: &Ui, indicator: ElementId) -> Option<String> {
    let label = status_indicator_label(ui, indicator)?;
    ui.resolved_value(label, ui.properties().text)
}

/// Replaces the displayed text of `indicator`.
///
/// Returns `false` if the element is stale, is not a [`StatusIndicator`], or
/// already resolves to `text`.
pub fn set_status_indicator_text(
    ui: &mut Ui,
    indicator: ElementId,
    text: impl Into<String>,
) -> bool {
    let Some(label) = status_indicator_label(ui, indicator) else {
        return false;
    };
    let text = text.into();
    let property = ui.properties().text;
    if ui.resolved_value(label, property).as_ref() == Some(&text) {
        return false;
    }
    ui.set_local(label, property, text);
    true
}

fn status_indicator_element(
    ui: &Ui,
    indicator: ElementId,
    tokens: StatusIndicatorTokens,
) -> Option<&Element> {
    ui.get(indicator)
        .filter(|element| element.type_tag() == Some(tokens.type_tag))
}

#[cfg(test)]
mod tests {
    use super::*;
    use overstory::TextResources;
    use overstory::accesskit::{Node, TreeUpdate};

    #[test]
    fn constructors_and_mutators_keep_state_and_text_explicit() {
        let mut ui = test_ui();
        let root = ui.root();
        let indicator = ui.append(root, StatusIndicator::in_progress("Indexing workspace"));

        assert_eq!(
            status_indicator_state(&ui, indicator),
            Some(StatusIndicatorState::InProgress)
        );
        assert_eq!(
            status_indicator_text(&ui, indicator).as_deref(),
            Some("Indexing workspace")
        );
        let marker =
            status_indicator_marker(&ui, indicator).expect("indicator should retain a marker");
        let marker_label = ui
            .get(marker)
            .and_then(|element| element.children().first())
            .copied()
            .expect("marker should retain decorative text");
        assert_eq!(
            ui.resolved_value(marker_label, ui.properties().text)
                .as_deref(),
            Some("↻"),
        );
        assert!(!set_status_indicator_state(
            &mut ui,
            indicator,
            StatusIndicatorState::InProgress
        ));
        assert!(set_status_indicator_state(
            &mut ui,
            indicator,
            StatusIndicatorState::Success
        ));
        assert!(set_status_indicator_text(
            &mut ui,
            indicator,
            "Index complete"
        ));
        assert_eq!(
            status_indicator_state(&ui, indicator),
            Some(StatusIndicatorState::Success)
        );
        assert_eq!(
            status_indicator_text(&ui, indicator).as_deref(),
            Some("Index complete")
        );
        assert_eq!(
            ui.resolved_value(marker_label, ui.properties().text)
                .as_deref(),
            Some("✓"),
        );
    }

    #[test]
    fn accessibility_exposes_live_and_busy_status_semantics() {
        let mut ui = test_ui();
        let root = ui.root();
        let indicator = ui.append(root, StatusIndicator::in_progress("Indexing workspace"));

        let update = ui.accesskit_tree_update();
        let status = node_with_role(&update, Role::Status);
        assert_eq!(status.live(), Some(Live::Polite));
        assert!(status.is_live_atomic());
        assert!(status.is_busy());
        let label = node_with_value(&update, "Indexing workspace");
        assert_eq!(label.value(), Some("Indexing workspace"));
        assert!(node_with_role(&update, Role::GenericContainer).is_hidden());

        assert!(set_status_indicator_state(
            &mut ui,
            indicator,
            StatusIndicatorState::Success
        ));
        let update = ui.accesskit_tree_update();
        let status = node_with_role(&update, Role::Status);
        assert!(!status.is_busy());
    }

    #[test]
    fn style_vocabulary_names_control_and_semantic_states() {
        let mut ui = test_ui();
        let root = ui.root();
        let indicator = ui.append(root, StatusIndicator::warning("Storage is nearly full"));
        let tokens = ui.style_tokens::<StatusIndicatorStyleTokens>();
        let element = ui.get(indicator).expect("status indicator should exist");

        assert_eq!(element.type_tag(), Some(tokens.type_tag));
        assert!(element.pseudos().contains(&tokens.warning));
        assert_eq!(
            ui.style_vocabulary().type_name(tokens.type_tag),
            Some(TYPE_NAME)
        );
        assert_eq!(
            ui.style_vocabulary().type_name(tokens.marker_type),
            Some(MARKER_TYPE_NAME)
        );
        assert_eq!(
            ui.style_vocabulary().pseudo_name(tokens.warning),
            Some(WARNING_PSEUDO_NAME)
        );
    }

    fn node_with_role(update: &TreeUpdate, role: Role) -> &Node {
        update
            .nodes
            .iter()
            .find(|(_, node)| node.role() == role)
            .map(|(_, node)| node)
            .expect("node with role should exist")
    }

    fn node_with_value<'a>(update: &'a TreeUpdate, value: &str) -> &'a Node {
        update
            .nodes
            .iter()
            .find(|(_, node)| node.value() == Some(value))
            .map(|(_, node)| node)
            .expect("node with value should exist")
    }

    fn test_ui() -> Ui {
        Ui::with_text_resources(&TextResources::empty())
    }
}
