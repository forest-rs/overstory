// Copyright 2026 the Overstory Authors
// SPDX-License-Identifier: Apache-2.0 OR MIT

#![no_std]

//! Build retained interfaces with controls, scoped children and typed state.
//!
//! Start with [`prelude`]. Build the tree once and bind values that change.
//! A [`View`] can build a reusable section and return handles to its controls.
//!
//! ```
//! use overstory::prelude::*;
//!
//! let mut ui = Ui::new();
//! let count = ui.local_state(0_u32);
//! ui.children(ui.root()).with_child(Panel::column(12.0), |column| {
//!     column.add(Text::new("").bind_text(count.map(|n| format!("Clicks: {n}"))));
//!     column.add(Button::new("Click me").on_activate(move |ui, _| {
//!         count.update(ui, |n| *n += 1);
//!     }));
//! });
//! ```
//!
//! [`Ui::children`] scopes a builder to an existing parent. Use [`ChildUi::add`]
//! for one control, [`ChildUi::with_child`] for a nested group and
//! [`ChildUi::content`] for a control's content slot. Return [`ChildUi::parent`]
//! from a group to keep its [`ElementId`].
//!
//! Use [local state](Ui::local_state) for individual values. When several
//! controls edit one document, move it into a single [action handler](Ui::action_handler).
//! Give controls [callbacks](ActionSender::callback) that describe the edits.
//! The handler can then update bindings, edit the tree and keep undo history
//! without sharing mutable access to the document with event handlers.
//!
//! # Focused imports
//!
//! - [`controls`] groups events, operations and template parts by control.
//! - [`Ui::action_handler`] routes typed actions to application state.
//! - [`binding`] connects local state and external data to properties.
//! - [`style`], [`theme`] and [`template`] customize control appearance.
//! - [`layouts`] and [`motion`] provide layout and animation details.
//! - [`inspection`] and [`diagnostics`] expose retained state and frame work.
//!
//! Implement [`AppendSpec`] for a new builder and [`Widget`] for custom
//! retained behavior. [`Ui::append`] accepts an explicit parent.
//!
//! # Semantic callback ordering
//!
//! Control callbacks run after the emitting widget has been restored to its
//! retained element. For callbacks caused by routed input, Overstory first
//! completes the route and its toolkit behavior. Delivery is still synchronous:
//! callbacks and any nested semantic changes settle before the outer dispatch or
//! direct mutation returns.
//!
//! Nested callbacks are delivered in FIFO order. A pending callback is discarded
//! if its emitting element is removed or no longer has a widget before delivery.
//! Reparenting does not cancel it. Repeated callbacks that do not converge panic
//! at a bounded dispatch budget instead of leaving a synchronous operation only
//! partially settled.

#[cfg(any(feature = "std", test))]
extern crate std;

#[cfg_attr(test, macro_use)]
extern crate alloc;

pub mod accessibility;
mod activation;
mod behavior;
pub mod binding;
pub mod channels;
mod composition;
pub mod controls;
pub mod diagnostics;
mod element;
mod element_ref;
mod element_side_map;
mod event_runtime;
mod focus_runtime;
mod geometry_runtime;
pub mod inspection;
mod inspection_runtime;
mod layout_runtime;
pub mod layouts;
mod lookup;
pub mod motion;
mod overlay;
mod paragraph_direction;
mod properties;
pub mod pseudos;
mod resolved_properties;
mod scroll_runtime;
pub mod selectors;
mod semantic_callback_runtime;
mod spec_ext;
mod widget_reads;

/// Selectors, style sheets, resources and value provenance.
///
/// Use [`crate::Ui::set_cascade`] for application styles and
/// [`crate::Ui::explain_property`] to inspect the winning source.
pub mod style {
    pub use crate::lookup::{UiResolveLookup, UiStoreLookup};
    pub use crate::style_class::StyleClass;
    pub use crate::widget::{SurfaceStyleExt, TYPE_GENERIC, TYPE_ROOT};
    pub use understory_style::{
        ClassId, PartTag, PseudoClassId, Resolved, ResolvedSource, ResourceKey, Selector,
        SelectorStep, Specificity, Style, StyleBuilder, StyleCascade, StyleCascadeBuilder,
        StyleOrigin, StyleTokenSet, StyleVocabulary, TypeTag,
    };
}

mod style_class;
mod style_runtime;
pub mod template;
#[cfg(test)]
pub(crate) mod test_support;
mod text;
pub mod theme;
mod timeline_properties;
mod timeline_runtime;
mod timer_runtime;
mod ui;
mod view;
mod widget;

