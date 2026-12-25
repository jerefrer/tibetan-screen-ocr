//! The pill on Windows: a layered, click-through, topmost window that never takes the focus, drawn by
//! `raster` in the app's light or dark theme. It lives on its own thread, whose message loop turns the
//! spinner and keeps the window beside the cursor on two timers, until `hide` closes it.
//!
//! The thread is made per-monitor DPI aware, so every coordinate here is a physical pixel. The pill is
//! drawn at the scale of the monitor under the cursor when it appears, and keeps that size if the cursor
//! then goes to a monitor with another scale.

use std::cell::RefCell;
use std::ptr::{null, null_mut};
use std::sync::Mutex;
use std::sync::mpsc;
use std::thread::JoinHandle;

use windows_sys::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, POINT, RECT, SIZE, WPARAM};
use windows_sys::Win32::Graphics::Gdi::{
    AC_SRC_ALPHA, AC_SRC_OVER, BLENDFUNCTION, CLEARTYPE_QUALITY, CreateFontW, DEFAULT_CHARSET, DeleteObject,
    EnumDisplayMonitors, FW_NORMAL, GdiFlush, GetDC, GetMonitorInfoW, GetTextExtentPoint32W, HDC, HFONT, HMONITOR,
    MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromPoint, ReleaseDC, SelectObject, SetBkMode, SetTextColor,
    TRANSPARENT, TextOutW,
};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::Registry::{HKEY_CURRENT_USER, RRF_RT_REG_DWORD, RegGetValueW};
use windows_sys::Win32::UI::HiDpi::{
    DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, GetDpiForMonitor, MDT_EFFECTIVE_DPI, SetThreadDpiAwarenessContext,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetMessageW, GetPhysicalCursorPos, KillTimer,
    MSG, PostMessageW, PostQuitMessage, RegisterClassExW, SW_SHOWNOACTIVATE, SWP_NOACTIVATE, SWP_NOSIZE, SWP_NOZORDER,
    SetTimer, SetWindowPos, ShowWindow, TranslateMessage, ULW_ALPHA, UpdateLayeredWindow, WM_CLOSE, WM_DESTROY,
    WM_DPICHANGED, WM_TIMER, WNDCLASSEXW, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST,
    WS_EX_TRANSPARENT, WS_POPUP,
};

use super::raster::{self, Bounds, Palette, SHADOW_BLUR, SHADOW_DROP};
use super::{TopDown, place_top_down};
use crate::capture::windows::Dib;

/// The pill's size and spacing at 100 % scale, as on macOS.
const HEIGHT: f64 = 34.0;
const PADDING: f64 = 14.0;
const SPINNER: f64 = 16.0;
const SPACING: f64 = 8.0;
const FONT: f64 = 13.0;
/// Spinner frame interval, in milliseconds.
const TICK: u32 = 80;
const SPINNER_TIMER: usize = 1;
/// Interval between two looks at the mouse, in milliseconds. Windows rounds it up to about 16.
const FOLLOW_EVERY: u32 = 15;
const FOLLOW_TIMER: usize = 2;

/// The pill on screen: its window, as an address (a window handle may cross threads), and its thread.
struct Shown {
    hwnd: usize,
    thread: JoinHandle<()>,
}

static SHOWN: Mutex<Option<Shown>> = Mutex::new(None);

/// Where the mouse is, in physical pixels of the virtual screen (y down), whatever the caller's DPI
/// awareness.
fn cursor_location() -> Option<(f64, f64)> {
    let mut p = POINT { x: 0, y: 0 };
    // SAFETY: writes one POINT.
    (unsafe { GetPhysicalCursorPos(&mut p) } != 0).then_some((f64::from(p.x), f64::from(p.y)))
}

/// Show the pill beside the cursor and keep it there, replacing one already shown. Returns once the window
/// is up, or could not be made.
pub fn show(text: &str) {
    hide();
    let (ready, window) = mpsc::channel();
    let text = text.to_string();
    let Ok(thread) = std::thread::Builder::new()
        .name("pill-window".into())
        .spawn(move || run(&text, &ready))
    else {
        return;
    };
    match window.recv() {
        Ok(Some(hwnd)) => *SHOWN.lock().unwrap_or_else(|e| e.into_inner()) = Some(Shown { hwnd, thread }),
        _ => {
            let _ = thread.join();
        }
    }
}

