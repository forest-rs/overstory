// Copyright 2026 the Overstory Authors
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Composition of retained Imaging scenes.
//!
//! Overstory maps elements to layers, chooses the composition parent and owns
//! each recorded scene. The [layer tree](understory_layer_tree::layer::LayerStore)
//! evaluates inherited properties and orders the layers. A [`SurfaceId`] links
//! a layer to its content without coupling the tree to a renderer.

mod runtime;

pub(crate) use runtime::CompositionRuntime;
pub use runtime::{CompositionPolicy, CompositionSurface};
pub use understory_layer_tree::layer::SurfaceId;
