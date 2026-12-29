//! 主窗口里显示结果的那一块：放大显示框里的画面，每条左端写编号，剩多少写在条里和右边列表里。
//!
//! 每条一行，血、技力、技能各是各的，靠颜色分，颜色和条一样。
//! 左键点没标的颜色补一条；从条的左端按住拉到右端，整条就是拉的那么长。三根竖线都能拖。
//! 列表里的字按住左键拖着选，Ctrl+C 复制。
//! 左键点一条或列表里的一行就是选中它，在右边的输入框里填最大值；列表里点的不在画面里就挪过去。
//! 左键点画面上的编号改序号，右键点条或列表里的一行弹出菜单：选种类、固定位置、删除。滚轮放大，按住右键挪画面。

use std::ptr::{null, null_mut};
use std::rc::Rc;

use hp_reader::detect::{fill_at, find_long, kind_of, long_total, pull_bar, HpBar, Kind, Rect};
use hp_reader::view::{
    describe, group_of, place_labels, place_texts, selected_text, view_box, zoom_to_fit, Adjust,
    Area, Camera, Full, Group, Label, Lean, Part, Pin, TextAt,
};
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

use crate::copy::{self, Run};
use crate::picture::{self, Picture};
use crate::search::{self, Choice};
use crate::shot::{self, Shot};
use crate::switch::{self, Hidden};
use crate::window::Place;
use crate::{mouse, pick, register, scaled, values, wide, with, Found};
use crate::{EM_LIMITTEXT, ID_COPY, ID_OTHER, ID_SAVE};

const UNSURE_COLOR: u32 = 0x5c_dcff; // 黄：没看清的只靠它表示，别的地方不能用
const WHITE: u32 = 0xff_ffff;
const LINE: u32 = 0xa0_a0a0; // 画面的边框
const CHOSEN_BACK: u32 = 0xff_d8a8; // 列表里选中的一行
const HOVER_BACK: u32 = 0xff_f0e0;
const VIEW_MAX: (i32, i32) = (1100, 640);
/// 画面再小，也给右边的列表留这么高
const VIEW_MIN: (i32, i32) = (780, 380);
const SIDE: i32 = 350; // 右边列表多宽
const FOOT: i32 = 40; // 下面一行多高
const BUTTON: i32 = 84; // 「复制图片」「另存为」多宽
const TYPING: i32 = 240; // 右下角填最大值的地方多高
const TABLE_TOP: i32 = 44; // 里面的表从这里开始，下面留一行放「编辑数值」
const TABLE: i32 = 154;
const EDIT: i32 = 76; // 「编辑模式」「颜色校正」多宽
const LONG: i32 = 104; // 「识别Boss血条」多宽
const ROW: i32 = 28;
const SECOND: i32 = 176; // 列表里最大值从这里写起
const BADGE_END: i32 = 38; // 列表里编号占到这里
const GRAB_PX: i32 = 10; // 离竖线这么近就能拖
const SNAP_PX: f64 = 8.0; // 拉条时离真的边这么近就吸过去
const SELECT_PX: i32 = 4; // 列表里按住移动这么远算选字，不然算点
const DRAW_PX: i32 = 6; // 按住移动这么远才算拖，不然算点
/// 整条长度填得比这还短，多半是还没打完
const MIN_LENGTH: i32 = 20;

/// 鼠标按着的时候在做什么。
#[derive(Clone, Copy, Debug)]
enum Press {
    /// 左键按在竖线上，移动了才算拖
    Handle {
        bar: usize,
        part: Part,
        from: (i32, i32),
        moved: bool,
    },
    /// 左键按在一条上：整个拖走。`old` 是拖之前的，`free` 是已经上下拖开了
    Move {
        bar: usize,
        from: (i32, i32),
        old: HpBar,
        moved: bool,
        free: bool,
    },
    /// 编辑模式里左键按在空的地方：从哪到哪，移动了才算拉
    Draw((i32, i32), (i32, i32)),
    /// 左键按在列表的第 `bar` 条上，从 `start` 那个字起；移动了才算选字
    Row {
        bar: usize,
        from: (i32, i32),
        start: TextAt,
    },
    /// 右键按在画面上、左键按在没选中的地方，拖的是画面：哪个键、按下的地方、上一次的位置、有没有挪动
    Pan {
        left: bool,
        from: (i32, i32),
        last: (i32, i32),
        moved: bool,
    },
}

#[derive(Clone)]
pub struct ResultView {
    pub window: HWND,
    shot: Rc<Shot>,
    found: Rc<Found>,
    adjust: Adjust,
    /// 左下角的字，平时没有
    note: String,
    camera: Camera,
    /// 窗口里面的宽高
    client: (i32, i32),
    bold: HFONT,
    small: HFONT,
    press: Option<Press>,
    /// 「编辑模式」按下去了：只有这时候才拉得出新条、拖得动条（2026-12-27 用户要求）
    pulling: bool,
    /// 「编辑数值」按下去了：右下角换成一行一行打字的框和四个标签
    table: bool,
    /// 鼠标指着哪一条
    hover: Option<usize>,
    /// 选中的是哪一条，输入框填的就是它
    chosen: Option<usize>,
    /// 哪几种条藏起来了：画面里、列表里都没有，只是不露，还在
    hidden: Hidden,
    /// 列表最上面是第几条
    scroll: usize,
    /// 填「其他」整条多长的格子，有「其他」才显示
    other: HWND,
    /// 「复制图片」「另存为」
    buttons: [HWND; 2],
    /// 列表里选中的字，从哪到哪
    selection: Option<(TextAt, TextAt)>,
    /// 露在画面里的血条是哪几条、编号写在哪
    labels: Vec<(usize, Label)>,
}

/// 和游戏里那种条差不多的颜色。
fn color_of(group: Group) -> u32 {
    color(match group {
        Group::Enemy => Kind::Enemy,
        Group::Operator => Kind::Operator,
        Group::Charge => Kind::Skill { active: false },
        Group::Active => Kind::Skill { active: true },
    })
}

fn color(kind: Kind) -> u32 {
    match kind {
        Kind::Enemy => 0x2c_69f4,
        Kind::Boss => 0x4a_45e0,
        Kind::Operator => 0xf5_c36f,
        Kind::Skill { active: false } => 0x3c_d69c,
        Kind::Skill { active: true } => 0x30_c0ff,
    }
}

/// 血和技能条上下挨着，字和竖线各往一边伸。
fn lean(kind: Kind) -> Lean {
    match group_of(kind) {
        Group::Enemy => Lean::Middle,
        Group::Operator => Lean::Up,
        Group::Charge | Group::Active => Lean::Down,
    }
}

impl ResultView {
    fn color(&self, i: usize) -> u32 {
        color(self.adjust.bars[i].kind)
    }

    /// 第 `i` 条没有藏起来。
    fn shown(&self, i: usize) -> bool {
        !self.hidden[switch::kind_at(self.adjust.bars[i].kind)]
    }

    /// 露出来的那些，一条一条。
    fn bars(&self) -> impl Iterator<Item = (usize, &HpBar)> {
        let bars = self.adjust.bars.iter().enumerate();
        bars.filter(|(i, _)| self.shown(*i))
    }

    /// 列表里从上到下是第几条，藏起来的不算。
    fn order(&self) -> Vec<usize> {
        let mut all = self.adjust.order();
        all.retain(|i| self.shown(*i));
        all
    }

    /// 改整张表时几个标签的位置，和 [`values::TABS`] 一一对应。
    fn tabs(&self) -> [(i32, i32, i32, i32); 4] {
        let s = |v| scaled(self.window, v);
        let left = self.camera.room().0 + s(12);
        let top = self.client.1 - s(TYPING) + s(10);
        let wide = s(SIDE - 24);
        [0, 1, 2, 3].map(|i| {
            (
                left + wide * i / 4,
                top,
                left + wide * (i + 1) / 4,
                top + s(26),
            )
        })
    }

    fn tab_at(&self, (x, y): (i32, i32)) -> Option<Group> {
        let on =
            |(x0, y0, x1, y1): (i32, i32, i32, i32)| (x0..x1).contains(&x) && (y0..y1).contains(&y);
        let at = self
            .tabs()
            .into_iter()
            .position(on)
            .filter(|_| self.table)?;
        Some(values::TABS[at].0)
    }

    /// 「编辑模式」在画面右下角、「复制图片」的左边。
    fn pull_button(&self) -> Area {
        let s = |v| scaled(self.window, v);
        let (right, bottom) = self.camera.room();
        let end = right - s(2 * BUTTON + 24);
        (end - s(EDIT), bottom + s(8), end, bottom + s(34))
    }

    fn on_pull_button(&self, (x, y): (i32, i32)) -> bool {
        let a = self.pull_button();
        (a.0..a.2).contains(&x) && (a.1..a.3).contains(&y)
    }

    /// 「识别Boss血条」在「编辑模式」的左边。
    fn long_button(&self) -> Area {
        let s = |v| scaled(self.window, v);
        let (left, top, _, bottom) = self.pull_button();
        (left - s(8 + LONG), top, left - s(8), bottom)
    }

    /// 「颜色校正」在「识别Boss血条」的左边。
    fn color_button(&self) -> Area {
        let s = |v| scaled(self.window, v);
        let (left, top, _, bottom) = self.long_button();
        (left - s(8 + EDIT), top, left - s(8), bottom)
    }

    fn on_color_button(&self, (x, y): (i32, i32)) -> bool {
        let a = self.color_button();
        (a.0..a.2).contains(&x) && (a.1..a.3).contains(&y)
    }

    fn on_long_button(&self, (x, y): (i32, i32)) -> bool {
        let a = self.long_button();
        (a.0..a.2).contains(&x) && (a.1..a.3).contains(&y)
    }

