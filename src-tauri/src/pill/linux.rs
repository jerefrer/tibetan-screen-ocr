//! The reading sign on Linux.
//!
//! - X11: a pill like the Windows one, a click-through GTK popup that never takes the focus. `raster` draws
//!   the capsule, its shadow and the spinner into a cairo image surface (cairo's `ARgb32` is premultiplied
//!   BGRA on little-endian machines, the layout `raster` produces), pango writes the text, and a timer
//!   turns the spinner.
//! - Wayland: an app cannot place a window beside the cursor, so a slow capture shows a "Reading…"
//!   notification instead (DECISIONS.md, 2026-12-13); hiding it does nothing.
//!
//! GTK may only be touched from the main thread. `show`, `hide` and the drawing run there (the caller
//! hops over with `run_on_main_thread`); `cursor_location` makes that hop itself.
//!
//! GDK's coordinates are logical: a monitor with a scale factor of 2 is half as many units wide as it has
//! pixels. The window is laid out in logical units, and its pixels are drawn at the monitor's scale.

use std::cell::RefCell;
use std::sync::mpsc;
use std::time::Duration;

use gtk::cairo::{self, Context, Format, ImageSurface, Operator, Region};
use gtk::glib::{self, ControlFlow};
use gtk::pango::{self, FontDescription};
use gtk::prelude::*;
use tauri::AppHandle;

use super::raster::{self, Bounds, Palette, SHADOW_BLUR, SHADOW_DROP};
use super::{TopDown, place_top_down};
use crate::shortcut_linux::Session;

/// The pill's size and spacing at 100 % scale, as on macOS and Windows.
const HEIGHT: f64 = 34.0;
const PADDING: f64 = 14.0;
const SPINNER: f64 = 16.0;
const SPACING: f64 = 8.0;
const FONT: f64 = 13.0;
/// Spinner frame interval.
const TICK: Duration = Duration::from_millis(80);
/// How long `cursor_location` waits for the main thread.
const MAIN_THREAD_WAIT: Duration = Duration::from_secs(1);

/// How a slow capture tells the user it is still reading.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Sign {
    /// A pill beside the cursor.
    Pill,
    /// A system notification.
    Notification,
}

/// The sign for this session: only X11 lets an app put a window where it wants.
pub fn reading_sign(session: Session) -> Sign {
    match session {
        Session::X11 => Sign::Pill,
        Session::Wayland => Sign::Notification,
    }
}

/// Whether a GTK theme name is a dark variant ("Adwaita-dark", "Yaru-dark").
fn is_dark_theme_name(name: &str) -> bool {
    name.to_lowercase().ends_with("-dark")
}

/// Whether apps are in a dark theme.
fn dark_theme() -> bool {
    gtk::Settings::default().is_some_and(|s| {
        s.is_gtk_application_prefer_dark_theme() || s.gtk_theme_name().is_some_and(|n| is_dark_theme_name(&n))
    })
}

/// Where the mouse is, in GDK's logical coordinates (y down). Runs on the main thread; call it from any
/// other thread. `None` when the main thread does not answer or there is no pointer.
pub fn cursor_location(app: &AppHandle) -> Option<(f64, f64)> {
    let (reply, answer) = mpsc::channel();
    app.run_on_main_thread(move || {
        let _ = reply.send(pointer());
    })
    .ok()?;
    answer.recv_timeout(MAIN_THREAD_WAIT).ok().flatten()
}

fn pointer() -> Option<(f64, f64)> {
    let device = gtk::gdk::Display::default()?.default_seat()?.pointer()?;
    let (_, x, y) = device.position();
    Some((f64::from(x), f64::from(y)))
}

/// The screens' whole areas and work areas.
fn screens(display: &gtk::gdk::Display) -> Vec<(TopDown, TopDown)> {
    let rect = |r: gtk::gdk::Rectangle| TopDown {
        left: f64::from(r.x()),
        top: f64::from(r.y()),
        width: f64::from(r.width()),
        height: f64::from(r.height()),
    };
    (0..display.n_monitors())
        .filter_map(|i| display.monitor(i))
        .map(|m| (rect(m.geometry()), rect(m.workarea())))
        .collect()
}

