// Copyright 2026 the Overstory Authors
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! A stable semantic row skeleton with independently authored regions.
//!
//! `StructuredRow` owns retained region structure and density; it explicitly
//! does not own row activation, selection, disclosure, domain state, or the
//! content placed in each region.

use alloc::boxed::Box;

use overstory::accesskit::Role;
use overstory::{
    AccessibilityContext, AppendSpec, ChildUi, Element, ElementConfig, ElementId, ElementSpec,
    ElementSpecExt, Layout, Panel, Ui, Widget,
    layouts::{LayoutDimension, LayoutSize},
    style::{ClassId, PseudoClassId, StyleTokenSet, StyleVocabulary, TypeTag},
};

const TYPE_NAME: &str = "OverstoryControls.StructuredRow";
const LEADING_CLASS_NAME: &str = ".structured-row-leading";
const CONTENT_CLASS_NAME: &str = ".structured-row-content";
const PRIMARY_CLASS_NAME: &str = ".structured-row-primary";
const SECONDARY_CLASS_NAME: &str = ".structured-row-secondary";
const METADATA_CLASS_NAME: &str = ".structured-row-metadata";
const STATUS_CLASS_NAME: &str = ".structured-row-status";
const TRAILING_CLASS_NAME: &str = ".structured-row-trailing";
const COMPACT_PSEUDO_NAME: &str = ":compact";
const COMFORTABLE_PSEUDO_NAME: &str = ":comfortable";

/// Density policy for a [`StructuredRow`].
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum StructuredRowDensity {
    /// Tight spacing for high-density lists and inspectors.
    Compact,
    /// Relaxed spacing for ordinary application surfaces.
    #[default]
    Comfortable,
}

impl StructuredRowDensity {
    const fn root_gap(self) -> f64 {
        match self {
            Self::Compact => 8.0,
            Self::Comfortable => 12.0,
        }
    }

    const fn content_gap(self) -> f64 {
        match self {
            Self::Compact => 2.0,
            Self::Comfortable => 4.0,
        }
    }
}

/// Semantic content region inside a [`StructuredRow`].
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum StructuredRowRegion {
    /// Identity, icon, thumbnail, or other content before the main copy.
    Leading,
    /// Main label or title.
    Primary,
    /// Supporting description beneath the primary region.
    Secondary,
    /// Compact contextual information such as a timestamp or count.
    Metadata,
    /// Semantic state or progress content.
    Status,
    /// Separately interactive actions at the end of the row.
    Trailing,
}

/// Marker type that registers [`StructuredRow`] styling vocabulary.
#[derive(Clone, Copy, Debug, Default)]
pub struct StructuredRowStyleTokens;

/// Resolved styling vocabulary for [`StructuredRow`].
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct StructuredRowTokens {
    /// Global selector identity for the structured row.
    pub type_tag: TypeTag,
    /// Class attached to the leading region.
    pub leading: ClassId,
    /// Class attached to the column containing primary and secondary regions.
    pub content: ClassId,
    /// Class attached to the primary region.
    pub primary: ClassId,
    /// Class attached to the secondary region.
    pub secondary: ClassId,
    /// Class attached to the metadata region.
    pub metadata: ClassId,
    /// Class attached to the status region.
    pub status: ClassId,
    /// Class attached to the trailing region.
    pub trailing: ClassId,
    /// Pseudoclass for [`StructuredRowDensity::Compact`].
    pub compact: PseudoClassId,
    /// Pseudoclass for [`StructuredRowDensity::Comfortable`].
    pub comfortable: PseudoClassId,
}

impl StyleTokenSet for StructuredRowStyleTokens {
    type Resolved = StructuredRowTokens;

    fn resolve(vocabulary: &mut StyleVocabulary) -> Self::Resolved {
        StructuredRowTokens {
            type_tag: vocabulary.type_tag(TYPE_NAME),
            leading: vocabulary.class_id(LEADING_CLASS_NAME),
            content: vocabulary.class_id(CONTENT_CLASS_NAME),
            primary: vocabulary.class_id(PRIMARY_CLASS_NAME),
            secondary: vocabulary.class_id(SECONDARY_CLASS_NAME),
            metadata: vocabulary.class_id(METADATA_CLASS_NAME),
            status: vocabulary.class_id(STATUS_CLASS_NAME),
            trailing: vocabulary.class_id(TRAILING_CLASS_NAME),
            compact: vocabulary.pseudo_class_id(COMPACT_PSEUDO_NAME),
            comfortable: vocabulary.pseudo_class_id(COMFORTABLE_PSEUDO_NAME),
        }
    }
}

