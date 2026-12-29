//! 截的是什么画面：框在游戏窗口里的，固定的条要跟着窗口走。
//!
//! 只问系统「窗口在哪、多大、是谁开的」，不读游戏内存。
//! 自动找游戏，不用人选（用户 2026-12-28 去掉）。

use hp_reader::detect::Rect;
use std::path::Path;
use windows_sys::core::BOOL;
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Graphics::Dwm::*;
use windows_sys::Win32::Graphics::Gdi::ClientToScreen;
use windows_sys::Win32::System::Threading::*;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

use crate::shot::Shot;
use crate::with;

const GAME: &str = "Arknights.exe";
/// 游戏窗口的类型；同一个程序还有别的看不见的小窗口
const GAME_CLASS: &str = "UnityWndClass";

/// 截图那一刻开着的一个窗口。
pub(crate) struct Open {
    exe: String,
    class: String,
    /// 最小化了，屏幕上看不到
    hidden: bool,
    /// 鼠标点得穿、浮在上面的提示层，不算挡住
    see_through: bool,
    outer: RECT,
    /// 不含标题栏和边框
    inner: RECT,
}

fn text(read: impl FnOnce(*mut u16, i32) -> i32) -> String {
    let mut buffer = [0u16; 512];
    let n = read(buffer.as_mut_ptr(), buffer.len() as i32);
    String::from_utf16_lossy(&buffer[..n.max(0) as usize])
}

/// 哪个程序开的，比如「Arknights.exe」。
fn exe_of(process: u32) -> Option<String> {
    unsafe {
        let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, process);
        if handle.is_null() {
            return None;
        }
        let mut buffer = [0u16; 1024];
        let mut n = buffer.len() as u32;
        let ok =
            QueryFullProcessImageNameW(handle, PROCESS_NAME_WIN32, buffer.as_mut_ptr(), &mut n);
        CloseHandle(handle);
        let path = String::from_utf16_lossy(&buffer[..n as usize]);
        let name = Path::new(&path).file_name()?.to_string_lossy().into_owned();
        (ok != 0).then_some(name)
    }
}

/// 藏在别的虚拟桌面里、后台挂着的应用窗口，系统说看得见其实看不见。
fn cloaked(window: HWND) -> bool {
    let mut how = 0u32;
    let size = size_of::<u32>() as u32;
    let to = (&raw mut how).cast();
    unsafe { DwmGetWindowAttribute(window, DWMWA_CLOAKED as u32, to, size) == 0 && how != 0 }
}

unsafe extern "system" fn each(window: HWND, to: LPARAM) -> BOOL {
    let all = &mut *(to as *mut Vec<Open>);
    if IsWindowVisible(window) == 0 || cloaked(window) {
        return 1;
    }
    let mut process = 0;
    GetWindowThreadProcessId(window, &mut process);
    if process == GetCurrentProcessId() {
        return 1;
    }
    let (mut outer, mut inner): (RECT, RECT) = std::mem::zeroed();
    GetWindowRect(window, &mut outer);
    GetClientRect(window, &mut inner);
    let mut corner = POINT { x: 0, y: 0 };
    ClientToScreen(window, &mut corner);
    let inner = RECT {
        left: corner.x,
        top: corner.y,
        right: corner.x + inner.right,
        bottom: corner.y + inner.bottom,
    };
    let style = GetWindowLongPtrW(window, GWL_EXSTYLE) as u32;
    all.push(Open {
        exe: exe_of(process).unwrap_or_default(),
        class: text(|to, n| GetClassNameW(window, to, n)),
        hidden: IsIconic(window) != 0,
        see_through: style & WS_EX_TRANSPARENT != 0,
        outer,
        inner,
    });
    1
}

/// 现在开着的窗口，盖在上面的排前面。
pub(crate) fn all() -> Vec<Open> {
    let mut all: Vec<Open> = Vec::new();
    unsafe { EnumWindows(Some(each), (&raw mut all) as LPARAM) };
    all
}

/// 截的是什么画面。固定的条只在一样的画面上用。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Place {
    kind: PlaceKind,
    size: (i32, i32),
    /// 画面的左上角在截图里的哪里；窗口挪了，固定的条跟着挪
    pub at: (i32, i32),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum PlaceKind {
    Picture,
    Window,
    Screen,
}

impl PlaceKind {
    const NAMES: [(Self, &'static str); 3] = [
        (Self::Picture, "图片"),
        (Self::Window, "窗口"),
        (Self::Screen, "屏幕"),
    ];
}

impl Place {
    /// 存进文件时叫什么。
    pub fn name(&self) -> &'static str {
        let mut names = PlaceKind::NAMES.iter();
        names.find(|n| n.0 == self.kind).map_or("", |n| n.1)
    }

    pub fn size(&self) -> (i32, i32) {
        self.size
    }

    /// 从文件里读回来的；画面现在在哪还不知道，先当在左上角。
    pub fn named(name: &str, size: (i32, i32)) -> Option<Self> {
        let kind = PlaceKind::NAMES.iter().find(|n| n.1 == name)?.0;
        let at = (0, 0);
        Some(Self { kind, size, at })
    }

    pub fn of(shot: &Shot, region: Rect) -> Self {
        let whole = (shot.width, shot.height);
        let (kind, size, at) = match inner_under(shot, region) {
            _ if shot.is_picture => (PlaceKind::Picture, whole, (0, 0)),
            Some(r) => (
                PlaceKind::Window,
                (r.right - r.left, r.bottom - r.top),
                (r.left - shot.left, r.top - shot.top),
            ),
            None => (PlaceKind::Screen, whole, (0, 0)),
        };
        Self { kind, size, at }
    }

    /// 是同一种、一样大的画面，只是可能挪了地方。
    pub fn is_like(&self, other: &Self) -> bool {
        (self.kind, self.size) == (other.kind, other.size)
    }
}

/// 框的地方是游戏窗口，它里面在屏幕上的哪里。
fn inner_under(shot: &Shot, region: Rect) -> Option<RECT> {
    with(|a| {
        let wanted = |w: &Open| w.exe.eq_ignore_ascii_case(GAME) && w.class == GAME_CLASS;
        let (left, top) = (shot.left + region.x, shot.top + region.y);
        let shown: Vec<&Open> = a.windows.iter().filter(|w| !w.hidden).collect();
        shown.iter().enumerate().find_map(|(i, w)| {
            let r = w.inner;
            // 框和窗口重合的那块，正中间没被别的窗口盖住才算
            let (x0, x1) = (left.max(r.left), (left + region.w).min(r.right));
            let (y0, y1) = (top.max(r.top), (top + region.h).min(r.bottom));
            if !wanted(w) || x1 <= x0 || y1 <= y0 {
                return None;
            }
            let (x, y) = ((x0 + x1) / 2, (y0 + y1) / 2);
            let covers = |o: &&Open| {
                let r = o.outer;
                !o.see_through && (r.left..r.right).contains(&x) && (r.top..r.bottom).contains(&y)
            };
            let covered = shown[..i].iter().any(covers);
            (!covered).then_some(r)
        })
    })
}