/// The scale factor of the monitor under `point`: 1 on an ordinary screen, 2 on a HiDPI one.
fn scale_at(display: &gtk::gdk::Display, point: (f64, f64)) -> f64 {
    let monitor = display.monitor_at_point(point.0 as i32, point.1 as i32);
    f64::from(monitor.map_or(1, |m| m.scale_factor()).max(1))
}

/// The pill on screen, and what draws it.
struct Pill {
    window: gtk::Window,
    /// The pill's pixels, `size` device pixels across and down.
    surface: ImageSurface,
    size: (i32, i32),
    scale: f64,
    palette: Palette,
    font: FontDescription,
    text: String,
    text_at: (f64, f64),
    spinner_centre: (f64, f64),
    /// The capsule inside the window, which leaves room for the shadow around it.
    bounds: Bounds,
    phase: usize,
    timer: Option<glib::SourceId>,
}

thread_local! {
    /// The one pill, on the main thread.
    static PILL: RefCell<Option<Pill>> = const { RefCell::new(None) };
}

/// Show the pill beside `cursor` (from `cursor_location`), replacing one already shown. Main thread only.
pub fn show(cursor: Option<(f64, f64)>, text: &str) {
    hide();
    if let Some(pill) = create(cursor, text) {
        PILL.with(|p| *p.borrow_mut() = Some(pill));
        PILL.with(|p| {
            if let Some(pill) = p.borrow_mut().as_mut() {
                // The first frame is ready: the window is drawn from it as soon as it is mapped.
                pill.window.show();
                pill.timer = Some(glib::timeout_add_local(TICK, tick));
            }
        });
    }
}

/// Take the pill off the screen, if it is there. Main thread only.
pub fn hide() {
    if let Some(pill) = PILL.with(|p| p.borrow_mut().take()) {
        if let Some(timer) = pill.timer {
            timer.remove();
        }
        pill.window.close();
    }
}

/// One spinner step.
fn tick() -> ControlFlow {
    PILL.with(|p| {
        // A tick that lands while a frame is drawn waits for the next one.
        if let Ok(mut slot) = p.try_borrow_mut()
            && let Some(pill) = slot.as_mut()
        {
            pill.phase = pill.phase.wrapping_add(1);
            if render(pill).is_ok() {
                pill.window.queue_draw();
            }
        }
    });
    ControlFlow::Continue
}

