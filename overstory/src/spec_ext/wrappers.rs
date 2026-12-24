// Copyright 2026 the Overstory Authors
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Forward authoring capabilities through decorators that keep the same element.

use super::{ControlTemplateSpec, ElementSpec, RangeSpecExt};
use crate::binding::{BoundSpec, RenderedTextSpec};
use crate::controls::{menu::ContextMenuSpec, tooltip::TooltipSpec};
use crate::template::TemplateSlot;
use crate::{ContentSlotSpec, ReferencedSpec};

// Each decorator inserts its inner spec and returns that exact element ID.
// The inner control determines which setters and slots are meaningful.
trait Decorator {
    type Inner;
}

impl<S, T> Decorator for ReferencedSpec<S, T> {
    type Inner = S;
}

impl<S, Source, Target> Decorator for BoundSpec<S, Source, Target> {
    type Inner = S;
}

impl<S> Decorator for TooltipSpec<S> {
    type Inner = S;
}

impl<S> Decorator for ContextMenuSpec<S> {
    type Inner = S;
}

impl<D> ContentSlotSpec for D
where
    D: Decorator + crate::AppendSpec,
    D::Inner: ContentSlotSpec,
{
    const CONTENT_SLOT: TemplateSlot = D::Inner::CONTENT_SLOT;
}

impl<D> ControlTemplateSpec for D
where
    D: Decorator + ElementSpec,
    D::Inner: ControlTemplateSpec,
{
}

impl<D> RangeSpecExt for D
where
    D: Decorator + ElementSpec,
    D::Inner: RangeSpecExt,
{
}

impl<D> RenderedTextSpec for D
where
    D: Decorator + crate::AppendSpec,
    D::Inner: RenderedTextSpec,
{
}
