// Copyright 2026 the Overstory Authors
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Same-process devtools session state.

use core::cell::RefCell;

#[cfg(feature = "live-inspection")]
use crate::{
    InspectionError, InspectionErrorCode, InspectionStreamId, LiveInspectionResponse,
    LiveInspectionStreamItem,
};
#[cfg(feature = "live-inspection")]
use alloc::boxed::Box;
use alloc::rc::Rc;
#[cfg(any(feature = "live-inspection", feature = "footfall-snapshot"))]
use alloc::vec::Vec;
#[cfg(feature = "footfall-snapshot")]
use footfall_session::{AssembleError, OwnedSessionEnvelope, OwnedSnapshot};
#[cfg(feature = "live-inspection")]
use overstory::inspection::UiInspectionChanges;
use overstory::{ElementId, controls::outline::OutlineNodeKey};

#[cfg(feature = "live-inspection")]
use crate::InspectionRevisionMismatch;
use crate::{DevtoolsSnapshot, DevtoolsTarget};
#[cfg(feature = "live-inspection")]
use crate::{
    InspectionDelta, InspectionDispatch, InspectionElementDetails, InspectionRequest,
    InspectionResponse, InspectionStreamItem, InspectionSubscription, InspectionSubscriptionKind,
    InspectionSubsystem, InspectionSummaries, InspectionUpdateReason, LiveInspectionRequest,
    selected_element_property_grid,
};

/// Same-process devtools session state.
///
/// This type owns Overstory-specific snapshot and selection state; it
/// explicitly does not own host event loops, rendering, network transport, or
/// Footfall's generic telemetry vocabulary.
#[derive(Clone, Debug)]
pub struct DevtoolsSession {
    snapshot: DevtoolsSnapshot,
    selected_element: Option<ElementId>,
    #[cfg(feature = "live-inspection")]
    next_inspection_stream_id: u64,
    #[cfg(feature = "live-inspection")]
    inspection_streams: Vec<InspectionStreamState>,
    #[cfg(feature = "footfall-snapshot")]
    footfall: Option<OwnedSnapshot>,
}

impl DevtoolsSession {
    /// Creates a session for `snapshot` with no explicit selected element.
    #[must_use]
    pub fn new(snapshot: DevtoolsSnapshot) -> Self {
        Self {
            snapshot,
            selected_element: None,
            #[cfg(feature = "live-inspection")]
            next_inspection_stream_id: 1,
            #[cfg(feature = "live-inspection")]
            inspection_streams: Vec::new(),
            #[cfg(feature = "footfall-snapshot")]
            footfall: None,
        }
    }

    /// Captures a snapshot from `target` and starts a session around it.
    #[must_use]
    pub fn capture(target: &impl DevtoolsTarget) -> Self {
        Self::new(DevtoolsSnapshot::capture(target))
    }

    /// Returns a copy of this session with `selected` as the selected element.
    #[must_use]
    pub fn with_selected_element(mut self, selected: Option<ElementId>) -> Self {
        self.set_selected_element(selected);
        self
    }

    /// Returns the currently attached inspection snapshot.
    #[must_use]
    pub const fn snapshot(&self) -> &DevtoolsSnapshot {
        &self.snapshot
    }

    /// Returns the currently selected element, if one is selected.
    #[must_use]
    pub const fn selected_element(&self) -> Option<ElementId> {
        self.selected_element
    }

    /// Returns the outline key for the currently selected element, if one is selected.
    #[must_use]
    pub fn selected_outline_key(&self) -> Option<OutlineNodeKey> {
        self.selected_element
            .and_then(|id| self.snapshot.outline_key_for_element(id))
    }

    /// Replaces the current selected element.
    ///
    /// Stale element ids are normalized to `None` because a session selection
    /// must be meaningful against its current snapshot.
    pub fn set_selected_element(&mut self, selected: Option<ElementId>) -> Option<DevtoolsEvent> {
        let selected = selected.filter(|id| self.snapshot.element(*id).is_some());
        if self.selected_element == selected {
            return None;
        }
        self.selected_element = selected;
        Some(DevtoolsEvent::SelectionChanged { selected })
    }

    /// Selects the element represented by `key`.
    pub fn select_outline_key(&mut self, key: Option<OutlineNodeKey>) -> Option<DevtoolsEvent> {
        let selected = key.and_then(|key| self.snapshot.element_for_outline_key(key));
        self.set_selected_element(selected)
    }