/// Take the pill off the screen, if it is there, and wait for its thread to end.
pub fn hide() {
    let shown = SHOWN.lock().unwrap_or_else(|e| e.into_inner()).take();
    if let Some(shown) = shown {
        // SAFETY: the window belongs to the pill thread, which handles WM_CLOSE by destroying it and ending
        // its loop; posting to a window already gone fails harmlessly.
        unsafe { PostMessageW(shown.hwnd as HWND, WM_CLOSE, 0, 0) };
        let _ = shown.thread.join();
    }
}

/// What the window procedure draws from.
struct Pill {
    hwnd: HWND,
    dib: Dib,
    font: HFONT,
    text: Vec<u16>,
    /// The mouse position the window was last placed for.
    cursor: (f64, f64),
    /// The window's top-left corner and size on the virtual screen.
    position: POINT,
    size: SIZE,
    /// The capsule inside the window, which leaves room for the shadow around it.
    bounds: Bounds,
    text_at: (i32, i32),
    spinner_centre: (f64, f64),
    scale: f64,
    palette: Palette,
    phase: usize,
}

thread_local! {
    static PILL: RefCell<Option<Pill>> = const { RefCell::new(None) };
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(Some(0)).collect()
}

/// The pill thread: make the window, report it, and run its messages until it is closed.
fn run(text: &str, ready: &mpsc::Sender<Option<usize>>) {
    // SAFETY: changes only this thread's awareness, which ends with the pill.
    unsafe { SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
    let Some(hwnd) = create(text) else {
        let _ = ready.send(None);
        return;
    };
    let _ = ready.send(Some(hwnd as usize));
    // SAFETY: the window and its timer were made on this thread, which runs their messages.
    unsafe {
        let mut msg: MSG = std::mem::zeroed();
        while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
    if let Some(Pill { dib, font, .. }) = PILL.with(|p| p.borrow_mut().take()) {
        // The DIB's DC goes first: a font still selected into a DC cannot be deleted.
        drop(dib);
        // SAFETY: the font was made by `create` and is no longer selected anywhere.
        unsafe { DeleteObject(font) };
    }
}

/// The screens' whole areas and work areas, in physical pixels.
fn screens() -> Vec<(TopDown, TopDown)> {
    unsafe extern "system" fn collect(monitor: HMONITOR, _: HDC, _: *mut RECT, data: LPARAM) -> i32 {
        // SAFETY: `data` is the Vec passed to EnumDisplayMonitors below, alive for the whole call.
        let list = unsafe { &mut *(data as *mut Vec<(TopDown, TopDown)>) };
        let mut info: MONITORINFO = unsafe { std::mem::zeroed() };
        info.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
        // SAFETY: a MONITORINFO with its size set.
        if unsafe { GetMonitorInfoW(monitor, &mut info) } != 0 {
            list.push((top_down(info.rcMonitor), top_down(info.rcWork)));
        }
        1
    }
    let mut list: Vec<(TopDown, TopDown)> = Vec::new();
    // SAFETY: the callback only touches `list`, which outlives the call.
    unsafe { EnumDisplayMonitors(null_mut(), null(), Some(collect), (&raw mut list) as LPARAM) };
    list
}

fn top_down(r: RECT) -> TopDown {
    TopDown {
        left: f64::from(r.left),
        top: f64::from(r.top),
        width: f64::from(r.right - r.left),
        height: f64::from(r.bottom - r.top),
    }
}

/// The monitor's scale under `point`: 1.0 at 96 dpi.
fn scale_at(point: (f64, f64)) -> f64 {
    let pt = POINT {
        x: point.0 as i32,
        y: point.1 as i32,
    };
    let (mut dpi_x, mut dpi_y) = (96u32, 96u32);
    // SAFETY: plain queries; the DPI stays 96 when they fail.
    unsafe {
        let monitor = MonitorFromPoint(pt, MONITOR_DEFAULTTONEAREST);
        GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut dpi_x, &mut dpi_y);
    }
    f64::from(dpi_x.max(96)) / 96.0
}

/// Whether apps are in the dark theme (Settings > Personalisation > Colours > app mode).
fn dark_theme() -> bool {
    let key = wide(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize");
    let value = wide("AppsUseLightTheme");
    let mut data: u32 = 1;
    let mut size = std::mem::size_of::<u32>() as u32;
    // SAFETY: NUL-terminated names, and a DWORD buffer whose size is passed with it.
    let status = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            key.as_ptr(),
            value.as_ptr(),
            RRF_RT_REG_DWORD,
            null_mut(),
            (&raw mut data).cast(),
            &mut size,
        )
    };
    status == 0 && data == 0
}