    /// 「编辑数值」在右下角，表的下面。
    fn table_button(&self) -> Area {
        let s = |v| scaled(self.window, v);
        let (right, bottom) = (self.client.0 - s(12), self.client.1 - s(10));
        (right - s(EDIT), bottom - s(26), right, bottom)
    }

    fn on_table_button(&self, (x, y): (i32, i32)) -> bool {
        let a = self.table_button();
        (a.0..a.2).contains(&x) && (a.1..a.3).contains(&y)
    }

    /// 在 `at` 点下去会放在哪、找没找到颜色。左头总在鼠标这里，不往别处吸；
    /// 左头这里有同一种颜色，就把剩下的血量到颜色的头。
    fn spot(&self, at: (i32, i32), kind: Kind) -> (Rect, bool) {
        let (x, y) = self.camera.to_shot(at);
        let h = self.adjust.usual_thick().unwrap_or(self.guess_thick());
        let full = self.adjust.full_of(kind, h);
        let (x, y) = (x.round() as i32, y.floor() as i32 - h / 2);
        let blood = self.blood_from((x, y), h, kind);
        // 「其他」长短不一，量到多长就多长
        let open = kind == Kind::Boss;
        let w = blood.map_or(full, |w| if open { w } else { w.min(full) });
        (Rect { x, y, w, h }, blood.is_some())
    }

    /// 左上角放在截图里的 (`x`, `y`)，从这里起有多长是这种颜色。
    fn blood_from(&self, (x, y): (i32, i32), h: i32, kind: Kind) -> Option<i32> {
        let image = self.shot.image();
        // 「其他」什么颜色都行
        let alike =
            |f: &Rect| kind == Kind::Boss || group_of(kind_of(&image, *f).0) == group_of(kind);
        // 左头对得准时，鼠标多半在颜色外面一两个像素，往右多看几列
        (0..=h)
            .filter_map(|d| fill_at(&image, x + d, y + h / 2, Some(h)))
            .find(|f| f.x + f.w > x && alike(f))
            .map(|f| f.x + f.w - x)
    }

    /// 按在 `at` 能整个拖走的是哪条；选中的那条先算。不在编辑模式就都拖不动。
    fn movable(&self, at: (i32, i32)) -> Option<usize> {
        let on = |i: &usize| {
            let (x0, y0, x1, y1) = self.place(&self.adjust.bars[*i]);
            (x0..=x1).contains(&at.0) && (y0 - 4..=y1 + 4).contains(&at.1)
        };
        if !self.pulling || self.on_unmarked(at) {
            return None;
        }
        let chosen = self.chosen.filter(|_| self.on_picture(at)).filter(on);
        chosen.or_else(|| self.bar_at(at, true))
    }

    /// 按着第 `bar` 条从 `from` 拖到 `at`：左右拖时不上下动，上下拖得够远才跟着动。
    fn move_bar(&mut self, bar: usize, old: &HpBar, from: (i32, i32), at: (i32, i32), free: bool) {
        let (a, b) = (self.camera.to_shot(from), self.camera.to_shot(at));
        let by = |a: f64, b: f64| (b - a).round() as i32;
        let image = self.shot.image();
        let (width, height) = (image.width as i32, image.height as i32);
        let x = (old.x + by(a.0, b.0)).clamp(0, width - 2);
        let down = if free { by(a.1, b.1) } else { 0 };
        let y = (old.y + down).clamp(0, (height - old.thick).max(0));
        self.adjust.move_to(bar, (x, y));
    }

    /// 血条在窗口里的左、上、右、下。
    fn place(&self, b: &HpBar) -> Area {
        let (x0, y0) = self.camera.to_window(b.x, b.y);
        let (x1, y1) = self.camera.to_window(b.x + b.total, b.y + b.thick);
        (x0, y0, x1, y1)
    }

    /// 露在画面里的条，和各露出哪一块。
    fn seen(&self) -> Vec<(usize, Area)> {
        let room = self.camera.room();
        let bars = self.bars();
        bars.filter_map(|(i, b)| {
            let (x0, y0, x1, y1) = self.place(b);
            let a = (x0.max(0), y0.max(0), x1.min(room.0), y1.min(room.1));
            (a.0 < a.2 && a.1 < a.3).then_some((i, a))
        })
        .collect()
    }

    fn on_picture(&self, (x, y): (i32, i32)) -> bool {
        let (w, h) = self.camera.room();
        (0..w).contains(&x) && (0..h).contains(&y)
    }

    /// 列表放得下几行。
    fn rows(&self) -> usize {
        let s = |v| scaled(self.window, v);
        ((self.client.1 - s(TYPING)) / s(ROW)).max(1) as usize
    }

    /// 列表滚到能看见第 `i` 条。
    fn show_row(&mut self, i: usize) {
        let rows = self.rows();
        let order = self.order();
        let row = order.iter().position(|o| *o == i).unwrap_or(0);
        self.scroll = self.scroll.clamp((row + 1).saturating_sub(rows), row);
    }

    fn row_at(&self, (x, y): (i32, i32)) -> Option<usize> {
        let row = usize::try_from(y / scaled(self.window, ROW)).ok()?;
        let inside = x >= self.camera.room().0 && y >= 0 && row < self.rows();
        let order = self.order();
        order.get(self.scroll + row).copied().filter(|_| inside)
    }

    /// 列表里第 `i` 条的字：编号、剩多少、最大值和名字、为什么可能不准。
    fn runs(&self, dc: HDC, i: usize) -> Vec<Run> {
        let s = |v| scaled(self.window, v);
        let left = self.camera.room().0;
        let run = |text: String, font: HFONT, left: i32| Run { text, font, left };
        let number = self.adjust.number(i).to_string();
        let middle = left + s(21) - text_size(dc, self.small, &number).0 / 2;
        let mut all = vec![
            run(number, self.small, middle),
            run(self.adjust.label(i), self.bold, left + s(46)),
        ];
        let from = left + s(46) + text_size(dc, self.bold, &self.adjust.label(i)).0;
        // 长条的误差多写一位，前面写不下时往后让
        let mut next = (left + s(SECOND)).max(from + s(10));
        if let Some(parts) = self.adjust.parts(i) {
            next = next.max(from + text_size(dc, self.small, &parts).0 + s(6));
            all.push(run(parts, self.small, from));
        }
        if let Some(full) = self.adjust.full_label(i) {
            let width = text_size(dc, self.small, &full).0;
            all.push(run(full, self.small, next));
            next += width + s(12);
        }
        if self.adjust.is_pinned(i) {
            all.push(run("固定".into(), self.small, next));
            next += text_size(dc, self.small, "固定").0 + s(12);
        }
        if let Some(why) = self.adjust.remark(i) {
            all.push(run(why.into(), self.small, next));
        }
        all
    }

    /// 鼠标最靠近列表里的哪个字；在列表外面就算最近的一行。
    fn text_at(&self, (x, y): (i32, i32)) -> TextAt {
        let order = self.order();
        let shown = order.len().saturating_sub(self.scroll).min(self.rows());
        let row = (y / scaled(self.window, ROW)).clamp(0, (shown as i32 - 1).max(0));
        let row = self.scroll + row as usize;
        let Some(&i) = order.get(row) else {
            return (0, 0);
        };
        unsafe {
            let dc = GetDC(self.window);
            let old = SelectObject(dc, self.small);
            let n = copy::nearest(dc, &self.runs(dc, i), x);
            SelectObject(dc, old);
            ReleaseDC(self.window, dc);
            (row, n)
        }
    }

    /// 鼠标在列表的字上，编号不算。
    fn over_text(&self, at: (i32, i32)) -> bool {
        self.row_at(at).is_some() && self.number_at(at).is_none()
    }

    /// 选中的字；没选就是 `None`。
    fn selected(&self) -> Option<String> {
        let selection = self.selection?;
        unsafe {
            let dc = GetDC(self.window);
            let old = SelectObject(dc, self.small);
            let line = |i: &usize| copy::line(&self.runs(dc, *i));
            let lines: Vec<String> = self.order().iter().map(line).collect();
            SelectObject(dc, old);
            ReleaseDC(self.window, dc);
            Some(selected_text(&lines, selection)).filter(|t| !t.is_empty())
        }
    }

    /// 鼠标在哪条的编号上，画面里的和列表里的都算。
    fn number_at(&self, at: (i32, i32)) -> Option<usize> {
        let (x, y) = at;
        if x >= self.camera.room().0 {
            let badge = self.camera.room().0 + scaled(self.window, BADGE_END);
            return self.row_at(at).filter(|_| x < badge);
        }
        let inside = |a: Area| (a.0..=a.2).contains(&x) && (a.1..=a.3).contains(&y);
        let label = self.labels.iter().find(|(_, l)| inside(l.area));
        label.map(|(i, _)| *i)
    }

    /// 鼠标下面是哪条血条的哪根竖线；选中的那条先算，再取最近的。不在编辑模式就都拖不动。
    fn handle_at(&self, (x, y): (i32, i32)) -> Option<(usize, Part)> {
        if !self.pulling || !self.on_picture((x, y)) || self.on_unmarked((x, y)) {
            return None;
        }
        let bars = self.bars();
        let near = bars.flat_map(|(i, b)| {
            let other = self.chosen != Some(i);
            let locked = self.adjust.is_locked(i);
            let (x0, y0, x1, y1) = self.place(b);
            let (end, _) = self.camera.to_window(b.x + b.fill, b.y);
            // 上下挨着的两条，鼠标在谁的高度上就先算谁的
            let off = (y0 - y).max(y - y1).max(0);
            [
                (Part::Left, x0, 4),
                (Part::Fill, end, 4),
                (Part::Right, x1, 8),
            ]
            .into_iter()
            .filter_map(move |(part, at, reach)| {
                if part == Part::Fill && self.adjust.is_endless(i) {
                    return None; // 右头还叠在血的头上，先让人拖右头
                }
                let gap = (x - at).abs();
                // 锁住的右头只能带着整条走，别的都够不着才轮到它
                let fixed = locked && part == Part::Right;
                let near = gap <= GRAB_PX && off <= reach;
                near.then_some((other, fixed, off, gap, i, part))
            })
        });
        near.min().map(|(.., i, part)| (i, part))
    }

