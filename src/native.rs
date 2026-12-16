//! Win32 helpers: placing and clipping the page windows, page pictures,
//! screenshots and synthetic input for the self-test.

use std::cell::RefCell;
use std::rc::Rc;

use bb_core::geometry::RectI;
use webview2_com::CapturePreviewCompletedHandler;
use webview2_com::Microsoft::Web::WebView2::Win32::{
    ICoreWebView2, ICoreWebView2Controller, ICoreWebView2Controller3,
    COREWEBVIEW2_CAPTURE_PREVIEW_IMAGE_FORMAT_PNG,
};
use windows::core::{Interface, HSTRING, PCWSTR};
use windows::Win32::Foundation::{HWND, POINT, RECT};
use windows::Win32::Graphics::Gdi::{
    BitBlt, ClientToScreen, CombineRgn, CreateCompatibleBitmap, CreateCompatibleDC, CreateRectRgn,
    DeleteDC, DeleteObject, GetDC, GetDIBits, GetRegionData, GetWindowRgn, ReleaseDC, SelectObject,
    SetWindowRgn, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, CAPTUREBLT, DIB_RGB_COLORS, HGDIOBJ, HRGN,
    RGNDATA, RGN_OR, SRCCOPY,
};
use windows::Win32::System::Com::StructuredStorage::CreateStreamOnHGlobal;
use windows::Win32::System::Com::{IStream, STATFLAG_NONAME, STATSTG, STREAM_SEEK_SET};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, INPUT_MOUSE, KEYBDINPUT, KEYBD_EVENT_FLAGS,
    KEYEVENTF_KEYUP, MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP, MOUSEEVENTF_MIDDLEDOWN,
    MOUSEEVENTF_MIDDLEUP, MOUSEEVENTF_WHEEL, MOUSEINPUT, MOUSE_EVENT_FLAGS, VIRTUAL_KEY,
};
use windows::Win32::UI::WindowsAndMessaging::{
    GetClientRect, GetWindowLongPtrW, GetWindowRect, MessageBoxW, SetCursorPos,
    SetForegroundWindow, SetWindowLongPtrW, SetWindowPos, GWL_STYLE, HWND_BOTTOM, HWND_TOP,
    MB_ICONERROR, MB_OK, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOOWNERZORDER, SWP_NOSIZE, SWP_NOZORDER,
    WS_CLIPSIBLINGS,
};

pub fn error_box(title: &str, msg: &str) {
    unsafe {
        MessageBoxW(
            None,
            &HSTRING::from(msg),
            &HSTRING::from(title),
            MB_OK | MB_ICONERROR,
        );
    }
}

/// Siblings that overlap must not paint over each other.
pub fn clip_siblings(hwnd: HWND) {
    unsafe {
        let style = GetWindowLongPtrW(hwnd, GWL_STYLE);
        SetWindowLongPtrW(hwnd, GWL_STYLE, style | WS_CLIPSIBLINGS.0 as isize);
    }
}

/// Move a page window (device pixels, parent client coordinates).
pub fn place(hwnd: HWND, controller: &ICoreWebView2Controller, r: RectI) {
    unsafe {
        let _ = controller.SetBounds(RECT {
            left: 0,
            top: 0,
            right: r.w,
            bottom: r.h,
        });
        let _ = SetWindowPos(
            hwnd,
            None,
            r.x,
            r.y,
            r.w,
            r.h,
            SWP_NOZORDER | SWP_NOACTIVATE | SWP_NOOWNERZORDER,
        );
    }
}

/// Device pixels per page pixel before zoom. The app sets it itself (instead
/// of following the monitor) so pages can be drawn below WebView2's 25% zoom.
pub fn set_rasterization_scale(controller: &ICoreWebView2Controller, scale: f64) {
    if let Ok(c3) = controller.cast::<ICoreWebView2Controller3>() {
        unsafe {
            let _ = c3.SetShouldDetectMonitorScaleChanges(false);
            let _ = c3.SetRasterizationScale(scale);
        }
    }
}

