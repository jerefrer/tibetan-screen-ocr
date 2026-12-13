//! Windows: freeze the screens, let the user drag a rectangle over them, and crop it from the frozen
//! image. The overlay is one borderless topmost window over the whole virtual screen, drawn with GDI on
//! the capture's worker thread, which runs its message loop until the selection ends.
//!
//! The thread is made per-monitor DPI aware, so every coordinate here is a physical pixel: the frozen
//! image, the window and the mouse agree on every monitor, whatever its scale.

use std::cell::RefCell;
use std::io::Cursor;
use std::ptr::{null, null_mut};

use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows_sys::Win32::Graphics::Gdi::{
    BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BeginPaint, BitBlt, CAPTUREBLT, CreateCompatibleBitmap, CreateCompatibleDC,
    CreateDIBSection, CreateSolidBrush, DIB_RGB_COLORS, DeleteDC, DeleteObject, EndPaint, FrameRect, GdiFlush, GetDC,
    HBITMAP, HBRUSH, HDC, HGDIOBJ, InvalidateRect, PAINTSTRUCT, ReleaseDC, SRCCOPY, SelectObject,
};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::HiDpi::{DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetThreadDpiAwarenessContext};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{ReleaseCapture, SetCapture, SetFocus, VK_ESCAPE};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetMessageW, GetSystemMetrics, IDC_CROSS,
    LoadCursorW, MSG, RegisterClassExW, SM_CXVIRTUALSCREEN, SM_CYVIRTUALSCREEN, SM_XVIRTUALSCREEN, SM_YVIRTUALSCREEN,
    SW_SHOW, SetForegroundWindow, ShowWindow, TranslateMessage, WM_ERASEBKGND, WM_KEYDOWN, WM_LBUTTONDOWN,
    WM_LBUTTONUP, WM_MOUSEMOVE, WM_PAINT, WM_RBUTTONUP, WNDCLASSEXW, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
};

use super::select::{Rect, crop_to_rgba, dim};
use crate::locale::t_with;

/// The selection's outline: the app icon's saffron, as GDI's 0x00BBGGRR.
const OUTLINE: u32 = 0x0035_9AE7;