    /// 鼠标在哪条的编号或橙红段上（`whole` 时空槽也算）；叠在一起时取最近的。
    fn bar_at(&self, (x, y): (i32, i32), whole: bool) -> Option<usize> {
        if !self.on_picture((x, y)) {
            return None;
        }
        let inside = |a: Area| (a.0..=a.2).contains(&x) && (a.1..=a.3).contains(&y);
        if let Some((i, _)) = self.labels.iter().find(|(_, l)| inside(l.area)) {
            return Some(*i);
        }
        let near = |(i, b): (usize, &HpBar)| {
            let (x0, y0, x1, y1) = self.place(b);
            let (end, _) = self.camera.to_window(b.x + b.fill, b.y);
            let right = if whole { x1 } else { end };
            inside((x0, y0 - 2, right, y1 + 2)).then_some(((y - (y0 + y1) / 2).abs(), i))
        };
        let bars = self.bars();
        bars.filter_map(near).min().map(|(_, i)| i)
    }

    fn hover_at(&self, at: (i32, i32)) -> Option<usize> {
        self.row_at(at).or_else(|| self.bar_at(at, true))
    }

    /// 点的地方的橙红段。
    fn clicked(&self, at: (i32, i32)) -> Option<Rect> {
        let (x, y) = self.camera.to_shot(at);
        let usual = self.adjust.usual_thick();
        fill_at(
            &self.shot.image(),
            x.floor() as i32,
            y.floor() as i32,
            usual,
        )
    }

    /// 按在没标过的一条的颜色上，左头偏出去一两个像素也算：血和技能条紧挨着，
    /// 漏了一条时要拉的是它，不能抓到隔壁标过的那条。
    fn on_unmarked(&self, at: (i32, i32)) -> bool {
        let (x, y) = self.camera.to_shot(at);
        let (x, y) = (x.floor() as i32, y.floor() as i32);
        let (image, usual) = (self.shot.image(), self.adjust.usual_thick());
        let found = (0..=2).find_map(|d| fill_at(&image, x + d, y, usual));
        found.is_some_and(|f| {
            let same = |b: &HpBar| {
                let rows = (b.y + b.thick).min(f.y + f.h) - b.y.max(f.y);
                2 * rows >= b.thick.min(f.h) && b.x < f.x + f.w && f.x < b.x + b.total
            };
            // 太小的一点是画面里的杂色
            f.w >= f.h && !self.adjust.bars.iter().any(same)
        })
    }

    /// 量不出粗细时按这么粗。
    fn guess_thick(&self) -> i32 {
        self.adjust.length().map_or(6, |l| (l / 15).max(3))
    }
    /// 从 `a` 拉到 `b` 的条：有颜色的那段、整条多长、颜色找没找到。
    fn pulled(&self, a: (i32, i32), b: (i32, i32)) -> (Rect, i32, bool) {
        pull_bar(
            &self.shot.image(),
            self.camera.to_shot(a),
            self.camera.to_shot(b).0,
            self.adjust.usual_thick(),
            self.guess_thick(),
            (SNAP_PX / self.camera.zoom()).clamp(2.0, 8.0) as i32,
        )
    }

    /// 从 `a` 拉到 `b` 以后是什么样，拉的是第几条。
    fn with_pulled(&self, a: (i32, i32), b: (i32, i32)) -> (Adjust, usize) {
        let image = self.shot.image();
        let (fill, total, found) = self.pulled(a, b);
        let mut adjust = self.adjust.clone();
        let i = adjust.add_pulled(fill, kind_of(&image, fill), total, found);
        adjust.find_shield(&image, i);
        (adjust, i)
    }
}

fn view<R>(f: impl FnOnce(&mut ResultView) -> R) -> Option<R> {
    with(|a| a.result.as_mut().map(f))
}

fn text_size(dc: HDC, font: HFONT, text: &str) -> (i32, i32) {
    let text = wide(text);
    let mut size = SIZE { cx: 0, cy: 0 };
    unsafe {
        SelectObject(dc, font);
        GetTextExtentPoint32W(dc, text.as_ptr(), text.len() as i32 - 1, &mut size);
    }
    (size.cx, size.cy)
}

/// 露在画面里的条各自的编号写在哪。
fn labels(r: &ResultView) -> Vec<(usize, Label)> {
    // 只管露在画面里的部分，不然编号会跟着跑到外面
    let seen = r.seen();
    let (sizes, texts): (Vec<(i32, i32)>, _) = unsafe {
        let dc = GetDC(r.window);
        let old = SelectObject(dc, r.small);
        let one = |(i, _): &(usize, Area)| {
            let (w, h) = text_size(dc, r.small, &r.adjust.number(*i).to_string());
            (w + scaled(r.window, 6), h)
        };
        let sizes = seen.iter().map(one).collect();
        SelectObject(dc, old);
        let font = bar_font(r);
        let texts = texts(dc, r, font);
        DeleteObject(font);
        ReleaseDC(r.window, dc);
        (sizes, texts)
    };
    // 条里的字比条宽、比条高时，编号让到字的外面，不然会盖住头一个数字
    let around = |((_, a), (_, _, spot)): (&(usize, Area), &OnBar)| match spot {
        Some(t) => (a.0.min(t.0), a.1.min(t.1), a.2.max(t.2), a.3.max(t.3)),
        None => *a,
    };
    let areas: Vec<Area> = seen.iter().zip(&texts).map(around).collect();
    let places = place_labels(&areas, &sizes, r.camera.room());
    seen.iter().map(|(i, _)| *i).zip(places).collect()
}

/// 重新安排编号的位置并重画。血条或画面变了就要叫它。
fn arrange(window: HWND) {
    show_other();
    let Some(r) = view(|r| r.clone()) else {
        return;
    };
    if unsafe { GetCapture() }.is_null() {
        crate::pinned::save(); // 正拖着的等松手再存
    }
    let labels = labels(&r);
    view(|r| {
        r.labels = labels;
        r.scroll = r.scroll.min(r.order().len().saturating_sub(r.rows()));
        r.hover = r.hover.filter(|i| *i < r.adjust.bars.len() && r.shown(*i));
    });
    unsafe { InvalidateRect(window, null(), 0) };
}

/// 选中第 `i` 条：输入框和下面的表换成它的，正在改整张表就不动。`jump` 是画面里看不全就挪过去。
fn choose(window: HWND, i: Option<usize>, jump: bool) {
    // 新拉的、改了种类的正好是藏起来的那种：露出来，不然像没加上
    let hidden = view(|r| {
        let i = i.filter(|i| !r.shown(*i))?;
        Some(switch::kind_at(r.adjust.bars[i].kind))
    });
    if let Some(at) = hidden.flatten() {
        switch::show_kind(at, true);
    }
    view(|r| {
        r.chosen = i;
        let i = i?;
        r.show_row(i);
        let b = r.adjust.bars[i];
        if jump {
            r.camera.show(Rect {
                x: b.x,
                y: b.y,
                w: b.total,
                h: b.thick,
            });
        }
        Some(())
    });
    search::refresh();
    arrange(window);
}

/// 选中第 `i` 条，接着就能打字填它。
fn choose_to_fill(window: HWND, i: usize, jump: bool) {
    choose(window, Some(i), jump);
    search::ready();
}

/// 正在改整张表。
pub(crate) fn table_open() -> bool {
    view(|r| r.table) == Some(true)
}

/// 开始改整张表（先露出选中那种条的），或者改完了。
fn edit_table(window: HWND, on: bool) {
    let group = chosen_group();
    view(|r| {
        r.table = on;
        r.note.clear();
    });
    if on {
        values::show(group.unwrap_or(with(|a| a.group)));
    } else {
        values::leave();
        search::refresh();
    }
    show_table();
    if on {
        type_in_table();
    } else {
        focus();
        search::ready();
    }
    unsafe { InvalidateRect(window, null(), 0) };
}

/// 光标放进一行一行打字的框。
fn type_in_table() {
    if let Some(edit) = with(|a| a.edit) {
        unsafe { SetFocus(edit) };
    }
}

/// 一行一行打字的框，和输入框、点一下就填的表，只露一样。
fn show_table() {
    let Some(on) = view(|r| r.table) else {
        return;
    };
    let (typing, search) = with(|a| (a.edit, a.search.as_ref().map(|s| [s.edit, s.list])));
    let how = |shown: bool| if shown { SW_SHOWNA } else { SW_HIDE };
    unsafe {
        if let Some(typing) = typing {
            ShowWindow(typing, how(on));
        }
        for child in search.into_iter().flatten() {
            ShowWindow(child, how(!on));
        }
    }
}

/// 选中的那条填的最大值。
pub(crate) fn chosen_full() -> Option<Full> {
    view(|r| r.adjust.picked(r.chosen?).cloned()).flatten()
}

/// 选中的那条是哪种颜色。
pub(crate) fn chosen_group() -> Option<Group> {
    view(|r| Some(r.adjust.group(r.chosen?))).flatten()
}

/// 下面一行一行的框改了：填着的跟着改，看不懂的说一声。
pub(crate) fn list_changed(group: Group, old: &[Full], new: &[Full], bad: &[usize]) {
    let one = |line: &usize| format!("第 {line} 行看不懂");
    let note = bad.iter().map(one).collect::<Vec<_>>().join(" ");
    if view(|r| r.adjust.follow(group, old, new)).is_some() {
        say(&note);
        search::refresh();
    }
}