impl StructuredRowTokens {
    fn from_existing(vocabulary: &StyleVocabulary) -> Option<Self> {
        Some(Self {
            type_tag: vocabulary.type_tag_by_name(TYPE_NAME)?,
            leading: vocabulary.class_id_by_name(LEADING_CLASS_NAME)?,
            content: vocabulary.class_id_by_name(CONTENT_CLASS_NAME)?,
            primary: vocabulary.class_id_by_name(PRIMARY_CLASS_NAME)?,
            secondary: vocabulary.class_id_by_name(SECONDARY_CLASS_NAME)?,
            metadata: vocabulary.class_id_by_name(METADATA_CLASS_NAME)?,
            status: vocabulary.class_id_by_name(STATUS_CLASS_NAME)?,
            trailing: vocabulary.class_id_by_name(TRAILING_CLASS_NAME)?,
            compact: vocabulary.pseudo_class_id_by_name(COMPACT_PSEUDO_NAME)?,
            comfortable: vocabulary.pseudo_class_id_by_name(COMFORTABLE_PSEUDO_NAME)?,
        })
    }

    const fn class_for(self, region: StructuredRowRegion) -> ClassId {
        match region {
            StructuredRowRegion::Leading => self.leading,
            StructuredRowRegion::Primary => self.primary,
            StructuredRowRegion::Secondary => self.secondary,
            StructuredRowRegion::Metadata => self.metadata,
            StructuredRowRegion::Status => self.status,
            StructuredRowRegion::Trailing => self.trailing,
        }
    }

    const fn density_pseudo(self, density: StructuredRowDensity) -> PseudoClassId {
        match density {
            StructuredRowDensity::Compact => self.compact,
            StructuredRowDensity::Comfortable => self.comfortable,
        }
    }
}

/// Builder for a row with stable semantic content regions.
///
/// Author content with [`StructuredRowChildUiExt`] while the row is the current
/// [`ChildUi`] parent:
///
/// ```
/// use overstory::{Text, TextResources, Ui};
/// use overstory_controls::{
///     StructuredRow, StructuredRowChildUiExt, install_default_styles,
/// };
///
/// let mut ui = Ui::with_text_resources(&TextResources::empty());
/// install_default_styles(&mut ui);
/// let root = ui.root();
/// ui.children(root).with_child( StructuredRow::new(), |row| {
///     row.primary(|primary| {
///         primary.add(Text::new("Build documentation"));
///     });
///     row.metadata(|metadata| {
///         metadata.add(Text::new("2 min"));
///     });
/// });
/// ```
pub struct StructuredRow {
    density: StructuredRowDensity,
    element: ElementConfig,
}

impl core::fmt::Debug for StructuredRow {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("StructuredRow")
            .field("density", &self.density)
            .finish_non_exhaustive()
    }
}

impl StructuredRow {
    /// Creates a comfortably spaced structured row.
    #[must_use]
    pub fn new() -> Self {
        Self {
            density: StructuredRowDensity::Comfortable,
            element: ElementConfig::default(),
        }
    }

    /// Sets the row's spacing density.
    #[must_use]
    pub const fn density(mut self, density: StructuredRowDensity) -> Self {
        self.density = density;
        self
    }
}

impl Default for StructuredRow {
    fn default() -> Self {
        Self::new()
    }
}

impl AppendSpec for StructuredRow {
    fn append_to(self, ui: &mut Ui, parent: ElementId) -> ElementId {
        let tokens = ui.style_tokens::<StructuredRowStyleTokens>();
        let row = ui.append_widget(parent, Box::new(StructuredRowWidget { tokens }));
        ui.set_layout(
            row,
            Layout::row(self.density.root_gap())
                .fill_width()
                .align_center(),
        );
        self.element.apply_to(ui, row);
        ui.add_pseudo(row, tokens.density_pseudo(self.density));

        append_region(ui, row, tokens.leading, Layout::row(0.0).align_center());
        let content = append_region(
            ui,
            row,
            tokens.content,
            Layout::column(self.density.content_gap())
                .size(LayoutSize::new().min_width(LayoutDimension::Logical(0.0)))
                .flex_grow(1.0)
                .flex_shrink(1.0),
        );
        append_region(
            ui,
            content,
            tokens.primary,
            Layout::row(0.0).fill_width().align_center(),
        );
        append_region(
            ui,
            content,
            tokens.secondary,
            Layout::row(0.0).fill_width().align_center(),
        );
        append_region(ui, row, tokens.metadata, Layout::row(0.0).align_center());
        append_region(ui, row, tokens.status, Layout::row(0.0).align_center());
        append_region(ui, row, tokens.trailing, Layout::row(4.0).align_center());
        row
    }
}

