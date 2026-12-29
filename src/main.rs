//! WWR显血工具：像截图一样框一块屏幕，读出框里敌人血条的百分比。
//!
//! 游戏、录像、网页视频、图片都行，只要屏幕上看得到。只看截图，不点游戏、不发按键。
//! 游戏是用管理员身份开的，快捷键要在游戏里有反应，自己也得是（`build.rs` 里要的）。

#![windows_subsystem = "windows"]

mod about;
mod copy;
mod hotkey;
mod load;
mod log;
mod pick;
mod picture;
mod pinned;
mod result;
mod search;
mod select;
mod settings;
mod shot;
mod switch;
mod tray;
mod values;
mod window;

use std::cell::RefCell;
use std::ptr::{null, null_mut};
use std::rc::Rc;
use std::time::Instant;

use hp_reader::detect::{in_bullet_time, playing_width, HpBar, Rect};
use hp_reader::keys::Hotkey;
use hp_reader::recolor::{correct, Kept};
use hp_reader::steady::{read, Reading};
use hp_reader::view::{describe, summary, Adjust, Full, Group, Pin};
use windows_sys::core::BOOL;
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Graphics::Dwm::*;
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::Threading::CreateMutexW;
use windows_sys::Win32::UI::HiDpi::GetDpiForWindow;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

use shot::Shot;

pub(crate) const TITLE: &str = "WWR显血工具";
/// 藏起自己的窗口后等这么久再截图，免得截到自己
const SETTLE_MS: u32 = 150;
const TIMER_ID: usize = 1;

pub const ID_SELECT: i32 = 1;
pub const ID_KEY: i32 = 4;
pub const ID_ERRORS: i32 = 5;
pub const ID_COPY: i32 = 6;
pub const ID_SAVE: i32 = 7;
pub const ID_OTHER: i32 = 8;
/// 从这个数起，每种条要不要显示各占一个
pub const ID_KINDS: i32 = 20;
// windows-sys 把这几个放在没启用的模块里
pub(crate) const EM_SETSEL: u32 = 0xb1;
pub(crate) const EM_LIMITTEXT: u32 = 0xc5;
pub(crate) const EM_SETCUEBANNER: u32 = 0x1501;
/// 还没有结果时窗口里面多大，出了问题再多几行写字
const SMALL: (i32, i32) = (332, 239);
const SMALL_NOTE: i32 = 72;
/// 有结果时，上面一行按钮多高、窗口最小多大
const BAR: i32 = 52;
const LEAST: (i32, i32) = (1154, 470);
/// 画面左边空这么宽，不贴着窗口的边
const MARGIN: i32 = 12;

/// 所有窗口共用的状态。借用期间不能调用会立刻回调窗口的接口（建、关、显示窗口）。
#[derive(Default)]
pub(crate) struct App {
    main: Option<HWND>,
    button: Option<HWND>,
    /// 一行一行填最大值的框，里面现在是哪种颜色的
    edit: Option<HWND>,
    group: Group,
    /// 框里看得懂的那些
    listed: Vec<Full>,
    /// 文件里现在的字；读不了时是 `None`，也就不去覆盖它
    saved: Option<String>,
    /// 程序正在换框里的字，不是人打的
    filling: bool,
    /// 截图那一刻开着的窗口
    windows: Vec<window::Open>,
    /// 改快捷键的那一格
    key_button: Option<HWND>,
    /// 「显示误差」那一格，和它勾没勾
    errors: Option<HWND>,
    show_errors: bool,
    /// 每种条要不要显示的几格，和哪几种藏起来了
    kinds: [Option<HWND>; 5],
    hidden: switch::Hidden,
    hotkey: Hotkey,
    hotkey_works: bool,
    /// 正在等人按新的快捷键
    asking_key: bool,
    /// 右下角有没有图标
    tray: bool,
    /// 桌面程序重启时会广播的消息
    tray_back: u32,
    /// 窗口是不是收到右下角了
    in_tray: bool,
    /// 上次按画面大小自动定的窗口大小；和现在不一样就是人拉过，不再替他改
    auto_size: Option<(i32, i32)>,
    font: Option<HFONT>,
    note: String,
    busy: bool,
    pub select: Option<select::Select>,
    pub result: Option<result::ResultView>,
    pub picker: Option<pick::Picker>,
    /// 固定着、现在的结果里没有的条，位置从那个画面的左上角量
    pins: Vec<(window::Place, Pin)>,
    settings: settings::Settings,
    /// 存着的「固定的条」现在是什么
    saved_pins: String,
    pub search: Option<search::Search>,
}

