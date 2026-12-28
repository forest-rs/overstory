// Copyright 2026 the Overstory Authors
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Split UIKit batches without re-dispatching items to discover their disposition.

use alloc::vec::Vec;

pub(crate) fn unhandled<T>(
    items: impl IntoIterator<Item = T>,
    mut dispatch: impl FnMut(&T) -> bool,
) -> Vec<T> {
    items.into_iter().filter(|item| !dispatch(item)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mixed_batch_preserves_identity_and_dispatches_every_item_once() {
        let inputs = [10, 11, 12, 13];
        let mut seen = Vec::new();
        let remaining = unhandled(inputs.iter(), |item| {
            seen.push(**item);
            **item % 2 == 0
        });
        assert_eq!(seen, inputs);
        assert_eq!(remaining.len(), 2);
        assert!(core::ptr::eq(remaining[0], &inputs[1]));
        assert!(core::ptr::eq(remaining[1], &inputs[3]));
    }

    #[test]
    fn forward_all_or_none_without_a_second_pass() {
        assert!(unhandled([1, 2], |_| true).is_empty());
        assert_eq!(unhandled([1, 2], |_| false), [1, 2]);
        assert!(unhandled::<u8>([], |_| unreachable!()).is_empty());
    }
}
