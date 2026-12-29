//! 拖到窗口上的图片文件、按 Ctrl+V 粘贴的图片：整张拿来识别，和框了一整块屏幕一样。

use std::path::PathBuf;
use std::ptr::null_mut;

use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::System::DataExchange::*;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;
use windows_sys::Win32::UI::Shell::*;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

use crate::shot::Shot;
use crate::{log, result, tell, with};

// windows-sys 把这几个放在没启用的模块里
const CF_BITMAP: u32 = 2;
const CF_UNICODETEXT: u32 = 13;
const CF_HDROP: u32 = 15;
/// 拖文件时系统用它把文件名送过来，没有公开的名字
const WM_COPYGLOBALDATA: u32 = 0x49;

/// 让主窗口能接文件。自己是管理员，资源管理器不是，默认会被系统拦下，只放开拖文件要的这两种。
pub(crate) fn accept(main: HWND) {
    unsafe {
        for message in [WM_DROPFILES, WM_COPYGLOBALDATA] {
            if ChangeWindowMessageFilterEx(main, message, MSGFLT_ALLOW, null_mut()) == 0 {
                let why = std::io::Error::last_os_error();
                log::write(&format!("拖文件没放开 {message:#x}：{why}"));
            }
        }
        DragAcceptFiles(main, 1);
    }
}

fn files(drop: HDROP) -> Vec<PathBuf> {
    unsafe {
        let count = DragQueryFileW(drop, u32::MAX, null_mut(), 0);
        let one = |i| {
            let n = DragQueryFileW(drop, i, null_mut(), 0);
            let mut name = vec![0u16; n as usize + 1];
            let n = DragQueryFileW(drop, i, name.as_mut_ptr(), n + 1);
            String::from_utf16_lossy(&name[..n as usize]).into()
        };
        (0..count).map(one).collect()
    }
}

/// 有文件拖到窗口上了。
pub(crate) fn dropped(drop: HDROP) {
    let all = files(drop);
    unsafe { DragFinish(drop) };
    // 正在框选时主窗口藏着，本来就拖不进来
    if !with(|a| a.busy) {
        open(&all).unwrap_or_else(|why| complain(&why));
    }
}

/// 打开第一张；`Err` 是要告诉人的话。
fn open(files: &[PathBuf]) -> Result<(), String> {
    let Some(first) = files.first() else {
        return Err("没有拿到文件".into());
    };
    let name = first.file_name().unwrap_or_default().to_string_lossy();
    let shot = Shot::of_file(first).map_err(|why| format!("打不开 {name}：{why}"))?;
    let note = match files.len() {
        1 => String::new(),
        n => format!("一次只看一张，{n} 张里打开了 {name}"),
    };
    log::write(&format!("图片文件 {}×{}", shot.width, shot.height));
    crate::opened(shot, &note);
    Ok(())
}

fn complain(why: &str) {
    log::write(why);
    if with(|a| a.result.is_some()) {
        result::say(why);
    } else {
        tell(why);
    }
}

/// 是不是按了 Ctrl+V 要贴图片；是的话已经办了。
pub(crate) fn key(msg: &MSG) -> bool {
    let down = |key| unsafe { GetKeyState(i32::from(key)) } < 0;
    if msg.message != WM_KEYDOWN || msg.wParam != usize::from(b'V') {
        return false;
    }
    if !down(VK_CONTROL) || down(VK_SHIFT) || down(VK_MENU) {
        return false;
    }
    let main = with(|a| a.main).unwrap_or_default();
    if msg.hwnd != main && unsafe { IsChild(main, msg.hwnd) } == 0 || with(|a| a.busy) {
        return false;
    }
    let has = |format| unsafe { IsClipboardFormatAvailable(format) } != 0;
    // 光标在输入框里，有字就照常贴字
    if is_edit(msg.hwnd) && (has(CF_UNICODETEXT) || !has(CF_HDROP) && !has(CF_BITMAP)) {
        return false;
    }
    let held = msg.lParam & 1 << 30 != 0; // 按着不放会一直来
    if !held {
        paste(main).unwrap_or_else(|why| complain(&why));
    }
    true
}

fn is_edit(window: HWND) -> bool {
    let mut name = [0u16; 16];
    let n = unsafe { GetClassNameW(window, name.as_mut_ptr(), name.len() as i32) };
    String::from_utf16_lossy(&name[..n.max(0) as usize]).eq_ignore_ascii_case("Edit")
}

/// 复制的是文件就打开文件，不然用复制的图片。
fn paste(main: HWND) -> Result<(), String> {
    let (all, picture) = unsafe {
        if OpenClipboard(main) == 0 {
            return Err("剪贴板正被别的程序用着，再按一次".into());
        }
        let drop = GetClipboardData(CF_HDROP);
        let all = if drop.is_null() {
            Vec::new()
        } else {
            files(drop)
        };
        let bitmap = GetClipboardData(CF_BITMAP);
        let picture = (!bitmap.is_null()).then(|| Shot::of_bitmap(bitmap));
        CloseClipboard();
        (all, picture)
    };
    let of_file = if all.is_empty() {
        Err("剪贴板里没有图片".into())
    } else {
        open(&all)
    };
    match (of_file, picture) {
        (Err(_), Some(picture)) => {
            let shot = picture.map_err(|why| format!("图片贴不了：{why}"))?;
            log::write(&format!("粘贴的图片 {}×{}", shot.width, shot.height));
            crate::opened(shot, "");
            Ok(())
        }
        (done, _) => done,
    }
}