/// 有「其他」才显示填它长度的格子，里面写现在多长；正在里面打字就不动它。
fn show_other() {
    let now = view(|r| (r.other, r.adjust.has_other(), r.adjust.other()));
    let Some((edit, shown, length)) = now else {
        return;
    };
    unsafe {
        let typing = GetFocus() == edit;
        if !(typing && shown) && typed_length(edit) != length {
            let text = length.map_or(String::new(), |l| l.to_string());
            SetWindowTextW(edit, wide(&text).as_ptr());
        }
        ShowWindow(edit, if shown { SW_SHOWNA } else { SW_HIDE });
    }
}

fn typed_length(edit: HWND) -> Option<i32> {
    let mut text = [0u16; 8];
    let n = unsafe { GetWindowTextW(edit, text.as_mut_ptr(), text.len() as i32) };
    String::from_utf16_lossy(&text[..n as usize]).parse().ok()
}

/// 误差要不要显示，改了马上换。
pub(crate) fn show_errors(on: bool) {
    let window = view(|r| {
        r.adjust.show_errors(on);
        r.selection = None; // 字变了，原来选的对不上
        r.window
    });
    if let Some(window) = window {
        arrange(window); // 字的宽窄变了
    }
}

/// 换了哪几种条要藏起来。
pub(crate) fn hide_kinds(hidden: Hidden) {
    let now = view(|r| {
        r.hidden = hidden;
        r.selection = None; // 行变了，原来选的对不上
        (r.window, r.chosen.is_some_and(|i| !r.shown(i)))
    });
    match now {
        Some((window, true)) => choose(window, None, false), // 选中的藏起来了，就不选了
        Some((window, false)) => arrange(window),
        None => {}
    }
}

/// 在左下角写一句话。
pub(crate) fn say(text: &str) {
    let window = view(|r| {
        r.note = text.into();
        r.window
    });
    if let Some(window) = window {
        unsafe { InvalidateRect(window, null(), 0) };
    }
}

/// 弹出小格子给第 `i` 条改序号。
fn choose_number(window: HWND, i: usize) {
    if let Some((font, now)) = view(|r| (r.small, r.adjust.number(i))) {
        pick::number(window, font, i, now, pick::Ask::Number);
    }
}

/// 右键菜单里填了第 `i` 条的整条长度，同一种的一起变。
pub(crate) fn length_typed(i: usize, total: i32) {
    let done = view(|r| {
        let b = r.adjust.bars.get(i)?;
        let old = describe(&[*b]);
        r.adjust.set_kind_length(i, total);
        let new = describe(&r.adjust.bars[i..=i]);
        Some((r.window, format!("改长度：{old} → {new}")))
    });
    if let Some(Some((window, line))) = done {
        crate::log::write(&line);
        arrange(window);
    }
}

/// 小格子里打好了新序号。
pub(crate) fn renumbered(i: usize, number: usize) {
    let done = view(|r| {
        if i >= r.adjust.bars.len() {
            return None;
        }
        r.note.clear();
        let old = r.adjust.number(i);
        r.adjust.renumber(i, number);
        r.show_row(i);
        Some((r.window, old))
    });
    if let Some(Some((window, old))) = done {
        crate::log::write(&format!("改序号：{old} -> {number}"));
        arrange(window);
    }
}

/// 边打边填：选中的那条马上换成这个，先不记进日志和记录。
pub(crate) fn fill(full: Option<Full>) {
    let window = view(|r| {
        if let Some(i) = r.chosen {
            r.adjust.pick(i, full);
        }
        r.note.clear();
        r.window
    });
    if let Some(window) = window {
        arrange(window); // 字的宽窄变了
    }
}

/// 输入框里填好了，给选中的那条。
pub(crate) fn picked(choice: Choice) {
    let new = match &choice {
        Choice::Use(full) => Some(full.clone()),
        Choice::Nothing => None,
    };
    let done = view(|r| {
        let i = r.chosen?;
        r.note.clear();
        match choice {
            Choice::Use(full) => r.adjust.pick(i, Some(full)),
            Choice::Nothing => r.adjust.pick(i, None),
        }
        let full = r.adjust.full_label(i).unwrap_or("不填".into());
        let line = format!(
            "第 {} 条填：{} {full}",
            r.adjust.number(i),
            r.adjust.label(i)
        );
        Some((r.window, line, r.adjust.group(i)))
    });
    if let Some(Some((window, line, group))) = done {
        crate::log::write(&line);
        if let Some(full) = new {
            values::remember(group, &full);
        }
        unsafe { InvalidateRect(window, null(), 0) };
    }
}

/// 从 `from` 拉到 `to`，整条就是这么长。
fn pull(window: HWND, from: (i32, i32), to: (i32, i32)) {
    let new = view(|r| {
        r.note.clear();
        let (adjust, i) = r.with_pulled(from, to);
        r.adjust = adjust;
        r.hover = Some(i);
        r.show_row(i);
        let bar = describe(&r.adjust.bars[i..=i]);
        (i, format!("手动拉：第 {} 条 {bar}", r.adjust.number(i)))
    });
    if let Some((i, line)) = new {
        crate::log::write(&line);
        choose_to_fill(window, i, false);
    }
}

/// 画面调过亮度、饱和度之类的，倒回原来的颜色再认一遍，画面也换成倒回去的。按了才用。
fn recolor(window: HWND) {
    let Some((shot, found, adjust)) = view(|r| {
        r.note.clear();
        (r.shot.clone(), r.found.clone(), r.adjust.clone())
    }) else {
        return;
    };
    // 要一两秒
    let old = unsafe { SetCursor(LoadCursorW(null_mut(), IDC_WAIT)) };
    let new = crate::recolored(&shot, &found, &adjust);
    unsafe { SetCursor(old) };
    let done = new.is_ok();
    view(|r| match new {
        Ok((shot, found, adjust, note)) => {
            (r.shot, r.found) = (Rc::new(shot), Rc::new(found));
            (r.adjust, r.note) = (adjust, note);
            (r.press, r.hover, r.selection, r.scroll) = (None, None, None, 0);
        }
        Err(why) => r.note = why,
    });
    if done {
        choose(window, None, false);
    }
    unsafe { InvalidateRect(window, null(), 0) };
}

/// 找框里没标出来的深红长条，都算「其他」。平时不自动认，按了按钮才找（用户 2026-12-29 要的）。
fn add_long(window: HWND) {
    let new = view(|r| {
        let found = find_long(&r.shot.image(), r.found.region, &r.adjust.bars);
        let add = |(b, known): (HpBar, bool)| {
            let fill = Rect {
                x: b.x,
                y: b.y,
                w: b.fill,
                h: b.thick,
            };
            r.adjust.add_boss(fill, known.then_some(b.total))
        };
        let all: Vec<usize> = found.into_iter().map(add).collect();
        r.note = if all.is_empty() {
            "没找到Boss血条".into()
        } else {
            String::new()
        };
        let bars: Vec<HpBar> = all.iter().map(|i| r.adjust.bars[*i]).collect();
        crate::log::write(&format!("识别Boss血条：{}", describe(&bars)));
        all.first().copied()
    });
    if let Some(Some(i)) = new {
        choose_to_fill(window, i, false);
    }
    unsafe { InvalidateRect(window, null(), 0) };
}

/// 在 `at` 放一条选好的种类。
fn put(window: HWND, at: (i32, i32), kind: Kind) {
    let new = view(|r| {
        r.note.clear();
        let (place, found) = r.spot(at, kind);
        let first = kind == Kind::Boss && found;
        let (i, new) = if first && r.adjust.already(place, kind).is_none() {
            let total = long_total(&r.shot.image(), place);
            (r.adjust.add_boss(place, total), true)
        } else {
            r.adjust.put(place, found, kind)
        };
        if new {
            r.adjust.find_shield(&r.shot.image(), i);
        }
        let bar = describe(&r.adjust.bars[i..=i]);
        let line = format!("手动放：第 {} 条 {bar}", r.adjust.number(i));
        (i, new.then_some(line))
    });
    if let Some((i, line)) = new {
        if let Some(line) = line {
            crate::log::write(&line);
        }
        choose_to_fill(window, i, false);
    }
}

/// 左键点了一下画面：编号上改序号，标过的选中，空的地方不选了。
///
/// 不在这里加条，点到地板也不会冒出血条来（2026-12-27 用户要求）；要加的用右键。
fn click(window: HWND, at: (i32, i32)) {
    if let Some(Some(i)) = view(|r| r.number_at(at)) {
        choose(window, Some(i), false);
        return choose_number(window, i);
    }
    let on = view(|r| r.bar_at(at, false).or_else(|| r.bar_at(at, true))).flatten();
    if let Some(i) = on {
        choose_to_fill(window, i, false);
    } else if view(|r| r.chosen.is_some()) == Some(true) {
        choose(window, None, false);
    }
}

/// 右键点了一下画面：标过的弹出它的菜单，没标的选一种放在这里。
fn right_click(window: HWND, at: (i32, i32)) {
    // 别的血条可能压在这条的空槽上，所以空槽里的颜色当成没标的
    let on = view(|r| {
        let empty = || r.bar_at(at, true).filter(|_| r.clicked(at).is_none());
        r.bar_at(at, false).or_else(empty)
    });
    match on {
        Some(Some(i)) => bar_menu(window, i),
        Some(None) => {
            let kind = pick::new_menu(window);
            // 菜单开着的时候可能又框了一次
            if let Some(kind) = kind.filter(|_| view(|r| r.window == window) == Some(true)) {
                put(window, at, kind);
            }
        }
        None => {}
    }
}