thread_local! {
    static APP: RefCell<App> = RefCell::default();
}

pub(crate) fn with<R>(f: impl FnOnce(&mut App) -> R) -> R {
    APP.with_borrow_mut(f)
}

pub(crate) fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}

/// 按窗口所在显示器的缩放换算尺寸（100% 时不变）。
pub(crate) fn scaled(window: HWND, size: i32) -> i32 {
    size * unsafe { GetDpiForWindow(window) }.max(96) as i32 / 96
}

/// 格子里现在的字。
pub(crate) fn text_of(edit: HWND) -> String {
    unsafe {
        let mut text = vec![0u16; GetWindowTextLengthW(edit) as usize + 1];
        let n = GetWindowTextW(edit, text.as_mut_ptr(), text.len() as i32);
        String::from_utf16_lossy(&text[..n as usize])
    }
}

pub(crate) fn mouse(lparam: LPARAM) -> (i32, i32) {
    (i32::from(lparam as i16), i32::from((lparam >> 16) as i16))
}

pub(crate) fn message(owner: HWND, text: &str, icon: MESSAGEBOX_STYLE) {
    unsafe {
        MessageBoxW(
            owner,
            wide(text).as_ptr(),
            wide(TITLE).as_ptr(),
            MB_OK | icon,
        )
    };
}

pub(crate) fn register(name: &str, proc: WNDPROC, cursor: *const u16) -> Vec<u16> {
    let name = wide(name);
    unsafe {
        let instance = GetModuleHandleW(null());
        let class = WNDCLASSEXW {
            cbSize: size_of::<WNDCLASSEXW>() as u32,
            lpfnWndProc: proc,
            hInstance: instance,
            hIcon: LoadIconW(instance, 1 as _),
            hCursor: LoadCursorW(null_mut(), cursor),
            lpszClassName: name.as_ptr(),
            ..std::mem::zeroed()
        };
        RegisterClassExW(&class); // 已经登记过时失败，正好不用管
    }
    name
}

pub(crate) fn button(parent: HWND, id: i32, text: &str) -> HWND {
    unsafe {
        CreateWindowExW(
            0,
            wide("BUTTON").as_ptr(),
            wide(text).as_ptr(),
            WS_CHILD | WS_VISIBLE | WS_TABSTOP,
            0,
            0,
            0,
            0,
            parent,
            id as usize as HMENU,
            GetModuleHandleW(null()),
            null(),
        )
    }
}

/// 开始框选：藏起自己的窗口，等画面更新后截图。正在框的时候再按没有反应。
pub(crate) fn begin() {
    if with(|a| std::mem::replace(&mut a.busy, true)) {
        return;
    }
    pick::close();
    hotkey::cancel();
    if let Some(main) = with(|a| a.main) {
        unsafe {
            ShowWindow(main, SW_HIDE);
            SetTimer(main, TIMER_ID, SETTLE_MS, None);
        }
    }
}

/// 框选完了，主窗口回来；原来收在右下角的话先放出来。
fn show_main() -> HWND {
    let main = with(|a| {
        (a.busy, a.in_tray) = (false, false);
        a.main.unwrap_or_default()
    });
    unsafe {
        let how = if IsIconic(main) != 0 {
            SW_RESTORE
        } else {
            SW_SHOWNA
        };
        ShowWindow(main, how);
    }
    main
}

/// 从右下角打开窗口。
fn open_from_tray() {
    if !with(|a| a.busy) {
        unsafe { SetForegroundWindow(show_main()) };
    }
}

