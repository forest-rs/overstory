// Copyright 2026 the Overstory Authors
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! UIKit class wrappers and view geometry helpers.

#![expect(
    unsafe_code,
    reason = "UIKit class definitions require Objective-C FFI"
)]

use core::cell::{Cell, RefCell};

use objc2::rc::Retained;
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
use objc2_core_foundation::{CGPoint, CGRect, CGSize};
use objc2_foundation::{NSArray, NSNumber, NSSet};
use objc2_quartz_core::{CALayer, CAMetalLayer};
use objc2_ui_kit::{
    UIEvent, UIGestureRecognizerState, UIPanGestureRecognizer, UIPress, UIPressesEvent, UITouch,
    UITouchType, UIView, UIWindow,
};
use ui_events_uikit::{UIKitInputResponder, pointer_scroll_from_uipan};

use super::input::{current_host_time_ns, dispatch_pointer_event};
use super::state::{resize_view, start_display_link};
use crate::batch::unhandled;

pub(crate) struct ContentViewIvars {
    input_responder: Retained<UIKitInputResponder>,
    scroll_pan_gesture: RefCell<Option<Retained<UIPanGestureRecognizer>>>,
    scroll_pan_last_translation: Cell<CGPoint>,
}

define_class! {
    /// UIKit content view for the rendered Overstory surface.
    #[unsafe(super(UIView))]
    #[thread_kind = MainThreadOnly]
    #[name = "OverstoryUIKitContentView"]
    #[ivars = ContentViewIvars]
    pub(crate) struct ContentView;

    impl ContentView {
        #[unsafe(method(canBecomeFirstResponder))]
        fn can_become_first_responder(&self) -> bool {
            true
        }

        #[unsafe(method(didMoveToWindow))]
        fn did_move_to_window(&self) {
            unsafe {
                let _: () = msg_send![super(self), didMoveToWindow];
            }
            if self.window().is_some() {
                let _ = self.becomeFirstResponder();
                resize_view();
                start_display_link();
            }
        }

        #[unsafe(method(layoutSubviews))]
        fn layout_subviews(&self) {
            unsafe {
                let _: () = msg_send![super(self), layoutSubviews];
            }
            resize_view();
        }

        #[unsafe(method(touchesBegan:withEvent:))]
        fn touches_began(&self, touches: &NSSet<UITouch>, event: Option<&UIEvent>) {
            let remaining = unhandled(touches.iter(), |touch| {
                self.ivars().input_responder.handle_touch(touch, event).is_handled()
            });
            if !remaining.is_empty() {
                let remaining = NSSet::from_retained_slice(&remaining);
                // SAFETY: call the overridden UIView method with the original event.
                unsafe { msg_send![super(self), touchesBegan: &*remaining, withEvent: event] }
            }
        }

        #[unsafe(method(touchesMoved:withEvent:))]
        fn touches_moved(&self, touches: &NSSet<UITouch>, event: Option<&UIEvent>) {
            let remaining = unhandled(touches.iter(), |touch| {
                self.ivars().input_responder.handle_touch(touch, event).is_handled()
            });
            if !remaining.is_empty() {
                let remaining = NSSet::from_retained_slice(&remaining);
                // SAFETY: call the overridden UIView method with the original event.
                unsafe { msg_send![super(self), touchesMoved: &*remaining, withEvent: event] }
            }
        }

        #[unsafe(method(touchesEnded:withEvent:))]
        fn touches_ended(&self, touches: &NSSet<UITouch>, event: Option<&UIEvent>) {
            let remaining = unhandled(touches.iter(), |touch| {
                self.ivars().input_responder.handle_touch(touch, event).is_handled()
            });
            if !remaining.is_empty() {
                let remaining = NSSet::from_retained_slice(&remaining);
                // SAFETY: call the overridden UIView method with the original event.
                unsafe { msg_send![super(self), touchesEnded: &*remaining, withEvent: event] }
            }
        }

        #[unsafe(method(touchesCancelled:withEvent:))]
        fn touches_cancelled(&self, touches: &NSSet<UITouch>, event: Option<&UIEvent>) {
            let remaining = unhandled(touches.iter(), |touch| {
                self.ivars().input_responder.handle_touch(touch, event).is_handled()
            });
            if !remaining.is_empty() {
                let remaining = NSSet::from_retained_slice(&remaining);
                // SAFETY: call the overridden UIView method with the original event.
                unsafe { msg_send![super(self), touchesCancelled: &*remaining, withEvent: event] }
            }
        }

        #[unsafe(method(handleScrollPan:))]
        fn handle_scroll_pan(&self, recognizer: &UIPanGestureRecognizer) {
            self.dispatch_scroll_pan(recognizer);
        }

        #[unsafe(method(pressesBegan:withEvent:))]
        fn presses_began(&self, presses: &NSSet<UIPress>, event: Option<&UIPressesEvent>) {
            let remaining = unhandled(presses.iter(), |press| {
                self.ivars().input_responder.handle_press(press, MainThreadMarker::from(self)).is_handled()
            });
            if !remaining.is_empty() {
                let remaining = NSSet::from_retained_slice(&remaining);
                // SAFETY: call the overridden UIView method with the original event.
                unsafe { msg_send![super(self), pressesBegan: &*remaining, withEvent: event] }
            }
        }

        #[unsafe(method(pressesChanged:withEvent:))]
        fn presses_changed(&self, presses: &NSSet<UIPress>, event: Option<&UIPressesEvent>) {
            let remaining = unhandled(presses.iter(), |press| {
                self.ivars().input_responder.handle_press(press, MainThreadMarker::from(self)).is_handled()
            });
            if !remaining.is_empty() {
                let remaining = NSSet::from_retained_slice(&remaining);
                // SAFETY: call the overridden UIView method with the original event.
                unsafe { msg_send![super(self), pressesChanged: &*remaining, withEvent: event] }
            }
        }

        #[unsafe(method(pressesEnded:withEvent:))]
        fn presses_ended(&self, presses: &NSSet<UIPress>, event: Option<&UIPressesEvent>) {
            let remaining = unhandled(presses.iter(), |press| {
                self.ivars().input_responder.handle_press(press, MainThreadMarker::from(self)).is_handled()
            });
            if !remaining.is_empty() {
                let remaining = NSSet::from_retained_slice(&remaining);
                // SAFETY: call the overridden UIView method with the original event.
                unsafe { msg_send![super(self), pressesEnded: &*remaining, withEvent: event] }
            }
        }

        #[unsafe(method(pressesCancelled:withEvent:))]
        fn presses_cancelled(&self, presses: &NSSet<UIPress>, event: Option<&UIPressesEvent>) {
            let remaining = unhandled(presses.iter(), |press| {
                self.ivars().input_responder.handle_press(press, MainThreadMarker::from(self)).is_handled()
            });
            if !remaining.is_empty() {
                let remaining = NSSet::from_retained_slice(&remaining);
                // SAFETY: call the overridden UIView method with the original event.
                unsafe { msg_send![super(self), pressesCancelled: &*remaining, withEvent: event] }
            }
        }
    }
}