/// 主窗口里面 `inner` 这么大时，一行一行填的框放在哪：左、上、宽、高。
pub(crate) fn list_box(main: HWND, inner: (i32, i32)) -> (i32, i32, i32, i32) {
    let s = |v| scaled(main, v);
    (
        inner.0 - s(SIDE) + s(12),
        inner.1 - s(TYPING) + s(TABLE_TOP),
        s(SIDE - 24),
        s(TABLE),
    )
}

/// 标好的画面做成图片：现在看得到的那一块，不比原来的截图糊。
fn picture_of(r: &ResultView) -> Option<Picture> {
    let part = r.camera.visible();
    let zoom = r.camera.zoom().clamp(1.0, 8.0);
    let size = |v: i32| (f64::from(v) * zoom).round() as i32;
    let mut r = r.clone();
    r.camera = Camera::new(part, (size(part.w), size(part.h)));
    (r.hover, r.chosen, r.press) = (None, None, None);
    r.pulling = false;
    r.labels = labels(&r);
    let (w, h) = r.camera.room();
    picture::draw(w, h, |dc| paint_picture(dc, &r))
}

fn copy_picture(window: HWND) {
    let done = view(|r| r.clone()).and_then(|r| picture_of(&r));
    let done = done.is_some_and(|p| copy::picture(window, &p));
    say(if done {
        "图片已复制"
    } else {
        "没复制上，再试一次"
    });
}

fn save_picture() {
    let Some(r) = view(|r| r.clone()) else {
        return;
    };
    // 先画好，选地方的时候画面变了也不影响
    let Some(image) = picture_of(&r) else {
        return say("图片太大，内存不够");
    };
    let Some(path) = with(|a| a.main).and_then(picture::ask_path) else {
        return;
    };
    match picture::save(&image, &path) {
        Ok(()) => say("图片已保存"),
        Err(why) => {
            crate::log::write(&format!("图片存不了：{why}"));
            say(&format!("图片存不了：{why}"));
        }
    }
}

pub(crate) fn focus() {
    if let Some(window) = view(|r| r.window) {
        unsafe { SetFocus(window) };
    }
}

/// 按大小摆好格子和画面。
fn layout(window: HWND) {
    let mut client = RECT {
        left: 0,
        top: 0,
        right: 0,
        bottom: 0,
    };
    unsafe { GetClientRect(window, &mut client) };
    let s = |v| scaled(window, v);
    let (w, h) = (client.right, client.bottom);
    if w <= s(SIDE) || h <= s(FOOT) {
        return; // 最小化了
    }
    let parts = view(|r| {
        r.client = (w, h);
        r.camera.resize((w - s(SIDE), h - s(FOOT)));
        (r.other, r.buttons)
    });
    if let Some((other, [copy, save])) = parts {
        let top = h - s(FOOT) + s(7);
        unsafe {
            MoveWindow(other, s(78), top, s(52), s(26), 1);
            let right = w - s(SIDE);
            MoveWindow(copy, right - s(2 * BUTTON + 8), top, s(BUTTON), s(28), 1);
            MoveWindow(save, right - s(BUTTON), top, s(BUTTON), s(28), 1);
            let search = with(|a| a.search.as_ref().map(|s| (s.edit, s.list)));
            if let Some((edit, list)) = search {
                let top = h - s(TYPING);
                MoveWindow(edit, right + s(108), top + s(8), s(SIDE - 120), s(30), 1);
                let (left, top) = (right + s(12), top + s(TABLE_TOP));
                MoveWindow(list, left, top, s(SIDE - 24), s(TABLE), 1);
            }
        }
    }
    arrange(window);
}

/// 换上新的结果，主窗口跟着变大。
pub(crate) fn open(shot: Rc<Shot>, found: Found, adjust: Adjust, note: String) {
    let region = found.region;
    let Some(main) = with(|a| a.main) else {
        return;
    };
    if let Some(old) = view(|r| r.window) {
        unsafe { DestroyWindow(old) };
    }
    let class = register("WWRHpResult", Some(proc), IDC_ARROW);
    let whole = view_box(region, &adjust.bars, shot.width, shot.height);
    let hidden = with(|a| a.hidden);
    unsafe {
        // 放在框所在的那块屏幕上
        let middle = POINT {
            x: shot.left + region.x + region.w / 2,
            y: shot.top + region.y + region.h / 2,
        };
        let mut info: MONITORINFO = std::mem::zeroed();
        info.cbSize = size_of::<MONITORINFO>() as u32;
        GetMonitorInfoW(
            MonitorFromPoint(middle, MONITOR_DEFAULTTONEAREST),
            &mut info,
        );
        let work = info.rcWork;
        let window = CreateWindowExW(
            0,
            class.as_ptr(),
            null(),
            WS_CHILD | WS_VISIBLE | WS_CLIPCHILDREN | WS_CLIPSIBLINGS,
            0,
            0,
            0,
            0,
            main,
            null_mut(),
            GetModuleHandleW(null()),
            null(),
        );
        if window.is_null() {
            return crate::log::write("显示结果的地方建不起来");
        }
        let s = |v| scaled(window, v);
        let (work_w, work_h) = (work.right - work.left, work.bottom - work.top);
        let max = (
            s(VIEW_MAX.0).min(work_w * 9 / 10 - s(SIDE)),
            s(VIEW_MAX.1).min(work_h * 9 / 10 - s(FOOT)),
        );
        let zoom = zoom_to_fit(whole, max);
        let grow = |v: i32, least: i32| ((f64::from(v) * zoom).round() as i32).max(s(least));
        let room = (grow(whole.w, VIEW_MIN.0), grow(whole.h, VIEW_MIN.1));
        let (bold, small) = (shot::font(s(20), true), shot::font(s(14), false));
        let box_of = |id: i32, shown: u32| {
            let edit = CreateWindowExW(
                WS_EX_CLIENTEDGE,
                wide("EDIT").as_ptr(),
                null(),
                WS_CHILD | shown | (ES_NUMBER | ES_CENTER) as u32,
                0,
                0,
                0,
                0,
                window,
                id as usize as HMENU,
                GetModuleHandleW(null()),
                null(),
            );
            SendMessageW(edit, EM_LIMITTEXT, 4, 0);
            SendMessageW(edit, WM_SETFONT, small as usize, 0);
            edit
        };
        let other = box_of(ID_OTHER, 0);
        let button = |text: &str, id: i32| {
            let button = CreateWindowExW(
                0,
                wide("BUTTON").as_ptr(),
                wide(text).as_ptr(),
                WS_CHILD | WS_VISIBLE | BS_PUSHBUTTON as u32,
                0,
                0,
                0,
                0,
                window,
                id as usize as HMENU,
                GetModuleHandleW(null()),
                null(),
            );
            SendMessageW(button, WM_SETFONT, small as usize, 0);
            button
        };
        let buttons = [button("复制图片", ID_COPY), button("另存为", ID_SAVE)];
        search::build(window, small);
        with(|a| {
            a.result = Some(ResultView {
                window,
                shot,
                found: Rc::new(found),
                adjust,
                note,
                camera: Camera::new(whole, room),
                client: (0, 0),
                bold,
                small,
                press: None,
                pulling: false,
                table: false,
                hover: None,
                chosen: None,
                hidden,
                scroll: 0,
                other,
                buttons,
                selection: None,
                labels: Vec::new(),
            });
        });
        crate::expand(main, (room.0 + s(SIDE), room.1 + s(FOOT)), work);
        crate::layout(main);
        show_table();
        choose(window, None, false); // 先不选，鼠标移到哪条右边就到哪条
    }
}

fn write(dc: HDC, font: HFONT, color: u32, text: &str, area: Area, how: DRAW_TEXT_FORMAT) {
    let mut area = RECT {
        left: area.0,
        top: area.1,
        right: area.2,
        bottom: area.3,
    };
    unsafe {
        SelectObject(dc, font);
        SetTextColor(dc, color);
        DrawTextW(dc, wide(text).as_ptr(), -1, &mut area, how | DT_NOPREFIX);
    }
}

const ONE_LINE: DRAW_TEXT_FORMAT = DT_SINGLELINE | DT_VCENTER | DT_END_ELLIPSIS;

/// 条两头和中间的竖线：白的带黑边，什么颜色上都看得见。
fn mark(dc: HDC, x: i32, y0: i32, y1: i32) {
    shot::fill(dc, x - 2, y0 - 1, x + 2, y1 + 1, 0);
    shot::fill(dc, x - 1, y0, x + 1, y1, WHITE);
}

/// 一条的三根竖线。
fn marks(dc: HDC, r: &ResultView, b: &HpBar) {
    let (x0, y0, x1, y1) = r.place(b);
    let (end, _) = r.camera.to_window(b.x + b.fill, b.y);
    let (up, down) = match lean(b.kind) {
        Lean::Middle => (4, 4),
        Lean::Up => (4, 0),
        Lean::Down => (0, 4),
    };
    for x in [x0, end, x1] {
        mark(dc, x, y0 - up, y1 + down);
    }
}

/// 白字带黑边；没看清的是黄字。
fn write_on_bar(dc: HDC, font: HFONT, text: &str, sure: bool, a: Area) {
    let how = DT_SINGLELINE | DT_VCENTER | DT_CENTER | DT_NOCLIP;
    let edges = (-1..=1).flat_map(|dx| (-1..=1).map(move |dy| (dx, dy)));
    for (dx, dy) in edges.filter(|d| *d != (0, 0)) {
        let moved = (a.0 + dx, a.1 + dy, a.2 + dx, a.3 + dy);
        write(dc, font, 0, text, moved, how);
    }
    let ink = if sure { WHITE } else { UNSURE_COLOR };
    write(dc, font, ink, text, a, how);
}