    /// Replaces the current inspection snapshot.
    ///
    /// If the selected element is not present in the new snapshot, selection is
    /// cleared.
    pub fn replace_snapshot(&mut self, snapshot: DevtoolsSnapshot) -> DevtoolsEvent {
        #[cfg(feature = "live-inspection")]
        {
            let previous_tree = self.snapshot.inspection_element_tree();
            let current_tree = snapshot.inspection_element_tree();
            let tree_patch = previous_tree.patch_to(&current_tree);
            self.snapshot = snapshot;
            self.normalize_selected_element();
            DevtoolsEvent::ElementTreePatched {
                selected: self.selected_element,
                tree_patch,
            }
        }
        #[cfg(not(feature = "live-inspection"))]
        {
            self.snapshot = snapshot;
            self.normalize_selected_element();
            DevtoolsEvent::SnapshotReplaced {
                selected: self.selected_element,
            }
        }
    }

    /// Applies target-authored inspection changes to the retained snapshot.
    ///
    /// This is the incremental live-update path. It keeps the session snapshot
    /// current without forcing a full target recapture, then emits the same
    /// keyed tree-patch event that snapshot replacement uses for mirrors and
    /// remote transports.
    #[cfg(feature = "live-inspection")]
    pub fn apply_inspection_changes(
        &mut self,
        changes: UiInspectionChanges,
    ) -> Result<Option<DevtoolsEvent>, InspectionRevisionMismatch> {
        if changes.is_empty() {
            return Ok(None);
        }

        let tree_topology_changed =
            !changes.tree.removed.is_empty() || !changes.tree.upserted.is_empty();
        let overlays_changed = changes
            .overlays
            .as_ref()
            .is_some_and(|overlays| overlays != &self.snapshot.inspection().overlays);
        let previous_tree = tree_topology_changed.then(|| self.snapshot.inspection_element_tree());
        self.snapshot.apply_inspection_changes(changes)?;
        self.normalize_selected_element();
        let Some(previous_tree) = previous_tree else {
            return Ok(Some(if overlays_changed {
                DevtoolsEvent::OverlaysChanged {
                    selected: self.selected_element,
                }
            } else {
                DevtoolsEvent::TargetChanged {
                    selected: self.selected_element,
                }
            }));
        };

        let current_tree = self.snapshot.inspection_element_tree();
        let tree_patch = previous_tree.patch_to(&current_tree);
        if tree_patch.removed.is_empty() && tree_patch.upserted.is_empty() {
            return Ok(Some(DevtoolsEvent::TargetChanged {
                selected: self.selected_element,
            }));
        }

        Ok(Some(DevtoolsEvent::ElementTreePatched {
            selected: self.selected_element,
            tree_patch,
        }))
    }

    /// Handles one typed live inspection request.
    ///
    /// This is the same-process implementation of the Overstory inspection
    /// messages. Remote inspection needs a separately designed protocol;
    /// Footfall snapshot transport does not carry these messages.
    #[cfg(feature = "live-inspection")]
    #[must_use]
    pub fn handle_inspection_request(
        &mut self,
        request: LiveInspectionRequest,
    ) -> LiveInspectionResponse {
        let request_id = request.id;
        match self.handle_inspection_payload(request.payload) {
            Ok(handled) => LiveInspectionResponse::ok(request_id, handled.response),
            Err(error) => LiveInspectionResponse::err(request_id, error),
        }
    }

    /// Dispatches one typed live inspection request.
    ///
    /// This returns both the response and any stream items emitted by the
    /// request. Use this path when a same-process client owns subscribed
    /// mirrors and wants selection or target changes to flow through the same
    /// stream vocabulary as remote transports.
    #[cfg(feature = "live-inspection")]
    #[must_use]
    pub fn dispatch_inspection_request(
        &mut self,
        request: LiveInspectionRequest,
    ) -> InspectionDispatch {
        let request_id = request.id;
        match self.handle_inspection_payload(request.payload) {
            Ok(handled) => {
                let stream_items = handled.event.map_or_else(Vec::new, |event| {
                    self.inspection_stream_items_for_event(event)
                });
                InspectionDispatch::new(
                    LiveInspectionResponse::ok(request_id, handled.response),
                    stream_items,
                )
            }
            Err(error) => {
                InspectionDispatch::new(LiveInspectionResponse::err(request_id, error), Vec::new())
            }
        }
    }

