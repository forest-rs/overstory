// Copyright 2026 the Overstory Authors
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Compact one-shot actions on Overstory's canonical button behavior.
//!
//! `ActionChip` deliberately specializes [`overstory::Button`] instead of
//! implementing another activation engine. Pointer, keyboard, focus, enabled,
//! routed-event, and accessibility behavior therefore stay identical to an
//! ordinary button while the chip contributes a stable style identity and
//! compact default presentation.

use alloc::string::String;

use overstory::{
    AppendSpec, Button, ContentSlotSpec, Element, ElementConfig, ElementId, ElementSpec,
    ElementSpecExt, Ui,
    controls::button::{ButtonActivatedEvent, SLOT_BUTTON_CONTENT},
    style::{StyleTokenSet, StyleVocabulary},
    template::ControlTemplateSpec,
};

const ACTION_CHIP_CLASS_NAME: &str = ".action-chip";

/// Marker type that registers [`ActionChip`] styling vocabulary.
#[derive(Clone, Copy, Debug, Default)]
pub struct ActionChipStyleTokens;

/// Resolved styling vocabulary for [`ActionChip`].
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ActionChipTokens {
    /// Class attached to the underlying button element.
    pub class: overstory::style::ClassId,
}

impl StyleTokenSet for ActionChipStyleTokens {
    type Resolved = ActionChipTokens;

    fn resolve(vocabulary: &mut StyleVocabulary) -> Self::Resolved {
        ActionChipTokens {
            class: vocabulary.class_id(ACTION_CHIP_CLASS_NAME),
        }
    }
}

impl ActionChipTokens {
    fn from_existing(vocabulary: &StyleVocabulary) -> Option<Self> {
        Some(Self {
            class: vocabulary.class_id_by_name(ACTION_CHIP_CLASS_NAME)?,
        })
    }
}

/// Builder for a compact, semantically activatable action.
///
/// `ActionChip` uses Overstory's normal [`Button`] element and activation
/// event. Use it for short, contextual commands such as “Retry”, “Open logs”,
/// or “Clear”. Selection and filtering belong in
/// `FilterChipGroup`, not this one-shot control.
///
/// ```
/// use overstory::{TextResources, Ui};
/// use overstory_controls::{ActionChip, install_default_styles};
///
/// let mut ui = Ui::with_text_resources(&TextResources::empty());
/// install_default_styles(&mut ui);
/// let root = ui.root();
/// let _retry = ui.append(
///     root,
///     ActionChip::new("Retry").on_activate(|_ui, _event| {}),
/// );
/// ```
pub struct ActionChip {
    button: Button,
}

impl core::fmt::Debug for ActionChip {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("ActionChip").finish_non_exhaustive()
    }
}

impl ActionChip {
    /// Creates an action chip with `label`.
    #[must_use]
    pub fn new(label: impl Into<String>) -> Self {
        Self {
            button: Button::new(label).class(ACTION_CHIP_CLASS_NAME),
        }
    }

    /// Registers a semantic activation handler.
    ///
    /// The callback receives the same [`ButtonActivatedEvent`] used by
    /// [`Button`], including its pointer, keyboard, or accessibility source.
    #[must_use]
    pub fn on_activate<F>(mut self, handler: F) -> Self
    where
        F: FnMut(&mut Ui, ButtonActivatedEvent) + 'static,
    {
        self.button = self.button.on_activate(handler);
        self
    }
}

impl AppendSpec for ActionChip {
    fn append_to(self, ui: &mut Ui, parent: ElementId) -> ElementId {
        self.button.append_to(ui, parent)
    }
}

impl ElementSpec for ActionChip {
    fn element_config_mut(&mut self) -> &mut ElementConfig {
        self.button.element_config_mut()
    }
}

impl ControlTemplateSpec for ActionChip {}

impl ContentSlotSpec for ActionChip {
    const CONTENT_SLOT: overstory::template::TemplateSlot = SLOT_BUTTON_CONTENT;
}

/// Returns whether `element` is an [`ActionChip`].
#[must_use]
pub fn is_action_chip(ui: &Ui, element: ElementId) -> bool {
    ActionChipTokens::from_existing(ui.style_vocabulary())
        .and_then(|tokens| action_chip_element(ui, element, tokens))
        .is_some()
}

/// Returns the resolved label of `chip`.
///
/// Returns `None` when the element is stale or is not an [`ActionChip`].
#[must_use]
pub fn action_chip_label(ui: &Ui, chip: ElementId) -> Option<String> {
    let tokens = ActionChipTokens::from_existing(ui.style_vocabulary())?;
    action_chip_element(ui, chip, tokens)?;
    ui.resolved_value(chip, ui.properties().content)
}

/// Replaces the label of `chip`.
///
/// Returns `false` when the element is stale, is not an [`ActionChip`], or
/// already resolves to `label`.
pub fn set_action_chip_label(ui: &mut Ui, chip: ElementId, label: impl Into<String>) -> bool {
    let Some(tokens) = ActionChipTokens::from_existing(ui.style_vocabulary()) else {
        return false;
    };
    if action_chip_element(ui, chip, tokens).is_none() {
        return false;
    }
    let label = label.into();
    let content = ui.properties().content;
    if ui.resolved_value(chip, content).as_ref() == Some(&label) {
        return false;
    }
    ui.set_local(chip, content, label);
    true
}

fn action_chip_element(ui: &Ui, chip: ElementId, tokens: ActionChipTokens) -> Option<&Element> {
    ui.get(chip).filter(|element| {
        element.type_tag() == Some(overstory::controls::button::TYPE_BUTTON)
            && element.classes().contains(&tokens.class)
    })
}

#[cfg(test)]
mod tests {
    use core::cell::Cell;

    use alloc::rc::Rc;
    use overstory::{TextResources, accesskit::Role};

    use super::*;

    #[test]
    fn action_chip_reuses_button_activation_and_accessibility() {
        let activations = Rc::new(Cell::new(0));
        let observed = Rc::clone(&activations);
        let mut ui = test_ui();
        let root = ui.root();
        let chip = ui.append(
            root,
            ActionChip::new("Retry").on_activate(move |_ui, _event| {
                observed.set(observed.get() + 1);
            }),
        );

        assert!(is_action_chip(&ui, chip));
        assert!(
            ui.synthesize_click(chip, overstory::Rect::ZERO.center())
                .handled
        );
        assert_eq!(activations.get(), 1);
        let update = ui.accesskit_tree_update();
        let button = update
            .nodes
            .iter()
            .find(|(_, node)| node.role() == Role::Button)
            .map(|(_, node)| node)
            .expect("action chip should expose a button node");
        assert_eq!(button.label(), Some("Retry"));
        assert_eq!(action_chip_label(&ui, chip).as_deref(), Some("Retry"));
    }

    #[test]
    fn labels_are_queryable_and_mutable_without_exposing_button_internals() {
        let mut ui = test_ui();
        let root = ui.root();
        let chip = ui.append(root, ActionChip::new("Retry"));

        assert_eq!(action_chip_label(&ui, chip).as_deref(), Some("Retry"));
        assert!(!set_action_chip_label(&mut ui, chip, "Retry"));
        assert!(set_action_chip_label(&mut ui, chip, "Retry now"));
        assert_eq!(action_chip_label(&ui, chip).as_deref(), Some("Retry now"));
    }

    fn test_ui() -> Ui {
        Ui::with_text_resources(&TextResources::empty())
    }
}
