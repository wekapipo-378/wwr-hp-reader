//! 铺满屏幕的定格画面，拖框选一块，点一下是要整个屏幕。鼠标点在这上面，不会点到游戏。

use std::ptr::{null, null_mut};
use std::rc::Rc;

use hp_reader::detect::Rect;
use hp_reader::view::box_from_drag;
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

use crate::shot::{self, Shot};
use crate::{mouse, register, scaled, selected, wide, with};

const HINT: &str = "Esc 取消";
const BOX_COLOR: u32 = 0x4d_e1ff;

pub struct Select {
    window: HWND,
    shot: Rc<Shot>,
    font: HFONT,
    start: Option<(i32, i32)>,
    now: (i32, i32),
}

pub(crate) fn open(shot: Rc<Shot>) {
    let class = register("WWRHpSelect", Some(proc), IDC_CROSS);
    unsafe {
        let window = CreateWindowExW(
            WS_EX_TOPMOST | WS_EX_TOOLWINDOW,
            class.as_ptr(),
            null(),
            WS_POPUP,
            shot.left,
            shot.top,
            shot.width,
            shot.height,
            null_mut(),
            null_mut(),
            GetModuleHandleW(null()),
            null(),
        );
        if window.is_null() {
            crate::log::write("框选窗口建不起来");
            return selected(shot, None);
        }
        let font = shot::font(scaled(window, 22), true);
        with(|a| {
            a.select = Some(Select {
                window,
                shot,
                font,
                start: None,
                now: (0, 0),
            })
        });
        ShowWindow(window, SW_SHOW);
        SetForegroundWindow(window);
        SetFocus(window);
    }
}

/// 只点了一下、没拖：要的是点的那块屏幕整个。
fn is_click(a: (i32, i32), b: (i32, i32)) -> bool {
    const STILL: i32 = 4;
    (a.0 - b.0).abs() <= STILL && (a.1 - b.1).abs() <= STILL
}

/// 截图里这一点在哪块屏幕上，那块屏幕在截图里的位置。
fn screen_at(shot: &Shot, (x, y): (i32, i32)) -> Option<Rect> {
    let at = POINT {
        x: shot.left + x,
        y: shot.top + y,
    };
    unsafe {
        let mut info: MONITORINFO = std::mem::zeroed();
        info.cbSize = size_of::<MONITORINFO>() as u32;
        let monitor = MonitorFromPoint(at, MONITOR_DEFAULTTONEAREST);
        let r = (GetMonitorInfoW(monitor, &mut info) != 0).then_some(info.rcMonitor)?;
        Some(Rect {
            x: r.left - shot.left,
            y: r.top - shot.top,
            w: r.right - r.left,
            h: r.bottom - r.top,
        })
    }
}

fn finish(dragged_to: Option<(i32, i32)>) {
    let Some(s) = with(|a| a.select.take()) else {
        return;
    };
    let region = dragged_to.and_then(|end| {
        let start = s.start?;
        if is_click(start, end) {
            screen_at(&s.shot, end)
        } else {
            box_from_drag(start, end)
        }
    });
    unsafe {
        DestroyWindow(s.window);
        DeleteObject(s.font);
    }
    selected(s.shot, region);
}

/// 只重画框的四周，不用整屏重画。
fn refresh(window: HWND, a: (i32, i32), b: (i32, i32)) {
    let area = RECT {
        left: a.0.min(b.0) - 3,
        top: a.1.min(b.1) - 3,
        right: a.0.max(b.0) + 3,
        bottom: a.1.max(b.1) + 3,
    };
    unsafe { InvalidateRect(window, &area, 0) };
}

fn paint(window: HWND) {
    let Some((shot, font, start, now)) = with(|a| {
        a.select
            .as_ref()
            .map(|s| (s.shot.clone(), s.font, s.start, s.now))
    }) else {
        return shot::paint_buffered(window, |_| {});
    };
    shot::paint_buffered(window, |dc| unsafe {
        BitBlt(dc, 0, 0, shot.width, shot.height, shot.dc, 0, 0, SRCCOPY);
        // 提示写在主屏上方正中（主屏左上角在画面里是 -left, -top）
        SelectObject(dc, font);
        SetBkMode(dc, TRANSPARENT as i32);
        SetTextColor(dc, 0xff_ffff);
        let text = wide(HINT);
        let mut size: SIZE = std::mem::zeroed();
        GetTextExtentPoint32W(dc, text.as_ptr(), text.len() as i32 - 1, &mut size);
        let x = -shot.left + (GetSystemMetrics(SM_CXSCREEN) - size.cx) / 2;
        let y = -shot.top + 28;
        shot::fill(
            dc,
            x - 16,
            y - 8,
            x + size.cx + 16,
            y + size.cy + 8,
            0x22_2222,
        );
        TextOutW(dc, x, y, text.as_ptr(), text.len() as i32 - 1);
        if let Some(from) = start {
            let (x0, x1) = (from.0.min(now.0), from.0.max(now.0));
            let (y0, y1) = (from.1.min(now.1), from.1.max(now.1));
            shot::frame(dc, x0, y0, x1 + 1, y1 + 1, 2, BOX_COLOR);
        }
    });
}

unsafe extern "system" fn proc(window: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_LBUTTONDOWN => {
            with(|a| {
                if let Some(s) = &mut a.select {
                    (s.start, s.now) = (Some(mouse(lp)), mouse(lp));
                }
            });
            SetCapture(window);
        }
        WM_MOUSEMOVE => {
            let moved = with(|a| {
                let s = a.select.as_mut()?;
                let old = std::mem::replace(&mut s.now, mouse(lp));
                Some((s.start?, old))
            });
            if let Some((start, old)) = moved {
                refresh(window, start, old);
                refresh(window, start, mouse(lp));
            }
        }
        WM_LBUTTONUP => {
            ReleaseCapture();
            let start = with(|a| a.select.as_ref().and_then(|s| s.start));
            if let Some(start) = start {
                if is_click(start, mouse(lp)) || box_from_drag(start, mouse(lp)).is_some() {
                    finish(Some(mouse(lp)));
                } else {
                    // 框太小，当没框，接着等
                    with(|a| a.select.as_mut().map(|s| s.start = None));
                    refresh(window, start, mouse(lp));
                }
            }
        }
        WM_RBUTTONDOWN | WM_CLOSE => finish(None),
        WM_KEYDOWN if wp as u16 == VK_ESCAPE => finish(None),
        WM_PAINT => paint(window),
        WM_ERASEBKGND => return 1,
        _ => return DefWindowProcW(window, msg, wp, lp),
    }
    0
}