/// 在主窗口里写一句话，空的就是清掉。
pub(crate) fn tell(text: &str) {
    let Some(main) = with(|a| {
        a.note = text.into();
        a.main
    }) else {
        return;
    };
    if with(|a| a.result.is_none()) {
        fit_small(main);
    }
    unsafe { InvalidateRect(main, null(), 0) };
}

fn fit_small(main: HWND) {
    let more = if with(|a| a.note.is_empty()) {
        0
    } else {
        SMALL_NOTE
    };
    let s = |v| scaled(main, v);
    resize_client(main, s(SMALL.0), s(SMALL.1 + more));
}

/// 有结果了：窗口变大，放得下 `inner` 这么大的结果。`work` 是要放在哪块屏幕上。
pub(crate) fn expand(main: HWND, inner: (i32, i32), work: RECT) {
    let size = || unsafe {
        let mut r: RECT = std::mem::zeroed();
        GetWindowRect(main, &mut r);
        (r.left, r.top, r.right - r.left, r.bottom - r.top)
    };
    let last = with(|a| a.auto_size);
    unsafe {
        if last.is_none() {
            let style = GetWindowLongPtrW(main, GWL_STYLE);
            let more = (WS_THICKFRAME | WS_MAXIMIZEBOX) as isize;
            SetWindowLongPtrW(main, GWL_STYLE, style | more);
            let only = SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE;
            SetWindowPos(main, null_mut(), 0, 0, 0, 0, SWP_FRAMECHANGED | only);
        }
        let (_, _, w, h) = size();
        if IsZoomed(main) != 0 || last.is_some_and(|l| l != (w, h)) {
            return; // 人自己定的大小
        }
        let s = |v| scaled(main, v);
        resize_client(
            main,
            (inner.0 + s(MARGIN)).max(s(LEAST.0)),
            inner.1 + s(BAR),
        );
        let (x, y, w, h) = size();
        let (x, y) = if last.is_none() {
            (
                (work.left + work.right - w) / 2,
                (work.top + work.bottom - h) / 2,
            )
        } else {
            (
                x.min(work.right - w).max(work.left),
                y.min(work.bottom - h).max(work.top),
            )
        };
        SetWindowPos(
            main,
            null_mut(),
            x,
            y,
            0,
            0,
            SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
        );
        with(|a| a.auto_size = Some((w, h)));
    }
}

/// 弹到最前面来；之后点别的窗口就能盖住它，不一直占着。
fn come_forward(main: HWND) {
    unsafe {
        for order in [HWND_TOPMOST, HWND_NOTOPMOST] {
            SetWindowPos(main, order, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE);
        }
        SetForegroundWindow(main);
    }
}

/// 关掉这个窗口的淡入淡出，让它一关就没：不然淡到一半会被截进图里（2026-12-25 用户遇到）。
pub(crate) fn no_fade(window: HWND) {
    let yes: BOOL = 1;
    let result = unsafe {
        DwmSetWindowAttribute(
            window,
            DWMWA_TRANSITIONS_FORCEDISABLED as u32,
            (&raw const yes).cast(),
            size_of::<BOOL>() as u32,
        )
    };
    if result < 0 {
        log::write(&format!("窗口淡出动画关不掉：{result:#x}"));
    }
}

fn freeze() {
    unsafe { DwmFlush() }; // 等屏幕上真的换成没有自己窗口的画面
    let windows = window::all(); // 和截图同一时刻的，之后再挪窗口也不影响
    with(|a| a.windows = windows);
    match Shot::take() {
        Ok(shot) => select::open(Rc::new(shot)),
        Err(why) => {
            log::write(&format!("截图失败：{why}"));
            message(show_main(), &format!("截图失败：{why}"), MB_ICONERROR);
        }
    }
}

/// 框好了就识别并显示；取消了（`None`）就回到主窗口。
/// 框了哪里，框里和整张截图里各找到哪些条。
pub(crate) struct Found {
    pub region: Rect,
    pub place: window::Place,
    bars: Vec<HpBar>,
    screen: Vec<HpBar>,
}

