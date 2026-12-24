// Copyright 2026 the Overstory Authors
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Numeric range authoring extension traits.

use crate::spec_ext::ElementSpec;
use crate::widget::BuiltInPropertyKey;

/// Initial values for numeric controls such as [`crate::Slider`] and
/// [`crate::ProgressBar`]. Custom range specs can opt in by implementing
/// this trait and applying their [`crate::ElementConfig`] on insertion.
///
/// The default range is 0 to 1. Reversing the bounds reverses the direction.
/// Values are clamped after both bounds are applied.
///
/// ```compile_fail
/// use overstory::prelude::*;
/// Text::new("Label").range(0.0, 100.0);
/// ```
pub trait RangeSpecExt: ElementSpec + Sized {
    /// Sets the initial numeric value property.
    #[must_use]
    fn value(mut self, value: f64) -> Self {
        self.element_config_mut()
            .set_built_in_local(BuiltInPropertyKey::Value, value);
        self
    }

    /// Sets the initial minimum numeric value.
    #[must_use]
    fn minimum(mut self, minimum: f64) -> Self {
        self.element_config_mut()
            .set_built_in_local(BuiltInPropertyKey::Minimum, minimum);
        self
    }

    /// Sets the initial maximum numeric value.
    #[must_use]
    fn maximum(mut self, maximum: f64) -> Self {
        self.element_config_mut()
            .set_built_in_local(BuiltInPropertyKey::Maximum, maximum);
        self
    }

    /// Sets the initial numeric value range.
    #[must_use]
    fn range(mut self, minimum: f64, maximum: f64) -> Self {
        self.element_config_mut()
            .set_built_in_local(BuiltInPropertyKey::Minimum, minimum);
        self.element_config_mut()
            .set_built_in_local(BuiltInPropertyKey::Maximum, maximum);
        self
    }
}

impl RangeSpecExt for crate::Slider {}
impl RangeSpecExt for crate::ProgressBar {}
impl<S: RangeSpecExt, T> RangeSpecExt for crate::ReferencedSpec<S, T> {}
impl<S, Source, Target> RangeSpecExt for crate::binding::BoundSpec<S, Source, Target>
where
    S: RangeSpecExt,
    Source: Clone + 'static,
    Target: Clone + 'static,
{
}