/// 条里的字用多大：跟着条的粗细走。用完要删。
fn bar_font(r: &ResultView) -> HFONT {
    let thick = r.adjust.usual_thick().unwrap_or(0);
    let s = |v| scaled(r.window, v);
    let high = (f64::from(thick) * r.camera.zoom() * 0.8) as i32;
    shot::font(high.clamp(s(13), s(24)), true)
}

/// 第几条、里面写什么、写在哪（没地方写就没有）。
type OnBar = (usize, String, Option<Area>);

/// 露在画面里的条，顺序和 `seen` 一样。
fn texts(dc: HDC, r: &ResultView, font: HFONT) -> Vec<OnBar> {
    let seen = r.seen();
    let texts: Vec<String> = seen.iter().map(|(i, _)| r.adjust.whole_label(*i)).collect();
    let size = |text: &String| {
        let (w, h) = text_size(dc, font, text);
        (w + 2, h * 4 / 5) // 字体上下自带的空不算
    };
    let sizes: Vec<_> = texts.iter().map(size).collect();
    let bars = &r.adjust.bars;
    let area = |(i, a): &(usize, Area)| (*a, lean(bars[*i].kind));
    let spots = place_texts(&seen.iter().map(area).collect::<Vec<_>>(), &sizes);
    let all = seen.iter().zip(texts).zip(spots);
    all.map(|(((i, _), text), spot)| (*i, text, spot)).collect()
}

/// 每条里写剩多少。正在拖的那条不写，免得挡着，放大的那一块下面有。
fn paint_texts(dc: HDC, r: &ResultView, dragging: Option<usize>) {
    let font = bar_font(r);
    for (i, text, spot) in texts(dc, r, font) {
        if let Some(area) = spot.filter(|_| dragging != Some(i)) {
            write_on_bar(dc, font, &text, r.adjust.bars[i].sure, area);
        }
    }
    unsafe { DeleteObject(font) };
}

/// 拉的时候在旁边放大显示那一头，下面写剩多少。`x` 是竖线在截图里的第几列。
fn paint_lens(dc: HDC, r: &ResultView, x: i32, b: &HpBar, text: &str) {
    const COLUMNS: i32 = 21;
    const LINES: i32 = 11;
    let s = |v| scaled(r.window, v);
    let (big, room) = (s(8), r.camera.room());
    let (w, h, foot) = (COLUMNS * big, LINES * big, s(28));
    let (at, _) = r.camera.to_window(x, b.y);
    let (_, top, _, bottom) = r.place(b);
    let above = top - s(24) - h - foot;
    let y = if above >= 0 { above } else { bottom + s(24) };
    let left = (at - w / 2).clamp(0, (room.0 - w).max(0));
    let from = (x - COLUMNS / 2, b.y + b.thick / 2 - LINES / 2);
    shot::fill(dc, left - 2, y - 2, left + w + 2, y + h + foot + 2, WHITE);
    shot::fill(dc, left, y, left + w, y + h + foot, 0x30_3030);
    unsafe {
        SetStretchBltMode(dc, COLORONCOLOR);
        StretchBlt(
            dc, left, y, w, h, r.shot.dc, from.0, from.1, COLUMNS, LINES, SRCCOPY,
        );
    }
    mark(dc, left + (x - from.0) * big, y + 1, y + h - 1);
    let area = (left, y + h, left + w, y + h + foot);
    let how = DT_SINGLELINE | DT_VCENTER | DT_CENTER;
    write(dc, r.bold, WHITE, text, area, how);
}

fn paint_picture(dc: HDC, r: &ResultView) {
    let (w, h) = r.camera.room();
    shot::fill(dc, 0, 0, w, h, 0x40_4040);
    let v = r.camera.visible();
    let (left, top) = r.camera.to_window(v.x, v.y);
    let (right, bottom) = r.camera.to_window(v.x + v.w, v.y + v.h);
    let enlarged = r.camera.zoom() >= 1.0;
    unsafe {
        // 放大时不抹平像素，右端看得清是哪一格
        SetStretchBltMode(dc, if enlarged { COLORONCOLOR } else { HALFTONE });
        StretchBlt(
            dc,
            left,
            top,
            right - left,
            bottom - top,
            r.shot.dc,
            v.x,
            v.y,
            v.w,
            v.h,
            SRCCOPY,
        );
    }
    for (i, b) in r.bars() {
        if r.hover == Some(i) || r.chosen == Some(i) {
            let (x0, y0, x1, y1) = r.place(b);
            shot::frame(dc, x0 - 3, y0 - 3, x1 + 4, y1 + 4, 2, WHITE);
        }
        marks(dc, r, b);
    }
    for (i, l) in r.labels.iter().filter(|(_, l)| l.moved) {
        let (x0, y0, x1, y1) = r.place(&r.adjust.bars[*i]);
        let (a, y) = (l.area, (y0 + y1) / 2);
        let to = (((a.0 + a.2) / 2).clamp(x0, x1), y);
        let from = (to.0.clamp(a.0, a.2), y.clamp(a.1, a.3));
        shot::line(dc, from, to, r.color(*i));
    }
    let dragged = match r.press {
        Some(Press::Handle {
            bar,
            part,
            moved: true,
            ..
        }) => Some((bar, part)),
        Some(Press::Move {
            bar, moved: true, ..
        }) => Some((bar, Part::Left)),
        _ => None,
    };
    paint_texts(dc, r, dragged.map(|d| d.0));
    // 编号最后画，不会被别的线划过
    for (i, l) in &r.labels {
        let a = l.area;
        if r.hover == Some(*i) {
            shot::fill(dc, a.0 - 2, a.1 - 2, a.2 + 2, a.3 + 2, WHITE);
        }
        shot::fill(dc, a.0, a.1, a.2, a.3, r.color(*i));
        let how = DT_SINGLELINE | DT_VCENTER | DT_CENTER;
        write(dc, r.small, 0, &r.adjust.number(*i).to_string(), a, how);
    }
    if let Some((i, part)) = dragged {
        let b = &r.adjust.bars[i];
        let x = match part {
            Part::Left => b.x,
            Part::Fill => b.x + b.fill,
            Part::Right => b.x + b.total,
        };
        paint_lens(dc, r, x, b, &r.adjust.whole_label(i));
    }
    if let Some(Press::Draw(from, to)) = r.press {
        if (from.0 - to.0).abs() >= DRAW_PX {
            // 和松手以后一模一样地算：不然敌人血条拉到一半写着 90%，一松手跳成 70%
            let (adjust, i) = r.with_pulled(from, to);
            let b = &adjust.bars[i];
            marks(dc, r, b);
            let x = if to.0 < from.0 { b.x } else { b.x + b.total };
            paint_lens(dc, r, x, b, &adjust.whole_label(i));
        }
    }
}

fn paint_list(dc: HDC, r: &ResultView) {
    let s = |v| scaled(r.window, v);
    let (left, right) = (r.camera.room().0, r.client.0);
    let (ink, rows) = (unsafe { GetSysColor(COLOR_BTNTEXT) }, r.rows());
    let bars = r.order();
    for (row, &i) in bars.iter().skip(r.scroll).take(rows).enumerate() {
        let top = row as i32 * s(ROW);
        let bottom = top + s(ROW);
        let back = match (r.chosen == Some(i), r.hover == Some(i)) {
            (true, _) => Some(CHOSEN_BACK),
            (_, true) => Some(HOVER_BACK),
            _ => None,
        };
        if let Some(back) = back {
            shot::fill(dc, left + s(4), top, right, bottom, back);
        }
        // 编号的底色和画面里的一样，好对上
        let badge = (left + s(8), top + s(4), left + s(34), bottom - s(4));
        shot::fill(dc, badge.0, badge.1, badge.2, badge.3, r.color(i));
        let how = DT_SINGLELINE | DT_VCENTER | DT_CENTER;
        write(dc, r.small, 0, &r.adjust.number(i).to_string(), badge, how);
        let runs = r.runs(dc, i);
        if !r.adjust.bars[i].sure {
            let from = runs[1].left;
            let to = from + text_size(dc, r.bold, &runs[1].text).0;
            let (from, to) = (from - s(4), to + s(4));
            shot::fill(dc, from, top + s(2), to, bottom - s(2), UNSURE_COLOR);
        }
        for run in runs.iter().skip(1) {
            let area = (run.left, top, right - s(6), bottom);
            write(dc, run.font, ink, &run.text, area, ONE_LINE);
        }
        let Some(selection) = r.selection else {
            continue;
        };
        for (k, from, to) in copy::chosen(dc, &runs, r.scroll + row, selection) {
            // 选中的那一截换底色再写一遍
            let run = &runs[k];
            let (from, to) = (from, to.min(right - s(6)));
            unsafe {
                let saved = SaveDC(dc);
                IntersectClipRect(dc, from, top + s(2), to, bottom - s(2));
                shot::fill(dc, from, top, to, bottom, GetSysColor(COLOR_HIGHLIGHT));
                let area = (run.left, top, right - s(6), bottom);
                let white = GetSysColor(COLOR_HIGHLIGHTTEXT);
                write(dc, run.font, white, &run.text, area, ONE_LINE);
                RestoreDC(dc, saved);
            }
        }
    }
    if bars.len() > rows {
        let (all, height) = (bars.len() as i32, rows as i32 * s(ROW));
        let top = r.scroll as i32 * height / all;
        let size = rows as i32 * height / all;
        shot::fill(dc, right - s(5), top, right - s(1), top + size, 0xa0_a0a0);
    }
}