/// 算每条整条多长，全看画面里的条。第二个是要告诉人的话。
///
/// 以前要人填界面缩放、选窗口（用户 2026-12-28 去掉）：不填和填对的考卷成绩一样，填错反而多漏。
fn measure(shot: &Shot, found: &Found, mut adjust: Adjust) -> (Adjust, String) {
    let (region, bars, screen) = (found.region, &found.bars, &found.screen);
    let size = (shot.width, shot.height);
    let wide = playing_width(&shot.image()) as i32;
    log::write(&format!("画面大小 {size:?}，游戏宽 {wide}"));
    adjust.show_errors(with(|a| a.show_errors));
    log::write(&format!(
        "统一长度后（整条 {:?}）：{}",
        adjust.length(),
        describe(&adjust.bars)
    ));
    let cut = match adjust.mark_cut(region, screen) {
        0 => String::new(),
        n => format!("有 {n} 条没截全"),
    };
    if !cut.is_empty() {
        log::write(&cut);
    }
    let parts = [summary(bars), &cut];
    let parts: Vec<&str> = parts.into_iter().filter(|p| !p.is_empty()).collect();
    (adjust, parts.join("　"))
}

/// 拖进来、粘贴进来的图片，整张都看。`note` 是要告诉人的话。
pub(crate) fn opened(mut shot: Shot, note: &str) {
    pick::close();
    hotkey::cancel();
    let main = show_main();
    unsafe {
        // 图片不在屏幕上：当成在主窗口正中间，结果就开在主窗口所在的那块屏幕上
        let mut r: RECT = std::mem::zeroed();
        GetWindowRect(main, &mut r);
        shot.left = (r.left + r.right - shot.width) / 2;
        shot.top = (r.top + r.bottom - shot.height) / 2;
    }
    let (w, h) = (shot.width, shot.height);
    show_bars(Rc::new(shot), Rect { x: 0, y: 0, w, h }, note);
}

pub(crate) fn selected(shot: Rc<Shot>, region: Option<Rect>) {
    if region.is_none() && with(|a| a.in_tray) {
        // 本来就收在右下角，接着收着
        return with(|a| a.busy = false);
    }
    if region.is_none() || with(|a| a.in_tray) {
        show_main();
    }
    if let Some(region) = region {
        show_bars(shot, region, "");
    }
}

/// 把上次固定的条放到新的结果里，只放框里的。没放上的先收着，换回那个画面还能用。
fn place_pins(shot: &Shot, found: &Found, adjust: &mut Adjust) {
    let (region, place) = (found.region, found.place);
    let mut all = with(|a| std::mem::take(&mut a.pins));
    all.extend(pinned::shown());
    let (here, rest): (Vec<_>, Vec<_>) = all.into_iter().partition(|(old, pin)| {
        let b = pin.moved(place.at.0, place.at.1).bar;
        let across = b.x < region.x + region.w && b.x + b.total > region.x;
        let down = b.y < region.y + region.h && b.y + b.thick > region.y;
        old.is_like(&place) && across && down
    });
    with(|a| a.pins = rest);
    for (_, pin) in here {
        let i = adjust.place_pin(&shot.image(), &pin.moved(place.at.0, place.at.1));
        adjust.find_shield(&shot.image(), i);
        log::write(&format!(
            "固定的：第 {} 条 {} {}",
            adjust.number(i),
            describe(&adjust.bars[i..=i]),
            adjust.label(i)
        ));
    }
}

/// 画面调过色的，倒回原来的颜色再认一遍。第二个是要告诉人的话。
pub(crate) fn recolored(
    shot: &Shot,
    found: &Found,
    old: &Adjust,
) -> Result<(Shot, Found, Adjust, String), String> {
    let start = Instant::now();
    let new = correct(&shot.image(), found.region);
    let time = start.elapsed().as_millis();
    let new = new.map_err(|why| {
        log::write(&format!("颜色校正：{why:?}，用时 {time} 毫秒"));
        match why {
            Kept::Fine => "颜色正常",
            Kept::Failed => "校正不了",
        }
    })?;
    log::write(&format!("颜色校正：{:?}，用时 {time} 毫秒", new.tune));
    let shot = shot.repainted(&new.data)?;
    let found = Found {
        region: found.region,
        place: found.place,
        bars: new.reading.bars,
        screen: new.reading.screen,
    };
    let (mut adjust, note) = measure(&shot, &found, new.reading.adjust);
    adjust.take_over(old, &shot.image());
    Ok((shot, found, adjust, note))
}

