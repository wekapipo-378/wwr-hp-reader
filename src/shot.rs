//! 截下所有显示器的画面，留在内存里：识别直接读像素，窗口直接拿它画。

use std::path::Path;
use std::ptr::{null, null_mut};

use hp_reader::detect::Image;
use windows::core::HSTRING;
use windows::Win32::Foundation::GENERIC_READ;
use windows::Win32::Graphics::Imaging::*;
use windows::Win32::System::Com::*;
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

pub struct Shot {
    pub dc: HDC,
    bitmap: HBITMAP,
    old: HGDIOBJ,
    pixels: *const u8,
    /// 所有显示器合起来的左上角（主屏左上角是 0, 0，副屏在左边时是负数）
    pub left: i32,
    pub top: i32,
    pub width: i32,
    pub height: i32,
    /// 拖进来、粘贴进来的图片，不是屏幕上的
    pub is_picture: bool,
}

/// 再大的图片不看：八千乘四千的两倍，免得内存不够。
const MOST_PIXELS: i64 = 64_000_000;

impl Shot {
    /// 一张这么大的空画面。
    fn blank(width: i32, height: i32) -> Result<Self, String> {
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
            let screen = GetDC(null_mut());
            if screen.is_null() {
                return Err("拿不到屏幕画面".into());
            }
            let mut pixels = null_mut();
            let bitmap =
                CreateDIBSection(screen, &info, DIB_RGB_COLORS, &mut pixels, null_mut(), 0);
            if bitmap.is_null() || pixels.is_null() {
                ReleaseDC(null_mut(), screen);
                return Err(format!("内存不够放 {width}×{height} 的截图"));
            }
            let dc = CreateCompatibleDC(screen);
            let old = SelectObject(dc, bitmap);
            ReleaseDC(null_mut(), screen);
            Ok(Self {
                dc,
                bitmap,
                old,
                pixels: pixels.cast(),
                left: 0,
                top: 0,
                width,
                height,
                is_picture: false,
            })
        }
    }

    pub fn take() -> Result<Self, String> {
        unsafe {
            let left = GetSystemMetrics(SM_XVIRTUALSCREEN);
            let top = GetSystemMetrics(SM_YVIRTUALSCREEN);
            let width = GetSystemMetrics(SM_CXVIRTUALSCREEN);
            let height = GetSystemMetrics(SM_CYVIRTUALSCREEN);
            let mut shot = Self::blank(width, height)?;
            (shot.left, shot.top) = (left, top);
            let screen = GetDC(null_mut());
            if screen.is_null() {
                return Err("拿不到屏幕画面".into());
            }
            let ok = BitBlt(
                shot.dc,
                0,
                0,
                width,
                height,
                screen,
                left,
                top,
                SRCCOPY | CAPTUREBLT,
            );
            let error = std::io::Error::last_os_error();
            GdiFlush();
            ReleaseDC(null_mut(), screen);
            if ok == 0 {
                return Err(error.to_string());
            }
            Ok(shot)
        }
    }

    fn blank_picture(width: i32, height: i32) -> Result<Self, String> {
        if width < 1 || height < 1 {
            return Err("图片是空的".into());
        }
        if i64::from(width) * i64::from(height) > MOST_PIXELS {
            return Err(format!("{width}×{height} 太大了"));
        }
        let mut shot = Self::blank(width, height)?;
        shot.is_picture = true;
        Ok(shot)
    }

    /// 图片文件里的画面，用系统自带的解码；透明的地方是黑的。
    pub fn of_file(path: &Path) -> Result<Self, String> {
        // 系统没有这种图片的解码，或者根本不是图片
        const UNKNOWN: [u32; 2] = [0x8898_2f50, 0x8898_2f07];
        let told = |e: windows::core::Error| {
            if UNKNOWN.contains(&(e.code().0 as u32)) {
                "不是图片，或者系统不认识这种图片".into()
            } else {
                e.message()
            }
        };
        unsafe {
            // 已经准备过了也会返回成功；真的不行，下一步会说
            let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
            let factory: IWICImagingFactory =
                CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)
                    .map_err(told)?;
            let name = HSTRING::from(path);
            let decoder = factory
                .CreateDecoderFromFilename(
                    &name,
                    None,
                    GENERIC_READ,
                    WICDecodeMetadataCacheOnDemand,
                )
                .map_err(told)?;
            let frame = decoder.GetFrame(0).map_err(told)?;
            let picture =
                WICConvertBitmapSource(&GUID_WICPixelFormat32bppPBGRA, &frame).map_err(told)?;
            let (mut w, mut h) = (0, 0);
            picture.GetSize(&mut w, &mut h).map_err(told)?;
            let size = |v: u32| i32::try_from(v).unwrap_or(i32::MAX);
            let shot = Self::blank_picture(size(w), size(h))?;
            let bytes = w as usize * h as usize * 4;
            let to = std::slice::from_raw_parts_mut(shot.pixels.cast_mut(), bytes);
            picture
                .CopyPixels(std::ptr::null(), w * 4, to)
                .map_err(told)?;
            Ok(shot)
        }
    }

    /// 剪贴板里的图片。
    pub fn of_bitmap(bitmap: HGDIOBJ) -> Result<Self, String> {
        unsafe {
            let mut info: BITMAP = std::mem::zeroed();
            let size = size_of::<BITMAP>() as i32;
            if GetObjectW(bitmap, size, (&raw mut info).cast()) == 0 {
                return Err("剪贴板里的图片读不了".into());
            }
            let shot = Self::blank_picture(info.bmWidth, info.bmHeight)?;
            let from = CreateCompatibleDC(null_mut());
            let old = SelectObject(from, bitmap);
            let (w, h) = (shot.width, shot.height);
            let ok = !old.is_null() && BitBlt(shot.dc, 0, 0, w, h, from, 0, 0, SRCCOPY) != 0;
            GdiFlush();
            SelectObject(from, old);
            DeleteDC(from);
            if ok {
                Ok(shot)
            } else {
                Err("剪贴板里的图片读不了".into())
            }
        }
    }

    /// 一样大、一样位置的画面，颜色换成 `data`：一行接一行，每个像素蓝、绿、红。
    pub fn repainted(&self, data: &[u8]) -> Result<Self, String> {
        let mut shot = Self::blank(self.width, self.height)?;
        (shot.left, shot.top, shot.is_picture) = (self.left, self.top, self.is_picture);
        let size = self.width as usize * self.height as usize;
        assert_eq!(data.len(), size * 3, "画面大小对不上");
        let to = unsafe { std::slice::from_raw_parts_mut(shot.pixels.cast_mut(), size * 4) };
        for (to, from) in to
            .as_chunks_mut::<4>()
            .0
            .iter_mut()
            .zip(data.as_chunks::<3>().0)
        {
            to[..3].copy_from_slice(from);
        }
        Ok(shot)
    }

    pub fn image(&self) -> Image<'_> {
        let (w, h) = (self.width as usize, self.height as usize);
        // 32 位图每行正好 4×宽，没有补齐
        Image::new(
            unsafe { std::slice::from_raw_parts(self.pixels, w * h * 4) },
            w,
            h,
            4,
        )
    }
}

