// Copyright 2026 the Overstory Authors
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Extra invalidation edges learned from resolved widget reads.
//!
//! The property registry covers ordinary reads on the owning element. We
//! only retain edges that add work, such as a paint property used by measure
//! or another element's value painted by a meter.

use alloc::vec::Vec;
use core::cell::RefCell;
use smallvec::SmallVec;
use understory_property::{PropertyId, PropertyRegistry, ReadDependencies};

use crate::ElementId;
use crate::channels::{ARRANGE, ARRANGE_WIDGET, GEOMETRY, LAYOUT, PAINT, REALIZE_ELEMENTS};
use crate::inspection::WidgetInput;

pub(crate) use crate::inspection::WidgetPhase as Phase;

impl Phase {
    pub(crate) fn channel(self) -> invalidation::Channel {
        match self {
            Self::Paint => PAINT,
            Self::Measure => LAYOUT,
            Self::Arrange => ARRANGE_WIDGET,
            Self::ChildOffset => ARRANGE,
            Self::Realize => REALIZE_ELEMENTS,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) struct Reader {
    pub(crate) element: ElementId,
    pub(crate) phase: Phase,
}

#[derive(Default)]
pub(crate) struct WidgetReads(RefCell<ReadDependencies<ElementId, Phase, WidgetInput>>);

impl WidgetReads {
    // A cached Taffy measure may still refer to a result for a different
    // constraint. Keep the union until the node loses its cached measures.
    pub(crate) fn begin(&self, element: ElementId, phase: Phase) -> Reader {
        let reader = Reader { element, phase };
        if phase != Phase::Measure {
            self.0.borrow_mut().clear_phase(element, phase);
        }
        reader
    }

    pub(crate) fn observe(
        &self,
        reader: Reader,
        source: ElementId,
        property: PropertyId,
        registry: &PropertyRegistry,
    ) {
        let channels = registry.affects_channels(property);
        if source == reader.element
            && (channels.contains(LAYOUT)
                || (reader.phase == Phase::Paint
                    && (channels.contains(PAINT)
                        || channels.contains(GEOMETRY)
                        || channels.contains(ARRANGE))))
        {
            return;
        }
        self.record(reader, source, WidgetInput::Property(property));
    }

    pub(crate) fn record(&self, reader: Reader, source: ElementId, input: WidgetInput) {
        self.0
            .borrow_mut()
            .record(reader.element, reader.phase, source, input);
    }

    pub(crate) fn readers(&self, id: ElementId, input: WidgetInput) -> SmallVec<[Reader; 2]> {
        self.0
            .borrow()
            .readers(id, input)
            .map(|(element, phase)| Reader { element, phase })
            .collect()
    }

    pub(crate) fn inputs(&self, id: ElementId, phase: Phase) -> Vec<(ElementId, WidgetInput)> {
        let mut inputs: Vec<_> = self.0.borrow().inputs(id, phase).collect();
        inputs.sort_unstable();
        inputs
    }

    pub(crate) fn forget_measurements(&mut self, id: ElementId) {
        self.0.get_mut().clear_phase(id, Phase::Measure);
    }

    pub(crate) fn forget_widget_inputs(&mut self, id: ElementId) {
        self.0.get_mut().clear_reader(id);
    }

    pub(crate) fn remove(
        &mut self,
        id: ElementId,
    ) -> impl Iterator<Item = (WidgetInput, Reader)> + use<> {
        self.0
            .get_mut()
            .remove(id)
            .map(|(input, element, phase)| (input, Reader { element, phase }))
    }
}
