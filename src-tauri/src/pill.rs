//! The pill shown beside the cursor while a capture is being read: "Reading the text…" and a spinner.
//!
//! It follows the cursor until it goes, so whatever it covers can be uncovered by moving the mouse.
//! It appears only when reading takes longer than `SHOW_AFTER`, so a fast Mac never sees it flash, and it
//! goes away as soon as the capture ends, before the notification or sound. It never takes the focus from
//! the app the user is about to paste into, and clicks go through it.

use std::sync::mpsc::{self, RecvTimeoutError};
use std::thread::JoinHandle;
use std::time::Duration;

use tauri::AppHandle;

use crate::locale::t;

#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "macos")]
mod macos;
mod raster;
#[cfg(windows)]
mod windows;

/// How long reading may take before the pill appears.
pub const SHOW_AFTER: Duration = Duration::from_secs(1);

/// Space between the cursor and the pill.
#[cfg_attr(not(any(target_os = "macos", windows, target_os = "linux")), allow(dead_code))]
const GAP: f64 = 12.0;
/// Space kept between the pill and the edges of the usable screen.
#[cfg_attr(not(any(target_os = "macos", windows, target_os = "linux")), allow(dead_code))]
const MARGIN: f64 = 8.0;

/// A rectangle in screen points, origin at its bottom-left corner, y going up (AppKit's convention).
#[derive(Debug, Clone, Copy, PartialEq)]
#[cfg_attr(not(any(target_os = "macos", windows, target_os = "linux")), allow(dead_code))]
pub struct Rect {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

#[cfg_attr(not(any(target_os = "macos", windows, target_os = "linux")), allow(dead_code))]
impl Rect {
    fn contains(&self, (x, y): (f64, f64)) -> bool {
        x >= self.x && x <= self.x + self.width && y >= self.y && y <= self.y + self.height
    }
}

/// One screen: its whole frame, and the part the menu bar and Dock leave free.
#[derive(Debug, Clone, Copy, PartialEq)]
#[cfg_attr(not(any(target_os = "macos", windows, target_os = "linux")), allow(dead_code))]
pub struct Display {
    pub frame: Rect,
    pub visible: Rect,
}

/// Where the pill's bottom-left corner goes. Below and to the right of the cursor; on the other side when
/// that would leave the cursor's screen; always inside that screen's usable area. Coordinates are AppKit's (y up); `scale` turns the gap and margin
/// into the coordinates' unit (1.0 for AppKit's points).
pub fn place(cursor: (f64, f64), size: (f64, f64), displays: &[Display], scale: f64) -> (f64, f64) {
    let (cx, cy) = cursor;
    let (width, height) = size;
    let (gap, margin) = (GAP * scale, MARGIN * scale);
    let (mut x, mut y) = (cx + gap, cy - gap - height);
    let Some(display) = displays.iter().find(|d| d.frame.contains(cursor)).or(displays.first()) else {
        return (x, y);
    };
    let v = display.visible;
    let (left, right) = (v.x + margin, v.x + v.width - margin);
    let (bottom, top) = (v.y + margin, v.y + v.height - margin);
    if x + width > right {
        x = cx - gap - width;
    }
    if y < bottom {
        y = cy + gap;
    }
    (x.min(right - width).max(left), y.min(top - height).max(bottom))
}

/// A rectangle with y going down (Windows' convention): its top-left corner and size.
#[cfg_attr(not(any(windows, target_os = "linux")), allow(dead_code))]
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TopDown {
    pub left: f64,
    pub top: f64,
    pub width: f64,
    pub height: f64,
}

#[cfg_attr(not(any(windows, target_os = "linux")), allow(dead_code))]
impl TopDown {
    /// The same rectangle with y going up: mirrored about the x axis.
    fn flipped(self) -> Rect {
        Rect {
            x: self.left,
            y: -(self.top + self.height),
            width: self.width,
            height: self.height,
        }
    }
}

/// [`place`] for coordinates with y going down: each screen's whole area and work area, the cursor, and
/// the pill's top-left corner in the result.
#[cfg_attr(not(any(windows, target_os = "linux")), allow(dead_code))]
pub fn place_top_down(cursor: (f64, f64), size: (f64, f64), screens: &[(TopDown, TopDown)], scale: f64) -> (f64, f64) {
    let displays: Vec<Display> = screens
        .iter()
        .map(|(frame, work)| Display {
            frame: frame.flipped(),
            visible: work.flipped(),
        })
        .collect();
    let (x, bottom) = place((cursor.0, -cursor.1), size, &displays, scale);
    (x, -(bottom + size.1))
}

/// Runs `show` once `delay` has passed, then `hide` when dropped; neither if dropped before `delay`.
/// Dropping waits for `hide` to have run.
pub struct Delayed {
    stop: Option<mpsc::Sender<()>>,
    worker: Option<JoinHandle<()>>,
}

pub fn after(delay: Duration, show: impl FnOnce() + Send + 'static, hide: impl FnOnce() + Send + 'static) -> Delayed {
    let (stop, stopped) = mpsc::channel::<()>();
    let worker = std::thread::Builder::new()
        .name("reading-pill".into())
        .spawn(move || {
            if stopped.recv_timeout(delay) == Err(RecvTimeoutError::Timeout) {
                show();
                // Nothing is ever sent: this returns when the sender is dropped.
                let _ = stopped.recv();
                hide();
            }
        })
        .ok();
    Delayed {
        stop: Some(stop),
        worker,
    }
}

impl Drop for Delayed {
    fn drop(&mut self) {
        drop(self.stop.take());
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

/// Show the pill beside the cursor if reading outlasts `SHOW_AFTER`, and keep it there as the mouse moves,
/// until the returned value is dropped.
pub fn while_reading(app: &AppHandle) -> Delayed {
    #[cfg(target_os = "macos")]
    {
        let (on_show, on_hide) = (app.clone(), app.clone());
        after(
            SHOW_AFTER,
            move || {
                let text = t("pill.reading");
                let _ = on_show.run_on_main_thread(move || macos::show(&text));
            },
            move || {
                let _ = on_hide.run_on_main_thread(macos::hide);
            },
        )
    }
    #[cfg(windows)]
    {
        let _ = app;
        let text = t("pill.reading");
        after(SHOW_AFTER, move || windows::show(&text), windows::hide)
    }
    #[cfg(target_os = "linux")]
    {
        use crate::shortcut_linux::session_from_env;
        match linux::reading_sign(session_from_env(|name| std::env::var(name).ok())) {
            linux::Sign::Pill => {
                let (on_show, on_hide) = (app.clone(), app.clone());
                after(
                    SHOW_AFTER,
                    move || {
                        let text = t("pill.reading");
                        let _ = on_show.run_on_main_thread(move || linux::show(&text));
                    },
                    move || {
                        let _ = on_hide.run_on_main_thread(linux::hide);
                    },
                )
            }
            // Hiding does nothing: the result's own notification follows.
            linux::Sign::Notification => {
                let app = app.clone();
                after(SHOW_AFTER, move || crate::app::notify(&app, t("pill.reading")), || {})
            }
        }
    }
    #[cfg(not(any(target_os = "macos", windows, target_os = "linux")))]
    {
        let _ = (app, t);
        after(SHOW_AFTER, || {}, || {})
    }
}

/// Show the pill for a few seconds without capturing, to look at it while developing.
#[cfg(debug_assertions)]
pub fn preview(app: &AppHandle) {
    let reading = while_reading(app);
    let _ = std::thread::Builder::new().name("pill-preview".into()).spawn(move || {
        std::thread::sleep(SHOW_AFTER + Duration::from_secs(5));
        drop(reading);
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Arc, Mutex};

    const SIZE: (f64, f64) = (180.0, 34.0);

    /// A 1440x900 main screen with a 25-point menu bar, and a 1920x1080 screen to its right.
    fn displays() -> Vec<Display> {
        vec![
            Display {
                frame: Rect {
                    x: 0.0,
                    y: 0.0,
                    width: 1440.0,
                    height: 900.0,
                },
                visible: Rect {
                    x: 0.0,
                    y: 0.0,
                    width: 1440.0,
                    height: 875.0,
                },
            },
            Display {
                frame: Rect {
                    x: 1440.0,
                    y: 0.0,
                    width: 1920.0,
                    height: 1080.0,
                },
                visible: Rect {
                    x: 1440.0,
                    y: 0.0,
                    width: 1920.0,
                    height: 1055.0,
                },
            },
        ]
    }

    #[test]
    fn should_place_pill_below_right_of_cursor_when_there_is_room() {
        assert_eq!(place((500.0, 400.0), SIZE, &displays(), 1.0), (512.0, 354.0));
    }

    #[test]
    fn should_place_pill_left_of_cursor_when_right_edge_is_too_close() {
        assert_eq!(place((1400.0, 400.0), SIZE, &displays(), 1.0), (1208.0, 354.0));
    }

    #[test]
    fn should_place_pill_above_cursor_when_bottom_edge_is_too_close() {
        assert_eq!(place((500.0, 30.0), SIZE, &displays(), 1.0), (512.0, 42.0));
    }

    #[test]
    fn should_keep_pill_on_the_cursor_screen_when_cursor_is_on_second_screen() {
        let (x, y) = place((3350.0, 1070.0), SIZE, &displays(), 1.0);
        assert_eq!((x, y), (3158.0, 1013.0));
        assert!(x >= 1440.0 && x + SIZE.0 <= 3360.0);
    }

    #[test]
    fn should_keep_pill_below_menu_bar_when_cursor_is_in_it() {
        let (_, y) = place((500.0, 899.0), SIZE, &displays(), 1.0);
        assert!(y + SIZE.1 <= 875.0 - MARGIN, "{y}");
    }

    #[test]
    fn should_use_first_screen_when_cursor_is_on_none() {
        let (x, y) = place((-5000.0, -5000.0), SIZE, &displays(), 1.0);
        assert_eq!((x, y), (MARGIN, MARGIN));
    }

    #[test]
    fn should_never_cover_the_cursor_when_following_it_across_the_screens() {
        // A Dock at the bottom of the main screen: the cursor can go where the pill may not.
        let mut displays = displays();
        displays[0].visible.y = 80.0;
        displays[0].visible.height -= 80.0;
        for x in (0..=3360).step_by(5) {
            for y in (0..=900).step_by(5) {
                let cursor = (f64::from(x), f64::from(y));
                let (left, bottom) = place(cursor, SIZE, &displays, 1.0);
                let pill = Rect {
                    x: left,
                    y: bottom,
                    width: SIZE.0,
                    height: SIZE.1,
                };
                assert!(!pill.contains(cursor), "{cursor:?} is under {pill:?}");
            }
        }
    }

    #[test]
    fn should_place_pill_beside_cursor_when_no_screen_is_known() {
        assert_eq!(place((500.0, 400.0), SIZE, &[], 1.0), (512.0, 354.0));
    }

    /// A 1920x1080 screen with a 40-pixel taskbar at the bottom, y going down.
    fn screens_top_down() -> Vec<(TopDown, TopDown)> {
        let frame = TopDown {
            left: 0.0,
            top: 0.0,
            width: 1920.0,
            height: 1080.0,
        };
        vec![(
            frame,
            TopDown {
                height: 1040.0,
                ..frame
            },
        )]
    }

    #[test]
    fn should_place_pill_below_right_of_cursor_when_y_goes_down() {
        assert_eq!(
            place_top_down((500.0, 400.0), SIZE, &screens_top_down(), 1.0),
            (512.0, 412.0)
        );
    }

    #[test]
    fn should_place_pill_above_cursor_when_the_taskbar_is_too_close() {
        assert_eq!(
            place_top_down((500.0, 1030.0), SIZE, &screens_top_down(), 1.0),
            (512.0, 984.0)
        );
    }

    #[test]
    fn should_scale_the_gap_with_the_monitor() {
        assert_eq!(
            place_top_down((500.0, 400.0), SIZE, &screens_top_down(), 1.5),
            (518.0, 418.0)
        );
    }

    type Log = Arc<Mutex<Vec<&'static str>>>;

    /// A callback that records `name` in `log` when it runs.
    fn event(log: &Log, name: &'static str) -> impl FnOnce() + Send + 'static {
        let log = Arc::clone(log);
        move || log.lock().unwrap().push(name)
    }

    #[test]
    fn should_neither_show_nor_hide_when_finished_before_the_delay() {
        let log = Log::default();
        let pill = after(Duration::from_secs(60), event(&log, "show"), event(&log, "hide"));
        drop(pill);
        assert!(log.lock().unwrap().is_empty());
    }

    #[test]
    fn should_show_then_hide_when_finished_after_the_delay() {
        let log = Log::default();
        let (shown, was_shown) = mpsc::channel();
        let show = event(&log, "show");
        let pill = after(
            Duration::from_millis(10),
            move || {
                show();
                let _ = shown.send(());
            },
            event(&log, "hide"),
        );
        was_shown
            .recv_timeout(Duration::from_secs(5))
            .expect("shown after the delay");
        assert_eq!(*log.lock().unwrap(), ["show"]);
        drop(pill);
        assert_eq!(*log.lock().unwrap(), ["show", "hide"]);
    }
}