pub use accessibility::AccessibilityContext;
pub use accesskit;
pub use activation::{ActivationDeniedEvent, ActivationDeniedReason, ActivationSource};
pub use behavior::{
    ArrangeContext, ArrangeResult, ElementRealizeContext, ElementRealizeResult, MeasureConstraints,
    MeasureContext, MeasureResult, MeasureSpace, PaintContext, WidgetEventContext,
};
pub use binding::{BindingSpecExt, LocalState};
pub use composition::{CompositionPolicy, CompositionSurface, SurfaceId};
pub use controls::accordion::{Accordion, AccordionChildUiExt, AccordionMode, AccordionSection};
pub use controls::badge::{Badge, BadgeCountOverflow};
pub use controls::badged::{BadgePlacement, Badged};
pub use controls::button::Button;
pub use controls::checkbox::CheckBox;
pub use controls::choice::ChoiceOption;
pub use controls::divider::Divider;
pub use controls::expander::Expander;
pub use controls::indexed_stack::IndexedStack;
pub use controls::list::{ListBox, ListSelectionMode};
pub use controls::menu::{ContextMenu, ContextMenuSpecExt, Menu, MenuButton, MenuItem};
pub use controls::outline::OutlineView;
pub use controls::panel::Panel;
pub use controls::popup::Popup;
pub use controls::progress::ProgressBar;
pub use controls::radio::{RadioButton, RadioGroup};
pub use controls::scroll::{ScrollArea, ScrollBar, ScrollView};
pub use controls::segmented::SegmentedControl;
pub use controls::select::Select;
pub use controls::slider::Slider;
pub use controls::spinner::Spinner;
pub use controls::splitter::{Splitter, SplitterOrientation};
pub use controls::support::CheckedChangedEvent;
pub use controls::tab_bar::{TabBar, TabKey, TabOption, TabOverflow};
pub use controls::tab_view::{TabPage, TabView, TabViewChildUiExt};
pub use controls::text::Text;
pub use controls::text_input::TextInput;
pub use controls::toggle::ToggleSwitch;
pub use controls::tooltip::{Tooltip, TooltipSpecExt};
pub use controls::vector_path::VectorPath;
pub use controls::viewport::Viewport;
pub use controls::zstack::{StackAlignment, ZStack};
pub use cursor_icon::CursorIcon;
pub use element::{Element, ElementId};
pub use element_ref::{ElementRef, ElementRefSpecExt, ReferencedSpec};
pub use event_runtime::{
    ClickEvent, DragEvent, FocusChangeReason, FocusEvent, KeyDispatchResult, KeyEvent,
    PointerDispatchResult, PointerEventKind, PointerRoutedEvent, RoutedDispatchResult,
    RoutedDispatchStep, RoutedEventContext, RoutedEventKind, RoutedEventOrigin,
    RoutedHandlerOptions, RoutedHandlerScope, ScrollEvent, TextInputDispatchResult,
    TextInputRoutedEvent,
};
pub use imaging::{GlyphPixelSnap, Painter};
pub use layouts::{Layout, LayoutDirection};
pub use overlay::Placement;
pub use paragraph_direction::ParagraphDirection;
pub use properties::{BuiltInProperties, Visibility};
pub use scroll_runtime::{
    ScrollCommandResult, ScrollInputSource, ScrollState, ScrollStateSnapshot,
};
pub use text::{
    FontRegistrationError, TextEngine, TextLayout, TextLayoutCacheStats, TextResources,
    TextResourcesBuilder,
};
pub use timer_runtime::TimerEvent;
pub use ui::{
    ActionSender, ChildUi, ControlState, RoutedEvents, TextInputDocumentSnapshot, TextInputStatus,
    Ui,
};
pub use view::View;
pub use widget::{
    AppendSpec, ContentSlotSpec, ElementConfig, ElementSpec, ElementSpecExt, RangeSpecExt,
    SurfaceSpecExt, TextSpecExt, Widget,
};

/// Common controls and builder methods for applications.
///
/// Start with `use overstory::prelude::*;`. Import [`crate::motion`],
/// [`crate::style`] and [`crate::template`] separately for customization.
/// Control-specific events, operations and part names live in [`crate::controls`].
pub mod prelude {
    pub use crate::{
        Accordion, AccordionChildUiExt, AccordionSection, Badge, Badged, BindingSpecExt, Button,
        CheckBox, ChildUi, ChoiceOption, Color, ContextMenu, ContextMenuSpecExt, Divider,
        ElementId, ElementRef, ElementRefSpecExt, ElementSpecExt, Expander, IndexedStack, Layout,
        LayoutDirection, ListBox, LocalState, Menu, MenuButton, MenuItem, OutlineView, Panel,
        Popup, ProgressBar, RadioButton, RadioGroup, RangeSpecExt, ScrollArea, ScrollBar,
        ScrollView, SegmentedControl, Select, Size, Slider, Spinner, Splitter, SurfaceSpecExt,
        TabBar, TabKey, TabOption, TabPage, TabView, TabViewChildUiExt, Text, TextAlign, TextInput,
        TextSpecExt, ToggleSwitch, Tooltip, TooltipSpecExt, Ui, View, Viewport, Visibility, ZStack,
    };
}

// Re-export the responder's `Phase` so callers can read
// `ClickEvent::phase()` / `KeyEvent::phase()` etc. without depending
// on `understory_responder` directly.
pub use parley::{FontFeature, FontVariation};
pub use peniko::color;
pub use peniko::kurbo::{Affine, BezPath, Cap, Join, Rect, Size, Stroke, Vec2};
pub use peniko::{Brush, Color, Fill, InterpolationAlphaSpace};
pub use understory_focus::Navigation;
pub use understory_presentation::{
    BorderStyle, CornerShape, CornerShapes, Corners, Edges, FontFamily, FontFamilyName, FontStyle,
    FontWeight, FontWidth, GenericFamily, Language, OverflowWrap, PathFill, PathPaintOrder,
    PathPrimitive, PathStroke, TextAlign, TextLineHeight, TextWrapMode, WordBreak,
};
pub use understory_presentation_properties::CornerRadius;
pub use understory_responder::types::Phase;

pub use understory_timing::{TimerDuration, TimerId, TimerInstant};
