// Copyright 2026 the Overstory Authors
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Calm empty-content messaging with explicit illustration and action regions.
//!
//! `EmptyState` owns a stable retained composition and accessibility-friendly
//! text structure. Applications own the reason content is empty and author
//! ordinary buttons or chips in the action region.

use alloc::boxed::Box;
use alloc::string::String;

use overstory::accesskit::{Node, Role};
use overstory::{
    AccessibilityContext, AppendSpec, ChildUi, Element, ElementConfig, ElementId, ElementSpec,
    ElementSpecExt, Layout, Panel, Text, Ui, Widget,
    layouts::{LayoutAlign, LayoutAlignment, LayoutDimension, LayoutSize},
    style::{ClassId, StyleTokenSet, StyleVocabulary, TypeTag},
};

const TYPE_NAME: &str = "OverstoryControls.EmptyState";
const EMBLEM_TYPE_NAME: &str = "OverstoryControls.EmptyStateEmblem";
const ILLUSTRATION_CLASS_NAME: &str = ".empty-state-illustration";
const EMBLEM_CLASS_NAME: &str = ".empty-state-emblem";
const EMBLEM_TEXT_CLASS_NAME: &str = ".empty-state-emblem-text";
const TITLE_CLASS_NAME: &str = ".empty-state-title";
const DESCRIPTION_CLASS_NAME: &str = ".empty-state-description";
const ACTIONS_CLASS_NAME: &str = ".empty-state-actions";

/// Semantic retained regions inside an [`EmptyState`].
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum EmptyStateRegion {
    /// Decorative or informative illustration before the title.
    Illustration,
    /// Primary empty-state heading.
    Title,
    /// Supporting explanation or recovery guidance.
    Description,
    /// Ordinary application-authored actions.
    Actions,
}

/// Marker type that registers [`EmptyState`] styling vocabulary.
#[derive(Clone, Copy, Debug, Default)]
pub struct EmptyStateStyleTokens;

/// Resolved styling vocabulary for [`EmptyState`].
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct EmptyStateTokens {
    /// Global selector identity for the root control.
    pub type_tag: TypeTag,
    /// Global selector identity for the default emblem.
    pub emblem_type: TypeTag,
    /// Class attached to the illustration host.
    pub illustration: ClassId,
    /// Class attached to the default emblem surface.
    pub emblem: ClassId,
    /// Class attached to the default emblem glyph.
    pub emblem_text: ClassId,
    /// Class attached to the title text.
    pub title: ClassId,
    /// Class attached to the description text.
    pub description: ClassId,
    /// Class attached to the action host.
    pub actions: ClassId,
}

impl StyleTokenSet for EmptyStateStyleTokens {
    type Resolved = EmptyStateTokens;

    fn resolve(vocabulary: &mut StyleVocabulary) -> Self::Resolved {
        EmptyStateTokens {
            type_tag: vocabulary.type_tag(TYPE_NAME),
            emblem_type: vocabulary.type_tag(EMBLEM_TYPE_NAME),
            illustration: vocabulary.class_id(ILLUSTRATION_CLASS_NAME),
            emblem: vocabulary.class_id(EMBLEM_CLASS_NAME),
            emblem_text: vocabulary.class_id(EMBLEM_TEXT_CLASS_NAME),
            title: vocabulary.class_id(TITLE_CLASS_NAME),
            description: vocabulary.class_id(DESCRIPTION_CLASS_NAME),
            actions: vocabulary.class_id(ACTIONS_CLASS_NAME),
        }
    }
}

impl EmptyStateTokens {
    fn from_existing(vocabulary: &StyleVocabulary) -> Option<Self> {
        Some(Self {
            type_tag: vocabulary.type_tag_by_name(TYPE_NAME)?,
            emblem_type: vocabulary.type_tag_by_name(EMBLEM_TYPE_NAME)?,
            illustration: vocabulary.class_id_by_name(ILLUSTRATION_CLASS_NAME)?,
            emblem: vocabulary.class_id_by_name(EMBLEM_CLASS_NAME)?,
            emblem_text: vocabulary.class_id_by_name(EMBLEM_TEXT_CLASS_NAME)?,
            title: vocabulary.class_id_by_name(TITLE_CLASS_NAME)?,
            description: vocabulary.class_id_by_name(DESCRIPTION_CLASS_NAME)?,
            actions: vocabulary.class_id_by_name(ACTIONS_CLASS_NAME)?,
        })
    }

    const fn class_for(self, region: EmptyStateRegion) -> ClassId {
        match region {
            EmptyStateRegion::Illustration => self.illustration,
            EmptyStateRegion::Title => self.title,
            EmptyStateRegion::Description => self.description,
            EmptyStateRegion::Actions => self.actions,
        }
    }
}