impl ElementSpec for StructuredRow {
    fn element_config_mut(&mut self) -> &mut ElementConfig {
        &mut self.element
    }
}

fn append_region(ui: &mut Ui, parent: ElementId, class: ClassId, layout: Layout) -> ElementId {
    ui.append(parent, Panel::new().class(class).layout(layout))
}

#[derive(Debug)]
struct StructuredRowWidget {
    tokens: StructuredRowTokens,
}

impl Widget for StructuredRowWidget {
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

/// Returns the retained host for `region` inside `row`.
///
/// Returns `None` when the row is stale, has a different runtime type, or its
/// retained region structure is incomplete.
#[must_use]
pub fn structured_row_region(
    ui: &Ui,
    row: ElementId,
    region: StructuredRowRegion,
) -> Option<ElementId> {
    let tokens = StructuredRowTokens::from_existing(ui.style_vocabulary())?;
    let element = ui
        .get(row)
        .filter(|element| element.type_tag() == Some(tokens.type_tag))?;
    // Only the content column owns nested regions. User-authored
    // descendants can contain other rows with the same region classes.
    let owner = match region {
        StructuredRowRegion::Primary | StructuredRowRegion::Secondary => {
            ui.get(crate::child_with_class(ui, element, tokens.content)?)?
        }
        _ => element,
    };
    crate::child_with_class(ui, owner, tokens.class_for(region))
}

/// Scoped region-authoring methods for a [`StructuredRow`] parent.
pub trait StructuredRowChildUiExt {
    /// Authors content in the leading region.
    fn leading<R>(&mut self, f: impl FnOnce(&mut ChildUi<'_>) -> R) -> R;

    /// Authors content in the primary region.
    fn primary<R>(&mut self, f: impl FnOnce(&mut ChildUi<'_>) -> R) -> R;

    /// Authors content in the secondary region.
    fn secondary<R>(&mut self, f: impl FnOnce(&mut ChildUi<'_>) -> R) -> R;

    /// Authors content in the metadata region.
    fn metadata<R>(&mut self, f: impl FnOnce(&mut ChildUi<'_>) -> R) -> R;

    /// Authors content in the status region.
    fn status<R>(&mut self, f: impl FnOnce(&mut ChildUi<'_>) -> R) -> R;

    /// Authors content in the trailing-actions region.
    fn trailing<R>(&mut self, f: impl FnOnce(&mut ChildUi<'_>) -> R) -> R;
}

impl StructuredRowChildUiExt for ChildUi<'_> {
    fn leading<R>(&mut self, f: impl FnOnce(&mut ChildUi<'_>) -> R) -> R {
        self.with_structured_row_region(StructuredRowRegion::Leading, f)
    }

    fn primary<R>(&mut self, f: impl FnOnce(&mut ChildUi<'_>) -> R) -> R {
        self.with_structured_row_region(StructuredRowRegion::Primary, f)
    }

    fn secondary<R>(&mut self, f: impl FnOnce(&mut ChildUi<'_>) -> R) -> R {
        self.with_structured_row_region(StructuredRowRegion::Secondary, f)
    }

    fn metadata<R>(&mut self, f: impl FnOnce(&mut ChildUi<'_>) -> R) -> R {
        self.with_structured_row_region(StructuredRowRegion::Metadata, f)
    }

    fn status<R>(&mut self, f: impl FnOnce(&mut ChildUi<'_>) -> R) -> R {
        self.with_structured_row_region(StructuredRowRegion::Status, f)
    }

    fn trailing<R>(&mut self, f: impl FnOnce(&mut ChildUi<'_>) -> R) -> R {
        self.with_structured_row_region(StructuredRowRegion::Trailing, f)
    }
}

trait StructuredRowChildUiPrivateExt {
    fn with_structured_row_region<R>(
        &mut self,
        region: StructuredRowRegion,
        f: impl FnOnce(&mut ChildUi<'_>) -> R,
    ) -> R;
}

impl StructuredRowChildUiPrivateExt for ChildUi<'_> {
    fn with_structured_row_region<R>(
        &mut self,
        region: StructuredRowRegion,
        f: impl FnOnce(&mut ChildUi<'_>) -> R,
    ) -> R {
        let row = self.parent();
        let host = structured_row_region(self.ui(), row, region)
            .expect("StructuredRowChildUiExt requires a StructuredRow parent");
        f(&mut self.ui_mut().children(host))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use overstory::accesskit::{Node, TreeUpdate};
    use overstory::{Text, TextResources};

    #[test]
    fn scoped_authoring_puts_content_in_stable_semantic_regions() {
        let mut ui = test_ui();
        let root = ui.root();
        let row = ui.children(root).with_child(StructuredRow::new(), |row| {
            row.leading(|leading| {
                leading.add(Text::new("leading"));
            });
            row.primary(|primary| {
                primary.add(Text::new("primary"));
            });
            row.secondary(|secondary| {
                secondary.add(Text::new("secondary"));
            });
            row.metadata(|metadata| {
                metadata.add(Text::new("metadata"));
            });
            row.status(|status| {
                status.add(Text::new("status"));
            });
            row.trailing(|trailing| {
                trailing.add(Text::new("trailing"));
            });
            row.parent()
        });

        for region in [
            StructuredRowRegion::Leading,
            StructuredRowRegion::Primary,
            StructuredRowRegion::Secondary,
            StructuredRowRegion::Metadata,
            StructuredRowRegion::Status,
            StructuredRowRegion::Trailing,
        ] {
            let host = structured_row_region(&ui, row, region)
                .expect("every structured region should be retained");
            assert_eq!(
                ui.get(host)
                    .expect("region host should exist")
                    .children()
                    .len(),
                1,
            );
        }
    }

    #[test]
    fn nested_row_does_not_capture_outer_regions() {
        let mut ui = test_ui();
        let row = ui.append(ui.root(), StructuredRow::new());
        let region = |ui: &Ui, part| structured_row_region(ui, row, part).unwrap();
        let primary = region(&ui, StructuredRowRegion::Primary);
        let trailing = region(&ui, StructuredRowRegion::Trailing);
        ui.append(
            region(&ui, StructuredRowRegion::Leading),
            StructuredRow::new(),
        );

        assert_eq!(region(&ui, StructuredRowRegion::Primary), primary);
        assert_eq!(region(&ui, StructuredRowRegion::Trailing), trailing);
    }

    #[test]
    fn density_is_explicit_style_state() {
        let mut ui = test_ui();
        let root = ui.root();
        let compact = ui.append(
            root,
            StructuredRow::new().density(StructuredRowDensity::Compact),
        );
        let comfortable = ui.append(root, StructuredRow::new());
        let tokens = ui.style_tokens::<StructuredRowStyleTokens>();

        assert!(
            ui.get(compact)
                .expect("compact row should exist")
                .pseudos()
                .contains(&tokens.compact),
        );
        assert!(
            ui.get(comfortable)
                .expect("comfortable row should exist")
                .pseudos()
                .contains(&tokens.comfortable),
        );
    }

    #[test]
    fn accessibility_keeps_row_content_and_trailing_actions_separate() {
        let mut ui = test_ui();
        let root = ui.root();
        ui.children(root).with_child(StructuredRow::new(), |row| {
            row.primary(|primary| {
                primary.add(Text::new("Build release artifacts"));
            });
            row.trailing(|trailing| {
                trailing.add(overstory::Button::new("Details"));
            });
        });

        let update = ui.accesskit_tree_update();
        assert!(node_with_role(&update, Role::GenericContainer).is_some());
        assert!(node_with_role(&update, Role::Button).is_some());
        assert!(
            update
                .nodes
                .iter()
                .any(|(_, node)| node.value() == Some("Build release artifacts")),
        );
    }

    fn node_with_role(update: &TreeUpdate, role: Role) -> Option<&Node> {
        update
            .nodes
            .iter()
            .find(|(_, node)| node.role() == role)
            .map(|(_, node)| node)
    }

    fn test_ui() -> Ui {
        Ui::with_text_resources(&TextResources::empty())
    }
}
