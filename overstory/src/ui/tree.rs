// Copyright 2026 the Overstory Authors
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Element tree mutation, template expansion, and element/runtime mirroring.

use alloc::boxed::Box;
use alloc::vec::Vec;

use understory_box_tree::NodeFlags;
use understory_style::PartTag;

use crate::binding::{BindingOwner, LocalState};
use crate::channels::{COMPOSE, LAYOUT};
use crate::element::ElementId;
use crate::inspection::WidgetInput;
use crate::template::{
    ControlTemplate, TemplateContext, TemplateExpansionReport, TemplateInstance, TemplateItemKey,
    TemplateSlot,
};
use crate::view::View;
use crate::widget::{AppendSpec, ContentSlotSpec, Widget};

use super::{Ui, collect_preorder};

struct PreservedSlotChildren {
    slot: TemplateSlot,
    key: Option<TemplateItemKey>,
    children: Vec<ElementId>,
}

/// A builder scoped to one parent in a retained [`Ui`].
///
/// Start with [`Ui::children`]. Use [`Self::add`] for a single control,
/// [`Self::with_child`] to nest a group, [`Self::content`] for a content
/// control and [`Self::view`] for a reusable section.
#[derive(Debug)]
pub struct ChildUi<'a> {
    ui: &'a mut Ui,
    parent: ElementId,
}