fn paint(window: HWND) {
    let Some(r) = view(|r| r.clone()) else {
        return shot::paint_buffered(window, |_| {});
    };
    shot::paint_buffered(window, |dc| {
        let s = |v| scaled(window, v);
        let (w, h) = r.client;
        let face = unsafe { GetSysColor(COLOR_BTNFACE) };
        let ink = unsafe { GetSysColor(COLOR_BTNTEXT) };
        unsafe { SetBkMode(dc, TRANSPARENT as i32) };
        paint_picture(dc, &r);
        // 伸到画面外的线和编号用底色盖掉
        let room = r.camera.room();
        shot::fill(dc, room.0, 0, w, h, face);
        shot::fill(dc, 0, room.1, room.0, h, face);
        shot::frame(dc, 0, 0, room.0, room.1, 1, LINE);
        paint_list(dc, &r);
        // 输入框左边写着填的是哪一条、填什么
        let top = h - s(TYPING);
        if let Some(i) = r.chosen.filter(|_| !r.table) {
            let group = r.adjust.group(i);
            let what = values::TABS.iter().find(|t| t.0 == group);
            let area = (room.0 + s(40), top + s(8), room.0 + s(106), top + s(38));
            write(dc, r.small, ink, what.map_or("", |t| t.1), area, ONE_LINE);
            let badge = (room.0 + s(8), top + s(12), room.0 + s(34), top + s(34));
            shot::fill(dc, badge.0, badge.1, badge.2, badge.3, r.color(i));
            let how = DT_SINGLELINE | DT_VCENTER | DT_CENTER;
            write(dc, r.small, 0, &r.adjust.number(i).to_string(), badge, how);
        }
        let now = with(|a| a.group);
        for ((group, text), area) in values::TABS.into_iter().zip(r.tabs()).filter(|_| r.table) {
            let (x0, y0, x1, y1) = area;
            // 正在改的那张是它的颜色，别的是灰的
            let (back, ink) = if group == now {
                (color_of(group), 0)
            } else {
                (face, ink)
            };
            shot::fill(dc, x0, y0, x1, y1, back);
            shot::frame(dc, x0, y0, x1, y1, 1, LINE);
            let how = DT_SINGLELINE | DT_VCENTER | DT_CENTER;
            write(dc, r.small, ink, text, area, how);
        }
        let (pull, long, color) = (r.pull_button(), r.long_button(), r.color_button());
        for (text, area, on) in [
            ("颜色校正", color, false),
            ("识别Boss血条", long, false),
            ("编辑模式", pull, r.pulling),
            ("编辑数值", r.table_button(), r.table),
        ] {
            let back = if on { CHOSEN_BACK } else { face };
            shot::fill(dc, area.0, area.1, area.2, area.3, back);
            shot::frame(dc, area.0, area.1, area.2, area.3, 1, LINE);
            let how = DT_SINGLELINE | DT_VCENTER | DT_CENTER;
            write(dc, r.small, if on { 0 } else { ink }, text, area, how);
        }
        let row = (room.1 + s(4), room.1 + s(36));
        let mut zoom = format!("放大 {:.1} 倍", r.camera.zoom());
        // 填「其他」长度的格子，有「其他」才有
        let (at, other) = (s(12), r.adjust.has_other());
        let (hint, unit) = if other {
            ("其他长度", "像素")
        } else {
            ("", "")
        };
        let start = at + if other { s(164) } else { 0 };
        if start + s(90) > color.0 {
            zoom.clear(); // 窗口小，放不下
        }
        for (text, left, right) in [
            (hint, at, at + s(64)),
            (unit, at + s(122), at + s(156)),
            (&zoom, start, start + s(90)),
            (&r.note, start + s(98), long.0 - s(8)),
        ] {
            write(
                dc,
                r.small,
                ink,
                text,
                (left, row.0, right, row.1),
                ONE_LINE,
            );
        }
    });
}

/// 在输入框里按了 Esc：没打过字就是不拉条了。
pub(crate) fn stop_editing() {
    if let Some(window) = view(|r| r.window) {
        edit_mode(window, false);
    }
}

/// 进编辑模式，或者退出来。
fn edit_mode(window: HWND, on: bool) {
    view(|r| {
        r.pulling = on;
        r.hover = None;
        r.note.clear();
    });
    unsafe { InvalidateRect(window, null(), 0) };
}

fn button_down(window: HWND, at: (i32, i32), left: bool) {
    unsafe { SetFocus(window) }; // 点了别处就不再往格子里打字
    if let Some(group) = view(|r| r.tab_at(at)).flatten() {
        // 只换正在改的那张，选中哪条不变
        if left && with(|a| a.group) != group {
            say("");
            values::show(group);
            unsafe { InvalidateRect(window, null(), 0) };
        }
        type_in_table();
        return;
    }
    if view(|r| r.on_pull_button(at)) == Some(true) {
        if left {
            edit_mode(window, view(|r| !r.pulling) == Some(true));
        }
        return;
    }
    if view(|r| r.on_color_button(at)) == Some(true) {
        if left {
            recolor(window);
        }
        return;
    }
    if view(|r| r.on_long_button(at)) == Some(true) {
        if left {
            add_long(window);
        }
        return;
    }
    if view(|r| r.on_table_button(at)) == Some(true) {
        if left {
            edit_table(window, !table_open());
        }
        return;
    }
    let pressed = view(|r| {
        if r.press.is_some() {
            return false; // 另一个键还按着
        }
        if r.selection.take().is_some() {
            unsafe { InvalidateRect(window, null(), 0) };
        }
        r.press = match (r.on_picture(at), left) {
            (true, true) => Some(match r.handle_at(at) {
                Some((bar, part)) => Press::Handle {
                    bar,
                    part,
                    from: at,
                    moved: false,
                },
                None => match r.movable(at) {
                    Some(bar) => Press::Move {
                        bar,
                        from: at,
                        old: r.adjust.bars[bar],
                        moved: false,
                        free: false,
                    },
                    None if r.pulling => Press::Draw(at, at),
                    None => Press::Pan {
                        left,
                        from: at,
                        last: at,
                        moved: false,
                    },
                },
            }),
            (true, false) => Some(Press::Pan {
                left,
                from: at,
                last: at,
                moved: false,
            }),
            (false, true) => r.row_at(at).map(|bar| Press::Row {
                bar,
                from: at,
                start: r.text_at(at),
            }),
            (false, false) => None,
        };
        r.press.is_some()
    });
    if pressed == Some(true) {
        unsafe { SetCapture(window) };
    }
}

fn mouse_move(window: HWND, at: (i32, i32)) {
    /// 动了以后要做什么
    enum Then {
        Nothing,
        Repaint,
        Arrange,
    }
    let far = |a: (i32, i32), b: (i32, i32)| (a.0 - b.0).abs().max((a.1 - b.1).abs());
    let then = view(|r| match r.press {
        Some(Press::Handle {
            bar,
            part,
            from,
            moved,
        }) => {
            if !moved && (at.0 - from.0).abs() < 3 {
                return Then::Nothing;
            }
            let part = if !moved && at.0 > from.0 {
                r.adjust.outward(bar, part)
            } else {
                part
            };
            r.press = Some(Press::Handle {
                bar,
                part,
                from,
                moved: true,
            });
            r.adjust.drag(bar, part, r.camera.to_shot(at).0);
            Then::Arrange
        }
        Some(Press::Move {
            bar,
            from,
            old,
            moved,
            free,
        }) => {
            if !moved && far(at, from) < DRAW_PX {
                return Then::Nothing;
            }
            let free = free || (at.1 - from.1).abs() >= DRAW_PX;
            r.press = Some(Press::Move {
                bar,
                from,
                old,
                moved: true,
                free,
            });
            r.move_bar(bar, &old, from, at, free);
            Then::Arrange
        }
        Some(Press::Draw(from, _)) => {
            r.press = Some(Press::Draw(from, at));
            Then::Repaint
        }
        Some(Press::Pan {
            left,
            from,
            last,
            moved,
        }) => {
            if !moved && far(at, from) < DRAW_PX {
                return Then::Nothing;
            }
            r.camera.pan(at.0 - last.0, at.1 - last.1);
            r.press = Some(Press::Pan {
                left,
                from,
                last: at,
                moved: true,
            });
            Then::Arrange
        }
        Some(Press::Row { from, start, .. }) => {
            if r.selection.is_none() && far(at, from) < SELECT_PX {
                return Then::Nothing;
            }
            r.selection = Some((start, r.text_at(at)));
            Then::Repaint
        }
        None => {
            let hover = r.hover_at(at);
            if hover == r.hover {
                return Then::Nothing;
            }
            r.hover = hover;
            // 选中了一条，右边就停在那条上，不跟着鼠标走（2026-12-26 用户要求）
            if let Some(i) = hover.filter(|_| r.chosen.is_none() && r.on_picture(at)) {
                r.show_row(i);
            }
            Then::Repaint
        }
    });
    match then {
        Some(Then::Arrange) => {
            arrange(window);
        }
        Some(Then::Repaint) => unsafe {
            InvalidateRect(window, null(), 0);
        },
        _ => {}
    }
}