/// 识别 `region` 里的，把结果摆出来。
fn show_bars(shot: Rc<Shot>, region: Rect, note: &str) {
    let start = Instant::now();
    let Reading {
        bars,
        screen,
        adjust,
    } = read(&shot.image(), region);
    let find = start.elapsed().as_millis();
    let how = if in_bullet_time(&shot.image(), region) {
        "（选中干员）"
    } else {
        ""
    };
    log::write(&format!("框 {region:?}{how}：{}", describe(&bars)));
    if let Err(why) = values::save() {
        log::write(&format!("最大值存不了：{why}"));
    }
    let found = Found {
        region,
        place: window::Place::of(&shot, region),
        bars,
        screen,
    };
    let (mut adjust, more) = measure(&shot, &found, adjust);
    place_pins(&shot, &found, &mut adjust);
    let note = [note, &more].join("　").trim().to_string();
    with(|a| a.note.clear());
    result::open(shot, found, adjust, note);
    come_forward(show_main());
    result::focus();
    let all = start.elapsed().as_millis();
    log::write(&format!(
        "用时：识别 {find} 毫秒，到显示出来一共 {all} 毫秒"
    ));
}

fn set_font(window: HWND) {
    let new = shot::font(scaled(window, 14), false);
    let (old, children, kinds) = with(|a| {
        let children = [a.button, a.key_button, a.errors, a.edit];
        (a.font.replace(new), children, a.kinds)
    });
    unsafe {
        for child in children.into_iter().chain(kinds).flatten() {
            SendMessageW(child, WM_SETFONT, new as usize, 1);
        }
        if let Some(old) = old {
            DeleteObject(old);
        }
    }
}

fn client(window: HWND) -> (i32, i32) {
    let mut r = RECT {
        left: 0,
        top: 0,
        right: 0,
        bottom: 0,
    };
    unsafe { GetClientRect(window, &mut r) };
    (r.right, r.bottom)
}

/// 摆好窗口里的东西：没有结果时从上往下排，有结果时按钮排成一行、结果在下面。
pub(crate) fn layout(window: HWND) {
    let s = |v| scaled(window, v);
    let (w, h) = client(window);
    let (children, kinds, pane) = with(|a| {
        let children = [a.button, a.key_button, a.errors, a.edit];
        let pane = a.result.as_ref().map(|r| r.window);
        (children, a.kinds, pane)
    });
    let places = if pane.is_some() {
        let edit = result::list_box(window, (w, h));
        [
            (s(12), s(9), s(150), s(34)),
            (s(224), s(11), s(110), s(30)),
            (s(344), s(13), s(90), s(26)),
            edit,
        ]
    } else {
        [
            (s(16), s(16), s(300), s(40)),
            (s(116), s(68), s(200), s(28)),
            (s(226), s(102), s(90), s(26)),
            (s(16), s(131), s(300), s(92)),
        ]
    };
    unsafe {
        for (child, (x, y, w, h)) in children.into_iter().zip(places) {
            if let Some(child) = child {
                MoveWindow(child, x, y, w, h, 1);
            }
        }
        // 有结果才用得上
        for (i, child) in kinds.into_iter().flatten().enumerate() {
            MoveWindow(child, s(494 + 60 * i as i32), s(13), s(58), s(26), 1);
            ShowWindow(child, if pane.is_some() { SW_SHOWNA } else { SW_HIDE });
        }
        if let Some(pane) = pane {
            let top = s(BAR);
            let left = s(MARGIN);
            // 垫在最下面，一行一行填的框才露得出来
            SetWindowPos(
                pane,
                HWND_BOTTOM,
                left,
                top,
                w - left,
                h - top,
                SWP_NOACTIVATE,
            );
        }
        InvalidateRect(window, null(), 0);
    }
}

