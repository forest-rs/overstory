// Copyright 2026 the Overstory Authors
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! User edits to a control value. Applications own undo and automation policy.

use crate::ElementId;

/// Where a user edit is in its lifetime.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EditPhase {
    /// First effective user change. The event carries the starting value.
    Began,
    /// An intermediate value, suitable for live feedback.
    Preview,
    /// The interaction finished normally, possibly back at the original value.
    Committed,
    /// The interaction was interrupted. The control restored the starting
    /// value subject to its current constraints.
    Cancelled,
    /// Another writer replaced the preview. The replacement wins and is
    /// not a user commit.
    Superseded,
}

/// One notification in an ordered edit. Every begin has one terminal event.
///
/// The payload is a snapshot. Callbacks run after the widget settles and
/// may outlive the source element, including when a callback removes it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ValueEdit<T> {
    /// Originating control. Check liveness before accessing it.
    pub element: ElementId,
    /// Effective control value immediately before the first change, stable throughout the edit.
    pub initial_value: T,
    /// Value for this phase, including the actual result of a cancellation.
    pub value: T,
    /// Progress or outcome of the interaction.
    pub phase: EditPhase,
}