fn button_up(window: HWND, at: (i32, i32), left: bool) {
    let press = view(|r| {
        let mine = !matches!(r.press, Some(Press::Pan { left: l, .. }) if l != left);
        if mine {
            r.press.take()
        } else {
            None
        }
    });
    let Some(Some(press)) = press else {
        return;
    };
    unsafe { ReleaseCapture() };
    match press {
        Press::Handle {
            bar, moved: true, ..
        } => {
            let line = view(|r| describe(&r.adjust.bars));
            crate::log::write(&format!("手动改了：{}", line.unwrap_or_default()));
            choose_to_fill(window, bar, false); // 接着拖还是它
        }
        Press::Move {
            bar, moved: true, ..
        } => {
            let line = view(|r| {
                let bars = &r.adjust;
                format!(
                    "手动挪：第 {} 条 {}",
                    bars.number(bar),
                    describe(&bars.bars[bar..=bar])
                )
            });
            crate::log::write(&line.unwrap_or_default());
            choose_to_fill(window, bar, false);
        }
        Press::Handle { from, .. } | Press::Move { from, .. } => click(window, from),
        Press::Draw(from, _) if (at.0 - from.0).abs() >= DRAW_PX => pull(window, from, at),
        Press::Draw(from, _) => {
            click(window, from);
            unsafe { InvalidateRect(window, null(), 0) };
        }
        // 拖过就是选字，不当成点
        Press::Row { .. } if view(|r| r.selection.is_some()) == Some(true) => {}
        Press::Row { bar: i, .. } => {
            if view(|r| r.row_at(at)) == Some(Some(i)) {
                choose_to_fill(window, i, true);
            }
        }
        Press::Pan { moved: true, .. } => {}
        Press::Pan {
            left: true, from, ..
        } => click(window, from),
        Press::Pan { from, .. } => right_click(window, from),
    }
}

/// 右键点了第 `i` 条，画面上的、列表里的都行。
fn bar_menu(window: HWND, i: usize) {
    choose(window, Some(i), false); // 让人看见改的是哪条
    let now = view(|r| {
        let b = &r.adjust.bars[i];
        let total = (!r.adjust.is_endless(i)).then_some(b.total);
        (b.kind, r.adjust.is_pinned(i), total)
    });
    let Some(what) = now.and_then(|(kind, pinned, total)| pick::menu(window, kind, pinned, total))
    else {
        return;
    };
    // 菜单开着的时候可能又框了一次
    if view(|r| r.window == window && i < r.adjust.bars.len()) != Some(true) {
        return;
    }
    match what {
        pick::Do::Kind(kind) => set_kind(window, i, kind),
        pick::Do::Length => {
            let now = view(|r| (r.small, r.adjust.bars[i].total));
            if let Some((font, total)) = now {
                pick::number(window, font, i, total as usize, pick::Ask::Length);
            }
        }
        pick::Do::Pin => pin(window, i),
        pick::Do::Remove => remove(window, i),
    }
}

/// 固定第 `i` 条，或者取消。
fn pin(window: HWND, i: usize) {
    let line = view(|r| {
        r.adjust.toggle_pin(&r.shot.image(), i);
        let what = if r.adjust.is_pinned(i) {
            "固定"
        } else {
            "取消固定"
        };
        let bar = describe(&r.adjust.bars[i..=i]);
        format!("{what}：第 {} 条 {bar}", r.adjust.number(i))
    });
    crate::log::write(&line.unwrap_or_default());
    arrange(window);
}

/// 上一次的结果里固定着的，和它们是在什么画面上的。
pub(crate) fn pins() -> Option<(Place, Vec<Pin>)> {
    view(|r| (r.found.place, r.adjust.pins()))
}

/// 第 `i` 条改成 `kind` 这一种。
fn set_kind(window: HWND, i: usize, kind: Kind) {
    let line = view(|r| {
        let bar = *r.adjust.bars.get(i)?;
        let old = describe(&[bar]);
        if kind == Kind::Boss {
            // 「其他」：整条多长从画面里量，量不到就先照原来的
            let fill = Rect {
                x: bar.x,
                y: bar.y,
                w: bar.fill,
                h: bar.thick,
            };
            // 右边没看出空槽的不算量到，不然没满的也成了 100%
            let total = long_total(&r.shot.image(), fill).filter(|t| *t > bar.fill);
            r.adjust.set_kind(i, kind);
            if let Some(total) = total {
                r.adjust.set_kind_length(i, total);
            }
        } else {
            r.adjust.set_kind(i, kind);
        }
        r.adjust.find_shield(&r.shot.image(), i);
        let new = describe(&r.adjust.bars[i..=i]);
        Some(format!(
            "改种类：第 {} 条 {old} → {new}",
            r.adjust.number(i)
        ))
    });
    if let Some(Some(line)) = line {
        crate::log::write(&line);
        choose_to_fill(window, i, false);
    }
}

/// 复制，没有字就不动剪贴板。
fn copy_text(window: HWND, text: Option<String>) {
    if let Some(text) = text.filter(|t| !t.is_empty()) {
        let done = copy::text(window, &text);
        say(if done {
            "已复制"
        } else {
            "没复制上，再试一次"
        });
    }
}

fn remove(window: HWND, i: usize) {
    let gone = view(|r| {
        r.hover = None;
        let chosen = match r.chosen {
            Some(c) if c == i => None,
            Some(c) if c > i => Some(c - 1),
            other => other,
        };
        (r.adjust.number(i), r.adjust.remove(i), chosen)
    });
    if let Some((number, bar, chosen)) = gone {
        crate::log::write(&format!("手动删：第 {number} 条 {}", describe(&[bar])));
        choose(window, chosen, false);
    }
}

unsafe extern "system" fn proc(window: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_KEYDOWN if wp as u8 == b'C' && GetKeyState(i32::from(VK_CONTROL)) < 0 => {
            copy_text(window, view(|r| r.selected()).flatten());
        }
        WM_KEYDOWN if wp as u16 == VK_ESCAPE => edit_mode(window, false),
        WM_LBUTTONDOWN => button_down(window, mouse(lp), true),
        WM_RBUTTONDOWN => button_down(window, mouse(lp), false),
        WM_MOUSEMOVE => mouse_move(window, mouse(lp)),
        WM_LBUTTONUP => button_up(window, mouse(lp), true),
        WM_RBUTTONUP => {
            let at = mouse(lp);
            let row = view(|r| r.row_at(at).filter(|_| r.press.is_none()));
            if let Some(Some(i)) = row {
                bar_menu(window, i);
            } else {
                button_up(window, at, false);
            }
        }
        WM_MOUSEWHEEL => {
            let (x, y) = mouse(lp);
            let mut at = POINT { x, y };
            ScreenToClient(window, &mut at);
            let at = (at.x, at.y);
            let steps = f64::from((wp >> 16) as i16) / f64::from(WHEEL_DELTA);
            view(|r| {
                if r.on_picture(at) {
                    r.camera.zoom_at(at, steps);
                } else {
                    let rows = -(3.0 * steps).round() as isize;
                    r.scroll = r.scroll.saturating_add_signed(rows); // arrange 会收回来
                }
            });
            arrange(window);
        }
        // 拖到一半被别的窗口抢走鼠标，就当松手了
        WM_CAPTURECHANGED => {
            view(|r| r.press = None);
            InvalidateRect(window, null(), 0);
        }
        WM_SETCURSOR if lp as u32 & 0xffff == HTCLIENT && wp as HWND == window => {
            let mut at = POINT { x: 0, y: 0 };
            GetCursorPos(&mut at);
            ScreenToClient(window, &mut at);
            let at = (at.x, at.y);
            let cursor = view(|r| {
                if matches!(r.press, Some(Press::Pan { moved: true, .. })) {
                    IDC_SIZEALL
                } else if r.over_text(at) {
                    IDC_IBEAM
                } else if r.handle_at(at).is_some() {
                    IDC_SIZEWE
                } else if r.on_pull_button(at)
                    || r.on_long_button(at)
                    || r.on_color_button(at)
                    || r.on_table_button(at)
                    || r.tab_at(at).is_some()
                    || r.number_at(at).is_some()
                {
                    IDC_HAND
                } else if r.movable(at).is_some() {
                    IDC_SIZEALL
                } else if r.bar_at(at, true).is_some() {
                    IDC_HAND
                } else if r.pulling && r.on_picture(at) {
                    IDC_CROSS
                } else {
                    IDC_ARROW
                }
            });
            SetCursor(LoadCursorW(null_mut(), cursor.unwrap_or(IDC_ARROW)));
            return 1;
        }
        WM_SIZE => layout(window),
        WM_COMMAND if wp as i32 == ID_COPY => {
            copy_picture(window);
            SetFocus(window); // 不然按空格又会点到它
        }
        WM_COMMAND if wp as i32 == ID_SAVE => {
            save_picture();
            SetFocus(window);
        }
        WM_COMMAND if with(|a| a.search.as_ref().is_some_and(|s| s.edit == lp as HWND)) => {
            match (wp >> 16) as u32 {
                EN_CHANGE => search::changed(),
                EN_KILLFOCUS => search::finish(),
                _ => {}
            }
        }
        WM_COMMAND if wp == ID_OTHER as usize | (EN_CHANGE as usize) << 16 => {
            let changed = view(|r| {
                let new = typed_length(r.other).filter(|v| *v >= MIN_LENGTH)?;
                let fresh = r.adjust.has_other() && r.adjust.other() != Some(new);
                fresh.then(|| r.adjust.set_other(new))
            });
            if changed.flatten().is_some() {
                arrange(window);
            }
        }
        // 填完了记一笔；没填完的变回去
        WM_COMMAND if wp == ID_OTHER as usize | (EN_KILLFOCUS as usize) << 16 => {
            let length = view(|r| r.adjust.other()).flatten();
            if let Some(length) = length {
                crate::log::write(&format!("其他长度：{length}"));
            }
            show_other();
        }
        WM_PAINT => paint(window),
        WM_ERASEBKGND => return 1,
        WM_DESTROY => {
            with(|a| a.search = None);
            if let Some(r) = with(|a| a.result.take()) {
                if let Some(length) = r.adjust.length() {
                    crate::log::write(&format!("整条长度：{length}"));
                }
                DeleteObject(r.bold);
                DeleteObject(r.small);
            }
        }
        _ => return DefWindowProcW(window, msg, wp, lp),
    }
    0
}