impl ChildUi<'_> {
    /// Returns the element new children are appended under.
    #[must_use]
    pub const fn parent(&self) -> ElementId {
        self.parent
    }

    /// Returns a shared reference to the underlying [`Ui`].
    #[must_use]
    pub fn ui(&self) -> &Ui {
        self.ui
    }

    /// Returns a mutable reference to the underlying [`Ui`].
    pub fn ui_mut(&mut self) -> &mut Ui {
        self.ui
    }

    /// Creates a local state value owned by this builder's underlying [`Ui`].
    ///
    /// "Local" means local to the retained UI tree, not to this builder
    /// closure. This forwards to [`Ui::local_state`] so view builders can
    /// create bindable local values without escaping from the scoped authoring
    /// API.
    pub fn local_state<T>(&mut self, initial: T) -> LocalState<T>
    where
        T: Clone + PartialEq + 'static,
    {
        self.ui.local_state(initial)
    }

    /// Adds `spec` under this builder's parent.
    pub fn add<S>(&mut self, spec: S) -> ElementId
    where
        S: AppendSpec,
    {
        self.ui.append(self.parent, spec)
    }

    /// Adds a control and returns the result of building its children.
    ///
    /// To keep the inserted control's ID, return [`Self::parent`] from
    /// the closure, optionally alongside handles to its children.
    ///
    /// ```
    /// use overstory::prelude::*;
    ///
    /// let mut ui = Ui::new();
    /// let (row, label) = ui.children(ui.root()).with_child(Panel::row(4.0), |row| {
    ///     (row.parent(), row.add(Text::new("Ready")))
    /// });
    /// assert_eq!(ui.get(label).unwrap().parent(), Some(row));
    /// ```
    pub fn with_child<S, R>(&mut self, spec: S, f: impl FnOnce(&mut ChildUi<'_>) -> R) -> R
    where
        S: AppendSpec,
    {
        let child = self.add(spec);
        f(&mut self.ui.children(child))
    }

    /// Adds a content control, scopes `f` to its declared content slot, and
    /// returns the owner id with the optional closure result.
    ///
    /// The result is `None` when a custom template omits the declared content
    /// slot. The owner is still inserted and the closure is skipped.
    /// Use [`Ui::slot`] to look up other named slots.
    pub fn content<S, R>(
        &mut self,
        spec: S,
        f: impl FnOnce(&mut ChildUi<'_>) -> R,
    ) -> (ElementId, Option<R>)
    where
        S: ContentSlotSpec,
    {
        let child = self.add(spec);
        let result = self
            .ui
            .slot(child, S::CONTENT_SLOT)
            .map(|host| f(&mut self.ui.children(host)));
        (child, result)
    }

    /// Builds `view` under this builder's parent.
    ///
    /// Views are reusable authoring units, not runtime widgets. They receive
    /// the same scoped builder and append ordinary controls into the retained
    /// tree.
    pub fn view<V>(&mut self, view: V) -> V::Output
    where
        V: View,
    {
        view.build(self)
    }
}

impl Ui {
    /// Reads direct children in document order. During arrangement or child
    /// realization, changes to this list wake the current widget phase.
    /// Returns `None` for a stale element.
    #[must_use]
    pub fn child_ids(&self, id: ElementId) -> Option<&[ElementId]> {
        let element = self.get(id)?;
        if let Some(reader) = self.active_layout_reader() {
            self.widget_reads.record(reader, id, WidgetInput::Children);
        }
        Some(element.children())
    }

    /// Reads the direct parent and tracks reparenting during arrangement
    /// or child realization. Returns `None` for the root or a stale element.
    #[must_use]
    pub fn parent_id(&self, id: ElementId) -> Option<ElementId> {
        let element = self.get(id)?;
        if let Some(reader) = self.active_layout_reader() {
            self.widget_reads.record(reader, id, WidgetInput::Parent);
        }
        element.parent()
    }

    /// Returns the retained template expansion for `owner`, if it has one.
    #[must_use]
    pub fn template_instance(&self, owner: ElementId) -> Option<&TemplateInstance> {
        self.templates.get(owner)
    }

    /// Returns the control contract report for `owner`'s expanded template.
    ///
    /// Non-templated elements, stale ids, and widgets with empty template
    /// contracts return `None`. The report combines the widget-declared
    /// contract, the retained template instance, and expansion diagnostics.
    #[must_use]
    pub fn template_expansion_report(&self, owner: ElementId) -> Option<TemplateExpansionReport> {
        let contract = self.get(owner)?.widget()?.template_contract();
        if contract.is_empty() {
            return None;
        }
        Some(contract.validate_expansion(self.template_instance(owner)))
    }

    /// Returns the first template part registered for `owner + tag`.
    #[must_use]
    pub fn part(&self, owner: ElementId, tag: PartTag) -> Option<ElementId> {
        self.templates.part(owner, tag)
    }

    /// Returns the first template part registered for `owner + slot`.
    ///
    /// Pass that ID to [`Self::children`] to populate a named slot. A stale
    /// owner or a template without that slot returns `None`.
    #[must_use]
    pub fn slot(&self, owner: ElementId, slot: TemplateSlot) -> Option<ElementId> {
        self.templates.slot(owner, slot)
    }

    /// Returns all template parts registered for `owner + tag`.
    pub fn parts(&self, owner: ElementId, tag: PartTag) -> impl Iterator<Item = ElementId> + '_ {
        self.templates.parts(owner, tag)
    }

    /// Returns all template parts registered for `owner + slot`.
    pub fn slots(
        &self,
        owner: ElementId,
        slot: TemplateSlot,
    ) -> impl Iterator<Item = ElementId> + '_ {
        self.templates.slots(owner, slot)
    }

    /// Inserts a single control under an existing parent.
    ///
    /// Use [`Self::children`] to build several controls or a nested group.
    pub fn append<S: AppendSpec>(&mut self, parent: ElementId, spec: S) -> ElementId {
        spec.append_to(self, parent)
    }

    /// Returns a builder for adding controls under an existing parent.
    ///
    /// ```
    /// use overstory::prelude::*;
    ///
    /// let mut ui = Ui::new();
    /// let mut root = ui.children(ui.root());
    /// root.add(Text::new("Settings"));
    /// root.with_child(Panel::row(8.0), |row| {
    ///     row.add(ToggleSwitch::new());
    ///     row.add(Text::new("Notifications"));
    /// });
    /// ```
    ///
    /// # Panics
    ///
    /// Panics if `parent` is stale. Use [`Self::get`] to check a stored ID.
    #[must_use]
    #[track_caller]
    pub fn children(&mut self, parent: ElementId) -> ChildUi<'_> {
        assert!(
            self.get(parent).is_some(),
            "children: stale parent {parent:?}"
        );
        ChildUi { ui: self, parent }
    }

    /// Inserts a custom widget and expands its resolved template.
    ///
    /// Use this when implementing [`AppendSpec`]. For an existing spec, use
    /// [`Self::append`] or [`ChildUi::add`].
    pub fn append_widget(&mut self, parent: ElementId, widget: Box<dyn Widget>) -> ElementId {
        self.insert_child_inner(parent, None, None, Some(widget), true)
    }

    pub(crate) fn append_widget_deferred_template(
        &mut self,
        parent: ElementId,
        widget: Box<dyn Widget>,
    ) -> ElementId {
        self.insert_child_inner(parent, None, None, Some(widget), false)
    }

    /// Inserts an anonymous container child. Used by tests + the
    /// occasional template that needs a no-widget slot; app code
    /// should prefer [`append(parent, Panel::new())`](Self::append).
    #[cfg(test)]
    pub(crate) fn insert_child(&mut self, parent: ElementId) -> ElementId {
        self.insert_child_inner(parent, None, None, None, true)
    }

    pub(crate) fn insert_template_child(
        &mut self,
        owner: ElementId,
        parent: ElementId,
        part_tag: Option<PartTag>,
        widget: Option<Box<dyn Widget>>,
    ) -> ElementId {
        assert!(
            self.get(owner).is_some(),
            "insert_template_child: owner id is stale"
        );
        self.insert_child_inner(parent, Some(owner), part_tag, widget, true)
    }

    fn insert_child_inner(
        &mut self,
        parent: ElementId,
        templated_parent: Option<ElementId>,
        part_tag: Option<PartTag>,
        widget: Option<Box<dyn Widget>>,
        expand_template: bool,
    ) -> ElementId {
        assert!(
            self.get(parent).is_some(),
            "insert_child: parent id is stale"
        );
        let child = self
            .elements
            .insert_child(parent, templated_parent, part_tag, widget);
        let previous_sibling = self
            .get(parent)
            .and_then(|element| element.children().iter().rev().nth(1).copied());
        self.mirror_allocated_element(child, Some(parent));
        self.style_one_for_insert(child);
        if self.initialize_enabled_projection(child) {
            self.style_one_for_insert(child);
        }
        // LAYOUT cascades to GEOMETRY, PAINT, and COMPOSE via the tracker's
        // channel cascade. `style_one`'s diff path only marks
        // channels on state transitions — first-time styling skips
        // the diff, so without this explicit mark a cascade-supplied
        // `Layout` would sit in the cascade but never reach the layout engine.
        self.invalidation.mark(child, LAYOUT);
        self.invalidation.mark(parent, COMPOSE);
        self.wake_readers(parent, WidgetInput::Children);
        if expand_template {
            self.expand_resolved_template(child);
        }
        self.record_element_tree_upsert(parent);
        if let Some(previous_sibling) = previous_sibling {
            self.record_element_tree_upsert(previous_sibling);
        }
        self.record_element_tree_upsert(child);
        child
    }

    /// Expands the currently resolved control template under `owner`, if any.
    ///
    /// The template may come from the `ControlTemplate` property via local
    /// value, style, or theme default. During the migration to fully
    /// property-driven templates, widgets can still provide a fallback default
    /// template when no property value resolves.
    pub(crate) fn expand_resolved_template(&mut self, owner: ElementId) {
        let Some(template) = self.resolved_control_template(owner) else {
            return;
        };
        self.expand_template(owner, template);
        self.with_widget_mut(owner, |widget, ui| widget.template_expanded(owner, ui));
    }

    pub(crate) fn retemplate_if_needed(&mut self, owner: ElementId) {
        let current_template_id = self.templates.get(owner).map(TemplateInstance::template_id);
        let template = self.resolved_control_template(owner);

        match (current_template_id, template) {
            (None, None) => {}
            (None, Some(template)) => {
                self.expand_template(owner, template);
                self.with_widget_mut(owner, |widget, ui| widget.template_expanded(owner, ui));
            }
            (Some(_), None) => {
                if self.get(owner).is_some_and(|element| {
                    element.has_widget_identity() && element.widget().is_none()
                }) {
                    return;
                }
                self.remove_template_instance(owner);
            }
            (Some(current_template_id), Some(template)) => {
                if current_template_id != template.id() {
                    self.replace_template(owner, template);
                }
            }
        }
    }

    fn resolved_control_template(&self, owner: ElementId) -> Option<ControlTemplate> {
        let element = self.get(owner)?;
        self.resolve_value_for(element, self.properties.control_template)
    }

    fn expand_template(&mut self, owner: ElementId, template: ControlTemplate) {
        let template_id = template.id();
        let mut cx = TemplateContext::new(self, owner, template_id);
        template.instantiate(&mut cx);
        let instance = cx.finish();
        self.templates.insert(owner, instance);
    }

    fn replace_template(&mut self, owner: ElementId, template: ControlTemplate) {
        let preserved = self.detach_authored_slot_children(owner);
        self.remove_template_instance(owner);
        self.expand_template(owner, template);
        self.reattach_authored_slot_children(owner, preserved);
        self.with_widget_mut(owner, |widget, ui| widget.template_expanded(owner, ui));
    }

    fn remove_template_instance(&mut self, owner: ElementId) {
        let roots = self.template_root_children(owner);
        for root in roots {
            self.remove(root);
        }
        self.templates.remove_instance(owner);
    }

    fn template_root_children(&self, owner: ElementId) -> Vec<ElementId> {
        self.get(owner)
            .map(|element| {
                element
                    .children()
                    .iter()
                    .copied()
                    .filter(|child| {
                        self.get(*child)
                            .is_some_and(|child| child.templated_parent() == Some(owner))
                    })
                    .collect()
            })
            .unwrap_or_default()
    }

    // Slot teardown removes whole subtrees in the backing trees. Detach
    // authored content from all of them before retiring the generated parts.
    fn reparent_slot_child(&mut self, child: ElementId, parent: Option<ElementId>) {
        let previous = if let Some(parent) = parent {
            self.elements.move_child(child, parent)
        } else {
            self.elements.detach_from_parent(child)
        };
        if let Some(old) = previous {
            self.wake_readers(old, WidgetInput::Children);
        }
        if previous != parent {
            if let Some(new) = parent {
                self.wake_readers(new, WidgetInput::Children);
            }
            self.wake_readers(child, WidgetInput::Parent);
        }
        self.layout.reparent(child, parent);
        self.geometry.reparent(child, parent);
        self.composition.reparent(child, parent);
    }

    fn detach_authored_slot_children(&mut self, owner: ElementId) -> Vec<PreservedSlotChildren> {
        let parts = self
            .templates
            .get(owner)
            .map(|instance| instance.part_records().to_vec())
            .unwrap_or_default();
        let mut preserved = Vec::new();
        for part in parts {
            let Some(slot) = part.slot() else {
                continue;
            };
            let children = self
                .get(part.element())
                .map(|slot_element| {
                    slot_element
                        .children()
                        .iter()
                        .copied()
                        .filter(|child| {
                            self.get(*child)
                                .is_some_and(|child| child.templated_parent() != Some(owner))
                        })
                        .collect::<Vec<_>>()
                })
                .unwrap_or_default();
            for child in &children {
                self.reparent_slot_child(*child, None);
            }
            if !children.is_empty() {
                preserved.push(PreservedSlotChildren {
                    slot,
                    key: part.key(),
                    children,
                });
            }
        }
        preserved
    }

    fn reattach_authored_slot_children(
        &mut self,
        owner: ElementId,
        preserved: Vec<PreservedSlotChildren>,
    ) {
        for preserved in preserved {
            let target = self.templates.get(owner).and_then(|instance| {
                preserved
                    .key
                    .and_then(|key| instance.keyed_slot(preserved.slot, key))
                    .or_else(|| instance.slot(preserved.slot))
            });
            let target = target.unwrap_or(owner);
            for child in preserved.children {
                if self.get(child).is_none() {
                    continue;
                }
                self.reparent_slot_child(child, Some(target));
                // The new ancestors can change selectors, inheritance and
                // interaction eligibility anywhere below the slot.
                self.restyle_subtree(child);
                self.reconcile_enabled_subtree(child);
                for id in collect_preorder(self, child) {
                    self.invalidation.mark(id, LAYOUT);
                }
                self.invalidation.mark(target, LAYOUT);
                self.record_element_tree_upsert(child);
            }
            self.record_element_tree_upsert(target);
        }
    }

    /// Removes `id` and all of its descendants from the tree.
    ///
    /// # Panics
    ///
    /// Panics if `id` is the root or stale.
    pub fn remove(&mut self, id: ElementId) {
        assert!(id != self.root(), "remove: cannot remove the tree root");
        assert!(self.get(id).is_some(), "remove: id is stale");

        // Overlay ownership gets first refusal while its target, popup, and
        // responder paths are all live. In particular, a directly removed
        // popup must restore or repair focus before generic subtree retirement
        // observes an otherwise misleading transient `None`.
        self.remove_overlay_state_for(id);
        if self.get(id).is_none() {
            return;
        }

        // Retire focus and pointer state while responder ancestry and widget
        // behavior are still available. Focus callbacks may themselves remove
        // this subtree, so all structural reads below must follow this phase.
        self.begin_interaction_subtree_exit(id);
        if self.get(id).is_none() {
            self.end_interaction_subtree_exit(id);
            return;
        }

        let parent = self.get(id).and_then(crate::element::Element::parent);
        let previous_sibling = parent.and_then(|parent| {
            self.get(parent)
                .and_then(|parent| parent.children().iter().position(|child| *child == id))
                .and_then(|index| index.checked_sub(1))
                .and_then(|index| {
                    self.get(parent)
                        .and_then(|parent| parent.children().get(index))
                })
                .copied()
        });
        let removed = collect_preorder(self, id)
            .into_iter()
            .filter_map(|id| self.get(id).map(|element| (id, element.parent())))
            .collect::<Vec<_>>();

        if let Some(parent) = self.elements.detach_from_parent(id) {
            // Removing an in-flow child changes the parent's intrinsic size
            // and may change container-owned child policy. Marking only
            // composition left retained layout stale until some unrelated
            // property happened to request a later layout pass.
            self.invalidation.mark(parent, LAYOUT);
            self.wake_readers(parent, WidgetInput::Children);
        }
        self.remove_subtree(id);
        for (id, parent) in removed {
            self.record_element_tree_removal(id, parent);
        }
        if let Some(parent) = parent {
            self.record_element_tree_upsert(parent);
        }
        if let Some(previous_sibling) = previous_sibling {
            self.record_element_tree_upsert(previous_sibling);
        }
        self.end_interaction_subtree_exit(id);
    }

    fn remove_subtree(&mut self, id: ElementId) {
        self.remove_overlay_state_for(id);
        let children: Vec<ElementId> = self
            .get(id)
            .map(|e| e.children().to_vec())
            .unwrap_or_default();
        for child in children {
            self.remove_subtree(child);
        }
        self.context_menus.remove(id);
        let _ = self.elements.remove_slot(id);
        self.style.remove(id);
        self.invalidation.remove_key(id);
        for reader in self.widget_reads.remove(id) {
            self.mark_channels(reader.element, reader.phase.channel().into_set());
        }
        self.binding_graph().clear_owner(BindingOwner::element(id));
        self.templates.remove_element(id);
        self.events.remove_target(id);
        self.timeline.remove_element(id, self.now());
        self.timers.remove_target(id);
        self.scrolling.remove_target(id);
        self.focus.remove_target(id);
        self.layout.remove_element(id);
        self.geometry.remove_element(id);
        self.composition.remove_element(id);
    }

    pub(in crate::ui) fn template_owner_for_presented_descendant(
        &self,
        descendant: ElementId,
    ) -> Option<ElementId> {
        let mut current = self
            .get(descendant)
            .and_then(crate::element::Element::parent);
        while let Some(id) = current {
            let element = self.get(id)?;
            if let Some(owner) = element.templated_parent()
                && element
                    .widget()
                    .is_some_and(|widget| widget.routes_descendants_to_template_owner(element))
            {
                return Some(owner);
            }
            current = element.parent();
        }
        None
    }

    pub(in crate::ui) fn is_descendant_or_self(
        &self,
        descendant: ElementId,
        ancestor: ElementId,
    ) -> bool {
        let mut current = Some(descendant);
        while let Some(id) = current {
            if id == ancestor {
                return true;
            }
            current = self.get(id).and_then(|element| element.parent());
        }
        false
    }

    pub(in crate::ui) fn mirror_allocated_element(
        &mut self,
        id: ElementId,
        parent: Option<ElementId>,
    ) {
        self.layout.insert_element(id, parent);
        let node = self.geometry.insert_element(id, parent);
        if let Some(element) = self.get(id)
            && let Some(widget) = element.widget()
            && !widget.is_hit_test_visible(element)
        {
            let mut flags = self.geometry.flags(node).unwrap_or_default();
            flags.remove(NodeFlags::PICKABLE);
            self.geometry.set_flags(node, flags);
        }
        let policy = self
            .get(id)
            .and_then(|element| element.widget())
            .map_or_else(Default::default, |widget| widget.composition_policy());
        self.composition.insert_element(id, parent, policy);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::channels::ARRANGE_WIDGET;
    use crate::inspection::WidgetInput::{Children, Parent};
    use crate::inspection::WidgetPhase::Arrange;

    #[test]
    fn moving_slot_content_wakes_both_containers_and_parent_readers() {
        #[derive(Debug)]
        struct Observer(ElementId, WidgetInput);
        impl Widget for Observer {
            fn arrange(&mut self, ctx: &mut crate::ArrangeContext<'_>) -> crate::ArrangeResult {
                match self.1 {
                    Parent => {
                        let _ = ctx.ui().parent_id(self.0);
                    }
                    Children => {
                        let _ = ctx.ui().child_ids(self.0);
                    }
                    _ => unreachable!(),
                }
                crate::ArrangeResult::UNCHANGED
            }
        }
        let mut ui = Ui::new();
        let root = ui.root();
        let old = ui.append(root, crate::Panel::new());
        let new = ui.append(root, crate::Panel::new());
        let child = ui.append(old, crate::Panel::new());
        let observers = [
            (old, Children),
            (new, Children),
            (child, Parent),
            (old, Parent),
        ]
        .map(|(source, input)| ui.append_widget(root, Box::new(Observer(source, input))));
        ui.compute_layout(kurbo::Size::new(240., 80.));
        assert_eq!(ui.input_readers(child, Parent), [(observers[2], Arrange)]);
        ui.reparent_slot_child(child, Some(new));
        assert_eq!(ui.parent_id(child), Some(new));
        for (index, observer) in observers.into_iter().enumerate() {
            assert_eq!(
                ui.invalidation().is_invalidated(observer, ARRANGE_WIDGET),
                index < 3
            );
        }
    }
}
