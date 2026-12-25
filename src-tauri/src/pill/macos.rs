//! The pill as an AppKit panel: a rounded translucent HUD that never activates the app or takes clicks.
//! Everything runs on the main thread (`while_reading` dispatches there), where a timer keeps the panel
//! beside the cursor.

use std::cell::RefCell;
use std::ptr::NonNull;

use block2::RcBlock;
use objc2::rc::Retained;
use objc2::runtime::Bool;
use objc2::{MainThreadMarker, MainThreadOnly};
use objc2_app_kit::{
    NSBackingStoreType, NSBezierPath, NSColor, NSControlSize, NSEvent, NSFont, NSFontWeightMedium, NSImage, NSPanel,
    NSProgressIndicator, NSProgressIndicatorStyle, NSScreen, NSStatusWindowLevel, NSTextField, NSView,
    NSVisualEffectBlendingMode, NSVisualEffectMaterial, NSVisualEffectState, NSVisualEffectView,
    NSWindowCollectionBehavior, NSWindowStyleMask,
};
use objc2_foundation::{NSEdgeInsets, NSPoint, NSRect, NSRunLoop, NSRunLoopCommonModes, NSSize, NSString, NSTimer};

use super::{Display, Rect, place};

const HEIGHT: f64 = 34.0;
const PADDING: f64 = 14.0;
const SPINNER: f64 = 16.0;
const SPACING: f64 = 8.0;
/// Seconds between two looks at the mouse: once per frame of a 60 Hz screen.
const FOLLOW_EVERY: f64 = 1.0 / 60.0;

/// The pill on screen, and the timer that moves it.
struct Shown {
    panel: Retained<NSPanel>,
    timer: Retained<NSTimer>,
    /// The mouse position the panel was last placed for.
    cursor: (f64, f64),
}

thread_local! {
    /// The pill on screen, if any. Only the main thread touches it.
    static SHOWN: RefCell<Option<Shown>> = const { RefCell::new(None) };
}

/// Where the mouse is, in AppKit's points (y up).
fn cursor_location() -> (f64, f64) {
    let point = NSEvent::mouseLocation();
    (point.x, point.y)
}

fn displays(mtm: MainThreadMarker) -> Vec<Display> {
    NSScreen::screens(mtm)
        .iter()
        .map(|s| Display {
            frame: rect_of(s.frame()),
            visible: rect_of(s.visibleFrame()),
        })
        .collect()
}

/// Move the panel back beside the mouse, if the mouse moved.
fn follow() {
    let Some(mtm) = MainThreadMarker::new() else {
        return;
    };
    SHOWN.with(|s| {
        if let Ok(mut slot) = s.try_borrow_mut()
            && let Some(shown) = slot.as_mut()
        {
            let cursor = cursor_location();
            if cursor != shown.cursor {
                shown.cursor = cursor;
                let size = shown.panel.frame().size;
                let (x, y) = place(cursor, (size.width, size.height), &displays(mtm), 1.0);
                shown.panel.setFrameOrigin(NSPoint::new(x, y));
            }
        }
    });
}