fn paint_main(window: HWND) {
    let (font, note, big) = with(|a| (a.font, a.note.clone(), a.result.is_some()));
    let (w, h) = client(window);
    shot::paint_buffered(window, |dc| unsafe {
        let s = |v| scaled(window, v);
        shot::fill(dc, 0, 0, w, h, GetSysColor(COLOR_BTNFACE));
        SelectObject(dc, font.unwrap_or_default());
        SetBkMode(dc, TRANSPARENT as i32);
        SetTextColor(dc, GetSysColor(COLOR_BTNTEXT));
        let texts: [(&str, i32, i32); 3] = if big {
            [("快捷键", 174, 16), ("显示", 456, 16), (&note, 806, 16)]
        } else {
            [
                ("框选快捷键", 16, 72),
                (values::title(Group::Enemy), 16, 107),
                (&note, 16, 231),
            ]
        };
        for (text, left, top) in texts {
            let mut area = RECT {
                left: s(left),
                top: s(top),
                right: w - s(8),
                bottom: s(top + 66),
            };
            DrawTextW(dc, wide(text).as_ptr(), -1, &mut area, DT_WORDBREAK);
        }
    });
}

/// 把窗口里填的存下来。
fn save_typed(window: HWND) {
    if let Err(why) = values::save() {
        message(window, &format!("最大值存不了：{why}"), MB_ICONERROR);
    }
}

unsafe extern "system" fn main_proc(window: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_HOTKEY => begin(),
        WM_DROPFILES => load::dropped(wp as _),
        WM_COMMAND if wp as i32 & 0xffff == ID_SELECT => begin(),
        WM_COMMAND if wp as i32 & 0xffff == ID_KEY => hotkey::ask(),
        WM_COMMAND if wp as i32 == ID_ERRORS => switch::clicked(lp as HWND),
        WM_COMMAND if (ID_KINDS..ID_KINDS + 5).contains(&(wp as i32)) => {
            switch::kind_clicked((wp as i32 - ID_KINDS) as usize, lp as HWND);
        }
        WM_ACTIVATE if wp as u32 & 0xffff == WA_INACTIVE => hotkey::cancel(),
        tray::CLICKED => match lp as u32 & 0xffff {
            WM_LBUTTONUP => open_from_tray(),
            WM_RBUTTONUP => match tray::menu(window) {
                Some(tray::Picked::Select) => begin(),
                Some(tray::Picked::Open) => open_from_tray(),
                Some(tray::Picked::About) => about::show(window),
                Some(tray::Picked::Exit) => {
                    DestroyWindow(window);
                }
                None => {}
            },
            _ => {}
        },
        WM_SIZE if wp as u32 == SIZE_MINIMIZED => {
            if with(|a| {
                a.in_tray = a.tray;
                a.in_tray
            }) {
                ShowWindow(window, SW_HIDE);
            }
        }
        WM_SIZE => layout(window),
        WM_GETMINMAXINFO if with(|a| a.result.is_some()) => {
            let info = &mut *(lp as *mut MINMAXINFO);
            info.ptMinTrackSize = POINT {
                x: scaled(window, LEAST.0),
                y: scaled(window, LEAST.1),
            };
        }
        // 鼠标在画面上、光标在上面的格子里时，滚轮也要能放大
        WM_MOUSEWHEEL => {
            if let Some(pane) = with(|a| a.result.as_ref().map(|r| r.window)) {
                SendMessageW(pane, msg, wp, lp);
            }
        }
        WM_COMMAND if (wp >> 16) as u32 == EN_CHANGE => {
            if with(|a| a.edit == Some(lp as HWND)) {
                values::changed();
            }
        }
        WM_TIMER => {
            KillTimer(window, TIMER_ID);
            freeze();
        }
        WM_DPICHANGED => {
            let r = &*(lp as *const RECT);
            let (w, h) = (r.right - r.left, r.bottom - r.top);
            SetWindowPos(
                window,
                null_mut(),
                r.left,
                r.top,
                w,
                h,
                SWP_NOZORDER | SWP_NOACTIVATE,
            );
            set_font(window);
            layout(window);
        }
        WM_PAINT => paint_main(window),
        WM_ERASEBKGND => return 1,
        // 点叉只是收到右下角，在那里右键才退出；图标没放上的话收起来就找不回来，照常退出
        WM_CLOSE if with(|a| a.tray) => {
            save_typed(window);
            ShowWindow(window, SW_MINIMIZE);
        }
        WM_DESTROY => {
            save_typed(window);
            tray::remove(window);
            PostQuitMessage(0);
        }
        _ if msg == with(|a| a.tray_back) && msg != 0 => tray::add(window),
        _ => return DefWindowProcW(window, msg, wp, lp),
    }
    0
}