/// Clip a window to `rects` (relative to the window). `None` removes the clip.
pub fn set_clip(hwnd: HWND, rects: Option<&[RectI]>) {
    unsafe {
        match rects {
            None => {
                SetWindowRgn(hwnd, None, true);
            }
            Some(rs) => {
                let rgn = CreateRectRgn(0, 0, 0, 0);
                for r in rs {
                    let part = CreateRectRgn(r.x, r.y, r.x + r.w, r.y + r.h);
                    CombineRgn(Some(rgn), Some(rgn), Some(part), RGN_OR);
                    let _ = DeleteObject(HGDIOBJ(part.0));
                }
                // The system owns the region after this call.
                SetWindowRgn(hwnd, Some(rgn), true);
            }
        }
    }
}

/// Board at the bottom, then cards from lowest to highest.
pub fn stack(board: HWND, cards_bottom_to_top: &[HWND]) {
    unsafe {
        let flags = SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOOWNERZORDER;
        let _ = SetWindowPos(board, Some(HWND_BOTTOM), 0, 0, 0, 0, flags);
        for h in cards_bottom_to_top {
            let _ = SetWindowPos(*h, Some(HWND_TOP), 0, 0, 0, 0, flags);
        }
    }
}

/// A PNG picture of what a page shows. `done` gets the bytes, or None.
pub fn capture_preview(webview: &ICoreWebView2, done: impl FnOnce(Option<Vec<u8>>) + 'static) {
    let stream: IStream = match unsafe { CreateStreamOnHGlobal(Default::default(), true) } {
        Ok(s) => s,
        Err(_) => return done(None),
    };
    let s2 = stream.clone();
    type Done = Box<dyn FnOnce(Option<Vec<u8>>)>;
    let done: Rc<RefCell<Option<Done>>> = Rc::new(RefCell::new(Some(Box::new(done))));
    let d2 = done.clone();
    let handler = CapturePreviewCompletedHandler::create(Box::new(move |hr| {
        let bytes = if hr.is_ok() { read_stream(&s2) } else { None };
        let d = d2.borrow_mut().take();
        if let Some(d) = d {
            d(bytes);
        }
        Ok(())
    }));
    let r = unsafe {
        webview.CapturePreview(
            COREWEBVIEW2_CAPTURE_PREVIEW_IMAGE_FORMAT_PNG,
            &stream,
            &handler,
        )
    };
    if r.is_err() {
        // The handler will not run: report no picture now.
        let d = done.borrow_mut().take();
        if let Some(d) = d {
            d(None);
        }
    }
}

fn read_stream(stream: &IStream) -> Option<Vec<u8>> {
    unsafe {
        let mut stat = STATSTG::default();
        stream.Stat(&mut stat, STATFLAG_NONAME).ok()?;
        let size = stat.cbSize as usize;
        if size == 0 || size > 64 * 1024 * 1024 {
            return None;
        }
        stream.Seek(0, STREAM_SEEK_SET, None).ok()?;
        let mut buf = vec![0u8; size];
        let mut read = 0u32;
        stream
            .Read(buf.as_mut_ptr() as _, size as u32, Some(&mut read))
            .ok()
            .ok()?;
        buf.truncate(read as usize);
        Some(buf)
    }
}

// ------------------------------------------------------------------ self-test helpers

/// A window's rectangle in its parent's client coordinates.
pub fn rect_in_parent(hwnd: HWND, parent: HWND) -> RectI {
    unsafe {
        let mut r = RECT::default();
        let _ = GetWindowRect(hwnd, &mut r);
        let mut origin = POINT::default();
        let _ = ClientToScreen(parent, &mut origin);
        RectI {
            x: r.left - origin.x,
            y: r.top - origin.y,
            w: r.right - r.left,
            h: r.bottom - r.top,
        }
    }
}

