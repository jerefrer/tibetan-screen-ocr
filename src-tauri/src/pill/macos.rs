//! The pill as an AppKit panel: a rounded translucent HUD that never activates the app or takes clicks.
//! Everything but `cursor_location` runs on the main thread (`while_reading` dispatches there).

use std::cell::RefCell;

use block2::RcBlock;
use core_graphics::event::CGEvent;
use core_graphics::event_source::{CGEventSource, CGEventSourceStateID};
use objc2::rc::Retained;
use objc2::runtime::Bool;
use objc2::{MainThreadMarker, MainThreadOnly};
use objc2_app_kit::{
    NSBackingStoreType, NSBezierPath, NSColor, NSControlSize, NSFont, NSFontWeightMedium, NSImage, NSPanel,
    NSProgressIndicator, NSProgressIndicatorStyle, NSScreen, NSStatusWindowLevel, NSTextField, NSView,
    NSVisualEffectBlendingMode, NSVisualEffectMaterial, NSVisualEffectState, NSVisualEffectView,
    NSWindowCollectionBehavior, NSWindowStyleMask,
};
use objc2_foundation::{NSEdgeInsets, NSPoint, NSRect, NSSize, NSString};

use super::{Display, Rect, place};

const HEIGHT: f64 = 34.0;
const PADDING: f64 = 14.0;
const SPINNER: f64 = 16.0;
const SPACING: f64 = 8.0;

thread_local! {
    /// The pill on screen, if any. Only the main thread touches it.
    static PANEL: RefCell<Option<Retained<NSPanel>>> = const { RefCell::new(None) };
}

/// Where the mouse is, in Core Graphics' global points (origin at the main screen's top-left, y down).
/// Safe off the main thread.
pub fn cursor_location() -> Option<(f64, f64)> {
    let source = CGEventSource::new(CGEventSourceStateID::CombinedSessionState).ok()?;
    let point = CGEvent::new(source).ok()?.location();
    Some((point.x, point.y))
}

/// Show the pill beside `cursor` (from `cursor_location`), replacing one already shown.
pub fn show(cursor: Option<(f64, f64)>, text: &str) {
    let Some(mtm) = MainThreadMarker::new() else {
        return;
    };
    hide();
    let screens = NSScreen::screens(mtm);
    let displays: Vec<Display> = screens
        .iter()
        .map(|s| Display {
            frame: rect_of(s.frame()),
            visible: rect_of(s.visibleFrame()),
        })
        .collect();
    // AppKit's y goes up from the main screen's bottom edge; Core Graphics' goes down from its top edge.
    let main_height = displays.first().map_or(0.0, |d| d.frame.height);
    let cursor = cursor.map(|(x, y)| (x, main_height - y)).unwrap_or_else(|| {
        let v = displays.first().map_or(
            Rect {
                x: 0.0,
                y: 0.0,
                width: 0.0,
                height: 0.0,
            },
            |d| d.visible,
        );
        (v.x + v.width / 2.0, v.y + v.height / 2.0)
    });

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

    let (x, y) = place(cursor, (width, HEIGHT), &displays, 1.0);
    let panel = NSPanel::initWithContentRect_styleMask_backing_defer(
        NSPanel::alloc(mtm),
        ns_rect(x, y, width, HEIGHT),
        NSWindowStyleMask::Borderless | NSWindowStyleMask::NonactivatingPanel,
        NSBackingStoreType::Buffered,
        false,
    );
    // SAFETY: the panel is kept in PANEL and released by dropping it there, never by closing.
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
    PANEL.with(|p| *p.borrow_mut() = Some(panel));
}

/// Take the pill off the screen, if it is there.
pub fn hide() {
    if let Some(panel) = PANEL.with(|p| p.borrow_mut().take()) {
        panel.orderOut(None);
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
