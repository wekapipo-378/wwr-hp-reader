//! 右下角一行一行填最大值的框，和用过哪些的记录，都存在「settings.ini」里。
//!
//! 每种颜色一段，一行一个「名字 最大值」。点了「编辑数值」才露出来，框里是哪一段由上面的标签决定，和选中哪条无关。

use std::io::Result;
use std::ptr::{null, null_mut};

use hp_reader::view::{parse_fulls, Full, Group};
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

use crate::{settings, text_of, wide, with};

const RECENT: &str = "搜索记录";
/// 每种颜色最多记这么多个
const KEEP: usize = 10;

fn name(group: Group) -> &'static str {
    match group {
        Group::Enemy => "怪物血量",
        Group::Operator => "干员血量",
        Group::Charge => "技力",
        Group::Active => "技能时间",
    }
}

/// 改整张表时框上面的几个标签，从左到右。
pub(crate) const TABS: [(Group, &str); 4] = [
    (Group::Enemy, "怪物血量"),
    (Group::Operator, "干员血量"),
    (Group::Charge, "技力"),
    (Group::Active, "技能时长"),
];

/// 还没有结果时框上面写什么。
pub(crate) fn title(group: Group) -> &'static str {
    match group {
        Group::Enemy => "怪物 最大血量",
        Group::Operator => "干员 最大血量",
        Group::Charge => "干员 最大技力",
        Group::Active => "干员 技能时长",
    }
}

/// 存不了要说出来。
fn told(name: &str, done: Result<()>) {
    if let Err(why) = done {
        let text = format!("{name}没存上：{why}");
        crate::log::write(&text);
        crate::result::say(&text);
    }
}

pub(crate) fn edit_box(parent: HWND) -> HWND {
    let style = (ES_MULTILINE | ES_AUTOVSCROLL | ES_WANTRETURN) as u32;
    unsafe {
        CreateWindowExW(
            WS_EX_CLIENTEDGE,
            wide("EDIT").as_ptr(),
            null(),
            WS_CHILD | WS_VISIBLE | WS_TABSTOP | WS_VSCROLL | style,
            0,
            0,
            0,
            0,
            parent,
            null_mut(),
            GetModuleHandleW(null()),
            null(),
        )
    }
}

fn typed() -> String {
    with(|a| a.edit).map(text_of).unwrap_or_default()
}

/// 框里换成这种颜色的，原来的先存好。
pub(crate) fn show(group: Group) {
    let (edit, old) = with(|a| (a.edit, a.group));
    told(name(old), save());
    // 换行统一成输入框用的那种
    let shown = settings::get(name(group)).unwrap_or_default();
    let shown = shown.replace('\n', "\r\n");
    with(|a| {
        a.group = group;
        a.listed = parse_fulls(&shown).0;
        a.saved = Some(shown.clone());
        a.filling = true;
    });
    if let Some(edit) = edit {
        unsafe { SetWindowTextW(edit, wide(&shown).as_ptr()) };
    }
    with(|a| a.filling = false);
}

/// 不改整张表了：存好。
pub(crate) fn leave() {
    told(name(with(|a| a.group)), save());
}

/// 改过才写。
pub(crate) fn save() -> Result<()> {
    let (group, text) = (with(|a| a.group), typed());
    if with(|a| a.saved.as_ref().is_none_or(|saved| *saved == text)) {
        return Ok(());
    }
    settings::set(name(group), &text)?;
    with(|a| a.saved = Some(text));
    Ok(())
}

/// 框里的字变了：填着的条跟着改。
pub(crate) fn changed() {
    if with(|a| a.filling) {
        return; // 是程序在换字，不是人打的
    }
    let (new, bad) = parse_fulls(&typed());
    let (group, old) = with(|a| (a.group, std::mem::replace(&mut a.listed, new.clone())));
    crate::result::list_changed(group, &old, &new, &bad);
}

/// 这种颜色填好了哪些：正在框里的按框里的，别的看存着的。
pub(crate) fn listed(group: Group) -> Vec<Full> {
    if with(|a| a.group) == group {
        return with(|a| a.listed.clone());
    }
    parse_fulls(&settings::get(name(group)).unwrap_or_default()).0
}

/// 记录里的一行：哪种颜色、「名字 最大值」。
fn split_line(line: &str) -> Option<(&str, Full)> {
    let (group, full) = line.trim().split_once(' ')?;
    Some((group, parse_fulls(full).0.pop()?))
}

/// 这种颜色用过哪些，刚用过的在前面。
pub(crate) fn recent(group: Group) -> Vec<Full> {
    let text = settings::get(RECENT).unwrap_or_default();
    let lines = text.lines().filter_map(split_line);
    let mine = lines.filter(|(g, _)| *g == name(group));
    mine.map(|(_, full)| full).collect()
}

/// 去掉这一个；`again` 是再记到最前面，太多了就丢掉最早的。
fn rewrite(group: Group, full: &Full, again: bool) {
    let text = settings::get(RECENT).unwrap_or_default();
    let mut lines: Vec<String> = Vec::new();
    if again {
        lines.push(format!("{} {}", name(group), full.text()));
    }
    let mut count = lines.len();
    for line in text.lines() {
        // 别的颜色的原样留着
        let mine = split_line(line).filter(|(g, _)| *g == name(group));
        count += usize::from(mine.is_some());
        match mine {
            Some((_, old)) if old == *full => count -= 1,
            Some(_) if count > KEEP => {}
            _ => lines.push(line.into()),
        }
    }
    told(RECENT, settings::set(RECENT, &lines.join("\n")));
}

pub(crate) fn remember(group: Group, full: &Full) {
    rewrite(group, full, true);
}

pub(crate) fn forget(group: Group, full: &Full) {
    rewrite(group, full, false);
}