fn open_main(log_error: Option<String>) -> bool {
    let class = register("WWRHpMain", Some(main_proc), IDC_ARROW);
    let title = wide(&format!("{TITLE} v{}", env!("CARGO_PKG_VERSION")));
    unsafe {
        let style = WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX | WS_CLIPCHILDREN;
        let window = CreateWindowExW(
            0,
            class.as_ptr(),
            title.as_ptr(),
            style,
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            100,
            100,
            null_mut(),
            null_mut(),
            GetModuleHandleW(null()),
            null(),
        );
        if window.is_null() {
            return false;
        }
        no_fade(window);
        load::accept(window);
        // 平时没有字，出了问题才写
        let mut note = settings::start();
        let select = button(window, ID_SELECT, "框选");
        let key_button = button(window, ID_KEY, "");
        if let Some(why) = log_error {
            note += &format!("日志写不了：{why}\n");
        }
        note += &pinned::start();
        let (errors, why) = switch::check_box(window);
        note += &why;
        switch::kind_boxes(window);
        let edit = values::edit_box(window);
        with(|a| a.edit = Some(edit));
        values::show(Group::Enemy);
        with(|a| {
            (a.main, a.button, a.key_button) = (Some(window), Some(select), Some(key_button));
            a.errors = Some(errors);
        });
        note += &hotkey::start(window);
        set_font(window);
        tell(&note);
        layout(window);
        let back = tray::comes_back(window);
        with(|a| a.tray_back = back);
        tray::add(window);
        ShowWindow(window, SW_SHOW);
        SetFocus(select);
    }
    true
}

/// 让窗口里面（不含标题栏）正好这么大。
pub(crate) fn resize_client(window: HWND, width: i32, height: i32) {
    unsafe {
        let (mut outer, mut inner): (RECT, RECT) = std::mem::zeroed();
        GetWindowRect(window, &mut outer);
        GetClientRect(window, &mut inner);
        let w = outer.right - outer.left - inner.right + width;
        let h = outer.bottom - outer.top - inner.bottom + height;
        SetWindowPos(
            window,
            null_mut(),
            0,
            0,
            w,
            h,
            SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE,
        );
    }
}

fn main() {
    // 出了程序错误要说出来，不能一声不响地消失
    std::panic::set_hook(Box::new(|info| {
        log::write(&format!("程序出错：{info}"));
        message(
            null_mut(),
            &format!("程序出错，要关掉了：\n{info}"),
            MB_ICONERROR,
        );
    }));
    unsafe {
        let mutex = CreateMutexW(null(), 0, wide("Local\\WWR_HP_READER_INSTANCE").as_ptr());
        if !mutex.is_null() && GetLastError() == ERROR_ALREADY_EXISTS {
            message(
                null_mut(),
                "显血工具已经开着了，找不到窗口就点右下角的小图标。",
                MB_ICONINFORMATION,
            );
            return;
        }
        let log_error = log::start().err().map(|e| e.to_string());
        log::write(&format!("启动 v{}", env!("CARGO_PKG_VERSION")));
        if !open_main(log_error) {
            message(null_mut(), "窗口建不起来。", MB_ICONERROR);
            return;
        }
        let mut msg: MSG = std::mem::zeroed();
        while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
            if hotkey::key(&msg) || pick::key(&msg) || load::key(&msg) || search::message(&msg) {
                continue;
            }
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
}
