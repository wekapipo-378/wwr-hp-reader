//! 右下角时钟旁边的小图标：左键打开窗口，右键有菜单。最小化的窗口收在这里。

use std::ptr::null;

use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::Shell::*;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

use crate::{log, wide, with, TITLE};

/// 图标被点时发给主窗口的消息
pub(crate) const CLICKED: u32 = WM_APP + 1;

/// 菜单里选了什么。
pub(crate) enum Picked {
    Select,
    Open,
    About,
    Exit,
}

fn data(main: HWND) -> NOTIFYICONDATAW {
    let mut data = NOTIFYICONDATAW {
        cbSize: size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: main,
        uID: 1,
        uFlags: NIF_MESSAGE | NIF_ICON | NIF_TIP,
        uCallbackMessage: CLICKED,
        hIcon: unsafe { LoadIconW(GetModuleHandleW(null()), 1 as _) },
        ..Default::default()
    };
    let tip = wide(TITLE);
    data.szTip[..tip.len()].copy_from_slice(&tip);
    data
}

/// 放上图标。放不上的话最小化就不收起来，不然窗口找不回来。
pub(crate) fn add(main: HWND) {
    let works = unsafe { Shell_NotifyIconW(NIM_ADD, &data(main)) } != 0;
    if !works {
        log::write("右下角图标放不上");
    }
    with(|a| a.tray = works);
}

pub(crate) fn remove(main: HWND) {
    if with(|a| std::mem::take(&mut a.tray)) {
        unsafe { Shell_NotifyIconW(NIM_DELETE, &data(main)) };
    }
}

/// 桌面程序重启后图标会没，它会广播这个消息，收到要重新放。
pub(crate) fn comes_back(main: HWND) -> u32 {
    unsafe {
        let msg = RegisterWindowMessageW(wide("TaskbarCreated").as_ptr());
        // 用管理员身份打开时，系统默认拦下普通程序发来的消息
        ChangeWindowMessageFilterEx(main, msg, MSGFLT_ALLOW, std::ptr::null_mut());
        msg
    }
}

pub(crate) fn menu(main: HWND) -> Option<Picked> {
    unsafe {
        let menu = CreatePopupMenu();
        for (id, text) in [(1, "框选"), (2, "打开"), (4, "关于"), (3, "退出")] {
            AppendMenuW(menu, MF_STRING, id, wide(text).as_ptr());
        }
        SetMenuDefaultItem(menu, 2, 0);
        let mut at = POINT { x: 0, y: 0 };
        GetCursorPos(&mut at);
        SetForegroundWindow(main); // 不这样的话点别处菜单不会关
        let how = TPM_RETURNCMD | TPM_NONOTIFY | TPM_RIGHTBUTTON;
        let chosen = TrackPopupMenu(menu, how, at.x, at.y, 0, main, null());
        DestroyMenu(menu);
        match chosen {
            1 => Some(Picked::Select),
            2 => Some(Picked::Open),
            3 => Some(Picked::Exit),
            4 => Some(Picked::About),
            _ => None,
        }
    }
}
