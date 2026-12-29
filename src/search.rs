//! 右边那一个输入框：给选中的那条填最大值，也能搜。
//!
//! 选中一条就能直接打字（用户 2026-12-28 定）。边打边填：打了数马上就填上，清空就是不填；
//! 下面的表一直在，列的是选中那种条的，打字时只剩搜到的，点一行就填上。
//! 没打字时先列用过的，再列填好的。上下键选、回车确定，Esc 变回原来的，用过的右键点一下删掉记录。
//! 光标一直在输入框里，点表不抢光标。

use std::ptr::{null, null_mut};

use hp_reader::view::{chosen_by, filled_by, search, Full};
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

use crate::result;
use crate::{text_of, values, wide, with, EM_SETCUEBANNER, EM_SETSEL};

/// 给一条填什么。
#[derive(Clone)]
pub(crate) enum Choice {
    Use(Full),
    /// 不填，写回百分比
    Nothing,
}

pub(crate) struct Search {
    pub edit: HWND,
    pub list: HWND,
    /// 表的每一行是什么，是不是记录
    rows: Vec<(Choice, bool)>,
    /// 人打过字；没打过时框里是现在填的，不拿它去搜
    typed: bool,
    /// 打字以前填的是什么
    before: Option<Full>,
    /// 程序在换字，不是人打的
    filling: bool,
}

/// 建好输入框和它下面的表。
pub(crate) fn build(pane: HWND, font: HFONT) {
    unsafe {
        let make = |class: &str, style: u32| {
            CreateWindowExW(
                WS_EX_CLIENTEDGE,
                wide(class).as_ptr(),
                null(),
                style,
                0,
                0,
                0,
                0,
                pane,
                null_mut(),
                GetModuleHandleW(null()),
                null(),
            )
        };
        let style = WS_CHILD | WS_VISIBLE | ES_AUTOHSCROLL as u32;
        let edit = make("EDIT", style);
        let style = WS_CHILD | WS_VISIBLE | WS_VSCROLL | LBS_NOINTEGRALHEIGHT as u32;
        let list = make("LISTBOX", style);
        for child in [edit, list] {
            SendMessageW(child, WM_SETFONT, font as usize, 0);
        }
        SendMessageW(
            edit,
            EM_SETCUEBANNER,
            1,
            wide("输入或搜索").as_ptr() as LPARAM,
        );
        with(|a| {
            a.search = Some(Search {
                edit,
                list,
                rows: Vec::new(),
                typed: false,
                before: None,
                filling: false,
            })
        });
    }
}

/// 光标放进输入框、全选上：接着打字就是换掉。没选中哪条、正在改整张表就不用。
pub(crate) fn ready() {
    if result::table_open() || result::chosen_group().is_none() {
        return;
    }
    if let Some(edit) = with(|a| a.search.as_ref().map(|s| s.edit)) {
        unsafe {
            SetFocus(edit);
            SendMessageW(edit, EM_SETSEL, 0, -1);
        }
    }
}

/// 输入框里写上选中的那条现在填的，下面的表换成那种条的。
pub(crate) fn refresh() {
    let text = result::chosen_full().map_or(String::new(), |f| f.text());
    let edit = with(|a| {
        let s = a.search.as_mut()?;
        (s.typed, s.filling) = (false, true);
        Some(s.edit)
    });
    if let Some(edit) = edit {
        unsafe { SetWindowTextW(edit, wide(&text).as_ptr()) };
        with(|a| a.search.as_mut().map(|s| s.filling = false));
        list();
    }
}

/// 人打了字：说清楚了就马上填上，同时重新搜。
pub(crate) fn changed() {
    let now = result::chosen_full();
    let before = with(|a| {
        let s = a.search.as_mut().filter(|s| !s.filling)?;
        if !s.typed {
            (s.typed, s.before) = (true, now);
        }
        Some(s.before.clone())
    });
    let Some(before) = before else {
        return;
    };
    if let Some(full) = live() {
        result::fill(full);
    } else {
        result::fill(before); // 名字才打到一半，先不动
    }
    if result::chosen_group().is_none() {
        result::say("先点一条");
    }
    list();
}

/// 打的字说清楚了要填什么；没说清楚是 `None`。
fn live() -> Option<Option<Full>> {
    let group = result::chosen_group()?;
    filled_by(&query(), &values::listed(group), &values::recent(group))
}

/// 打完了（点了别处或按了回车）：填的数记下来，框里换成填好的。
pub(crate) fn finish() {
    let before = with(|a| {
        let s = a.search.as_mut().filter(|s| s.typed)?;
        s.typed = false;
        Some(s.before.take())
    });
    let Some(before) = before else {
        return;
    };
    let now = result::chosen_full();
    if now != before {
        result::picked(now.map_or(Choice::Nothing, Choice::Use));
    }
    refresh();
}

/// 打的字；没打过就是空的。
fn query() -> String {
    let edit = with(|a| a.search.as_ref().filter(|s| s.typed).map(|s| s.edit));
    edit.map(text_of).unwrap_or_default()
}

