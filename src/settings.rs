//! 所有设置和填过的数都在 exe 旁边的「settings.ini」一个文件里（用户 2026-12-28 定）。以前一样一个 txt 的，第一次打开时搬进来。

use std::io::{Error, ErrorKind, Result};
use std::path::PathBuf;
use std::ptr::null_mut;

use hp_reader::sections::Sections;
use windows_sys::Win32::UI::Shell::*;

use crate::{log, wide, with};

const FILE: &str = "settings.ini";
/// 以前每样一个文件，文件名就是这一段的名字。
const OLD: [&str; 7] = [
    "快捷键",
    "显示误差",
    "怪物血量",
    "干员血量",
    "技力",
    "技能时间",
    "搜索记录",
];
/// 去掉的功能留下的，不用搬
const USELESS: [&str; 3] = ["显示掉血", "界面缩放", "窗口"];

#[derive(Default)]
pub(crate) struct Settings {
    all: Sections,
    /// 文件在、却读不了：先不写，免得把里面的盖掉
    broken: bool,
}

fn beside(file: &str) -> Result<PathBuf> {
    Ok(std::env::current_exe()?.with_file_name(file))
}

fn read(file: &str) -> Result<Option<String>> {
    match std::fs::read(beside(file)?) {
        Ok(bytes) => match String::from_utf8(bytes) {
            Ok(text) => Ok(Some(text.trim_start_matches('\u{feff}').into())),
            Err(_) => Err(Error::new(ErrorKind::InvalidData, "要用 UTF-8 编码")),
        },
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e),
    }
}

fn load() -> Result<Option<Sections>> {
    let bad = |line| Error::new(ErrorKind::InvalidData, format!("第 {line} 行看不懂"));
    let text = read(FILE)?;
    text.map(|t| Sections::parse(&t).map_err(bad)).transpose()
}

/// 先写到旁边再换过去：写到一半断电，原来的还在。
fn write(all: &Sections) -> Result<()> {
    let new = beside("settings.ini.new")?;
    std::fs::write(&new, all.write())?;
    std::fs::rename(new, beside(FILE)?)
}

/// 打开程序时先读好。返回出了问题要说的话。
pub(crate) fn start() -> String {
    let mut note = String::new();
    let (all, broken) = match load() {
        Ok(Some(all)) => (all, false),
        Ok(None) => (move_in(&mut note), false),
        Err(why) => {
            note = format!("{FILE} 读不了：{why}\n");
            (Sections::default(), true)
        }
    };
    if !note.is_empty() {
        log::write(note.trim_end());
    }
    with(|a| a.settings = Settings { all, broken });
    note
}

/// 把以前那些 txt 搬进来；确实写好了，旧的才进回收站。
fn move_in(note: &mut String) -> Sections {
    let mut all = Sections::default();
    let mut moved: Vec<String> = Vec::new();
    for name in OLD {
        let file = format!("{name}.txt");
        match read(&file) {
            Ok(Some(text)) => {
                all.set(name, &text);
                moved.push(file);
            }
            Ok(None) => {}
            Err(why) => *note += &format!("{file} 没搬过来：{why}\n"),
        }
    }
    if moved.is_empty() {
        return all;
    }
    let same = write(&all)
        .and_then(|()| load())
        .map(|new| new.as_ref() == Some(&all));
    match same {
        Ok(true) => {
            log::write(&format!("搬进 {FILE}：{}", moved.join("、")));
            moved.extend(USELESS.map(|name| format!("{name}.txt")));
            if !recycle(&moved) {
                log::write("旧的 txt 没能放进回收站，留在原处");
            }
        }
        Ok(false) => *note += &format!("{FILE} 写得不对，旧的 txt 没动\n"),
        Err(why) => *note += &format!("{FILE} 存不了：{why}\n"),
    }
    all
}

/// 放进回收站，不是直接删掉。
fn recycle(files: &[String]) -> bool {
    files.iter().all(|file| {
        let Ok(path) = beside(file) else {
            return false;
        };
        if !path.exists() {
            return true;
        }
        let mut from = wide(&path.to_string_lossy());
        from.push(0); // 名单的结尾要两个 0
        let mut how: SHFILEOPSTRUCTW = unsafe { std::mem::zeroed() };
        how.hwnd = null_mut();
        how.wFunc = FO_DELETE;
        how.pFrom = from.as_ptr();
        how.fFlags = (FOF_ALLOWUNDO | FOF_NOCONFIRMATION | FOF_SILENT | FOF_NOERRORUI) as u16;
        unsafe { SHFileOperationW(&mut how) == 0 && how.fAnyOperationsAborted == 0 }
    })
}

/// 还没存过就是没有。
pub(crate) fn get(name: &str) -> Option<String> {
    with(|a| a.settings.all.get(name).map(Into::into))
}

/// 和原来不一样才写。
pub(crate) fn set(name: &str, text: &str) -> Result<()> {
    let (mut all, broken) = with(|a| (a.settings.all.clone(), a.settings.broken));
    let old = all.clone();
    all.set(name, text);
    if all == old {
        return Ok(());
    }
    if broken {
        let why = format!("{FILE} 读不了，先不动它");
        return Err(Error::new(ErrorKind::InvalidData, why));
    }
    write(&all)?;
    with(|a| a.settings.all = all);
    Ok(())
}