/// The clip rectangles of a window, or None when it has no clip.
pub fn clip_rects(hwnd: HWND) -> Option<Vec<RectI>> {
    unsafe {
        let rgn: HRGN = CreateRectRgn(0, 0, 0, 0);
        let kind = GetWindowRgn(hwnd, rgn);
        // ERROR = 0: no region.
        if kind.0 == 0 {
            let _ = DeleteObject(HGDIOBJ(rgn.0));
            return None;
        }
        let size = GetRegionData(rgn, 0, None);
        let mut buf = vec![0u8; size as usize];
        GetRegionData(rgn, size, Some(buf.as_mut_ptr() as *mut RGNDATA));
        let _ = DeleteObject(HGDIOBJ(rgn.0));
        let data = &*(buf.as_ptr() as *const RGNDATA);
        let n = data.rdh.nCount as usize;
        let rects = std::slice::from_raw_parts(data.Buffer.as_ptr() as *const RECT, n);
        Some(
            rects
                .iter()
                .map(|r| RectI {
                    x: r.left,
                    y: r.top,
                    w: r.right - r.left,
                    h: r.bottom - r.top,
                })
                .collect(),
        )
    }
}

pub fn client_to_screen(hwnd: HWND, x: i32, y: i32) -> (i32, i32) {
    let mut p = POINT { x, y };
    unsafe {
        let _ = ClientToScreen(hwnd, &mut p);
    }
    (p.x, p.y)
}

/// The mouse position in a window's client area (device pixels).
pub fn cursor_in_client(hwnd: HWND) -> (i32, i32) {
    use windows::Win32::Graphics::Gdi::ScreenToClient;
    use windows::Win32::UI::WindowsAndMessaging::GetCursorPos;
    let mut p = POINT::default();
    unsafe {
        let _ = GetCursorPos(&mut p);
        let _ = ScreenToClient(hwnd, &mut p);
    }
    (p.x, p.y)
}

pub fn foreground(hwnd: HWND) {
    unsafe {
        let _ = SetForegroundWindow(hwnd);
    }
}

/// The client area of a window as RGBA pixels, read from the screen.
pub fn screenshot(hwnd: HWND) -> Option<(u32, u32, Vec<u8>)> {
    unsafe {
        let mut rc = RECT::default();
        GetClientRect(hwnd, &mut rc).ok()?;
        let (w, h) = (rc.right - rc.left, rc.bottom - rc.top);
        if w <= 0 || h <= 0 {
            return None;
        }
        let (sx, sy) = client_to_screen(hwnd, 0, 0);
        let screen = GetDC(None);
        let mem = CreateCompatibleDC(Some(screen));
        let bmp = CreateCompatibleBitmap(screen, w, h);
        let old = SelectObject(mem, HGDIOBJ(bmp.0));
        let _ = BitBlt(mem, 0, 0, w, h, Some(screen), sx, sy, SRCCOPY | CAPTUREBLT);
        let mut info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: w,
                biHeight: -h,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut px = vec![0u8; (w * h * 4) as usize];
        let lines = GetDIBits(
            mem,
            bmp,
            0,
            h as u32,
            Some(px.as_mut_ptr() as _),
            &mut info,
            DIB_RGB_COLORS,
        );
        SelectObject(mem, old);
        let _ = DeleteObject(HGDIOBJ(bmp.0));
        let _ = DeleteDC(mem);
        ReleaseDC(None, screen);
        if lines == 0 {
            return None;
        }
        for p in px.chunks_exact_mut(4) {
            p.swap(0, 2);
            p[3] = 255;
        }
        Some((w as u32, h as u32, px))
    }
}

pub fn encode_png(w: u32, h: u32, rgba: &[u8]) -> Option<Vec<u8>> {
    let mut out = Vec::new();
    {
        let mut enc = png::Encoder::new(&mut out, w, h);
        enc.set_color(png::ColorType::Rgba);
        enc.set_depth(png::BitDepth::Eight);
        let mut writer = enc.write_header().ok()?;
        writer.write_image_data(rgba).ok()?;
    }
    Some(out)
}

