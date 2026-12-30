// Copyright 2026 the Overstory Authors
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Apply slider edits to application state after host dispatch.

use overstory::accesskit::{Action, ActionData, ActionRequest, Role, TreeId};
use overstory::controls::edit::{EditPhase, ValueEdit};
use overstory::controls::slider::set_slider_value;
use overstory::{RangeSpecExt, Size, Slider, Ui};
use overstory_host::UiHost;
use std::sync::mpsc;

// Only the application owns the patch and undo history.
#[derive(Default)]
struct Patch {
    gain: f64,
    undo: Vec<f64>,
}

impl Patch {
    fn apply(&mut self, edit: ValueEdit<f64>) {
        match edit.phase {
            EditPhase::Began | EditPhase::Superseded => {}
            EditPhase::Preview | EditPhase::Cancelled => self.gain = edit.value,
            EditPhase::Committed => {
                self.gain = edit.value;
                if edit.initial_value != edit.value {
                    self.undo.push(edit.initial_value);
                }
            }
        }
    }
}

#[test]
fn a_user_edit_records_undo_and_automation_does_not_echo() {
    let mut ui = Ui::new();
    let (send, edits) = mpsc::channel();
    let slider = ui.append(
        ui.root(),
        Slider::new()
            .range(0., 100.)
            .value(0.)
            .on_edit(move |_, e| {
                send.send(e).unwrap();
            }),
    );
    ui.compute_layout(Size::new(400., 100.));
    let mut host = UiHost::new(ui);
    let tree = host.accesskit_tree_update(1.);
    let target_node = tree
        .nodes
        .iter()
        .find(|(_, node)| node.role() == Role::Slider)
        .unwrap()
        .0;
    let mut patch = Patch::default();
    let result = host.handle_accesskit_action(&ActionRequest {
        action: Action::SetValue,
        target_tree: TreeId::ROOT,
        target_node,
        data: Some(ActionData::NumericValue(80.)),
    });
    assert!(
        result.handled,
        "the host should deliver the edit to the slider"
    );
    assert!(
        patch.undo.is_empty(),
        "callbacks do not mutate the application model"
    );

    let mut phases = Vec::new();
    for edit in edits.try_iter() {
        phases.push(edit.phase);
        patch.apply(edit);
    }
    assert_eq!(phases, [EditPhase::Began, EditPhase::Committed]);
    assert_eq!(patch.gain, 80., "the application received the edit");
    patch.gain = 30.;
    assert!(
        set_slider_value(host.ui_mut(), slider, patch.gain),
        "automation should update the control"
    );
    let ui = host.ui();
    assert_eq!(
        ui.resolved_value(slider, ui.properties().value),
        Some(patch.gain),
        "the retained control should reflect automation"
    );
    assert_eq!(
        edits.try_recv(),
        Err(mpsc::TryRecvError::Empty),
        "automation should not submit another user edit"
    );
    assert_eq!(patch.undo, [0.], "only the user edit contributes to undo");
}
