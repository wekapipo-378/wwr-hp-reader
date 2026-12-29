//! 点画面上的编号后在旁边弹出的小格子，填新序号。回车确定，Esc 或点别处关掉。
//! 还有右键点一条弹出的菜单：选它是哪一种、改整条长度、固定位置、删除。

use std::ptr::{null, null_mut};

use hp_reader::detect::Kind;
use hp_reader::view::same_kind;
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

use crate::result;
use crate::{no_fade, register, scaled, text_of, wide, with, EM_SETSEL};

const WIDTH: i32 = 80;
const HEIGHT: i32 = 30;

pub(crate) struct Picker {
    window: HWND,
    edit: HWND,
    /// 给第几条改
    bar: usize,
    ask: Ask,
}

/// 格子里填的是什么
#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Ask {
    Number,
    /// 整条多长，像素
    Length,
}

/// 右键菜单里选了什么
pub(crate) enum Do {
    Kind(Kind),
    /// 改整条长度
    Length,
    /// 固定，或者取消固定
    Pin,
    Remove,
}

const KINDS: [(Kind, &str); 5] = [
    (Kind::Enemy, "敌人血条"),
    (Kind::Operator, "干员血条"),
    (Kind::Skill { active: false }, "技力条"),
    (Kind::Skill { active: true }, "技能条"),
    (Kind::Boss, "其他"),
];

/// 在鼠标旁边弹出一条的菜单，它现在是 `now` 这种、整条 `total` 像素。没选就是 `None`。
pub(crate) fn menu(owner: HWND, now: Kind, pinned: bool, total: Option<i32>) -> Option<Do> {
    const PIN: usize = 11;
    const REMOVE: usize = 12;
    const LENGTH: usize = 13;
    let chosen = unsafe {
        let menu = CreatePopupMenu();
        for (id, (kind, text)) in KINDS.iter().enumerate() {
            let mark = if same_kind(*kind, now) {
                MF_CHECKED
            } else {
                MF_UNCHECKED
            };
            AppendMenuW(menu, MF_STRING | mark, id + 1, wide(text).as_ptr());
        }
        AppendMenuW(menu, MF_SEPARATOR, 0, null());
        let pin = if pinned {
            "取消固定"
        } else {
            "固定位置"
        };
        let length = match total {
            Some(total) => format!("整条长度：{total} 像素"),
            None => "整条长度".into(),
        };
        AppendMenuW(menu, MF_STRING, LENGTH, wide(&length).as_ptr());
        for (id, text) in [(PIN, pin), (REMOVE, "删除")] {
            AppendMenuW(menu, MF_STRING, id, wide(text).as_ptr());
        }
        track(menu, owner)
    };
    match chosen {
        PIN => Some(Do::Pin),
        REMOVE => Some(Do::Remove),
        LENGTH => Some(Do::Length),
        id => KINDS.get(id.checked_sub(1)?).map(|k| Do::Kind(k.0)),
    }
}

/// 在鼠标旁边弹出加一条的菜单，选要加哪一种。没选就是 `None`。
pub(crate) fn new_menu(owner: HWND) -> Option<Kind> {
    let chosen = unsafe {
        let menu = CreatePopupMenu();
        for (id, (_, text)) in KINDS.iter().enumerate() {
            let text = wide(&format!("加{text}"));
            AppendMenuW(menu, MF_STRING, id + 1, text.as_ptr());
        }
        track(menu, owner)
    };
    KINDS.get(chosen.checked_sub(1)?).map(|k| k.0)
}

/// 弹出菜单，等人选完；没选是 0。
unsafe fn track(menu: HMENU, owner: HWND) -> usize {
    let mut at = POINT { x: 0, y: 0 };
    GetCursorPos(&mut at);
    let how = TPM_RETURNCMD | TPM_NONOTIFY | TPM_RIGHTBUTTON;
    let chosen = TrackPopupMenu(menu, how, at.x, at.y, 0, owner, null());
    DestroyMenu(menu);
    usize::try_from(chosen).unwrap_or(0)
}

