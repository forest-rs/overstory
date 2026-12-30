// Copyright 2026 the Overstory Authors
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Visual-only presentation properties synchronized into composition layers.

use kurbo::{Affine, Vec2};
use understory_property::DependencyObjectExt;

use crate::channels::COMPOSE;
use crate::element::ElementId;
use crate::motion::{PresentationSlot, PresentationTarget};

use super::Ui;

impl Ui {
    /// Writes a visual-only presentation transform for `id`.
    ///
    /// The transform is applied by composition after layout has placed the
    /// element's layer. It does not change layout bounds, flow, or the element's
    /// target geometry.
    pub fn set_visual_transform(&mut self, id: ElementId, transform: Affine) {
        self.set_local(id, self.properties.visual_transform, transform);
        self.composition.set_visual_transform(id, transform);
    }

    /// Returns the cascade-resolved visual presentation transform for `id`.
    ///
    /// Missing or stale element ids resolve to [`Affine::IDENTITY`].
    #[must_use]
    pub fn effective_visual_transform(&self, id: ElementId) -> Affine {
        self.get(id)
            .map(|element| self.resolve_value_for(element, self.properties.visual_transform))
            .unwrap_or(Affine::IDENTITY)
    }

    // Keep internal scrolling separate from authored transforms and animation.
    pub(crate) fn content_offset(&self, id: ElementId) -> Vec2 {
        self.get(id)
            .and_then(|el| el.get_local_value(self.content_offset))
            .copied()
            .unwrap_or(Vec2::ZERO)
    }

    pub(crate) fn set_content_offset(&mut self, id: ElementId, offset: Vec2) {
        if offset == Vec2::ZERO {
            self.clear_local(id, self.content_offset);
        } else {
            self.set_local(id, self.content_offset, offset);
        }
    }

    pub(in crate::ui) fn sync_composition_values(&mut self) {
        // Each update reads the element's own presentation values and writes
        // only to composition. Keep the marks borrowed until the walk ends.
        for id in self.invalidation.invalidated().iter(COMPOSE) {
            if self.get(id).is_none() {
                continue;
            }
            let visual_transform = self.presented_visual_transform(id);
            let opacity = self.presented_layer_opacity(id);
            self.composition.set_visual_transform(id, visual_transform);
            self.composition.set_opacity(id, opacity);
        }
        self.invalidation.clear(COMPOSE);
    }

    pub(in crate::ui) fn presented_visual_transform(&self, id: ElementId) -> Affine {
        let translation = self.presented_value(
            id,
            PresentationTarget::Slot(PresentationSlot::VisualTranslation),
            Vec2::ZERO,
        );
        Affine::translate(translation + self.content_offset(id))
            * self.effective_visual_transform(id)
    }
}
