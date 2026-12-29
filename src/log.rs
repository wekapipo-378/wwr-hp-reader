//! 日志：exe 旁边的 `out/logs/hp_<时间>.log`，和 WWR 的放法一样。只留最近的几份。

use std::fs::{create_dir_all, read_dir, remove_file, File};
use std::io::Write;
use std::path::Path;
use std::sync::Mutex;

use windows_sys::Win32::System::SystemInformation::GetLocalTime;

/// 留最近这么多份（用户 2026-12-29 定），打开程序时删掉更早的。
const KEEP: usize = 30;

static LOG: Mutex<Option<File>> = Mutex::new(None);

fn now() -> windows_sys::Win32::Foundation::SYSTEMTIME {
    unsafe {
        let mut t = std::mem::zeroed();
        GetLocalTime(&mut t);
        t
    }
}

/// 建日志文件；建不了时返回原因，程序照样能用。
pub(crate) fn start() -> std::io::Result<()> {
    let exe = std::env::current_exe()?;
    let dir = exe.with_file_name("out").join("logs");
    create_dir_all(&dir)?;
    let t = now();
    let name = format!(
        "hp_{:04}{:02}{:02}_{:02}{:02}{:02}.log",
        t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute, t.wSecond
    );
    let file = File::create(dir.join(name))?;
    *LOG.lock().unwrap_or_else(|e| e.into_inner()) = Some(file);
    match drop_old(&dir) {
        Ok(0) => {}
        Ok(n) => write(&format!("删掉 {n} 份旧日志")),
        Err(why) => write(&format!("旧日志没删掉：{why}")),
    }
    Ok(())
}

/// 是这个程序自己建的日志：`hp_年月日_时分秒.log`。别的文件不碰。
fn is_ours(name: &str) -> bool {
    let time = name
        .strip_prefix("hp_")
        .and_then(|n| n.strip_suffix(".log"));
    time.is_some_and(|t| {
        let digit = |(i, c): (usize, char)| if i == 8 { c == '_' } else { c.is_ascii_digit() };
        t.len() == 15 && t.chars().enumerate().all(digit)
    })
}

/// 只留最近 [`KEEP`] 份，返回删了几份。名字就是时间，按名字排就是按先后排。
fn drop_old(dir: &Path) -> std::io::Result<usize> {
    let mut names = Vec::new();
    for entry in read_dir(dir)? {
        let name = entry?.file_name().to_string_lossy().into_owned();
        if is_ours(&name) {
            names.push(name);
        }
    }
    names.sort_unstable();
    let old = names.len().saturating_sub(KEEP);
    for name in &names[..old] {
        remove_file(dir.join(name))?;
    }
    Ok(old)
}

pub(crate) fn write(text: &str) {
    let t = now();
    if let Some(file) = LOG.lock().unwrap_or_else(|e| e.into_inner()).as_mut() {
        // 日志写不进去（比如盘满了）不该影响看血量
        let _ = writeln!(
            file,
            "{:02}:{:02}:{:02}.{:03} {text}",
            t.wHour, t.wMinute, t.wSecond, t.wMilliseconds
        );
    }
}
