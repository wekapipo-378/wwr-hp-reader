//! 上面一行打勾的格子，都存在「settings.ini」里。
//!
//! 「显示误差」写着「开」或「关」；「显示的条」写着露出来的是哪几种（用户 2026-12-29 要的开关）。

use std::ptr::null;

use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

use hp_reader::detect::Kind;

use crate::{result, settings, wide, with, ID_ERRORS, ID_KINDS};

const NAME: &str = "显示误差";
const SHOWN: &str = "显示的条";
/// 几种条，从左到右。
const KINDS: [&str; 5] = ["敌人", "干员", "技力", "技能", "其他"];

/// 每种条藏没藏起来，和 [`KINDS`] 一一对应。
pub(crate) type Hidden = [bool; KINDS.len()];

/// 是 [`KINDS`] 里的第几种。
pub(crate) fn kind_at(kind: Kind) -> usize {
    match kind {
        Kind::Enemy => 0,
        Kind::Operator => 1,
        Kind::Skill { active: false } => 2,
        Kind::Skill { active: true } => 3,
        Kind::Boss => 4,
    }
}

fn set(on: bool) {
    with(|a| a.show_errors = on);
}

/// 还没存过就是不显示。
fn load() -> Result<bool, String> {
    match settings::get(NAME).as_deref().map(str::trim) {
        Some("开") => Ok(true),
        Some("关") | None => Ok(false),
        Some(_) => Err(format!("settings.ini 里的{NAME}不是「开」或「关」\n")),
    }
}

/// 建好这一格。返回它，和读不了时要说的话。
pub(crate) fn check_box(parent: HWND) -> (HWND, String) {
    let (on, note) = match load() {
        Ok(on) => (on, String::new()),
        Err(why) => (false, why),
    };
    set(on);
    (make(parent, NAME, ID_ERRORS, on), note)
}

fn make(parent: HWND, text: &str, id: i32, on: bool) -> HWND {
    unsafe {
        let window = CreateWindowExW(
            0,
            wide("BUTTON").as_ptr(),
            wide(text).as_ptr(),
            WS_CHILD | WS_VISIBLE | WS_TABSTOP | BS_AUTOCHECKBOX as u32,
            0,
            0,
            0,
            0,
            parent,
            id as usize as HMENU,
            GetModuleHandleW(null()),
            null(),
        );
        SendMessageW(window, BM_SETCHECK, usize::from(on), 0);
        window
    }
}

/// 建好每种条的那几格，返回认不出来时要说的话。没存过就是都显示。
pub(crate) fn kind_boxes(parent: HWND) -> String {
    let mut note = String::new();
    let mut hidden = Hidden::default();
    if let Some(text) = settings::get(SHOWN) {
        let words: Vec<&str> = text.split_whitespace().collect();
        if words.iter().all(|w| KINDS.contains(w)) {
            hidden = KINDS.map(|k| !words.contains(&k));
        } else {
            note = format!("settings.ini 里的{SHOWN}看不懂，先都显示\n");
        }
    }
    let boxes = std::array::from_fn(|i| {
        let id = ID_KINDS + i as i32;
        Some(make(parent, KINDS[i], id, !hidden[i]))
    });
    with(|a| (a.hidden, a.kinds) = (hidden, boxes));
    note
}

/// 第 `at` 种点了一下：马上藏起来或露出来，马上存。
pub(crate) fn kind_clicked(at: usize, window: HWND) {
    show_kind(at, unsafe { SendMessageW(window, BM_GETCHECK, 0, 0) } != 0);
}

/// 第 `at` 种露出来或藏起来，格子里的勾也跟着变。
pub(crate) fn show_kind(at: usize, on: bool) {
    let (hidden, window) = with(|a| {
        a.hidden[at] = !on;
        (a.hidden, a.kinds[at])
    });
    if let Some(window) = window {
        unsafe { SendMessageW(window, BM_SETCHECK, usize::from(on), 0) };
    }
    result::hide_kinds(hidden);
    let shown = KINDS.iter().zip(hidden).filter(|(_, h)| !h);
    let shown: Vec<&str> = shown.map(|(k, _)| *k).collect();
    if let Err(why) = settings::set(SHOWN, &shown.join(" ")) {
        crate::log::write(&format!("{SHOWN}存不了：{why}"));
        result::say(&format!("{SHOWN}没存上，下次打开还是原来的"));
    }
}

/// 点了一下：马上换，马上存。
pub(crate) fn clicked(window: HWND) {
    let on = unsafe { SendMessageW(window, BM_GETCHECK, 0, 0) } != 0;
    set(on);
    result::show_errors(on);
    let text = if on { "开" } else { "关" };
    if let Err(why) = settings::set(NAME, text) {
        crate::log::write(&format!("{NAME}存不了：{why}"));
        result::say(&format!("{NAME}没存上，下次打开还是原来的"));
    }
}