fn colorref(rgb: [u8; 3]) -> COLORREF {
    u32::from(rgb[0]) | (u32::from(rgb[1]) << 8) | (u32::from(rgb[2]) << 16)
}

/// The window's top-left corner that puts the capsule, `bounds` inside the window, beside `cursor`.
fn position_beside(cursor: (f64, f64), bounds: Bounds, scale: f64) -> POINT {
    let (left, top) = place_top_down(cursor, (bounds.width, bounds.height), &screens(), scale);
    POINT {
        x: (left - bounds.left).round() as i32,
        y: (top - bounds.top).round() as i32,
    }
}

/// Move the window back beside the mouse, if the mouse moved. Its picture moves with it as it is.
fn follow(pill: &mut Pill) {
    let Some(cursor) = cursor_location().filter(|c| *c != pill.cursor) else {
        return;
    };
    pill.cursor = cursor;
    pill.position = position_beside(cursor, pill.bounds, pill.scale);
    // SAFETY: the pill's own window, on its own thread.
    unsafe {
        SetWindowPos(
            pill.hwnd,
            null_mut(),
            pill.position.x,
            pill.position.y,
            0,
            0,
            SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
        );
    }
}

/// Lay the pill out, make its window and draw its first frame.
fn create(text: &str) -> Option<HWND> {
    let cursor = cursor_location().unwrap_or((0.0, 0.0));
    let scale = scale_at(cursor);
    let palette = raster::palette(dark_theme());
    let text = wide(text);
    let chars = (text.len() - 1) as i32;
    let face = wide("Segoe UI");
    // SAFETY: every GDI object made here is freed on the failure paths, or handed to `Pill`, whose thread
    // frees it; the screen DC is released before returning.
    unsafe {
        let font = CreateFontW(
            -(FONT * scale).round() as i32,
            0,
            0,
            0,
            FW_NORMAL as i32,
            0,
            0,
            0,
            u32::from(DEFAULT_CHARSET),
            0,
            0,
            u32::from(CLEARTYPE_QUALITY),
            0,
            face.as_ptr(),
        );
        if font.is_null() {
            return None;
        }
        let screen = GetDC(null_mut());
        let measure = Dib::new(screen, 1, 1);
        let mut extent = SIZE { cx: 0, cy: 0 };
        if let Some(m) = &measure {
            let old = SelectObject(m.dc, font);
            GetTextExtentPoint32W(m.dc, text.as_ptr(), chars, &mut extent);
            SelectObject(m.dc, old);
        }
        drop(measure);

        let height = (HEIGHT * scale).round();
        let width = (PADDING * 2.0 + SPINNER + SPACING) * scale + f64::from(extent.cx);
        let width = width.ceil();
        let margin = ((SHADOW_BLUR + SHADOW_DROP) * scale).ceil();
        let size = SIZE {
            cx: (width + 2.0 * margin) as i32,
            cy: (height + 2.0 * margin) as i32,
        };
        let bounds = Bounds {
            left: margin,
            top: margin,
            width,
            height,
        };
        let position = position_beside(cursor, bounds, scale);
        let dib = Dib::new(screen, size.cx, size.cy);
        ReleaseDC(null_mut(), screen);
        let Some(dib) = dib else {
            DeleteObject(font);
            return None;
        };
        SelectObject(dib.dc, font);

        let class = wide("TibetanScreenOcrPill");
        let instance = GetModuleHandleW(null());
        let mut wc: WNDCLASSEXW = std::mem::zeroed();
        wc.cbSize = std::mem::size_of::<WNDCLASSEXW>() as u32;
        wc.lpfnWndProc = Some(window_proc);
        wc.hInstance = instance;
        wc.lpszClassName = class.as_ptr();
        // Fails harmlessly from the second pill on: the class is registered already.
        RegisterClassExW(&wc);
        let hwnd = CreateWindowExW(
            WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
            class.as_ptr(),
            null(),
            WS_POPUP,
            position.x,
            position.y,
            size.cx,
            size.cy,
            null_mut(),
            null_mut(),
            instance,
            null(),
        );
        if hwnd.is_null() {
            drop(dib);
            DeleteObject(font);
            return None;
        }
        let pad = PADDING * scale;
        let pill = Pill {
            hwnd,
            dib,
            font,
            text,
            cursor,
            position,
            size,
            bounds,
            text_at: (
                (margin + pad + (SPINNER + SPACING) * scale).round() as i32,
                (margin + (height - f64::from(extent.cy)) / 2.0).round() as i32,
            ),
            spinner_centre: (margin + pad + SPINNER * scale / 2.0, margin + height / 2.0),
            scale,
            palette,
            phase: 0,
        };
        PILL.with(|p| *p.borrow_mut() = Some(pill));
        PILL.with(|p| {
            if let Some(pill) = p.borrow_mut().as_mut() {
                draw(pill);
            }
        });
        ShowWindow(hwnd, SW_SHOWNOACTIVATE);
        SetTimer(hwnd, SPINNER_TIMER, TICK, None);
        SetTimer(hwnd, FOLLOW_TIMER, FOLLOW_EVERY, None);
        Some(hwnd)
    }
}

