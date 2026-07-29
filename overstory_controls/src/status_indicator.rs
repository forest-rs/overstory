// Copyright 2026 the Overstory Authors
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Compact semantic status text.
//!
//! `StatusIndicator` owns status semantics, live-region behavior, and the
//! retained label that presents the status. It explicitly does not own the
//! operation whose status is shown, progress measurement, retry behavior, or
//! visual look policy.

use alloc::boxed::Box;
use alloc::string::String;

use overstory::accesskit::{Live, Node, Role};
use overstory::{
    AccessibilityContext, AppendSpec, ClassId, Element, ElementConfig, ElementId, ElementSpec,
    Layout, PseudoClassId, StyleTokenSet, StyleVocabulary, Text, TypeTag, Ui, Widget,
};

const TYPE_NAME: &str = "OverstoryControls.StatusIndicator";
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

/// Builder for compact semantic status text.
///
/// The neutral fallback presentation is an ordinary retained
/// [`Text`] label. The root exposes a stable type tag and semantic state
/// pseudoclasses so applications and future looks can add markers, color, or
/// motion without changing control behavior.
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
        element.set_layout(Layout::row(6.0).align_center());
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
    true
}

/// Returns the retained label element inside `indicator`.
#[must_use]
pub fn status_indicator_label(ui: &Ui, indicator: ElementId) -> Option<ElementId> {
    let tokens = StatusIndicatorTokens::from_existing(ui.style_vocabulary())?;
    status_indicator_element(ui, indicator, tokens)?
        .children()
        .first()
        .copied()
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
        let label = node_with_role(&update, Role::Label);
        assert_eq!(label.value(), Some("Indexing workspace"));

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

    fn test_ui() -> Ui {
        Ui::with_text_resources(&TextResources::empty())
    }
}