/// Builder for a composed empty-content message.
///
/// The title is required, the description is optional, and a theme-aware
/// emblem is included by default. Use [`EmptyStateChildUiExt::actions`] to add
/// ordinary retained actions. Use [`EmptyStateChildUiExt::illustration`] to
/// replace the default emblem with application-authored content.
///
/// ```
/// use overstory::{Button, TextResources, Ui};
/// use overstory_controls::{
///     EmptyState, EmptyStateChildUiExt, install_default_styles,
/// };
///
/// let mut ui = Ui::with_text_resources(&TextResources::empty());
/// install_default_styles(&mut ui);
/// let root = ui.root();
/// ui.children(root).with_child(
///     EmptyState::new("No deployments")
///         .description("Create a deployment to see its status here."),
///     |empty| {
///         empty.actions(|actions| {
///             actions.add(Button::new("Create deployment"));
///         });
///     },
/// );
/// ```
pub struct EmptyState {
    title: String,
    description: String,
    emblem: Option<String>,
    element: ElementConfig,
}

impl core::fmt::Debug for EmptyState {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("EmptyState")
            .field("title", &self.title)
            .field("description", &self.description)
            .field("emblem", &self.emblem)
            .finish_non_exhaustive()
    }
}

impl EmptyState {
    /// Creates an empty state with `title` and the default emblem.
    #[must_use]
    pub fn new(title: impl Into<String>) -> Self {
        let mut element = ElementConfig::default();
        element.set_layout(
            Layout::column(12.0)
                .fill_width()
                .alignment(LayoutAlignment::new().align_items(LayoutAlign::Center)),
        );
        Self {
            title: title.into(),
            description: String::new(),
            emblem: Some(String::from("—")),
            element,
        }
    }

    /// Sets the supporting description.
    #[must_use]
    pub fn description(mut self, description: impl Into<String>) -> Self {
        self.description = description.into();
        self
    }

    /// Replaces the default emblem glyph.
    #[must_use]
    pub fn emblem(mut self, emblem: impl Into<String>) -> Self {
        self.emblem = Some(emblem.into());
        self
    }

    /// Omits the default emblem without changing the retained illustration host.
    #[must_use]
    pub fn without_emblem(mut self) -> Self {
        self.emblem = None;
        self
    }
}

impl AppendSpec for EmptyState {
    fn append_to(self, ui: &mut Ui, parent: ElementId) -> ElementId {
        let tokens = ui.style_tokens::<EmptyStateStyleTokens>();
        let state = ui.append_widget(parent, Box::new(EmptyStateWidget { tokens }));
        self.element.apply_to(ui, state);

        let illustration = ui.append(
            state,
            Panel::new()
                .class(tokens.illustration)
                .layout(Layout::row(0.0).justify_center().align_center()),
        );
        if let Some(emblem) = self.emblem {
            let marker = ui.append_widget(
                illustration,
                Box::new(EmptyStateEmblemWidget {
                    type_tag: tokens.emblem_type,
                }),
            );
            ui.add_class(marker, tokens.emblem);
            ui.set_layout(
                marker,
                Layout::row(0.0)
                    .logical_size(56.0, 56.0)
                    .justify_center()
                    .align_center(),
            );
            ui.append(marker, Text::new(emblem).class(tokens.emblem_text));
        }

        ui.append(
            state,
            Text::new(self.title).wrap().class(tokens.title).layout(
                Layout::row(0.0).size(
                    LayoutSize::new()
                        .min_width(LayoutDimension::Logical(0.0))
                        .max_width(LayoutDimension::Logical(440.0)),
                ),
            ),
        );
        ui.append(
            state,
            Text::new(self.description)
                .wrap()
                .class(tokens.description)
                .layout(
                    Layout::row(0.0).size(
                        LayoutSize::new()
                            .min_width(LayoutDimension::Logical(0.0))
                            .max_width(LayoutDimension::Logical(440.0)),
                    ),
                ),
        );
        ui.append(
            state,
            Panel::new().class(tokens.actions).layout(
                Layout::row(8.0)
                    .wrap()
                    .fill_width()
                    .justify_center()
                    .align_center(),
            ),
        );
        state
    }
}

impl ElementSpec for EmptyState {
    fn element_config_mut(&mut self) -> &mut ElementConfig {
        &mut self.element
    }
}

#[derive(Debug)]
struct EmptyStateWidget {
    tokens: EmptyStateTokens,
}

impl Widget for EmptyStateWidget {
    fn type_tag(&self) -> Option<TypeTag> {
        Some(self.tokens.type_tag)
    }

    fn accessibility_role(
        &self,
        _element: &Element,
        _ctx: &AccessibilityContext<'_>,
    ) -> Option<Role> {
        Some(Role::GenericContainer)
    }