/// Lay the pill out, make its window and draw its first frame. The window is not shown yet.
fn create(cursor: Option<(f64, f64)>, text: &str) -> Option<Pill> {
    let display = gtk::gdk::Display::default()?;
    let cursor = cursor.or_else(pointer).unwrap_or((0.0, 0.0));
    let scale = scale_at(&display, cursor);
    let palette = raster::palette(dark_theme());

    // Cantarell is GNOME's face; anything else the desktop has stands in for it.
    let mut font = FontDescription::new();
    font.set_family("Cantarell, sans-serif");
    font.set_absolute_size(FONT * scale * f64::from(pango::SCALE));
    let probe = ImageSurface::create(Format::ARgb32, 1, 1).ok()?;
    let probe = Context::new(&probe).ok()?;
    let layout = pangocairo::functions::create_layout(&probe);
    layout.set_font_description(Some(&font));
    layout.set_text(text);
    let (text_width, text_height) = layout.pixel_size();

    // Device pixels, rounded up to whole logical units so the window and the surface agree.
    let to_units = |pixels: f64| (pixels / scale).ceil() as i32;
    let height = (HEIGHT * scale).round();
    let width = ((PADDING * 2.0 + SPINNER + SPACING) * scale + f64::from(text_width)).ceil();
    let margin = ((SHADOW_BLUR + SHADOW_DROP) * scale).ceil();
    let units = (to_units(width + 2.0 * margin), to_units(height + 2.0 * margin));
    let size = (units.0 * scale as i32, units.1 * scale as i32);

    // GDK places in logical units: the pill's size in them, and the gap at 100 %.
    let (left, top) = place_top_down(cursor, (width / scale, height / scale), &screens(&display), 1.0);
    let window = gtk::Window::new(gtk::WindowType::Popup);
    window.set_app_paintable(true);
    window.set_decorated(false);
    window.set_accept_focus(false);
    window.set_focus_on_map(false);
    window.set_skip_taskbar_hint(true);
    window.set_keep_above(true);
    window.set_resizable(false);
    window.set_default_size(units.0, units.1);
    window.set_size_request(units.0, units.1);
    // Without an RGBA visual the window would have no alpha: a black box around the pill.
    if let Some(visual) = gtk::prelude::WidgetExt::screen(&window).and_then(|s| s.rgba_visual()) {
        window.set_visual(Some(&visual));
    }
    window.move_(
        (left - margin / scale).round() as i32,
        (top - margin / scale).round() as i32,
    );
    // An empty input region lets every click through. It needs the native window, hence the realize.
    window.realize();
    if let Some(native) = window.window() {
        native.input_shape_combine_region(&Region::create(), 0, 0);
    }
    window.connect_draw(|_, cr| {
        PILL.with(|p| {
            if let Ok(slot) = p.try_borrow()
                && let Some(pill) = slot.as_ref()
            {
                // The surface holds device pixels: one cairo unit of the window is `scale` of them.
                cr.scale(1.0 / pill.scale, 1.0 / pill.scale);
                cr.set_operator(Operator::Source);
                if cr.set_source_surface(&pill.surface, 0.0, 0.0).is_ok() {
                    let _ = cr.paint();
                }
            }
        });
        glib::Propagation::Stop
    });

    let pad = PADDING * scale;
    let surface = ImageSurface::create(Format::ARgb32, size.0, size.1).ok()?;
    let mut pill = Pill {
        window,
        surface,
        size,
        scale,
        palette,
        font,
        text: text.to_string(),
        text_at: (
            (margin + pad + (SPINNER + SPACING) * scale).round(),
            (margin + (height - f64::from(text_height)) / 2.0).round(),
        ),
        spinner_centre: (margin + pad + SPINNER * scale / 2.0, margin + height / 2.0),
        bounds: Bounds {
            left: margin,
            top: margin,
            width,
            height,
        },
        phase: 0,
        timer: None,
    };
    render(&mut pill).ok()?;
    Some(pill)
}

/// Draw the current frame into the pill's surface.
fn render(pill: &mut Pill) -> Result<(), cairo::Error> {
    let width = pill.size.0 as usize;
    let p = pill.palette;
    let s = pill.scale;
    // The text goes between the two raster passes: onto the opaque fill, before `finish` turns the
    // pixels into the capsule and its shadow.
    {
        let mut data = pill.surface.data().map_err(|_| cairo::Error::InvalidStatus)?;
        raster::fill(&mut data, p.fill);
        let dot = 1.6 * s;
        raster::spinner(
            &mut data,
            width,
            pill.spinner_centre,
            SPINNER * s / 2.0 - dot,
            dot,
            pill.phase,
            p.ink,
        );
    }
    {
        let cr = Context::new(&pill.surface)?;
        let layout = pangocairo::functions::create_layout(&cr);
        layout.set_font_description(Some(&pill.font));
        layout.set_text(&pill.text);
        let [r, g, b] = p.ink.map(|c| f64::from(c) / 255.0);
        cr.set_source_rgb(r, g, b);
        cr.move_to(pill.text_at.0, pill.text_at.1);
        pangocairo::functions::show_layout(&cr, &layout);
    }
    let mut data = pill.surface.data().map_err(|_| cairo::Error::InvalidStatus)?;
    raster::finish(&mut data, width, pill.bounds, s, p);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn should_use_the_pill_when_the_session_is_x11() {
        assert_eq!(reading_sign(Session::X11), Sign::Pill);
    }

    #[test]
    fn should_use_a_notification_when_the_session_is_wayland() {
        assert_eq!(reading_sign(Session::Wayland), Sign::Notification);
    }

    #[test]
    fn should_treat_a_dark_suffix_as_dark_when_reading_the_theme_name() {
        assert!(is_dark_theme_name("Adwaita-dark"));
        assert!(is_dark_theme_name("Yaru-DARK"));
        assert!(!is_dark_theme_name("Adwaita"));
    }
}
