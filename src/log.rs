//! 日志：exe 旁边的 `out/logs/hp_<时间>.log`，和 WWR 的放法一样。

use std::fs::{create_dir_all, File};
use std::io::Write;
use std::sync::Mutex;

use windows_sys::Win32::System::SystemInformation::GetLocalTime;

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
    Ok(())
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