/// Draw the current frame into the DIB and hand it to the layered window.
fn draw(pill: &mut Pill) {
    let width = pill.size.cx as usize;
    let p = pill.palette;
    let s = pill.scale;
    {
        let buf = pill.dib.pixels_mut();
        raster::fill(buf, p.fill);
        let dot = 1.6 * s;
        raster::spinner(
            buf,
            width,
            pill.spinner_centre,
            SPINNER * s / 2.0 - dot,
            dot,
            pill.phase,
            p.ink,
        );
    }
    // SAFETY: the DIB's DC has the pill's font selected; GDI is flushed before the pixels are read again.
    unsafe {
        SetBkMode(pill.dib.dc, TRANSPARENT as i32);
        SetTextColor(pill.dib.dc, colorref(p.ink));
        TextOutW(
            pill.dib.dc,
            pill.text_at.0,
            pill.text_at.1,
            pill.text.as_ptr(),
            (pill.text.len() - 1) as i32,
        );
        GdiFlush();
    }
    raster::finish(pill.dib.pixels_mut(), width, pill.bounds, s, p);
    let source = POINT { x: 0, y: 0 };
    let blend = BLENDFUNCTION {
        BlendOp: AC_SRC_OVER as u8,
        BlendFlags: 0,
        SourceConstantAlpha: 255,
        AlphaFormat: AC_SRC_ALPHA as u8,
    };
    // SAFETY: the window is layered and the DIB holds premultiplied BGRA of exactly `size`.
    unsafe {
        UpdateLayeredWindow(
            pill.hwnd,
            null_mut(),
            &pill.position,
            &pill.size,
            pill.dib.dc,
            &source,
            0,
            &blend,
            ULW_ALPHA,
        );
    }
}

unsafe extern "system" fn window_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match msg {
        WM_TIMER => {
            PILL.with(|p| {
                // A timer that fires while a frame is drawn waits for the next one.
                if let Ok(mut slot) = p.try_borrow_mut()
                    && let Some(pill) = slot.as_mut()
                {
                    if wparam == FOLLOW_TIMER {
                        follow(pill);
                    } else {
                        pill.phase = pill.phase.wrapping_add(1);
                        draw(pill);
                    }
                }
            });
            0
        }
        // On a monitor with another scale the pill keeps the size it was drawn at.
        WM_DPICHANGED => 0,
        WM_CLOSE => {
            // SAFETY: the pill's own window, on its own thread.
            unsafe { DestroyWindow(hwnd) };
            0
        }
        WM_DESTROY => {
            // SAFETY: as above; ends this thread's message loop.
            unsafe {
                KillTimer(hwnd, SPINNER_TIMER);
                KillTimer(hwnd, FOLLOW_TIMER);
                PostQuitMessage(0);
            }
            0
        }
        // SAFETY: forwarding the message as received.
        _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
}