/// Show the pill beside the cursor and keep it there, replacing one already shown.
pub fn show(text: &str) {
    let Some(mtm) = MainThreadMarker::new() else {
        return;
    };
    hide();

    let label = NSTextField::labelWithString(&NSString::from_str(text), mtm);
    // SAFETY: a constant AppKit exports.
    let weight = unsafe { NSFontWeightMedium };
    label.setFont(Some(&NSFont::systemFontOfSize_weight(13.0, weight)));
    label.setTextColor(Some(&NSColor::labelColor()));
    label.sizeToFit();
    let label_size = label.frame().size;
    let width = (PADDING + SPINNER + SPACING + label_size.width + PADDING).ceil();

    let content = NSVisualEffectView::initWithFrame(NSVisualEffectView::alloc(mtm), ns_rect(0.0, 0.0, width, HEIGHT));
    content.setMaterial(NSVisualEffectMaterial::HUDWindow);
    content.setBlendingMode(NSVisualEffectBlendingMode::BehindWindow);
    content.setState(NSVisualEffectState::Active);
    content.setMaskImage(Some(&rounded_mask(HEIGHT / 2.0)));

    let spinner = NSProgressIndicator::initWithFrame(
        NSProgressIndicator::alloc(mtm),
        ns_rect(PADDING, (HEIGHT - SPINNER) / 2.0, SPINNER, SPINNER),
    );
    spinner.setStyle(NSProgressIndicatorStyle::Spinning);
    spinner.setControlSize(NSControlSize::Small);
    spinner.setIndeterminate(true);
    // SAFETY: called on the main thread, with no sender.
    unsafe { spinner.startAnimation(None) };
    label.setFrame(ns_rect(
        PADDING + SPINNER + SPACING,
        ((HEIGHT - label_size.height) / 2.0).round(),
        label_size.width,
        label_size.height,
    ));
    content.addSubview(&spinner);
    content.addSubview(&label);

    let cursor = cursor_location();
    let (x, y) = place(cursor, (width, HEIGHT), &displays(mtm), 1.0);
    let panel = NSPanel::initWithContentRect_styleMask_backing_defer(
        NSPanel::alloc(mtm),
        ns_rect(x, y, width, HEIGHT),
        NSWindowStyleMask::Borderless | NSWindowStyleMask::NonactivatingPanel,
        NSBackingStoreType::Buffered,
        false,
    );
    // SAFETY: the panel is kept in SHOWN and released by dropping it there, never by closing.
    unsafe { panel.setReleasedWhenClosed(false) };
    panel.setOpaque(false);
    panel.setBackgroundColor(Some(&NSColor::clearColor()));
    panel.setHasShadow(true);
    panel.setIgnoresMouseEvents(true);
    panel.setLevel(NSStatusWindowLevel);
    panel.setCollectionBehavior(
        NSWindowCollectionBehavior::CanJoinAllSpaces
            | NSWindowCollectionBehavior::FullScreenAuxiliary
            | NSWindowCollectionBehavior::Stationary
            | NSWindowCollectionBehavior::IgnoresCycle,
    );
    panel.setContentView(Some(&content as &NSView));
    // Shown without making this app active: the user's app keeps the focus.
    panel.orderFrontRegardless();
    // The shadow follows the window's shape as drawn: recompute it now that the rounded mask is on screen.
    panel.invalidateShadow();

    let tick = RcBlock::new(|_: NonNull<NSTimer>| follow());
    // SAFETY: the block captures nothing, and the timer runs on this thread, the main one.
    let timer = unsafe { NSTimer::timerWithTimeInterval_repeats_block(FOLLOW_EVERY, true, &tick) };
    // The common modes: the pill also follows while a menu is open or a window is being resized.
    // SAFETY: a constant Foundation exports.
    unsafe { NSRunLoop::currentRunLoop().addTimer_forMode(&timer, NSRunLoopCommonModes) };
    SHOWN.with(|s| *s.borrow_mut() = Some(Shown { panel, timer, cursor }));
}

/// Take the pill off the screen, if it is there.
pub fn hide() {
    if let Some(shown) = SHOWN.with(|s| s.borrow_mut().take()) {
        shown.timer.invalidate();
        shown.panel.orderOut(None);
    }
}

/// A stretchable rounded rectangle for the blur view's `maskImage`. AppKit clips the blur to it and shapes
/// the window's shadow after it. A layer corner radius only clips the drawing: macOS 13 then casts the
/// shadow of the whole, square window.
fn rounded_mask(radius: f64) -> Retained<NSImage> {
    let side = radius * 2.0 + 1.0;
    let draw = RcBlock::new(move |rect: NSRect| -> Bool {
        NSColor::blackColor().set();
        NSBezierPath::bezierPathWithRoundedRect_xRadius_yRadius(rect, radius, radius).fill();
        Bool::YES
    });
    let image = NSImage::imageWithSize_flipped_drawingHandler(NSSize::new(side, side), false, &draw);
    image.setCapInsets(NSEdgeInsets {
        top: radius,
        left: radius,
        bottom: radius,
        right: radius,
    });
    // The resizing mode stays at its default, stretch, which AppKit requires of a window's corner mask (it
    // throws otherwise). Not set explicitly: objc2-app-kit 0.3.2 swaps `Stretch` and `Tile` on both Intel
    // and Apple Silicon, so `NSImageResizingMode::Stretch` asks for tiling and the app aborts.
    image
}

fn rect_of(r: NSRect) -> Rect {
    Rect {
        x: r.origin.x,
        y: r.origin.y,
        width: r.size.width,
        height: r.size.height,
    }
}

fn ns_rect(x: f64, y: f64, width: f64, height: f64) -> NSRect {
    NSRect::new(NSPoint::new(x, y), NSSize::new(width, height))
}