    #[cfg(feature = "live-inspection")]
    fn handle_inspection_payload(
        &mut self,
        payload: InspectionRequest,
    ) -> Result<HandledInspectionPayload, InspectionError> {
        match payload {
            InspectionRequest::CaptureSnapshot => Ok(HandledInspectionPayload::response(
                InspectionResponse::Snapshot(Box::new(self.snapshot.clone())),
            )),
            InspectionRequest::ElementTree => Ok(HandledInspectionPayload::response(
                InspectionResponse::ElementTree(self.snapshot.inspection_element_tree()),
            )),
            InspectionRequest::ElementDetails { element } => {
                let row = self
                    .snapshot
                    .element(element)
                    .cloned()
                    .ok_or_else(|| element_not_found(element))?;
                Ok(HandledInspectionPayload::response(
                    InspectionResponse::ElementDetails(Box::new(InspectionElementDetails {
                        row: row.clone(),
                        properties: selected_element_property_grid(&self.snapshot, &row),
                    })),
                ))
            }
            InspectionRequest::Selection => Ok(HandledInspectionPayload::response(
                InspectionResponse::Selection {
                    selected: self.selected_element,
                },
            )),
            InspectionRequest::Summaries => Ok(HandledInspectionPayload::response(
                InspectionResponse::Summaries(Box::new(InspectionSummaries::from_snapshot(
                    &self.snapshot,
                ))),
            )),
            InspectionRequest::SetSelection { selected } => {
                let event = self.set_selected_element(selected);
                Ok(HandledInspectionPayload::new(
                    InspectionResponse::Selection {
                        selected: self.selected_element,
                    },
                    event,
                ))
            }
            InspectionRequest::Subscribe(subscription) => {
                let stream_id = self.allocate_inspection_stream(subscription);
                Ok(HandledInspectionPayload::response(
                    InspectionResponse::Subscribed {
                        stream_id,
                        subscription,
                    },
                ))
            }
        }
    }

    #[cfg(feature = "live-inspection")]
    fn allocate_inspection_stream(
        &mut self,
        subscription: InspectionSubscription,
    ) -> InspectionStreamId {
        let stream_id = InspectionStreamId::new(self.next_inspection_stream_id);
        self.next_inspection_stream_id = self.next_inspection_stream_id.saturating_add(1);
        self.inspection_streams.push(InspectionStreamState {
            id: stream_id,
            subscription,
            next_sequence: 0,
        });
        stream_id
    }

    /// Builds stream items for `event` across all matching inspection streams.
    #[cfg(feature = "live-inspection")]
    #[must_use]
    pub fn inspection_stream_items_for_event(
        &mut self,
        event: DevtoolsEvent,
    ) -> Vec<LiveInspectionStreamItem> {
        let stream_item = inspection_stream_item_for_event(event);
        let mut items = Vec::new();
        for stream in &mut self.inspection_streams {
            if !stream.matches(stream_item.subsystem()) {
                continue;
            }
            let item =
                LiveInspectionStreamItem::new(stream.id, stream.next_sequence, stream_item.clone());
            stream.next_sequence = stream.next_sequence.saturating_add(1);
            items.push(item);
        }
        items
    }

    /// Reassembles and replaces one complete Footfall snapshot publication.
    ///
    /// Invalid publications leave the currently attached snapshot unchanged.
    #[cfg(feature = "footfall-snapshot")]
    pub fn replace_footfall_envelopes(
        &mut self,
        envelopes: Vec<OwnedSessionEnvelope>,
    ) -> Result<(), AssembleError> {
        self.footfall = Some(OwnedSnapshot::from_envelopes(envelopes)?);
        Ok(())
    }

    /// Returns the attached validated Footfall snapshot, when present.
    #[cfg(feature = "footfall-snapshot")]
    #[must_use]
    pub const fn footfall_snapshot(&self) -> Option<&OwnedSnapshot> {
        self.footfall.as_ref()
    }
}

impl DevtoolsSession {
    fn normalize_selected_element(&mut self) {
        if self
            .selected_element
            .is_some_and(|id| self.snapshot.element(id).is_none())
        {
            self.selected_element = None;
        }
    }
}

#[cfg(feature = "live-inspection")]
#[derive(Clone, Debug)]
struct HandledInspectionPayload {
    response: InspectionResponse,
    event: Option<DevtoolsEvent>,
}