impl Drop for Shot {
    fn drop(&mut self) {
        unsafe {
            SelectObject(self.dc, self.old);
            DeleteDC(self.dc);
            DeleteObject(self.bitmap);
        }
    }
}

/// 先画到内存里再一次贴上去，拖动时不闪。`paint` 里用的是窗口坐标。
pub(crate) fn paint_buffered(
    window: windows_sys::Win32::Foundation::HWND,
    paint: impl FnOnce(HDC),
) {
    unsafe {
        let mut ps: PAINTSTRUCT = std::mem::zeroed();
        let target = BeginPaint(window, &mut ps);
        let r = ps.rcPaint;
        let (w, h) = (r.right - r.left, r.bottom - r.top);
        if w > 0 && h > 0 {
            let dc = CreateCompatibleDC(target);
            let bitmap = CreateCompatibleBitmap(target, w, h);
            let old = SelectObject(dc, bitmap);
            SetViewportOrgEx(dc, -r.left, -r.top, null_mut());
            paint(dc);
            SetViewportOrgEx(dc, 0, 0, null_mut());
            BitBlt(target, r.left, r.top, w, h, dc, 0, 0, SRCCOPY);
            SelectObject(dc, old);
            DeleteObject(bitmap);
            DeleteDC(dc);
        }
        EndPaint(window, &ps);
    }
}

/// 只画边框的长方形。
pub(crate) fn frame(dc: HDC, x0: i32, y0: i32, x1: i32, y1: i32, width: i32, color: u32) {
    unsafe {
        let pen = CreatePen(PS_SOLID, width, color);
        let old_pen = SelectObject(dc, pen);
        let old_brush = SelectObject(dc, GetStockObject(NULL_BRUSH));
        Rectangle(dc, x0, y0, x1, y1);
        SelectObject(dc, old_brush);
        SelectObject(dc, old_pen);
        DeleteObject(pen);
    }
}

pub(crate) fn line(dc: HDC, from: (i32, i32), to: (i32, i32), color: u32) {
    unsafe {
        let pen = CreatePen(PS_SOLID, 1, color);
        let old_pen = SelectObject(dc, pen);
        MoveToEx(dc, from.0, from.1, null_mut());
        LineTo(dc, to.0, to.1);
        SelectObject(dc, old_pen);
        DeleteObject(pen);
    }
}

pub(crate) fn fill(dc: HDC, x0: i32, y0: i32, x1: i32, y1: i32, color: u32) {
    unsafe {
        let brush = CreateSolidBrush(color);
        let rect = windows_sys::Win32::Foundation::RECT {
            left: x0,
            top: y0,
            right: x1,
            bottom: y1,
        };
        FillRect(dc, &rect, brush);
        DeleteObject(brush);
    }
}

pub(crate) fn font(pixels: i32, bold: bool) -> HFONT {
    let name = crate::wide("Microsoft YaHei UI");
    let weight = if bold { FW_BOLD } else { FW_NORMAL } as i32;
    unsafe {
        CreateFontW(
            -pixels,
            0,
            0,
            0,
            weight,
            0,
            0,
            0,
            DEFAULT_CHARSET as u32,
            OUT_DEFAULT_PRECIS as u32,
            CLIP_DEFAULT_PRECIS as u32,
            CLEARTYPE_QUALITY as u32,
            0,
            if name.is_empty() {
                null()
            } else {
                name.as_ptr()
            },
        )
    }
}