/// 给第 `bar` 条改序号或者整条长度，现在是 `now`。在鼠标旁边弹出来。
pub(crate) fn number(owner: HWND, font: HFONT, bar: usize, now: usize, ask: Ask) {
    close();
    let class = register("WWRHpPick", Some(proc), IDC_ARROW);
    unsafe {
        let window = CreateWindowExW(
            WS_EX_TOOLWINDOW,
            class.as_ptr(),
            null(),
            WS_POPUP | WS_BORDER | WS_CLIPCHILDREN,
            0,
            0,
            10,
            10,
            owner,
            null_mut(),
            GetModuleHandleW(null()),
            null(),
        );
        if window.is_null() {
            return crate::log::write("改序号的格子建不起来");
        }
        no_fade(window);
        let s = |v| scaled(window, v);
        let (w, h) = (s(WIDTH), s(HEIGHT) + 2);
        let edit = CreateWindowExW(
            WS_EX_CLIENTEDGE,
            wide("EDIT").as_ptr(),
            wide(&now.to_string()).as_ptr(),
            WS_CHILD | WS_VISIBLE | ES_AUTOHSCROLL as u32,
            0,
            0,
            w - 2,
            h - 2,
            window,
            null_mut(),
            GetModuleHandleW(null()),
            null(),
        );
        SendMessageW(edit, WM_SETFONT, font as usize, 0);
        SendMessageW(edit, EM_SETSEL, 0, -1);

        // 放在鼠标右下，屏幕边上放不下就往回挪
        let mut at = POINT { x: 0, y: 0 };
        GetCursorPos(&mut at);
        let mut info: MONITORINFO = std::mem::zeroed();
        info.cbSize = size_of::<MONITORINFO>() as u32;
        GetMonitorInfoW(MonitorFromPoint(at, MONITOR_DEFAULTTONEAREST), &mut info);
        let work = info.rcWork;
        let x = (at.x + s(8)).min(work.right - w).max(work.left);
        let y = (at.y + s(12)).min(work.bottom - h).max(work.top);
        with(|a| {
            a.picker = Some(Picker {
                window,
                edit,
                bar,
                ask,
            })
        });
        SetWindowPos(window, null_mut(), x, y, w, h, SWP_NOZORDER);
        ShowWindow(window, SW_SHOW);
        SetFocus(edit);
    }
}

pub(crate) fn close() {
    if let Some(p) = with(|a| a.picker.take()) {
        unsafe { DestroyWindow(p.window) };
    }
}

/// 格子里按的键；用掉了就返回 `true`，不再往下传。
pub(crate) fn key(msg: &MSG) -> bool {
    let Some((edit, bar, ask)) = with(|a| a.picker.as_ref().map(|p| (p.edit, p.bar, p.ask))) else {
        return false;
    };
    if msg.message != WM_KEYDOWN || msg.hwnd != edit {
        return false;
    }
    match msg.wParam as u16 {
        VK_ESCAPE => close(),
        VK_RETURN => match text_of(edit).trim().parse() {
            Ok(number @ 1..=999) if ask == Ask::Number => {
                close();
                result::renumbered(bar, number);
            }
            Ok(total @ 10..=4000) if ask == Ask::Length => {
                close();
                result::length_typed(bar, total as i32);
            }
            _ => {
                // 看不懂：不关，全选上让人重打
                result::say(match ask {
                    Ask::Number => "序号要填 1 到 999",
                    Ask::Length => "长度要填 10 到 4000",
                });
                unsafe { SendMessageW(edit, EM_SETSEL, 0, -1) };
            }
        },
        _ => return false,
    }
    true
}

unsafe extern "system" fn proc(window: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        // 点了别处。这时系统还没处理完，不能马上关
        WM_ACTIVATE if wp as u32 & 0xffff == WA_INACTIVE => {
            PostMessageW(window, WM_CLOSE, 0, 0);
        }
        WM_DESTROY => {
            // 结果窗口关了会带着它一起关
            with(|a| a.picker = a.picker.take().filter(|p| p.window != window));
        }
        _ => return DefWindowProcW(window, msg, wp, lp),
    }
    0
}