    fn is_hit_test_visible(&self, _element: &Element) -> bool {
        false
    }
}

#[derive(Debug)]
struct EmptyStateEmblemWidget {
    type_tag: TypeTag,
}

impl Widget for EmptyStateEmblemWidget {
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

/// Returns whether `element` is an [`EmptyState`].
#[must_use]
pub fn is_empty_state(ui: &Ui, element: ElementId) -> bool {
    let Some(tokens) = EmptyStateTokens::from_existing(ui.style_vocabulary()) else {
        return false;
    };
    ui.get(element)
        .is_some_and(|element| element.type_tag() == Some(tokens.type_tag))
}

/// Returns the retained element for `region`.
///
/// Returns `None` when the element is stale, has another runtime type, or its
/// retained structure is incomplete.
#[must_use]
pub fn empty_state_region(
    ui: &Ui,
    state: ElementId,
    region: EmptyStateRegion,
) -> Option<ElementId> {
    let tokens = EmptyStateTokens::from_existing(ui.style_vocabulary())?;
    let element = ui
        .get(state)
        .filter(|element| element.type_tag() == Some(tokens.type_tag))?;
    crate::child_with_class(ui, element, tokens.class_for(region))
}

/// Returns the resolved title.
///
/// Returns `None` when `state` is stale or has another runtime type.
#[must_use]
pub fn empty_state_title(ui: &Ui, state: ElementId) -> Option<String> {
    let title = empty_state_region(ui, state, EmptyStateRegion::Title)?;
    ui.resolved_value(title, ui.properties().text)
}

/// Replaces the title.
///
/// Returns `false` when the state is invalid or already resolves to `title`.
pub fn set_empty_state_title(ui: &mut Ui, state: ElementId, title: impl Into<String>) -> bool {
    set_empty_state_text(ui, state, EmptyStateRegion::Title, title.into())
}

/// Returns the resolved description.
///
/// A state built without a description returns an empty string. Returns `None`
/// when `state` is stale or has another runtime type.
#[must_use]
pub fn empty_state_description(ui: &Ui, state: ElementId) -> Option<String> {
    let description = empty_state_region(ui, state, EmptyStateRegion::Description)?;
    ui.resolved_value(description, ui.properties().text)
}

/// Replaces the description.
///
/// Returns `false` when the state is invalid or already resolves to
/// `description`.
pub fn set_empty_state_description(
    ui: &mut Ui,
    state: ElementId,
    description: impl Into<String>,
) -> bool {
    set_empty_state_text(ui, state, EmptyStateRegion::Description, description.into())
}

fn set_empty_state_text(
    ui: &mut Ui,
    state: ElementId,
    region: EmptyStateRegion,
    text: String,
) -> bool {
    let Some(element) = empty_state_region(ui, state, region) else {
        return false;
    };
    let property = ui.properties().text;
    if ui.resolved_value(element, property).as_ref() == Some(&text) {
        return false;
    }
    ui.set_local(element, property, text);
    true
}

/// Scoped rich-content authoring methods for an [`EmptyState`] parent.
pub trait EmptyStateChildUiExt {
    /// Replaces the default emblem with application-authored illustration
    /// content, then returns `f`'s result.
    fn illustration<R>(&mut self, f: impl FnOnce(&mut ChildUi<'_>) -> R) -> R;

    /// Authors ordinary retained controls in the action region.
    fn actions<R>(&mut self, f: impl FnOnce(&mut ChildUi<'_>) -> R) -> R;
}

impl EmptyStateChildUiExt for ChildUi<'_> {
    fn illustration<R>(&mut self, f: impl FnOnce(&mut ChildUi<'_>) -> R) -> R {
        let state = self.parent();
        let host = empty_state_region(self.ui(), state, EmptyStateRegion::Illustration)
            .expect("EmptyStateChildUiExt requires an EmptyState parent");
        let tokens = self.ui_mut().style_tokens::<EmptyStateStyleTokens>();
        let emblem = self.ui().get(host).and_then(|host| {
            host.children().iter().copied().find(|child| {
                self.ui()
                    .get(*child)
                    .is_some_and(|element| element.type_tag() == Some(tokens.emblem_type))
            })
        });
        if let Some(emblem) = emblem {
            self.ui_mut().remove(emblem);
        }
        f(&mut self.ui_mut().children(host))
    }

    fn actions<R>(&mut self, f: impl FnOnce(&mut ChildUi<'_>) -> R) -> R {
        let state = self.parent();
        let host = empty_state_region(self.ui(), state, EmptyStateRegion::Actions)
            .expect("EmptyStateChildUiExt requires an EmptyState parent");
        f(&mut self.ui_mut().children(host))
    }
}

#[cfg(test)]
mod tests {
    use overstory::accesskit::Role;
    use overstory::{Button, TextResources, TextWrapMode};

    use super::*;

    #[test]
    fn retained_regions_support_queries_mutation_and_actions() {
        let mut ui = test_ui();
        let root = ui.root();
        let state = ui.children(root).with_child(
            EmptyState::new("No deployments").description("Create one to get started."),
            |empty| {
                empty.actions(|actions| {
                    actions.add(Button::new("Create deployment"));
                });
                empty.parent()
            },
        );

        assert!(is_empty_state(&ui, state));
        assert_eq!(
            empty_state_title(&ui, state).as_deref(),
            Some("No deployments")
        );
        assert_eq!(
            empty_state_description(&ui, state).as_deref(),
            Some("Create one to get started."),
        );
        let title = empty_state_region(&ui, state, EmptyStateRegion::Title)
            .expect("title should be retained");
        assert_eq!(
            ui.resolved_value(title, ui.properties().text_wrap_mode),
            Some(TextWrapMode::Wrap),
        );
        let actions = empty_state_region(&ui, state, EmptyStateRegion::Actions)
            .expect("actions should be retained");
        assert!(
            ui.get(actions)
                .expect("action host should exist")
                .children()
                .iter()
                .any(|child| ui
                    .get(*child)
                    .is_some_and(|element| element.type_tag()
                        == Some(overstory::controls::button::TYPE_BUTTON))),
        );

        assert!(set_empty_state_title(&mut ui, state, "Still empty"));
        assert!(!set_empty_state_title(&mut ui, state, "Still empty"));
        assert!(set_empty_state_description(
            &mut ui,
            state,
            "Checked again just now.",
        ));
        assert_eq!(
            empty_state_title(&ui, state).as_deref(),
            Some("Still empty")
        );
    }

    #[test]
    fn nested_illustration_does_not_capture_outer_title_or_actions() {
        let mut ui = test_ui();
        let outer = ui.append(ui.root(), EmptyState::new("Outer"));
        let actions = empty_state_region(&ui, outer, EmptyStateRegion::Actions).unwrap();
        let inner = ui
            .children(outer)
            .illustration(|content| content.add(EmptyState::new("Inner")));

        assert!(set_empty_state_title(&mut ui, outer, "Updated"));
        assert_eq!(empty_state_title(&ui, inner).as_deref(), Some("Inner"));
        assert_eq!(
            empty_state_region(&ui, outer, EmptyStateRegion::Actions),
            Some(actions)
        );
    }

    #[test]
    fn custom_illustration_replaces_only_the_default_emblem() {
        let mut ui = test_ui();
        let root = ui.root();
        let state = ui
            .children(root)
            .with_child(EmptyState::new("No matches"), |empty| {
                empty.illustration(|illustration| {
                    illustration.add(Text::new("Custom illustration"));
                });
                empty.parent()
            });
        let tokens = ui.style_tokens::<EmptyStateStyleTokens>();
        let illustration = empty_state_region(&ui, state, EmptyStateRegion::Illustration)
            .expect("illustration should be retained");

        assert!(
            ui.get(illustration)
                .expect("illustration should exist")
                .children()
                .iter()
                .all(|child| ui
                    .get(*child)
                    .is_none_or(|element| element.type_tag() != Some(tokens.emblem_type))),
        );
        assert!(
            ui.get(illustration)
                .expect("illustration should exist")
                .children()
                .iter()
                .any(
                    |child| ui.resolved_value(*child, ui.properties().text).as_deref()
                        == Some("Custom illustration")
                ),
        );
    }

    #[test]
    fn accessibility_hides_default_emblem_but_keeps_copy_and_actions() {
        let mut ui = test_ui();
        let root = ui.root();
        ui.children(root).with_child(
            EmptyState::new("No deployments").description("Create one to get started."),
            |empty| {
                empty.actions(|actions| {
                    actions.add(Button::new("Create deployment"));
                });
            },
        );

        let update = ui.accesskit_tree_update();
        assert!(
            update
                .nodes
                .iter()
                .any(|(_, node)| node.value() == Some("No deployments")),
        );
        assert!(
            update
                .nodes
                .iter()
                .any(|(_, node)| node.value() == Some("Create one to get started.")),
        );
        assert!(
            update
                .nodes
                .iter()
                .any(|(_, node)| node.role() == Role::Button
                    && node.label() == Some("Create deployment")),
        );
        assert!(
            update
                .nodes
                .iter()
                .any(|(_, node)| node.role() == Role::GenericContainer && node.is_hidden()),
            "the decorative emblem should be hidden",
        );
    }

    fn test_ui() -> Ui {
        Ui::with_text_resources(&TextResources::empty())
    }
}
