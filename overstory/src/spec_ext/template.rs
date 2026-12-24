// Copyright 2026 the Overstory Authors
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Control-template authoring extension traits.

use crate::template::ControlTemplate;
use crate::widget::{BuiltInPropertyKey, ElementSpec};

/// Append specs that can replace a control's visual template.
///
/// This is an opt-in authoring capability for lookless controls. The control
/// still owns semantic state, routed input, accessibility role, and property
/// synchronization; the replacement template owns only the generated visual
/// tree.
pub trait ControlTemplateSpec: ElementSpec {}

/// Builder method shared by specs that support visual-template replacement.
///
/// Import `overstory::template::ControlTemplateSpecExt` to call
/// `.template(&MY_TEMPLATE)` on controls that implement [`ControlTemplateSpec`].
pub trait ControlTemplateSpecExt: ControlTemplateSpec + Sized {
    /// Replaces the control's default visual template for the element created
    /// by this spec.
    #[must_use]
    fn template(mut self, template: impl Into<ControlTemplate>) -> Self {
        self.element_config_mut()
            .set_built_in_local(BuiltInPropertyKey::ControlTemplate, Some(template.into()));
        self
    }
}

impl<T> ControlTemplateSpecExt for T where T: ControlTemplateSpec {}