/// 表里列出对得上的；现在填着的那一行亮着。没选中哪条就是空的。
fn list() {
    let Some((list, typed)) = with(|a| a.search.as_ref().map(|s| (s.list, s.typed))) else {
        return;
    };
    let now = result::chosen_full();
    let mut rows: Vec<(Choice, bool)> = Vec::new();
    if let Some(group) = result::chosen_group() {
        let recent = values::recent(group);
        let found = search(&query(), &values::listed(group), &recent);
        rows.extend(found.into_iter().map(|full| {
            let used = recent.contains(&full);
            (Choice::Use(full), used)
        }));
        if !typed && now.is_some() {
            rows.push((Choice::Nothing, false));
        }
    }
    let is_now = |r: &(Choice, bool)| matches!(&r.0, Choice::Use(f) if Some(f) == now.as_ref());
    let at = rows.iter().position(is_now).filter(|_| !typed);
    unsafe {
        SendMessageW(list, WM_SETREDRAW, 0, 0);
        SendMessageW(list, LB_RESETCONTENT, 0, 0);
        for (choice, _) in &rows {
            let text = match choice {
                Choice::Use(full) => full.text(),
                Choice::Nothing => "不填".into(),
            };
            SendMessageW(list, LB_ADDSTRING, 0, wide(&text).as_ptr() as LPARAM);
        }
        if let Some(at) = at {
            SendMessageW(list, LB_SETCURSEL, at, 0);
        }
        SendMessageW(list, WM_SETREDRAW, 1, 0);
        InvalidateRect(list, null(), 1);
    }
    with(|a| a.search.as_mut().map(|s| s.rows = rows));
}

/// 点了表里的一行：填上，输入框里换成填好的。
fn pick(choice: Choice) {
    with(|a| a.search.as_mut().map(|s| s.typed = false));
    let same = match (&choice, result::chosen_full()) {
        (Choice::Use(new), Some(old)) => *new == old,
        (Choice::Nothing, old) => old.is_none(),
        _ => false,
    };
    if !same {
        result::picked(choice);
    }
    refresh();
    ready();
}

/// 回车：用上下键选中的；没选就是打的那个，没说清楚就用搜到的第一个。
fn enter(list: HWND) {
    let row = unsafe { SendMessageW(list, LB_GETCURSEL, 0, 0) };
    if let Some(choice) = choice_at(row) {
        return pick(choice);
    }
    let typed = with(|a| a.search.as_ref().is_some_and(|s| s.typed));
    if !typed || live().is_some() {
        finish();
        return ready();
    }
    let Some(group) = result::chosen_group() else {
        return result::say("先点一条");
    };
    match chosen_by(&query(), &values::listed(group), &values::recent(group)) {
        Some(full) => pick(Choice::Use(full)),
        None => result::say("没搜到"),
    }
}

fn choice_at(row: isize) -> Option<Choice> {
    let row = usize::try_from(row).ok()?;
    with(|a| Some(a.search.as_ref()?.rows.get(row)?.0.clone()))
}

/// 鼠标点的是表里第几行；点在最后一行下面就是 `None`。
fn row_under(list: HWND, at: LPARAM) -> Option<isize> {
    let found = unsafe { SendMessageW(list, LB_ITEMFROMPOINT, 0, at) };
    (found >> 16 == 0).then_some(found)
}

/// 右键点了一条记录：不再记着它。
fn forget(row: isize) {
    let gone = with(|a| {
        let (choice, used) = a.search.as_ref()?.rows.get(usize::try_from(row).ok()?)?;
        match choice {
            Choice::Use(full) if *used => Some(full.clone()),
            _ => None,
        }
    });
    if let (Some(full), Some(group)) = (gone, result::chosen_group()) {
        crate::log::write(&format!("删记录：{}", full.text()));
        values::forget(group, &full);
        list();
    }
}

/// 输入框和表上的鼠标、按键；用掉了就返回 `true`，不再往下传。
pub(crate) fn message(msg: &MSG) -> bool {
    let all = with(|a| a.search.as_ref().map(|s| (s.edit, s.list)));
    let Some((edit, list)) = all else {
        return false;
    };
    unsafe {
        if msg.hwnd == list {
            let row = || row_under(list, msg.lParam);
            match msg.message {
                // 填过的会挪到最上面，连点两下的第二下已经是别的了，不算
                WM_LBUTTONDBLCLK => {}
                WM_LBUTTONDOWN => {
                    if let Some(choice) = row().and_then(choice_at) {
                        pick(choice);
                    }
                }
                WM_RBUTTONDOWN => {
                    if let Some(row) = row() {
                        forget(row);
                    }
                }
                _ => return false,
            }
            return true;
        }
        if msg.hwnd != edit {
            return false;
        }
        match (msg.message, msg.wParam as u16) {
            (WM_LBUTTONDOWN, _) => {
                let first = GetFocus() != edit;
                if first {
                    SetFocus(edit);
                    SendMessageW(edit, EM_SETSEL, 0, -1); // 全选上，直接打就是换掉
                }
                return first;
            }
            (WM_KEYDOWN, VK_ESCAPE) => {
                let before = with(|a| {
                    let s = a.search.as_mut().filter(|s| s.typed)?;
                    s.typed = false;
                    Some(s.before.take())
                });
                if let Some(before) = before {
                    result::fill(before);
                    refresh();
                    ready();
                } else {
                    result::stop_editing();
                    result::focus();
                }
            }
            (WM_KEYDOWN, VK_RETURN) => enter(list),
            (WM_KEYDOWN, k @ (VK_UP | VK_DOWN)) => {
                let now = SendMessageW(list, LB_GETCURSEL, 0, 0); // 还没选时是 -1
                let all = SendMessageW(list, LB_GETCOUNT, 0, 0);
                if all > 0 {
                    let to = if k == VK_DOWN { now + 1 } else { now - 1 };
                    SendMessageW(list, LB_SETCURSEL, to.clamp(0, all - 1) as usize, 0);
                }
            }
            _ => return false,
        }
    }
    true
}