impl ContentView {
    pub(crate) fn new(
        mtm: MainThreadMarker,
        frame: CGRect,
        input_responder: Retained<UIKitInputResponder>,
    ) -> Retained<Self> {
        let this = mtm.alloc::<Self>().set_ivars(ContentViewIvars {
            input_responder,
            scroll_pan_gesture: RefCell::new(None),
            scroll_pan_last_translation: Cell::new(CGPoint::new(0.0, 0.0)),
        });
        let view: Retained<Self> = unsafe { msg_send![super(this), initWithFrame: frame] };
        view.setUserInteractionEnabled(true);
        view.setMultipleTouchEnabled(true);
        view.install_scroll_pan_gesture(mtm);
        view
    }

    fn install_scroll_pan_gesture(&self, mtm: MainThreadMarker) {
        if self.ivars().scroll_pan_gesture.borrow().is_some() {
            return;
        }
        let pan = unsafe {
            UIPanGestureRecognizer::initWithTarget_action(
                mtm.alloc(),
                Some(self),
                Some(sel!(handleScrollPan:)),
            )
        };
        pan.setMinimumNumberOfTouches(2);
        pan.setMaximumNumberOfTouches(2);
        // A pan owns fingers, never Pencil contacts. UIKit delivers exactly
        // the participating touches through touchesCancelled:withEvent: with
        // their original identities. Do not synthesize a primary cancellation.
        pan.setAllowedTouchTypes(&NSArray::from_retained_slice(&[
            NSNumber::new_isize(UITouchType::Direct.0),
            NSNumber::new_isize(UITouchType::Indirect.0),
        ]));
        pan.setCancelsTouchesInView(true);
        pan.setDelaysTouchesBegan(false);
        pan.setDelaysTouchesEnded(false);
        self.addGestureRecognizer(&pan);
        self.ivars().scroll_pan_gesture.replace(Some(pan));
    }

