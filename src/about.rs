//! 右下角小图标的右键菜单里的「关于」：版本、作者、主页和项目地址（用户 2026-12-28 定）。

use std::ptr::{null, null_mut};

use windows_sys::core::HRESULT;
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::Controls::*;
use windows_sys::Win32::UI::Shell::ShellExecuteW;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

use crate::{log, wide, TITLE};

/// 英文名，以后建仓库也用它
const ENGLISH: &str = "WWR HP Reader";
const AUTHOR: &str = "威猛先生";
const HOME: &str = "https://space.bilibili.com/440985091";
const PROJECT: &str = "https://github.com/wekapipo-378/wwr-hp-reader";

/// 点了链接：交给桌面去开，浏览器就不会跟着这个程序用管理员身份打开。
unsafe extern "system" fn told(_: HWND, what: u32, _: WPARAM, link: LPARAM, _: isize) -> HRESULT {
    if what as TASKDIALOG_NOTIFICATIONS == TDN_HYPERLINK_CLICKED {
        let (how, desktop) = (wide("open"), wide("explorer.exe"));
        // 传来的是那个链接写的地址，只开自己写的这两个
        let is = |to: &&str| {
            wide(to)
                .iter()
                .enumerate()
                .all(|(i, c)| *(link as *const u16).add(i) == *c)
        };
        let Some(to) = [HOME, PROJECT].into_iter().find(is) else {
            return S_OK;
        };
        let to = wide(&format!("\"{to}\""));
        let done = ShellExecuteW(
            null_mut(),
            how.as_ptr(),
            desktop.as_ptr(),
            to.as_ptr(),
            null(),
            SW_SHOWNORMAL,
        );
        if done as isize <= 32 {
            log::write(&format!("链接打不开：{}", done as isize));
        }
    }
    S_OK
}

pub(crate) fn show(main: HWND) {
    let title = wide("关于");
    let name = wide(&format!("{TITLE} v{}", env!("CARGO_PKG_VERSION")));
    let text = wide(&format!(
        "{ENGLISH}\n\n作者：{AUTHOR}\n主页：<a href=\"{HOME}\">{HOME}</a>\n项目：<a href=\"{PROJECT}\">{PROJECT}</a>"
    ));
    unsafe {
        let mut what: TASKDIALOGCONFIG = std::mem::zeroed();
        what.cbSize = size_of::<TASKDIALOGCONFIG>() as u32;
        // 收在右下角时主窗口看不见，不能挂在它下面
        if IsWindowVisible(main) != 0 {
            what.hwndParent = main;
        }
        what.dwFlags = TDF_ENABLE_HYPERLINKS | TDF_USE_HICON_MAIN | TDF_ALLOW_DIALOG_CANCELLATION;
        what.dwCommonButtons = TDCBF_OK_BUTTON;
        what.pszWindowTitle = title.as_ptr();
        what.Anonymous1.hMainIcon = LoadIconW(GetModuleHandleW(null()), 1 as _);
        what.pszMainInstruction = name.as_ptr();
        what.pszContent = text.as_ptr();
        what.pfCallback = Some(told);
        what.cxWidth = 240; // 项目地址一行放得下
        let done = TaskDialogIndirect(&what, null_mut(), null_mut(), null_mut());
        if done < 0 {
            log::write(&format!("「关于」打不开：{done:#x}"));
        }
    }
}