/// Interactive region selection; `None` when the user cancelled.
pub fn capture_region() -> Result<Option<Vec<u8>>, String> {
    let failed = |what: &str| t_with("error.overlay", &[("detail", what)]);
    // SAFETY: changes only this thread's awareness; the previous context is not needed back, because the
    // thread ends with the capture.
    unsafe { SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
    let frozen = Frozen::grab().ok_or_else(|| failed("cannot capture the screens"))?;
    let Some(r) = select(&frozen).map_err(|e| failed(&e))? else {
        return Ok(None);
    };
    let r = r.clamp(frozen.width, frozen.height);
    // A drag that ended mostly off the screens.
    if !r.is_selection() {
        return Ok(None);
    }
    let rgba = crop_to_rgba(frozen.image.pixels(), frozen.width, r);
    let image = image::RgbaImage::from_raw(r.width as u32, r.height as u32, rgba)
        .ok_or_else(|| failed("the selection does not fit the capture"))?;
    let mut png = Vec::new();
    image
        .write_to(&mut Cursor::new(&mut png), image::ImageFormat::Png)
        .map_err(|e| failed(&e.to_string()))?;
    Ok(Some(png))
}

/// A 32-bit top-down DIB section selected into its own memory DC, so GDI blits it and Rust reads it.
/// The reading pill draws into one too.
pub(crate) struct Dib {
    pub(crate) dc: HDC,
    bitmap: HBITMAP,
    old: HGDIOBJ,
    bits: *mut u8,
    len: usize,
}

impl Dib {
    pub(crate) fn new(screen: HDC, width: i32, height: i32) -> Option<Dib> {
        // SAFETY: a zeroed BITMAPINFO with its header filled describes a 32-bit DIB; the DIB section and the
        // DC are freed in `drop`, or here when the other could not be made.
        unsafe {
            let mut info: BITMAPINFO = std::mem::zeroed();
            info.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
            info.bmiHeader.biWidth = width;
            // Negative: top row first, as `select` expects.
            info.bmiHeader.biHeight = -height;
            info.bmiHeader.biPlanes = 1;
            info.bmiHeader.biBitCount = 32;
            info.bmiHeader.biCompression = BI_RGB;
            let mut bits = null_mut();
            let bitmap = CreateDIBSection(screen, &info, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
            if bitmap.is_null() || bits.is_null() {
                return None;
            }
            let dc = CreateCompatibleDC(screen);
            if dc.is_null() {
                DeleteObject(bitmap);
                return None;
            }
            let old = SelectObject(dc, bitmap);
            Some(Dib {
                dc,
                bitmap,
                old,
                bits: bits.cast(),
                len: width as usize * height as usize * 4,
            })
        }
    }

    fn pixels(&self) -> &[u8] {
        // SAFETY: the DIB section holds `len` bytes for as long as `self` lives; GDI is flushed before reads.
        unsafe {
            GdiFlush();
            std::slice::from_raw_parts(self.bits, self.len)
        }
    }

    pub(crate) fn pixels_mut(&mut self) -> &mut [u8] {
        // SAFETY: as in `pixels`, and `&mut self` keeps any other view away.
        unsafe {
            GdiFlush();
            std::slice::from_raw_parts_mut(self.bits, self.len)
        }
    }
}

impl Drop for Dib {
    fn drop(&mut self) {
        // SAFETY: undo `new`: put the DC's first bitmap back, then free both.
        unsafe {
            SelectObject(self.dc, self.old);
            DeleteDC(self.dc);
            DeleteObject(self.bitmap);
        }
    }
}

/// The screens as they were when the capture started, and the dimmed copy the overlay shows.
struct Frozen {
    /// The virtual screen's top-left corner, negative when a monitor sits left of or above the main one.
    left: i32,
    top: i32,
    width: i32,
    height: i32,
    image: Dib,
    dimmed: Dib,
}

impl Frozen {
    fn grab() -> Option<Frozen> {
        // SAFETY: plain metrics; the screen DC is released on every path below.
        unsafe {
            let left = GetSystemMetrics(SM_XVIRTUALSCREEN);
            let top = GetSystemMetrics(SM_YVIRTUALSCREEN);
            let width = GetSystemMetrics(SM_CXVIRTUALSCREEN);
            let height = GetSystemMetrics(SM_CYVIRTUALSCREEN);
            if width <= 0 || height <= 0 {
                return None;
            }
            let screen = GetDC(null_mut());
            if screen.is_null() {
                return None;
            }
            let frozen = Self::copy(screen, left, top, width, height);
            ReleaseDC(null_mut(), screen);
            frozen
        }
    }

    fn copy(screen: HDC, left: i32, top: i32, width: i32, height: i32) -> Option<Frozen> {
        let image = Dib::new(screen, width, height)?;
        // SAFETY: both DCs are valid; CAPTUREBLT includes layered windows, such as menus and tooltips.
        let copied = unsafe { BitBlt(image.dc, 0, 0, width, height, screen, left, top, SRCCOPY | CAPTUREBLT) };
        if copied == 0 {
            return None;
        }
        let mut dimmed = Dib::new(screen, width, height)?;
        let backdrop = dim(image.pixels());
        dimmed.pixels_mut().copy_from_slice(&backdrop);
        Some(Frozen {
            left,
            top,
            width,
            height,
            image,
            dimmed,
        })
    }
}

/// What the window procedure sees: the frozen screens, the drag so far, and how the selection ended.
struct Overlay {
    frozen: *const Frozen,
    outline: HBRUSH,
    /// Where the button went down, and where the mouse is now.
    drag: Option<((i32, i32), (i32, i32))>,
    /// `Some` once the selection is over: the rectangle, or `None` when cancelled.
    result: Option<Option<Rect>>,
}

thread_local! {
    static OVERLAY: RefCell<Option<Overlay>> = const { RefCell::new(None) };
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(Some(0)).collect()
}

fn selection_over() -> bool {
    OVERLAY.with(|o| o.borrow().as_ref().is_none_or(|o| o.result.is_some()))
}

/// Show the overlay over `frozen` and run its message loop until the selection ends.
fn select(frozen: &Frozen) -> Result<Option<Rect>, String> {
    let class = wide("TibetanScreenOcrSelection");
    // SAFETY: the class and window are made and destroyed on this thread, which also runs their messages;
    // `OVERLAY` is cleared before `frozen` can go away.
    unsafe {
        let instance = GetModuleHandleW(null());
        let mut wc: WNDCLASSEXW = std::mem::zeroed();
        wc.cbSize = std::mem::size_of::<WNDCLASSEXW>() as u32;
        wc.lpfnWndProc = Some(window_proc);
        wc.hInstance = instance;
        wc.hCursor = LoadCursorW(null_mut(), IDC_CROSS);
        wc.lpszClassName = class.as_ptr();
        // Fails harmlessly from the second capture on: the class is registered already.
        RegisterClassExW(&wc);
        let outline = CreateSolidBrush(OUTLINE);
        OVERLAY.with(|o| {
            *o.borrow_mut() = Some(Overlay {
                frozen,
                outline,
                drag: None,
                result: None,
            })
        });
        let hwnd = CreateWindowExW(
            WS_EX_TOPMOST | WS_EX_TOOLWINDOW,
            class.as_ptr(),
            class.as_ptr(),
            WS_POPUP,
            frozen.left,
            frozen.top,
            frozen.width,
            frozen.height,
            null_mut(),
            null_mut(),
            instance,
            null(),
        );
        if hwnd.is_null() {
            OVERLAY.with(|o| o.borrow_mut().take());
            DeleteObject(outline);
            return Err("cannot create the window".into());
        }
        ShowWindow(hwnd, SW_SHOW);
        // The shortcut or the tray click that started the capture lets this process take the foreground,
        // which Esc needs.
        SetForegroundWindow(hwnd);
        SetFocus(hwnd);
        let mut msg: MSG = std::mem::zeroed();
        while !selection_over() {
            if GetMessageW(&mut msg, null_mut(), 0, 0) <= 0 {
                break;
            }
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        DestroyWindow(hwnd);
        let overlay = OVERLAY.with(|o| o.borrow_mut().take());
        DeleteObject(outline);
        Ok(overlay.and_then(|o| o.result).flatten())
    }
}

/// The mouse position a mouse message carries, in client pixels; signed, because it can be left of or
/// above the window while the mouse is captured.
fn point(lparam: LPARAM) -> (i32, i32) {
    (i32::from(lparam as u16 as i16), i32::from((lparam >> 16) as u16 as i16))
}

unsafe extern "system" fn window_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    let handled = OVERLAY.with(|cell| {
        // A message sent while another is handled goes to the default procedure.
        let Ok(mut slot) = cell.try_borrow_mut() else {
            return false;
        };
        let Some(o) = slot.as_mut() else {
            return false;
        };
        // SAFETY: the calls below are on the window this thread made, with `o.frozen` alive (see `select`).
        unsafe {
            match msg {
                WM_LBUTTONDOWN => {
                    let at = point(lparam);
                    o.drag = Some((at, at));
                    SetCapture(hwnd);
                }
                WM_MOUSEMOVE => {
                    if let Some((start, _)) = o.drag {
                        o.drag = Some((start, point(lparam)));
                        InvalidateRect(hwnd, null(), 0);
                    }
                }
                WM_LBUTTONUP => {
                    if let Some((start, _)) = o.drag.take() {
                        ReleaseCapture();
                        let r = Rect::between(start, point(lparam));
                        if r.is_selection() {
                            o.result = Some(Some(r));
                        } else {
                            // A click, not a drag: wait for a drag.
                            InvalidateRect(hwnd, null(), 0);
                        }
                    }
                }
                WM_RBUTTONUP => o.result = Some(None),
                WM_KEYDOWN if wparam == usize::from(VK_ESCAPE) => o.result = Some(None),
                WM_ERASEBKGND => {}
                WM_PAINT => paint(hwnd, o),
                _ => return false,
            }
        }
        true
    });
    if handled {
        // WM_ERASEBKGND answers non-zero for "erased"; the others handled here answer zero.
        LRESULT::from(msg == WM_ERASEBKGND)
    } else {
        // SAFETY: forwarding the message as received.
        unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
    }
}

/// The dimmed screens, the selection at full brightness, and its outline; drawn off screen, then blitted
/// once, so the drag does not flicker.
///
/// # Safety
/// `o.frozen` must point to a live `Frozen`, and `hwnd` be the overlay window.
unsafe fn paint(hwnd: HWND, o: &Overlay) {
    // SAFETY: per the contract above; every DC and bitmap made here is freed here.
    unsafe {
        let frozen = &*o.frozen;
        let (w, h) = (frozen.width, frozen.height);
        let mut ps: PAINTSTRUCT = std::mem::zeroed();
        let target = BeginPaint(hwnd, &mut ps);
        let back = CreateCompatibleDC(target);
        let bitmap = CreateCompatibleBitmap(target, w, h);
        let old = SelectObject(back, bitmap);
        BitBlt(back, 0, 0, w, h, frozen.dimmed.dc, 0, 0, SRCCOPY);
        if let Some((start, now)) = o.drag {
            let r = Rect::between(start, now).clamp(w, h);
            BitBlt(back, r.x, r.y, r.width, r.height, frozen.image.dc, r.x, r.y, SRCCOPY);
            // Two one-pixel frames: a two-pixel outline just outside the selection.
            for grow in 1..=2 {
                let frame = RECT {
                    left: r.x - grow,
                    top: r.y - grow,
                    right: r.x + r.width + grow,
                    bottom: r.y + r.height + grow,
                };
                FrameRect(back, &frame, o.outline);
            }
        }
        BitBlt(target, 0, 0, w, h, back, 0, 0, SRCCOPY);
        SelectObject(back, old);
        DeleteObject(bitmap);
        DeleteDC(back);
        EndPaint(hwnd, &ps);
    }
}