fn send_inputs(inputs: &[INPUT]) {
    unsafe {
        SendInput(inputs, std::mem::size_of::<INPUT>() as i32);
    }
}

fn mouse(flags: MOUSE_EVENT_FLAGS, data: i32) -> INPUT {
    INPUT {
        r#type: INPUT_MOUSE,
        Anonymous: INPUT_0 {
            mi: MOUSEINPUT {
                dx: 0,
                dy: 0,
                mouseData: data as u32,
                dwFlags: flags,
                time: 0,
                dwExtraInfo: 0,
            },
        },
    }
}

pub fn mouse_move(screen_x: i32, screen_y: i32) {
    unsafe {
        let _ = SetCursorPos(screen_x, screen_y);
    }
}

#[derive(Clone, Copy)]
pub enum Button {
    Left,
    Middle,
}

pub fn mouse_button(b: Button, down: bool) {
    let f = match (b, down) {
        (Button::Left, true) => MOUSEEVENTF_LEFTDOWN,
        (Button::Left, false) => MOUSEEVENTF_LEFTUP,
        (Button::Middle, true) => MOUSEEVENTF_MIDDLEDOWN,
        (Button::Middle, false) => MOUSEEVENTF_MIDDLEUP,
    };
    send_inputs(&[mouse(f, 0)]);
}

pub fn wheel(delta: i32) {
    send_inputs(&[mouse(MOUSEEVENTF_WHEEL, delta)]);
}

pub fn key(vk: u16, down: bool) {
    let flags = if down {
        KEYBD_EVENT_FLAGS(0)
    } else {
        KEYEVENTF_KEYUP
    };
    send_inputs(&[INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: VIRTUAL_KEY(vk),
                wScan: 0,
                dwFlags: flags,
                time: 0,
                dwExtraInfo: 0,
            },
        },
    }]);
}

/// Working-set bytes of every WebView2 process (msedgewebview2.exe).
pub fn webview2_memory() -> (u64, u32) {
    use windows::Win32::Foundation::CloseHandle;
    use windows::Win32::System::Diagnostics::ToolHelp::{
        CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W,
        TH32CS_SNAPPROCESS,
    };
    use windows::Win32::System::ProcessStatus::{GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS};
    use windows::Win32::System::Threading::{OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION};
    let mut total = 0u64;
    let mut count = 0u32;
    unsafe {
        let Ok(snap) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else {
            return (0, 0);
        };
        let mut e = PROCESSENTRY32W {
            dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32,
            ..Default::default()
        };
        let mut ok = Process32FirstW(snap, &mut e).is_ok();
        while ok {
            let len = e
                .szExeFile
                .iter()
                .position(|&c| c == 0)
                .unwrap_or(e.szExeFile.len());
            let name = String::from_utf16_lossy(&e.szExeFile[..len]).to_ascii_lowercase();
            if name == "msedgewebview2.exe" {
                if let Ok(h) =
                    OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, e.th32ProcessID)
                {
                    let mut pmc = PROCESS_MEMORY_COUNTERS {
                        cb: std::mem::size_of::<PROCESS_MEMORY_COUNTERS>() as u32,
                        ..Default::default()
                    };
                    if GetProcessMemoryInfo(h, &mut pmc, pmc.cb).is_ok() {
                        total += pmc.WorkingSetSize as u64;
                        count += 1;
                    }
                    let _ = CloseHandle(h);
                }
            }
            ok = Process32NextW(snap, &mut e).is_ok();
        }
        let _ = CloseHandle(snap);
    }
    (total, count)
}

#[allow(dead_code)]
pub fn pcwstr(s: &HSTRING) -> PCWSTR {
    PCWSTR(s.as_ptr())
}
