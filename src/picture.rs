//! 把标好的画面变成一张图片，另存成 PNG。

use std::io::{BufWriter, Error, Result};
use std::path::{Path, PathBuf};
use std::ptr::{null, null_mut};

use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::System::SystemInformation::GetLocalTime;
use windows_sys::Win32::UI::Controls::Dialogs::*;

use crate::wide;

/// 一行接一行，每个像素是红、绿、蓝。
pub(crate) struct Picture {
    pub width: usize,
    pub height: usize,
    pub rgb: Vec<u8>,
}

/// 在内存里画一张这么大的。
pub(crate) fn draw(width: i32, height: i32, paint: impl FnOnce(HDC)) -> Option<Picture> {
    unsafe {
        let mut info: BITMAPINFO = std::mem::zeroed();
        info.bmiHeader = BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: width,
            biHeight: -height, // 负数 = 第一行在最上面
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB,
            ..std::mem::zeroed()
        };
        let mut pixels = null_mut();
        let bitmap = CreateDIBSection(
            null_mut(),
            &info,
            DIB_RGB_COLORS,
            &mut pixels,
            null_mut(),
            0,
        );
        if bitmap.is_null() || pixels.is_null() {
            return None;
        }
        let dc = CreateCompatibleDC(null_mut());
        let old = SelectObject(dc, bitmap);
        SetBkMode(dc, TRANSPARENT as i32);
        paint(dc);
        GdiFlush();
        let (width, height) = (width as usize, height as usize);
        let all = std::slice::from_raw_parts(pixels.cast::<u8>(), width * height * 4);
        let rgb = all
            .as_chunks::<4>()
            .0
            .iter()
            .flat_map(|p| [p[2], p[1], p[0]])
            .collect();
        SelectObject(dc, old);
        DeleteDC(dc);
        DeleteObject(bitmap);
        Some(Picture { width, height, rgb })
    }
}

/// 问存到哪里；点了取消就是 `None`。
pub(crate) fn ask_path(owner: HWND) -> Option<PathBuf> {
    unsafe {
        let mut now: SYSTEMTIME = std::mem::zeroed();
        GetLocalTime(&mut now);
        let name = format!(
            "显血 {:04}{:02}{:02} {:02}{:02}{:02}.png",
            now.wYear, now.wMonth, now.wDay, now.wHour, now.wMinute, now.wSecond
        );
        let mut file = wide(&name);
        file.resize(1024, 0);
        let filter = wide("PNG 图片\0*.png\0");
        let ending = wide("png");
        let mut ask: OPENFILENAMEW = std::mem::zeroed();
        ask.lStructSize = size_of::<OPENFILENAMEW>() as u32;
        ask.hwndOwner = owner;
        ask.lpstrFilter = filter.as_ptr();
        ask.lpstrFile = file.as_mut_ptr();
        ask.nMaxFile = file.len() as u32;
        ask.lpstrDefExt = ending.as_ptr();
        ask.lpstrTitle = null();
        ask.Flags = OFN_OVERWRITEPROMPT | OFN_NOCHANGEDIR | OFN_PATHMUSTEXIST | OFN_HIDEREADONLY;
        if GetSaveFileNameW(&mut ask) == 0 {
            let why = CommDlgExtendedError();
            if why != 0 {
                crate::log::write(&format!("另存为的窗口打不开：{why:#x}"));
                crate::result::say("另存为的窗口打不开");
            }
            return None;
        }
        let end = file.iter().position(|c| *c == 0)?;
        Some(String::from_utf16_lossy(&file[..end]).into())
    }
}

pub(crate) fn save(image: &Picture, path: &Path) -> Result<()> {
    let file = BufWriter::new(std::fs::File::create(path)?);
    let mut png = png::Encoder::new(file, image.width as u32, image.height as u32);
    png.set_color(png::ColorType::Rgb);
    png.set_depth(png::BitDepth::Eight);
    let mut to = png.write_header().map_err(Error::other)?;
    to.write_image_data(&image.rgb).map_err(Error::other)?;
    to.finish().map_err(Error::other)
}