    fn dispatch_scroll_pan(&self, recognizer: &UIPanGestureRecognizer) {
        match recognizer.state() {
            UIGestureRecognizerState::Began => {
                let translation = recognizer.translationInView(None);
                self.ivars().scroll_pan_last_translation.set(translation);
            }
            UIGestureRecognizerState::Changed => {
                self.dispatch_scroll_pan_delta(recognizer);
            }
            UIGestureRecognizerState::Ended => {
                self.dispatch_scroll_pan_delta(recognizer);
                self.ivars()
                    .scroll_pan_last_translation
                    .set(CGPoint::new(0.0, 0.0));
            }
            UIGestureRecognizerState::Cancelled | UIGestureRecognizerState::Failed => {
                self.ivars()
                    .scroll_pan_last_translation
                    .set(CGPoint::new(0.0, 0.0));
            }
            _ => {}
        }
    }

    fn dispatch_scroll_pan_delta(&self, recognizer: &UIPanGestureRecognizer) {
        let previous_translation = self.ivars().scroll_pan_last_translation.get();
        if let Some((event, translation)) = pointer_scroll_from_uipan(
            recognizer,
            previous_translation,
            scale_factor(self),
            current_host_time_ns(),
        ) {
            self.ivars().scroll_pan_last_translation.set(translation);
            dispatch_pointer_event(&event);
        }
    }
}

pub(crate) struct SurfaceSize {
    pub(crate) bounds: CGRect,
    pub(crate) scale_factor: f64,
    pub(crate) width: u32,
    pub(crate) height: u32,
}

pub(crate) fn create_metal_sublayer(
    parent: &CALayer,
    size: &SurfaceSize,
) -> Retained<CAMetalLayer> {
    let layer = CAMetalLayer::new();
    layer.setBounds(CGRect::new(CGPoint::new(0.0, 0.0), size.bounds.size));
    layer.setContentsScale(size.scale_factor);
    layer.setDrawableSize(CGSize::new(f64::from(size.width), f64::from(size.height)));
    layer.setFrame(size.bounds);
    parent.addSublayer(&layer);
    layer
}

pub(crate) fn scale_factor(view: &ContentView) -> f64 {
    let scale_factor = view
        .window()
        .as_deref()
        .map_or_else(|| fallback_screen_scale_factor(view), window_scale_factor);
    normalized_scale_factor(scale_factor)
}

fn window_scale_factor(window: &UIWindow) -> f64 {
    window.screen().scale()
}

fn fallback_screen_scale_factor(view: &ContentView) -> f64 {
    let scale_factor = view.contentScaleFactor();
    if scale_factor.is_finite() && scale_factor > 0.0 {
        scale_factor
    } else {
        1.0
    }
}

#[expect(
    clippy::cast_possible_truncation,
    reason = "UIKit logical extents are clamped before converting to pixel dimensions"
)]
pub(crate) fn physical_extent(logical: f64, scale_factor: f64) -> u32 {
    let value = (logical * normalized_scale_factor(scale_factor)).round();
    if !value.is_finite() || value <= 1.0 {
        return 1;
    }
    if value >= f64::from(u32::MAX) {
        return u32::MAX;
    }
    value as u32
}

fn normalized_scale_factor(scale_factor: f64) -> f64 {
    if scale_factor.is_finite() && scale_factor > 0.0 {
        scale_factor
    } else {
        1.0
    }
}
