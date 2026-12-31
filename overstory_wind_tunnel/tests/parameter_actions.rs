// Copyright 2026 the Overstory Authors
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Apply slider edits to application state after host dispatch.

use overstory::accesskit::{Action, ActionData, ActionRequest, Role, TreeId};
use overstory::controls::edit::{EditPhase, ValueEdit};
use overstory::controls::slider::set_slider_value;
use overstory::{RangeSpecExt, Size, Slider, Ui};
use overstory_host::UiHost;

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
    let observed = ui.local_state((Vec::new(), 0., Vec::new()));
    let mut patch = Patch::default();
    let mut phases = Vec::new();
    let edits = ui.action_handler(move |ui, edit: ValueEdit<f64>, _| {
        phases.push(edit.phase);
        patch.apply(edit);
        observed.set(ui, (phases.clone(), patch.gain, patch.undo.clone()));
    });
    let slider = ui.append(
        ui.root(),
        Slider::new()
            .range(0., 100.)
            .value(0.)
            .on_edit(move |ui, edit| edits.send(ui, edit)),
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
    let snapshot = observed.get(host.ui()).unwrap();
    assert_eq!(snapshot.0, [EditPhase::Began, EditPhase::Committed]);
    assert_eq!(snapshot.1, 80., "the application received the edit");
    assert_eq!(snapshot.2, [0.], "the edit contributed one undo entry");
    assert!(set_slider_value(host.ui_mut(), slider, 30.));
    let ui = host.ui();
    assert_eq!(ui.resolved_value(slider, ui.properties().value), Some(30.));
    assert_eq!(
        observed.get(ui),
        Some(snapshot),
        "automation should not submit another user edit"
    );
}