#[cfg(feature = "live-inspection")]
impl HandledInspectionPayload {
    fn response(response: InspectionResponse) -> Self {
        Self::new(response, None)
    }

    const fn new(response: InspectionResponse, event: Option<DevtoolsEvent>) -> Self {
        Self { response, event }
    }
}

#[cfg(feature = "live-inspection")]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct InspectionStreamState {
    id: InspectionStreamId,
    subscription: InspectionSubscription,
    next_sequence: u64,
}

#[cfg(feature = "live-inspection")]
impl InspectionStreamState {
    fn matches(self, subsystem: InspectionSubsystem) -> bool {
        match self.subscription.kind {
            InspectionSubscriptionKind::All => true,
            InspectionSubscriptionKind::Subsystem(candidate) => candidate == subsystem,
        }
    }
}

#[cfg(feature = "live-inspection")]
fn element_not_found(element: ElementId) -> InspectionError {
    InspectionError::new(
        InspectionErrorCode::NotFound,
        alloc::format!("element {element:?} is not present in the current snapshot"),
    )
}

#[cfg(feature = "live-inspection")]
fn inspection_stream_item_for_event(event: DevtoolsEvent) -> InspectionStreamItem {
    match event {
        DevtoolsEvent::SelectionChanged { .. } => {
            InspectionStreamItem::Delta(InspectionDelta::new(
                InspectionSubsystem::Elements,
                InspectionUpdateReason::SelectionChanged,
            ))
        }
        DevtoolsEvent::SnapshotReplaced { .. } => {
            InspectionStreamItem::Delta(InspectionDelta::new(
                InspectionSubsystem::Elements,
                InspectionUpdateReason::SnapshotReplaced,
            ))
        }
        DevtoolsEvent::TargetChanged { .. } => InspectionStreamItem::Delta(InspectionDelta::new(
            InspectionSubsystem::Elements,
            InspectionUpdateReason::TargetChanged,
        )),
        DevtoolsEvent::OverlaysChanged { .. } => InspectionStreamItem::Delta(InspectionDelta::new(
            InspectionSubsystem::Overlays,
            InspectionUpdateReason::TargetChanged,
        )),
        DevtoolsEvent::ElementTreePatched { tree_patch, .. } => {
            InspectionStreamItem::ElementTreePatch(tree_patch)
        }
    }
}

/// Shared handle for a same-process devtools session.
///
/// The handle is intentionally small: it lets inspector UI callbacks update
/// session state without making the target `Ui` borrowable through the devtools
/// view.
#[derive(Clone, Debug)]
pub struct DevtoolsSessionHandle {
    inner: Rc<RefCell<DevtoolsSession>>,
}

impl DevtoolsSessionHandle {
    /// Wraps `session` in a shareable handle.
    #[must_use]
    pub fn new(session: DevtoolsSession) -> Self {
        Self {
            inner: Rc::new(RefCell::new(session)),
        }
    }

    /// Reads the session through a short-lived callback.
    pub fn with<R>(&self, f: impl FnOnce(&DevtoolsSession) -> R) -> R {
        f(&self.inner.borrow())
    }

    /// Mutates the session through a short-lived callback.
    pub fn with_mut<R>(&self, f: impl FnOnce(&mut DevtoolsSession) -> R) -> R {
        f(&mut self.inner.borrow_mut())
    }
}

/// Event produced by a [`DevtoolsSession`] mutation.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum DevtoolsEvent {
    /// The selected element changed.
    SelectionChanged {
        /// Newly selected element, or `None` when selection was cleared.
        selected: Option<ElementId>,
    },
    /// The current snapshot changed.
    SnapshotReplaced {
        /// Selection after stale ids were normalized.
        selected: Option<ElementId>,
    },
    /// Target details changed without changing the projected element tree.
    #[cfg(feature = "live-inspection")]
    TargetChanged {
        /// Selection after stale ids were normalized.
        selected: Option<ElementId>,
    },
    /// Overlay state changed without changing the projected element tree.
    #[cfg(feature = "live-inspection")]
    OverlaysChanged {
        /// Selection after stale ids were normalized.
        selected: Option<ElementId>,
    },
    /// The projected retained element tree changed.
    #[cfg(feature = "live-inspection")]
    ElementTreePatched {
        /// Selection after stale ids were normalized.
        selected: Option<ElementId>,
        /// Keyed element tree patch for subscribed mirrors.
        tree_patch: crate::InspectionElementTreePatch,
    },
}
