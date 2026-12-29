//! 右边列表里的字能拖着选中；字和图片放进剪贴板。

use std::ptr::null_mut;

use hp_reader::view::{part_of_line, TextAt};
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::System::DataExchange::*;
use windows_sys::Win32::System::Memory::*;

use crate::picture::Picture;
use crate::wide;

// windows-sys 把这两个放在没启用的模块里
const CF_DIB: u32 = 8;
const CF_UNICODETEXT: u32 = 13;

/// 一行里的一段字，从窗口的第 `left` 列写起。
#[derive(Clone)]
pub(crate) struct Run {
    pub text: String,
    pub font: HFONT,
    pub left: i32,
}

/// 复制出来的一行，各段之间空一格。
pub(crate) fn line(runs: &[Run]) -> String {
    let all: Vec<&str> = runs.iter().map(|r| r.text.as_str()).collect();
    all.join("　")
}

/// 每个字的左边在窗口的第几列，最后再加上末尾的右边。
fn edges(dc: HDC, run: &Run) -> Vec<i32> {
    let text = wide(&run.text);
    let mut ends = vec![0i32; text.len()];
    let mut size = SIZE { cx: 0, cy: 0 };
    unsafe {
        SelectObject(dc, run.font);
        GetTextExtentExPointW(
            dc,
            text.as_ptr(),
            text.len() as i32 - 1,
            0,
            null_mut(),
            ends.as_mut_ptr(),
            &mut size,
        );
    }
    let mut all = vec![run.left];
    let mut units = 0;
    for c in run.text.chars() {
        units += c.len_utf16();
        all.push(run.left + ends[units - 1]);
    }
    all
}

/// 每一段在整行里从第几个字开始，和它的 `edges`。
fn laid(dc: HDC, runs: &[Run]) -> Vec<(usize, Vec<i32>)> {
    let mut from = 0;
    let one = |run: &Run| {
        let here = (from, edges(dc, run));
        from += here.1.len(); // 字数加上中间空的那一格
        here
    };
    runs.iter().map(one).collect()
}

/// 第 `x` 列最靠近第几个字的左边。
pub(crate) fn nearest(dc: HDC, runs: &[Run], x: i32) -> usize {
    let all = laid(dc, runs);
    let each = all.iter().flat_map(|(from, edges)| {
        let one = move |(n, at): (usize, &i32)| ((at - x).abs(), from + n);
        edges.iter().enumerate().map(one)
    });
    each.min().map_or(0, |(_, n)| n)
}

/// 选中的那几段在窗口里的左右。
pub(crate) fn chosen(
    dc: HDC,
    runs: &[Run],
    row: usize,
    selection: (TextAt, TextAt),
) -> Vec<(usize, i32, i32)> {
    let mut found = Vec::new();
    for (k, (from, edges)) in laid(dc, runs).into_iter().enumerate() {
        let last = edges.len() - 1;
        if let Some((a, b)) = part_of_line(row, from + last, selection) {
            let (a, b) = (a.saturating_sub(from), b.saturating_sub(from).min(last));
            if a < b {
                found.push((k, edges[a], edges[b]));
            }
        }
    }
    found
}

/// 把字放进剪贴板，成不成。
pub(crate) fn text(window: HWND, text: &str) -> bool {
    let bytes: Vec<u8> = wide(text).into_iter().flat_map(u16::to_le_bytes).collect();
    put(window, CF_UNICODETEXT, &bytes)
}

/// 把图片放进剪贴板，成不成。
pub(crate) fn picture(window: HWND, image: &Picture) -> bool {
    let line = (3 * image.width).next_multiple_of(4);
    let head = BITMAPINFOHEADER {
        biSize: size_of::<BITMAPINFOHEADER>() as u32,
        biWidth: image.width as i32,
        biHeight: image.height as i32, // 正数 = 第一行在最下面，这样的到处都能粘
        biPlanes: 1,
        biBitCount: 24,
        biCompression: BI_RGB,
        biSizeImage: (line * image.height) as u32,
        biXPelsPerMeter: 0,
        biYPelsPerMeter: 0,
        biClrUsed: 0,
        biClrImportant: 0,
    };
    let head = (&raw const head).cast::<u8>();
    let head = unsafe { std::slice::from_raw_parts(head, size_of::<BITMAPINFOHEADER>()) };
    let mut bytes = head.to_vec();
    for row in image.rgb.chunks_exact(3 * image.width).rev() {
        bytes.extend(
            row.as_chunks::<3>()
                .0
                .iter()
                .flat_map(|p| [p[2], p[1], p[0]]),
        );
        bytes.resize(bytes.len().next_multiple_of(4), 0); // 头是 40 字节，每行补到 4 的倍数
    }
    put(window, CF_DIB, &bytes)
}

fn put(window: HWND, format: u32, bytes: &[u8]) -> bool {
    unsafe {
        if OpenClipboard(window) == 0 {
            return false;
        }
        let memory = GlobalAlloc(GMEM_MOVEABLE, bytes.len());
        let to = if memory.is_null() {
            null_mut()
        } else {
            GlobalLock(memory).cast::<u8>()
        };
        let mut done = false;
        if !to.is_null() {
            std::ptr::copy_nonoverlapping(bytes.as_ptr(), to, bytes.len());
            GlobalUnlock(memory);
            EmptyClipboard();
            done = !SetClipboardData(format, memory).is_null();
        }
        if !done && !memory.is_null() {
            GlobalFree(memory); // 放成功了就归系统管
        }
        CloseClipboard();
        done
    }
}
