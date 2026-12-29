//! 框选和结果窗口用到的计算，不碰 Windows 接口，好单独测。

use crate::detect::{
    confirm, confirm_ends, confirm_enemies, darker_after, doubt_covered, doubt_operators,
    ends_empty, fades_out, fill_at, find_fits, goes_on, half_columns, in_bullet_time, is_pattern,
    kind_of, odd_ends, screen_lengths, shield, slot_beyond, touches, under_slot, Fit, HpBar, Image,
    Kind, Rect, Skill, BOSS_LONGER, OPERATOR_LONGER,
};

/// 框小于这么多像素当没框
const MIN_BOX: i32 = 8;

/// 拖出来的两个角变成框；往哪个方向拖都行，太小算没框。
pub fn box_from_drag(a: (i32, i32), b: (i32, i32)) -> Option<Rect> {
    let (w, h) = ((a.0 - b.0).abs(), (a.1 - b.1).abs());
    (w >= MIN_BOX && h >= MIN_BOX).then(|| Rect {
        x: a.0.min(b.0),
        y: a.1.min(b.1),
        w,
        h,
    })
}

/// 结果里显示哪一块：框本身，再加上伸到框外的血条右端，右边留点地方好拖。
pub fn view_box(region: Rect, bars: &[HpBar], width: i32, height: i32) -> Rect {
    let (x, y) = (region.x.max(0), region.y.max(0));
    let right = bars.iter().map(|b| b.x + b.total.max(b.thick * 20));
    let bottom = bars.iter().map(|b| b.y + b.thick * 3);
    let right = right.fold(region.x + region.w, i32::max).min(width);
    let bottom = bottom.fold(region.y + region.h, i32::max).min(height);
    Rect {
        x,
        y,
        w: right - x,
        h: bottom - y,
    }
}

/// 放大多少倍：不超过 `max` 的宽高，最多 8 倍。
pub fn zoom_to_fit(view: Rect, max: (i32, i32)) -> f64 {
    let fit = |have: i32, want: i32| f64::from(have) / f64::from(want.max(1));
    fit(max.0, view.w).min(fit(max.1, view.h)).min(8.0)
}

/// 最多放大这么多倍，再大也看不出更多东西
const MAX_ZOOM: f64 = 16.0;

/// 结果窗口正在看画面的哪一块、放大多少。
#[derive(Clone, Copy, Debug)]
pub struct Camera {
    /// 能看的范围（截图里的像素）
    whole: Rect,
    /// 画面在窗口里占多大
    room: (i32, i32),
    zoom: f64,
    /// 窗口左上角是截图里的哪一点
    corner: (f64, f64),
}

impl Camera {
    /// 一开始正好看全。
    pub fn new(whole: Rect, room: (i32, i32)) -> Self {
        let mut new = Self {
            whole,
            room,
            zoom: zoom_to_fit(whole, room),
            corner: (f64::from(whole.x), f64::from(whole.y)),
        };
        new.keep_inside();
        new
    }

    pub fn zoom(&self) -> f64 {
        self.zoom
    }

    pub fn room(&self) -> (i32, i32) {
        self.room
    }

    pub fn to_window(&self, x: i32, y: i32) -> (i32, i32) {
        let at = |v: i32, corner: f64| ((f64::from(v) - corner) * self.zoom).round() as i32;
        (at(x, self.corner.0), at(y, self.corner.1))
    }

    pub fn to_shot(&self, (x, y): (i32, i32)) -> (f64, f64) {
        (
            f64::from(x) / self.zoom + self.corner.0,
            f64::from(y) / self.zoom + self.corner.1,
        )
    }

    /// 滚轮滚了几格；鼠标指着的那一点不动。最小是正好看全。
    pub fn zoom_at(&mut self, at: (i32, i32), steps: f64) {
        let fixed = self.to_shot(at);
        let fit = zoom_to_fit(self.whole, self.room);
        self.zoom = (self.zoom * 1.25f64.powf(steps)).clamp(fit, MAX_ZOOM.max(fit));
        self.corner = (
            fixed.0 - f64::from(at.0) / self.zoom,
            fixed.1 - f64::from(at.1) / self.zoom,
        );
        self.keep_inside();
    }

    /// 画面跟着鼠标挪这么多。
    pub fn pan(&mut self, dx: i32, dy: i32) {
        self.corner.0 -= f64::from(dx) / self.zoom;
        self.corner.1 -= f64::from(dy) / self.zoom;
        self.keep_inside();
    }

    /// 窗口变了大小：原来看全的还是看全，放大过的倍数不变、中间不动。
    pub fn resize(&mut self, room: (i32, i32)) {
        let was_fit = self.zoom <= zoom_to_fit(self.whole, self.room) * 1.001;
        let middle = self.to_shot((self.room.0 / 2, self.room.1 / 2));
        self.room = room;
        let fit = zoom_to_fit(self.whole, room);
        self.zoom = if was_fit { fit } else { self.zoom.max(fit) };
        self.corner = (
            middle.0 - f64::from(room.0 / 2) / self.zoom,
            middle.1 - f64::from(room.1 / 2) / self.zoom,
        );
        self.keep_inside();
    }

    /// 这一块没有整个露出来就挪过去，放在正中间。返回挪没挪。
    pub fn show(&mut self, part: Rect) -> bool {
        let (x0, y0) = self.to_window(part.x, part.y);
        let (x1, y1) = self.to_window(part.x + part.w, part.y + part.h);
        if x0 >= 0 && y0 >= 0 && x1 <= self.room.0 && y1 <= self.room.1 {
            return false;
        }
        let middle = |at: i32, size: i32, room: i32| {
            f64::from(at) + f64::from(size) / 2.0 - f64::from(room) / 2.0 / self.zoom
        };
        self.corner = (
            middle(part.x, part.w, self.room.0),
            middle(part.y, part.h, self.room.1),
        );
        self.keep_inside();
        true
    }

    /// 看得到的那一块，边上露一半的像素也算。
    pub fn visible(&self) -> Rect {
        let (left, top) = self.to_shot((0, 0));
        let (right, bottom) = self.to_shot(self.room);
        let w = &self.whole;
        let x = (left.floor() as i32).max(w.x);
        let y = (top.floor() as i32).max(w.y);
        Rect {
            x,
            y,
            w: (right.ceil() as i32).min(w.x + w.w) - x,
            h: (bottom.ceil() as i32).min(w.y + w.h) - y,
        }
    }

    /// 不挪到画面外面；画面比窗口小就放中间。
    fn keep_inside(&mut self) {
        let keep = |corner: f64, start: i32, size: i32, room: i32| {
            let (start, size) = (f64::from(start), f64::from(size));
            let extra = size - f64::from(room) / self.zoom;
            if extra <= 0.0 {
                start + extra / 2.0
            } else {
                corner.clamp(start, start + extra)
            }
        };
        self.corner = (
            keep(self.corner.0, self.whole.x, self.whole.w, self.room.0),
            keep(self.corner.1, self.whole.y, self.whole.h, self.room.1),
        );
    }
}

/// 1 个像素占百分之几：用户要的误差只算像素精度，不加别的估计（2026-12-26）。
///
/// 用 1080p 录像核对，整条长度按缩放算时约九成的血条落在范围里；视频糊，实际会差得更多。
pub fn margin(bar: &HpBar) -> f64 {
    // 有护盾时最大血量只占整条的一部分，一像素就值得更多
    100.0 / f64::from(bar.most())
}

/// 界面缩放 100%、1920×1080 全屏时普通敌人的满条长度。
///
/// 2026-12-28 量的：满血的红条是干员整条（125）的 1/1.195，和关卡、镜头远近无关。
const USUAL_AT_FULL_SCALE: f64 = 125.0 / OPERATOR_LONGER;

/// 后来补上的条，按摆在哪记是第几条：从这个数往后。
const ADDED: usize = 1 << 20;

/// 界面缩放填的百分数；太离谱的当没填对。
pub fn parse_scale(text: &str) -> Option<i32> {
    let scale = text.trim().parse().ok()?;
    (50..=150).contains(&scale).then_some(scale)
}

/// 游戏全屏时普通敌人的整条长度。`screen` 是显示器的宽高，16:10 的界面大小跟着宽走。
pub fn length_at_scale(scale: i32, screen: (i32, i32)) -> i32 {
    let fit = (f64::from(screen.0) / 1920.0).min(f64::from(screen.1) / 1080.0);
    (USUAL_AT_FULL_SCALE * f64::from(scale) / 100.0 * fit).round() as i32
}

/// 填的缩放算出来干员整条是 `whole`，和画面里的条对不上：填错了。
///
/// 铺满屏幕的画面里只有两种长度。看清的都是另一种，算填错；没有看清的，就看多数像哪种，
/// 或者有条比它还长、却装得进另一种（2026-12-28 考卷：填 90%，其实是 100%，整张图都算偏）。
fn wrong_scale(bars: &[HpBar], whole: i32, size: (i32, i32)) -> bool {
    if !fills_screen(size) {
        return false;
    }
    let bars = bars.iter().filter(|b| b.kind != Kind::Boss);
    let bars: Vec<&HpBar> = bars.filter(|b| b.fill >= 2 * b.thick).collect();
    let times = |b: &HpBar| OPERATOR_LONGER / longer(b.kind);
    let whole = f64::from(whole);
    let lengths = screen_lengths(size.0 as usize).into_iter();
    let others: Vec<f64> = lengths.filter(|l| (l - whole).abs() > 3.0).collect();
    let is = |b: &HpBar, l: f64, slack: f64| (f64::from(b.total) * times(b) - l).abs() <= slack;
    let sure: Vec<&&HpBar> = bars.iter().filter(|b| b.sure).collect();
    others.iter().any(|other| {
        if !sure.is_empty() {
            return sure
                .iter()
                .all(|b| is(b, *other, 2.0) && !is(b, whole, 2.0));
        }
        let like = |l: f64| bars.iter().filter(|b| is(b, l, 0.03 * l)).count();
        let grown = |b: &&HpBar| {
            let fill = f64::from(b.fill) * times(b);
            fill > whole + 3.0
                && fill <= other + 2.0
                && f64::from(b.total) * times(b) <= 1.05 * other
        };
        like(*other) >= 2 && like(*other) > like(whole) || bars.iter().any(grown)
    })
}

/// 干员的整条不会是 `whole`：有条比它还长，又正好是铺满屏幕的另一种长度。
fn outgrown(bars: &[HpBar], whole: i32, width: usize) -> bool {
    bars.iter().filter(|b| b.kind != Kind::Boss).any(|b| {
        let times = OPERATOR_LONGER / longer(b.kind);
        let other = |l: &f64| (f64::from(b.total) * times - l.round()).abs() <= 2.0;
        let over = f64::from(b.fill) * times > f64::from(whole) + 3.0;
        over && screen_lengths(width).iter().any(other)
    })
}

/// 满条是普通敌人的几倍长。
fn longer(kind: Kind) -> f64 {
    match kind {
        Kind::Enemy => 1.0,
        Kind::Boss => BOSS_LONGER,
        Kind::Operator | Kind::Skill { .. } => OPERATOR_LONGER,
    }
}

/// 普通敌人的满条是 `usual` 这么长时，这种血条该多长。
fn full_length(usual: i32, kind: Kind) -> i32 {
    (f64::from(usual) * longer(kind)).round() as i32
}

/// 用户填的一个最大值：怪物、干员的最大血量，最大技力，或技能一共几秒。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Full {
    pub name: String,
    pub most: u64,
}

impl Full {
    /// 「大盾 10000」，没写名字就只有数。
    pub fn text(&self) -> String {
        format!("{} {}", self.name, self.most).trim().into()
    }
}

/// 颜色一样的条算一类，填过的数各记各的。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub enum Group {
    #[default]
    Enemy,
    Operator,
    Charge,
    Active,
}

pub fn group_of(kind: Kind) -> Group {
    match kind {
        Kind::Enemy | Kind::Boss => Group::Enemy, // 「其他」的最大值也从怪物血量那张表里找
        Kind::Operator => Group::Operator,
        Kind::Skill { active: false } => Group::Charge,
        Kind::Skill { active: true } => Group::Active,
    }
}

/// 是不是同一种条。`Kind::Boss` 就是界面上的「其他」，长度自己定，和敌人不是一种。
pub fn same_kind(a: Kind, b: Kind) -> bool {
    group_of(a) == group_of(b) && (a == Kind::Boss) == (b == Kind::Boss)
}

/// 血和下面的技能条拆成两条，各算各的：场上也有只有血、只有技力的。
pub fn split(bars: &[HpBar]) -> Vec<HpBar> {
    let mut all: Vec<HpBar> = Vec::new();
    for b in bars {
        all.push(HpBar { skill: None, ..*b });
        all.extend(b.skill.map(|s| HpBar {
            y: b.y + b.thick,
            fill: s.fill.clamp(1, b.total.max(1)),
            kind: Kind::Skill { active: s.active },
            skill: None,
            shield: 0,
            ..*b
        }));
    }
    all
}

/// 写几位小数：只看一像素值多少（`step`），写到差一像素看得出来、又不多写没用的。
fn decimals(step: f64) -> usize {
    (0..6)
        .find(|d| 0.1f64.powi(*d as i32) <= step / 4.0)
        .unwrap_or(6)
}

/// 每行一个「名字 最大值」，名字可以不写。返回看懂的和看不懂的行号（从 1 数）。
pub fn parse_fulls(text: &str) -> (Vec<Full>, Vec<usize>) {
    let (mut fulls, mut bad) = (Vec::new(), Vec::new());
    for (i, line) in text.lines().enumerate() {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        let name = line.trim_end_matches(|c: char| c.is_ascii_digit() || c == ',' || c == '，');
        let digits: String = line[name.len()..]
            .chars()
            .filter(char::is_ascii_digit)
            .collect();
        // 「1.5」「-3」这种只会剩半截数字，宁可说看不懂
        let cut = name.ends_with(['.', '-', '－', '。']);
        match digits.parse() {
            Ok(most) if most > 0 && !cut => fulls.push(Full {
                name: name.trim_end_matches([':', '：', '=']).trim().into(),
                most,
            }),
            _ => bad.push(i + 1),
        }
    }
    (fulls, bad)
}

/// 输入框下面列出哪些：没打字就先是用过的 `recent`，再是填好的 `list`；打了字只留对得上的。
pub fn search(query: &str, list: &[Full], recent: &[Full]) -> Vec<Full> {
    let plain = |text: &str| text.to_lowercase().replace([' ', '　'], "");
    let query = plain(query);
    let mut found: Vec<Full> = Vec::new();
    for full in recent.iter().chain(list) {
        if plain(&full.text()).contains(&query) && !found.contains(full) {
            found.push(full.clone());
        }
    }
    // 从头对上的排前面
    found.sort_by_key(|f| !plain(&f.text()).starts_with(&query));
    found
}

/// 边打边填：打到这里已经说清楚了，就是要填的（空的是不填）；还说不清是 `None`。
///
/// 说清楚是指打了数，或者名字和填过的一样。
pub fn filled_by(query: &str, list: &[Full], recent: &[Full]) -> Option<Option<Full>> {
    let query = query.trim();
    if query.is_empty() {
        return Some(None);
    }
    if let Some(full) = list.iter().chain(recent).find(|f| f.name == query) {
        return Some(Some(full.clone()));
    }
    // 「机甲2」是名字，「大盾 500」「500」才是在填数
    let clear = |f: &Full| f.name.is_empty() || query.contains([' ', '　', ':', '：', '=']);
    parse_fulls(query).0.pop().filter(clear).map(Some)
}

/// 没说清楚就按了回车：用搜到的第一个，没搜到再把结尾的数当成填的数。
pub fn chosen_by(query: &str, list: &[Full], recent: &[Full]) -> Option<Full> {
    let found = search(query, list, recent).into_iter().next();
    found.or_else(|| parse_fulls(query).0.pop())
}

/// 结果窗口左下角的字：血条上已经写了百分比，只有没找到才要说。
pub fn summary(bars: &[HpBar]) -> &'static str {
    if bars.is_empty() {
        "没找到血条"
    } else {
        ""
    }
}

/// 总长差这么多以内算一样长
fn same_length(a: i32, b: i32) -> bool {
    f64::from((a - b).abs()) <= (0.03 * f64::from(a.max(b))).max(2.0)
}

/// 量的长度和按缩放算的差不多；大敌人长两成，缩放填错一档差一成，都不算
fn close_to(measured: i32, by_scale: i32) -> bool {
    f64::from((measured - by_scale).abs()) <= 0.08 * f64::from(by_scale)
}

/// 看清右端的血条里最常见的总长；一样多时取短的（长的多半是大敌人）。
fn common_length(bars: &[HpBar]) -> Option<i32> {
    // 橙红段太短的可能是画面里的碎块，不拿它当标准
    let clear = |b: &&HpBar| b.sure && b.fill >= 2 * b.thick && b.kind == Kind::Enemy;
    let mut sure: Vec<i32> = bars.iter().filter(clear).map(|b| b.total).collect();
    sure.sort_unstable();
    let alike = |t: i32| sure.iter().copied().filter(move |o| same_length(*o, t));
    let mut best = *sure.first()?;
    for t in &sure {
        if alike(*t).count() > alike(best).count() {
            best = *t;
        }
    }
    let group: Vec<i32> = alike(best).collect();
    Some(group[(group.len() - 1) / 2])
}

/// 从画面里满血的干员条推算普通敌人的整条多长：蓝的有多长，整条就有多长。
/// `known` 是按填的缩放算的。
///
/// 只有一条可能是被特效挡短的，要有另一条干员的、或看清的敌人的对得上才算；
/// 比按缩放算的整条还长就不用别的作证：血不会比整条长，一定是缩放不对。
fn length_from_operators(bars: &[HpBar], known: Option<i32>, size: (i32, i32)) -> Option<i32> {
    let usual = |b: &HpBar| (f64::from(b.fill) / OPERATOR_LONGER).round() as i32;
    let over = |b: &HpBar| known.is_some_and(|k| usual(b) > k && !same_length(usual(b), k));
    let full = |b: &&HpBar| {
        b.kind == Kind::Operator && (same_length(b.fill, b.total) || b.sure && over(b))
    };
    // 没满的（比填的整条还长才算进来的），量的整条正好是铺满屏幕的一种长度就用整条，不是剩多少血
    // （2026-12-28 考卷：填 90%，150 的条剩 140，全按 140 算了）
    let whole = |b: &HpBar| {
        let is = |l: &f64| fills_screen(size) && (f64::from(b.total) - l).abs() <= 2.0;
        let whole = screen_lengths(size.0 as usize).iter().any(is);
        // 只差一列是两头糊的，差两列就是真没满（2026-12-28 录像：150 的条剩 148，整条按 148 算了）
        let whole = whole && b.total - b.fill > 1;
        (f64::from(if whole { b.total } else { b.fill }) / OPERATOR_LONGER).round() as i32
    };
    let longest = bars.iter().filter(full).max_by_key(|b| whole(b))?;
    let length = whole(longest);
    let mut alike: Vec<i32> = bars.iter().filter(full).map(whole).collect();
    let enemies = bars.iter().filter(|b| {
        let long = b.fill >= 2 * b.thick;
        b.kind == Kind::Enemy && b.sure && long
    });
    alike.extend(enemies.map(|b| b.total));
    alike.retain(|l| same_length(*l, length));
    alike.sort_unstable();
    let agreed = alike.len() >= 2 || longest.sure && over(longest);
    agreed.then(|| alike[(alike.len() - 1) / 2])
}

/// 满血的干员条量到多长：两条以上一样长，又没有哪条比它们还长。
///
/// 按敌人的倍数算会差一像素（2026-12-27 用户截图：125 算成 124，差三像素的补成了满的）。
fn operator_length<'a>(bars: impl Iterator<Item = &'a HpBar>, usual: i32) -> Option<i32> {
    let about = full_length(usual, Kind::Operator);
    let ours = bars.filter(|b| b.kind == Kind::Operator && (b.fill - about).abs() <= 2);
    // 框里的和整张截图里的是同一批，不算两条
    let mut seen: Vec<(i32, i32, i32)> = ours.map(|b| (b.fill, b.x, b.y)).collect();
    seen.sort_unstable();
    seen.dedup();
    let longest = seen.last()?.0;
    let common = seen.windows(2).rfind(|w| w[0].0 == w[1].0)?[0].0;
    (longest - common <= 1).then_some(common)
}

/// 铺满屏幕时干员的整条只有两种长度，多半的干员都差不多是这么长，就用算的。
///
/// 按敌人的倍数推会差一像素，满血的写成 98%（2026-12-27 录像：150 推成了 151）。
fn screen_length<'a>(bars: impl Iterator<Item = &'a HpBar>, usual: i32, width: i32) -> Option<i32> {
    let about = full_length(usual, Kind::Operator);
    let mut seen: Vec<(i32, i32, i32)> = bars
        .filter(|b| b.kind == Kind::Operator)
        .map(|b| (b.x, b.y, b.total))
        .collect();
    seen.sort_unstable();
    seen.dedup_by_key(|s| (s.0, s.1));
    let fits = |whole: &i32| {
        let alike = seen.iter().filter(|s| (s.2 - whole).abs() <= 1).count();
        (whole - about).abs() <= 2 && alike >= 2 && 2 * alike > seen.len()
    };
    screen_lengths(width as usize)
        .map(|v| v.round() as i32)
        .into_iter()
        .find(fits)
}

/// 看清的干员有两条、或者一共有三条以上一样长，又占多数：推算普通敌人多长。
fn agreed_length<'a>(bars: impl Iterator<Item = &'a HpBar>) -> Option<i32> {
    let ours = bars.filter(|b| b.kind == Kind::Operator);
    let mut seen: Vec<(i32, i32, i32, bool)> = ours.map(|b| (b.total, b.x, b.y, b.sure)).collect();
    seen.sort_unstable();
    seen.dedup_by_key(|s| (s.1, s.2));
    let middle = seen.get(seen.len() / 2)?.0;
    let alike = seen.iter().filter(|s| same_length(s.0, middle));
    let (all, sure) = alike.fold((0, 0), |(n, k), s| (n + 1, k + i32::from(s.3)));
    let usual = (f64::from(middle) / OPERATOR_LONGER).round() as i32;
    ((sure >= 2 || all >= 3) && 3 * all >= 2 * seen.len()).then_some(usual)
}

/// 是铺满屏幕的画面，不是截了一块的。
fn fills_screen(size: (i32, i32)) -> bool {
    let (w, h) = (f64::from(size.0), f64::from(size.1));
    let shaped = [16.0 / 9.0, 16.0 / 10.0].map(|r| (w / h - r).abs() < 0.02);
    size.0 >= 900 && shaped.contains(&true)
}

/// 铺满屏幕的画面里，普通敌人的整条只有两种长度：和 `usual` 差不超过 `slack` 的是哪一种，
/// 干员的整条跟着是多长。
fn standard_lengths(usual: i32, slack: i32, size: (i32, i32)) -> Option<(i32, i32)> {
    if !fills_screen(size) {
        return None;
    }
    let both = screen_lengths(size.0 as usize).map(|own| {
        let enemy = (own / OPERATOR_LONGER).round() as i32;
        (enemy, own.round() as i32)
    });
    both.into_iter().find(|l| (l.0 - usual).abs() <= slack)
}

/// 量出来的普通敌人整条 `measured`，换成准的：看得见的空槽外面多一圈暗边，常常多量 1 像素。
///
/// 2026-12-28 录像里量满血的红条：是满血干员条 `ours` 的 1/1.195，和关卡、镜头远近无关。
fn exact_length(measured: i32, ours: Option<i32>, size: (i32, i32)) -> i32 {
    let by_screen = standard_lengths(measured, 1, size).map(|l| l.0);
    let by_ours = ours.map(|o| (f64::from(o) / OPERATOR_LONGER).round() as i32);
    let by_ours = by_ours.filter(|l| (l - measured).abs() <= 1);
    by_screen.or(by_ours).unwrap_or(measured)
}

/// 剩下的血占多少，0～1。
fn share(b: &HpBar) -> f64 {
    (f64::from(b.fill) / f64::from(b.most())).min(1.0)
}

/// 碰到或伸出屏幕边缘：可能只露出一截。
fn at_edge(b: &HpBar, (width, height): (i32, i32)) -> bool {
    b.x <= 0 || b.y <= 0 || b.x + b.total >= width || b.y + b.thick >= height
}

/// 和框里的血条差不多粗，才是同一个画面里的（屏幕上可能还开着别的视频）。
fn alike_thick(b: &HpBar, bars: &[HpBar]) -> bool {
    bars.iter()
        .any(|o| f64::from((b.thick - o.thick).abs()) <= (0.35 * f64::from(o.thick)).max(2.0))
}

/// 血条上能拖的三个地方。
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Part {
    Left,
    /// 橙红段的右端
    Fill,
    Right,
}

/// 整条比普通敌人长过这么多倍的不信；大敌人是 1.25 倍，缩放填错一档还差一成
const TOO_LONG: f64 = 1.4;
/// 不知道总长时先按粗细的这么多倍估
const USUAL_RATIO: i32 = 15;

/// 固定在画面上的一条。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pin {
    pub bar: HpBar,
    /// 固定时那里是哪种颜色；种类是人选的，可能不一样
    pub color: Group,
    /// 整条多长还不知道
    pub open: bool,
}

impl Pin {
    /// 整个挪一下，换成从别处量的位置。
    #[must_use]
    pub fn moved(self, dx: i32, dy: i32) -> Self {
        let bar = HpBar {
            x: self.bar.x + dx,
            y: self.bar.y + dy,
            ..self.bar
        };
        Self { bar, ..self }
    }

    /// 在原来的地方找它的颜色，返回颜色到第几列为止、看清没有。
    fn read(&self, image: &Image) -> Option<(i32, bool)> {
        let b = &self.bar;
        let y = b.y + b.thick / 2;
        [2, b.thick / 2, b.thick].into_iter().find_map(|d| {
            let f = fill_at(image, b.x + d, y, Some(b.thick))?;
            let there = (f.y - b.y).abs() <= 2 && (f.x - b.x).abs() <= 3;
            let right = f.x + f.w;
            let fits = right <= b.x + b.total + 3;
            let alike = group_of(kind_of(image, f).0) == self.color;
            let near = (f.y - b.y).abs() <= 1 && (f.h - b.thick).abs() <= 1;
            // 后面得是暗下来的空槽，一直到整条的头；不然右头可能被数字、特效盖着
            let now = HpBar {
                fill: right - b.x,
                ..*b
            };
            let full = right + 2 >= b.x + b.total;
            let sure = near && (full || darker_after(image, &now) && ends_empty(image, &now));
            (there && fits && alike).then_some((right, sure))
        })
    }
}

/// 结果窗口里的血条，两端和橙红段都可以拖，漏掉的可以补。
///
/// 同一画面里普通敌人的满条一样长（2026-12-25 量过 94 条，只有个别大敌人更长），
/// 所以没看清右端的统一用一个长度，不用一条条拖。
#[derive(Clone, Debug)]
pub struct Adjust {
    pub bars: Vec<HpBar>,
    /// 各自量的总长
    measured: Vec<i32>,
    /// 普通敌人的整条长度，显示在输入格里；不知道就是 `None`
    length: Option<i32>,
    /// 满血的干员条量到多长，和量的时候 `length` 是多少
    ours: Option<(i32, i32)>,
    /// 跟着 `length` 变；大敌人和单独拖过右端的不跟
    follows: Vec<bool>,
    /// 其他「?」跟着哪一条变；框里有看清的就谁也不跟
    leader: Leader,
    /// 截图的宽高
    size: (i32, i32),
    /// 游戏画面有多宽
    wide: i32,
    /// 每条填的最大值，填了就不写百分比
    picked: Vec<Option<Full>>,
    /// 每条血条的序号，从 1 起
    numbers: Vec<usize>,
    /// 人改过序号
    renumbered: bool,
    /// 框切到了它，读出来的不对
    cut: Vec<bool>,
    /// 整条是人用「手动拉条」拉出来的
    pulled: Vec<bool>,
    /// 右头是人拖过的
    right_moved: Vec<bool>,
    /// 右头没量到，也没得参照，等人拖
    endless: Vec<bool>,
    /// 种类是人选的：不再看颜色，整条和同类的一样长
    chosen: Vec<bool>,
    /// 一开始找到的第几条；人补的是 `None`
    origin: Vec<Option<usize>>,
    /// 人动过它（填数、改序号不算），重算时照人的
    touched: Vec<bool>,
    /// 固定着的，和它是哪种颜色
    pinned: Vec<Option<Group>>,
    /// 「其他」那种的整条多长，所有「其他」都一样（2026-12-27 用户要求）；还没有就是 `None`
    other: Option<i32>,
    /// 写不写「±0.9」
    errors: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Leader {
    /// 框里都没看清：等人拖第一条
    Waiting,
    Bar(usize),
    Nobody,
}

impl Adjust {
    /// 干员的血和技能条拆开，同一类的排在一起。
    ///
    /// `bars` 是框里的，`screen` 是整张截图里的：框里没有看清的，就参照框外的。
    /// `known` 是按界面缩放算的整条长度，框里框外都没有看清的才用它。`size` 是截图的宽高。
    pub fn new(bars: &[HpBar], screen: &[HpBar], known: Option<i32>, size: (i32, i32)) -> Self {
        Self::playing(bars, screen, known, size, size.0)
    }

    /// 同 `new`；`wide` 是游戏画面有多宽，左右留了边的比 `size` 窄。
    pub fn playing(
        bars: &[HpBar],
        screen: &[HpBar],
        known: Option<i32>,
        size: (i32, i32),
        wide: i32,
    ) -> Self {
        // 整条多长跟着游戏画面的宽度走
        let game = (wide, wide * size.1 / size.0.max(1));
        let (mut bars, screen) = (split(bars), split(screen));
        bars.sort_by_key(|b| group_of(b.kind));
        for b in &mut bars {
            b.sure &= !at_edge(b, size);
        }
        let mut near: Vec<HpBar> = screen
            .iter()
            .filter(|s| alike_thick(s, &bars) && !at_edge(s, size))
            .copied()
            .collect();
        let known = known.filter(|k| {
            let all: Vec<HpBar> = bars.iter().chain(&near).copied().collect();
            !wrong_scale(&all, full_length(*k, Kind::Operator), game)
        });
        // 视频不一定是照填的缩放录的（2026-12-26 用户说的）：和干员条推算的对不上，就信画面里的
        let seen_length = length_from_operators(&near, known, game);
        let by_scale = known.map(|k| {
            let other = seen_length.filter(|s| !same_length(*s, k));
            other.unwrap_or(k)
        });
        let filled = known;
        let known = by_scale.or(seen_length).or(known);
        // 比大敌人还长得多，是右边的背景太黑，当成空槽了（同一天的截图：94 量成 148）
        let too_long = |b: &HpBar| {
            let limit = |k: i32| TOO_LONG * f64::from(k);
            b.kind == Kind::Enemy && by_scale.is_some_and(|k| f64::from(b.total) > limit(k))
        };
        for b in bars.iter_mut().chain(&mut near) {
            b.sure &= !too_long(b);
        }
        // 看清了、和按缩放算的差不多长，就是普通敌人：直接用算的，比量的准
        let settle = |b: &mut HpBar| {
            let full = by_scale.map(|k| full_length(k, b.kind));
            if let Some(k) = full.filter(|k| b.sure && close_to(b.total, *k)) {
                b.total = k.max(b.fill);
            }
        };
        bars.iter_mut().for_each(settle);
        // 只有一条敌人看清了，又和两条满血干员条推算的差一点：满的条量得准，信它们
        let clear = |b: &HpBar| b.sure && b.kind == Kind::Enemy;
        if near.iter().filter(|b| clear(b)).count() == 1 {
            for b in bars.iter_mut().chain(&mut near).filter(|b| clear(b)) {
                if let Some(s) = seen_length.filter(|s| close_to(b.total, *s)) {
                    b.total = s.max(b.fill);
                }
            }
        }
        // 只看清一条、却比满血干员条推算的短一截：血条没有更短的，是它的右头看错了
        // （2026-12-27 用户日志：104 读成 80，整个画面都按 80 算）
        let lone = near.iter().filter(|b| clear(b)).count() == 1;
        if let Some(s) = seen_length.filter(|_| lone) {
            for b in bars.iter_mut().chain(&mut near).filter(|b| clear(b)) {
                b.sure = b.total >= s || close_to(b.total, s);
            }
        }
        let measured = bars.iter().map(|b| b.total).collect();
        near.iter_mut().for_each(settle);
        let usual = common_length(&near).or_else(|| common_length(&bars));
        let agree = |usual: i32| {
            let clear = near.iter().filter(|b| b.sure && b.kind == Kind::Enemy);
            clear.filter(|b| same_length(b.total, usual)).count() >= 2
        };
        if let Some(usual) = usual.filter(|u| agree(*u)) {
            // 至少两条一样长，才能说比它们长出太多的量错了；大敌人只长两成左右（113 比 95）
            for b in &mut bars {
                b.sure &= f64::from(b.total) <= 1.25 * longer(b.kind) * f64::from(usual);
            }
        }
        let own = common_length(&bars);
        // 比按缩放算的长出不少，那条看清的是大敌人（长两成），不能拿它当普通的
        // 只看清一条、又比两条满血干员条推算的长出一截，也是大敌人
        let lone_big = |u: &i32| {
            let much = |s: i32| f64::from(*u) > 1.1 * f64::from(s);
            seen_length.is_some_and(much) && !agree(*u)
        };
        let seen = own.or(usual);
        let seen = seen_length
            .filter(|_| seen.is_some_and(|u| lone_big(&u)))
            .or(seen);
        let all_big = |k: &i32| seen.is_some_and(|s| f64::from(s) > 1.15 * f64::from(*k));
        let length = by_scale.filter(all_big).or(seen).or(known);
        // 干员自己对得上的最可信：敌人的空槽常看错，还有和干员一样长的装置混在里面
        // （2026-12-27 录像：敌人量成 110，干员跟着按 131 算，真的 135）
        let length = agreed_length(bars.iter().chain(&near))
            .filter(|o| by_scale.is_none_or(|k| !same_length(k, *o)))
            .or(length);
        // 填的缩放算出来的本来就准；量的只差一点的也用它
        let near_filled = |l: &i32| {
            let same = |k: &i32| same_length(*l, *k) && standard_lengths(*k, 1, game).is_some();
            filled.filter(same)
        };
        let length = length.map(|l| near_filled(&l).unwrap_or(l));
        let length = length.map(|l| {
            let full = operator_length(bars.iter().chain(&near), l);
            let own = filled == Some(l);
            if own {
                l
            } else {
                exact_length(l, full, game)
            }
        });
        let ours = length.and_then(|l| {
            let seen = || bars.iter().chain(&near);
            let own = screen_length(seen(), l, wide)
                .or_else(|| operator_length(seen(), l))
                .or_else(|| standard_lengths(l, 0, game).map(|s| s.1));
            Some((l, own?))
        });
        // 条的长度都是定死的，知道普通敌人多长时一律按倍数算；自己量的差太多就算没看清。
        // 敌人也只按普通长度（2026-12-27 用户定的）
        for b in &mut bars {
            b.sure &= length.is_none_or(|l| close_to(b.total, full_length(l, b.kind)));
            // 同一种的都一样长，量得比整条还长的截掉（2026-12-27 用户要求）：长一两个像素是边上糊了；
            // 干员的长出一截，是右头接着旁边蓝的、绿的（125 量成 135）
            let operator = matches!(b.kind, Kind::Operator | Kind::Skill { .. });
            let whole = length.map(|l| match ours {
                Some((_, own)) if operator => own,
                _ => full_length(l, b.kind),
            });
            let over = whole.map_or(0, |w| b.fill - w);
            if over > 0 && (operator || over <= 2) {
                b.fill -= over;
                b.sure &= over <= 2;
            }
        }
        let mut new = Self {
            measured,
            length,
            ours,
            follows: vec![true; bars.len()],
            // 游戏的长度是按缩放算好的，拖一条（多半是大敌人）别的不跟着变
            leader: if own.is_some() || (by_scale.is_some() && usual.is_none()) {
                Leader::Nobody
            } else {
                Leader::Waiting
            },
            size,
            wide,
            picked: vec![None; bars.len()],
            numbers: (1..=bars.len()).collect(),
            renumbered: false,
            cut: vec![false; bars.len()],
            pulled: vec![false; bars.len()],
            chosen: vec![false; bars.len()],
            right_moved: vec![false; bars.len()],
            endless: vec![false; bars.len()],
            origin: (0..bars.len()).map(Some).collect(),
            touched: vec![false; bars.len()],
            pinned: vec![None; bars.len()],
            other: None,
            errors: true,
            bars,
        };
        for i in 0..new.bars.len() {
            new.refit(i);
        }
        new
    }

    /// 换了缩放或窗口，`self` 是拿同一张截图重新算的：把人在 `old` 里弄过的搬过来。
    ///
    /// 人补的、拖过的、选过种类的照旧，删掉的不再出现，填的数和序号都留着。
    /// 跟着整条长度走的，按新的长度重算（2026-12-26 用户要求）。
    #[must_use]
    pub fn keep(mut self, old: &Self) -> Self {
        self.other = old.other;
        let fresh = self.clone();
        // 每一条的状态从哪边、第几条拿
        let from: Vec<(&Self, usize)> = (0..old.bars.len())
            .map(|i| {
                let first = old.origin[i].filter(|_| !old.touched[i]);
                // 断成几截的会并成一条，不一定还在原来的第几条
                let now = first.and_then(|_| fresh.origin.iter().position(|o| *o == first));
                now.map_or((old, i), |now| (&fresh, now))
            })
            .collect();
        self.bars = from.iter().map(|(a, i)| a.bars[*i]).collect();
        self.measured = from.iter().map(|(a, i)| a.measured[*i]).collect();
        self.follows = from.iter().map(|(a, i)| a.follows[*i]).collect();
        self.cut = from.iter().map(|(a, i)| a.cut[*i]).collect();
        self.pulled = from.iter().map(|(a, i)| a.pulled[*i]).collect();
        self.chosen = from.iter().map(|(a, i)| a.chosen[*i]).collect();
        self.right_moved = from.iter().map(|(a, i)| a.right_moved[*i]).collect();
        self.endless = from.iter().map(|(a, i)| a.endless[*i]).collect();
        self.origin.clone_from(&old.origin);
        self.touched.clone_from(&old.touched);
        self.pinned.clone_from(&old.pinned);
        self.picked.clone_from(&old.picked);
        self.numbers.clone_from(&old.numbers);
        (self.renumbered, self.errors) = (old.renumbered, old.errors);
        for i in (0..self.bars.len()).filter(|i| old.touched[*i]) {
            if self.chosen[i] && self.follows[i] {
                self.fit_kind(i);
            } else {
                self.refit(i);
            }
        }
        self
    }

    /// 每条血后面有多长的护盾，要在知道整条多长以后看。
    pub fn find_shields(&mut self, image: &Image) {
        (0..self.bars.len()).for_each(|i| self.find_shield(image, i));
    }

    /// 人拉过、改过种类的，再看一遍第 `i` 条有没有护盾。
    pub fn find_shield(&mut self, image: &Image, i: usize) {
        self.bars[i].shield = shield(image, &self.bars[i]);
    }

    /// 干员的条离整条的头只差一两像素、后面又不是空槽的，就是满的。
    ///
    /// 视频压过的两头会糊，少数一两列（2026-12-26 用户截图：满的读成 98.2%）。
    /// 敌人满血时不显示血条，不用管。
    pub fn fill_up(&mut self, image: &Image) {
        let all = self.bars.clone();
        for b in self.bars.iter_mut().filter(|b| b.kind != Kind::Enemy) {
            // 右边紧挨着另一条的，后面亮是因为那一条，不能当成满的（2026-12-27 用户截图）
            let end = b.x + b.fill;
            let joined = all.iter().any(|o| {
                o.kind == b.kind
                    && (o.y - b.y).abs() <= 2
                    && o.x > b.x
                    && (end - 1..=b.x + b.total + 3).contains(&o.x)
                    && !(b.kind == Kind::Operator && touches(image, b, o.x))
            });
            // 技能条的头比正上方满血的那条短一截：真的没满（2026-12-27 用户截图：地面黑，看不出空槽）
            let short = matches!(b.kind, Kind::Skill { .. })
                && all.iter().any(|o| {
                    o.kind == Kind::Operator
                        && o.x == b.x
                        && (1..=2 * o.thick).contains(&(b.y - o.y))
                        && o.fill - b.fill >= 2
                });
            // 右头再往右还是条的颜色，只是淡了：糊了，不是空槽
            let blurred = fades_out(image, b);
            let skill = b.kind != Kind::Operator;
            let empty =
                |b: &HpBar| !(blurred && skill) && ends_empty(image, b) || slot_beyond(image, b);
            let left = b.total - b.fill;
            let halves = || half_columns(image, b) >= 0.6;
            let full =
                left <= 2 && !empty(b) || left == 3 && blurred && !skill || left == 1 && halves();
            if !short && b.white() == 0 && full && !joined {
                b.fill = b.total;
            }
        }
    }

    /// 标黄的血条再量一遍，两头清楚的照量到的摆，算有把握。选中干员的画面认的时候核对过了。
    pub fn confirm(&mut self, image: &Image) {
        self.confirm_doubtful(image);
        doubt_covered(image, &mut self.bars);
    }

    fn confirm_doubtful(&mut self, image: &Image) {
        let (w, h) = self.size;
        let doubtful = self.bars.iter().any(|b| b.kind != Kind::Boss && !b.sure);
        if !doubtful || in_bullet_time(image, Rect { x: 0, y: 0, w, h }) {
            return;
        }
        let mut bars = self.bars.clone();
        confirm(image, &mut bars);
        confirm_enemies(image, &mut bars);
        confirm_ends(image, &mut bars);
        // 中间被盖住、原来断成几截的，量成了一整条：剩下的几截是多出来的
        let mut whole = Vec::new();
        for (i, new) in bars.into_iter().enumerate() {
            let old = self.bars[i];
            if new == old || self.endless[i] || at_edge(&new, self.size) {
                continue;
            }
            self.bars[i] = new;
            if (new.x, new.fill) != (old.x, old.fill) {
                self.find_shield(image, i);
                whole.extend((new.kind == Kind::Operator).then_some(new));
            }
        }
        for new in whole {
            self.drop_pieces(&new);
        }
        while let Some(i) = self.bars.iter().position(|b| is_pattern(image, b)) {
            self.remove(i);
        }
    }

    /// 知道整条多长以后，`region` 里照样子再找一遍：漏了的补上，标黄的对得上就算有把握，
    /// 有把握但两头不对劲的改过来，改不了的标黄。
    pub fn complete(&mut self, image: &Image, region: Rect) {
        let (w, h) = self.size;
        if in_bullet_time(image, Rect { x: 0, y: 0, w, h }) {
            return;
        }
        // 整条多长：算好的；没有就看有把握的干员条；再没有就试铺满屏幕的两种，找到的多的那种
        let ours = |b: &&HpBar| b.sure && matches!(b.kind, Kind::Operator | Kind::Skill { .. });
        let seen = || {
            let all: Vec<i32> = self.bars.iter().filter(ours).map(|b| b.total).collect();
            let times = |t: &i32| all.iter().filter(|o| *o == t).count();
            all.iter().copied().max_by_key(times)
        };
        let known = self.known_full(Kind::Operator).or_else(seen);
        // 原来量着正好是满的，按标准长度却差一截：窗口里的画面，不是标准长度，不猜
        let against = |f: &Fit| {
            let mut same = self.bars.iter().filter(|b| b.kind == f.kind);
            let short = f.fill + 4 < f.total;
            let full = |b: &HpBar| b.total <= b.fill + 1 && (b.fill - f.fill).abs() <= 2;
            short && same.any(|b| full(b) && (b.x - f.x).abs() <= 2 && (b.y - f.y).abs() <= 3)
        };
        let tries = screen_lengths(self.wide as usize).map(|l| l.round() as i32);
        let whole = known.map_or_else(|| tries.to_vec(), |k| vec![k]);
        let found = whole
            .into_iter()
            .filter(|l| *l >= 100)
            .map(|whole| (whole, find_fits(image, region, whole, &self.bars)))
            .filter(|(whole, _)| {
                known.is_some() || !outgrown(&self.bars, *whole, self.wide as usize)
            })
            .filter(|(_, found)| {
                let odd = found.iter().filter(|f| against(f)).count();
                known.is_some() || 2 * odd <= found.len()
            });
        if let Some((whole, found)) = found.max_by_key(|f| f.1.len()) {
            self.take_fits(image, found);
            // 有的血条这回才有把握，再看一遍它的技能条
            let found = find_fits(image, region, whole, &self.bars);
            self.take_fits(image, found);
        }
        let odd: Vec<bool> = self
            .bars
            .iter()
            .map(|b| b.sure && odd_ends(image, b, &self.bars))
            .collect();
        for (b, odd) in self.bars.iter_mut().zip(odd) {
            b.sure &= !odd;
        }
        doubt_operators(image, &mut self.bars);
        self.drop_stubs();
    }

    /// 铺满屏幕的画面里，整条短得不像话的标黄条是地砖、菜单的花纹，不要了。
    /// 干员的血条、技能条上下成对的留着：可能是被字、鼠标盖住了一截。
    fn drop_stubs(&mut self) {
        let (w, h) = self.size;
        if !fills_screen((w, h)) {
            return;
        }
        let [a, b] = screen_lengths(self.wide as usize);
        // 界面缩放调得特别小的，跟着已知的长度走
        let known = self.known_full(Kind::Operator).map_or(a, f64::from);
        let least = a.min(b).min(known) * 0.75;
        let long = |b: &HpBar| match b.kind {
            Kind::Enemy => f64::from(b.total) * OPERATOR_LONGER,
            _ => f64::from(b.total),
        };
        let bars = self.bars.clone();
        let paired = |b: &HpBar| {
            let own = |o: &&HpBar| (o.kind == Kind::Operator) != (b.kind == Kind::Operator);
            let beside = |o: &&HpBar| (o.x - b.x).abs() <= 3 && (o.y - b.y).abs() <= 12;
            let mut ours = bars
                .iter()
                .filter(|o| o.kind != Kind::Enemy)
                .filter(own)
                .filter(beside);
            b.kind != Kind::Enemy && ours.any(|o| o.fill.max(b.fill) >= 16)
        };
        let stub = |b: &HpBar| !b.sure && b.kind != Kind::Boss && long(b) < least && !paired(b);
        for i in (0..self.bars.len()).rev() {
            if !self.touched[i] && stub(&self.bars[i]) {
                self.remove(i);
            }
        }
    }

    fn take_fits(&mut self, image: &Image, found: Vec<Fit>) {
        for f in found {
            let near = |b: &HpBar| {
                let level = b.kind == f.kind && (b.y - f.y).abs() <= 3;
                level && b.x < f.x + f.fill && f.x < b.x + b.fill
            };
            let same = (0..self.bars.len()).filter(|i| near(&self.bars[*i]));
            let Some(i) = same.min_by_key(|i| (self.bars[*i].x - f.x).abs()) else {
                // 太短的分不清是条还是花纹
                if f.fill >= 16 {
                    self.add_fit(image, &f);
                }
                continue;
            };
            let b = self.bars[i];
            let agrees = (b.x - f.x).abs() <= 2 && (b.x + b.fill - f.x - f.fill).abs() <= 2;
            if agrees && b.sure {
                continue;
            }
            // 被鼠标、字切断，只读到其中一截的
            let part = f.x <= b.x + 2 && f.x + f.fill + 2 >= b.x + b.fill;
            let part = part && f.fill == f.total && b.fill + 12 <= f.fill;
            let part = part && !(b.sure && under_slot(image, &b, f.x + f.fill));
            // 右头是另一个敌人的，不是这条断开的另一截（2026-12-28 录像：两个敌人中间隔着一只耳朵）
            let theirs = |o: &HpBar| {
                let level = o.kind == Kind::Enemy && (o.y - b.y).abs() <= 3;
                let end = (o.x + o.fill - f.x - f.fill).abs() <= 2;
                level && end && o.x > b.x + b.fill
            };
            if b.kind == Kind::Enemy && self.bars.iter().any(theirs) {
                continue;
            }
            let longer = f.x + f.fill - b.x - b.fill;
            let short = (b.x - f.x).abs() <= 1 && (3..=8).contains(&longer);
            let same = goes_on(image, &b, f.x + f.fill, f.thick);
            // 右头只多出一小截，颜色又和条里的不一样：是空槽底下透出来的（2026-12-28 录像里的石柱）
            if (b.x - f.x).abs() <= 1 && (3..=12).contains(&longer) && !same {
                continue;
            }
            let short = short && same;
            if b.sure && !part && !short && !odd_ends(image, &b, &self.bars) {
                continue;
            }
            self.settle_fit(image, i, &f);
        }
    }

    fn settle_fit(&mut self, image: &Image, i: usize, f: &Fit) {
        let b = &mut self.bars[i];
        (b.x, b.fill, b.total, b.sure) = (f.x, f.fill, f.total, true);
        self.endless[i] = false;
        self.measured[i] = f.total;
        self.find_shield(image, i);
        let new = self.bars[i];
        if new.kind == Kind::Operator {
            self.drop_pieces(&new);
        }
        // 被鼠标、字切断的，另外几截也不要了
        let piece = |b: &HpBar| {
            let level = b.kind == new.kind && *b != new && (b.y - new.y).abs() <= 3;
            level && b.x >= new.x - 2 && b.x + b.fill <= new.x + new.fill + 2
        };
        while let Some(i) = self
            .bars
            .iter()
            .position(|b| new.kind != Kind::Enemy && piece(b))
        {
            self.remove(i);
        }
    }

    fn add_fit(&mut self, image: &Image, f: &Fit) {
        let fill = Rect {
            x: f.x,
            y: f.y,
            w: f.fill,
            h: f.thick,
        };
        let i = self.add(fill, (f.kind, None));
        self.touched[i] = false;
        self.origin[i] = Some(ADDED + (f.y * self.size.0 + f.x) as usize);
        self.settle_fit(image, i, f);
    }

    /// 干员条 `new` 是由断开的几截量成的：去掉别的几截，连下面技能条的。
    fn drop_pieces(&mut self, new: &HpBar) {
        let inside = |b: &HpBar, y: i32| {
            let end = new.x + new.total;
            (b.y - y).abs() <= 2 && b.x >= new.x - 2 && b.x + b.fill <= end + 2
        };
        let piece = |b: &HpBar| b.kind == Kind::Operator && inside(b, new.y) && !b.sure;
        while let Some(i) = self.bars.iter().position(piece) {
            self.remove(i);
        }
        let below = new.y + new.thick;
        let is_skill = |b: &HpBar| matches!(b.kind, Kind::Skill { .. }) && inside(b, below);
        // 有把握的留着；都没有的，颜色和左头一样的里面留最长的
        let skills = self.bars.iter().filter(|b| is_skill(b));
        let left = skills.clone().min_by_key(|b| (b.x, b.fill)).map(|b| b.kind);
        let best = skills.max_by_key(|b| (b.sure, Some(b.kind) == left, b.fill));
        let Some(best) = best.copied() else { return };
        let extra = |b: &HpBar| is_skill(b) && *b != best;
        while let Some(i) = self.bars.iter().position(extra) {
            self.remove(i);
        }
    }

    /// 框的边切到血条、读得和整张截图里的不一样，就记成没截全。返回一共几条，连没认出来的也算。
    ///
    /// 右边切掉的不影响，本来就会往框外多看。
    pub fn mark_cut(&mut self, region: Rect, screen: &[HpBar]) -> usize {
        let (screen, bottom) = (split(screen), region.y + region.h);
        let right = region.x + region.w;
        let crossing = |b: &&HpBar| {
            let (end, low) = (b.x + b.fill, b.y + b.thick);
            let touches = b.x < right && end > region.x && b.y < bottom && low > region.y;
            touches && (b.x < region.x || b.y < region.y || low > bottom)
        };
        let mut count = 0;
        for whole in screen.iter().filter(crossing) {
            let near = |b: &HpBar| {
                let rows = 2 * (b.y - whole.y).abs() <= whole.thick; // 技能条紧挨在血的下面
                rows && b.x < whole.x + whole.fill && whole.x < b.x + b.fill
            };
            let found = self.bars.iter().position(near);
            let right = found.is_some_and(|i| {
                let b = &self.bars[i];
                b.kind == whole.kind && (b.fill - whole.fill).abs() <= 1
            });
            if right {
                continue;
            }
            count += 1;
            if let Some(i) = found {
                self.cut[i] = true;
                self.bars[i].sure = false;
            }
        }
        count
    }

    /// 第 `i` 条固定了没有。
    pub fn is_pinned(&self, i: usize) -> bool {
        self.pinned[i].is_some()
    }

    /// 固定第 `i` 条，已经固定的就取消。
    pub fn toggle_pin(&mut self, image: &Image, i: usize) {
        let b = &self.bars[i];
        let fill = Rect {
            x: b.x,
            y: b.y,
            w: b.fill,
            h: b.thick,
        };
        self.pinned[i] = match self.pinned[i] {
            Some(_) => None,
            None => Some(group_of(kind_of(image, fill).0)),
        };
    }

    /// 现在固定着的那些，下次截图接着用。
    pub fn pins(&self) -> Vec<Pin> {
        let one = |i: usize| {
            Some(Pin {
                bar: self.bars[i],
                color: self.pinned[i]?,
                open: self.is_endless(i),
            })
        };
        (0..self.bars.len()).filter_map(one).collect()
    }

    /// 上次固定的那一条：左上角、整条多长、种类都照旧，只看剩多少（2026-12-27 用户要求）。
    ///
    /// 那里自动认出来的就换成它，不会重复。找不到它的颜色就不写剩多少。返回它是第几条。
    pub fn place_pin(&mut self, image: &Image, pin: &Pin) -> usize {
        let old = &pin.bar;
        let end = old.x + old.total;
        // 同一行、左头差不多的，或者整个在它里面的同一种
        let same = |b: &HpBar| {
            let near = (b.x - old.x).abs() <= 2 * old.thick;
            let inside = b.x > old.x && b.x + b.fill <= end + 2;
            let alike = group_of(b.kind) == group_of(old.kind);
            2 * (b.y - old.y).abs() <= old.thick && (near || alike && inside)
        };
        let mut there: Vec<usize> = (0..self.bars.len())
            .filter(|i| self.pinned[*i].is_none() && same(&self.bars[*i]))
            .collect();
        there.sort_by_key(|i| (self.bars[*i].x - old.x).abs());
        let read = there.first().map(|i| self.bars[*i]).filter(|b| {
            let fits = b.x + b.fill <= end + 2 && (b.y - old.y).abs() <= 2;
            fits && (b.x - old.x).abs() <= 3 && group_of(b.kind) == pin.color
        });
        // 自动认的没把握多半是不知道整条多长；固定的知道，自己再量一遍对得上就算看清
        let own = pin.read(image);
        let agrees = |b: &HpBar| own.is_some_and(|(x, sure)| sure && (x - b.x - b.fill).abs() <= 2);
        let read = read.map(|b| (b.x + b.fill, b.sure || agrees(&b))).or(own);
        let i = match there.first() {
            Some(first) => {
                let mut i = *first;
                there.remove(0);
                there.sort_unstable();
                for other in there.into_iter().rev() {
                    self.remove(other);
                    i -= usize::from(other < i);
                }
                i
            }
            None => self.add(
                Rect {
                    x: old.x,
                    y: old.y,
                    w: 1,
                    h: old.thick,
                },
                (old.kind, None),
            ),
        };
        let (right, sure) = read.unwrap_or((old.x + 1, false));
        self.bars[i] = HpBar {
            fill: (right - old.x).clamp(1, old.total),
            sure,
            skill: None,
            shield: 0,
            ..*old
        };
        self.measured[i] = old.total;
        (self.follows[i], self.pulled[i], self.right_moved[i]) = (false, false, false);
        (self.chosen[i], self.touched[i], self.cut[i]) = (true, true, false);
        // 固定时就没有右头的，还是没有
        self.endless[i] = read.is_none() || pin.open;
        if pin.open {
            self.bars[i].total = self.bars[i].fill;
        } else if old.kind == Kind::Boss {
            self.other = Some(old.total);
        }
        self.pinned[i] = Some(pin.color);
        i
    }

    /// 同一张画面重新认了一遍：人在 `old` 里动过的、固定的、填了数的都留着，其余的算没把握。
    pub fn take_over(&mut self, old: &Self, image: &Image) {
        self.bars.iter_mut().for_each(|b| b.sure = false);
        for (i, bar) in old.bars.iter().enumerate() {
            let by_hand = old.touched[i] || old.pinned[i].is_some() || old.origin[i].is_none();
            if !by_hand && old.picked[i].is_none() {
                continue;
            }
            let same = |b: &HpBar| {
                let level = 2 * (b.y - bar.y).abs() <= bar.thick;
                level && group_of(b.kind) == group_of(bar.kind) && (b.x - bar.x).abs() <= bar.thick
            };
            let there = self.bars.iter().position(same);
            let at = match there.filter(|_| !by_hand) {
                Some(at) => at,
                None => {
                    let pin = Pin {
                        bar: *bar,
                        color: old.pinned[i].unwrap_or(group_of(bar.kind)),
                        open: old.is_endless(i),
                    };
                    let at = self.place_pin(image, &pin);
                    self.bars[at] = *bar;
                    self.endless[at] = old.endless[i];
                    self.pulled[at] = old.pulled[i];
                    self.right_moved[at] = old.right_moved[i];
                    self.pinned[at] = old.pinned[i];
                    at
                }
            };
            self.picked[at].clone_from(&old.picked[i]);
        }
    }

    /// 误差要不要显示。
    pub fn show_errors(&mut self, on: bool) {
        self.errors = on;
    }

    /// 第 `i` 条是不是没截全。
    pub fn is_cut(&self, i: usize) -> bool {
        self.cut[i]
    }

    /// 整条长度那一格里的数字。
    pub fn length(&self) -> Option<i32> {
        self.length
    }

    /// 跟着整条长度走的，按它重算总长；橙红段比它还长的是大敌人，仍用自己量的。
    fn refit(&mut self, i: usize) {
        if self.bars[i].kind == Kind::Boss {
            if !self.is_endless(i) {
                self.bars[i].total = self.measured[i].max(self.bars[i].fill);
            }
            return;
        }
        let full = self.known_full(self.bars[i].kind);
        let (bar, measured) = (&mut self.bars[i], self.measured[i]);
        if self.follows[i] {
            let fits = full.filter(|l| bar.fill <= *l);
            bar.total = fits.unwrap_or(measured).max(bar.fill);
        }
    }

    /// 补一条漏掉的，`fill` 是它有颜色的那段；返回它是第几条。
    ///
    /// 下面有技能条的只拿来看整条至少多长，不跟着补。
    pub fn add(&mut self, fill: Rect, (kind, skill): (Kind, Option<Skill>)) -> usize {
        let i = self.bars.len();
        // 血条和下面的技能条整条一样长，不会比技能条的颜色还短
        let least = fill.w.max(skill.map_or(0, |s| s.fill));
        let guess = full_length(fill.h * USUAL_RATIO, kind).max(least);
        self.bars.push(HpBar {
            x: fill.x,
            y: fill.y,
            thick: fill.h,
            fill: fill.w,
            total: guess,
            sure: false,
            kind,
            skill: None,
            shield: 0,
        });
        self.measured.push(guess);
        self.follows.push(true);
        self.pulled.push(false);
        self.chosen.push(false);
        self.right_moved.push(false);
        self.endless.push(false);
        self.origin.push(None);
        self.touched.push(true);
        self.pinned.push(None);
        self.refit(i);
        self.picked.push(None);
        self.cut.push(false);
        self.numbers
            .push(self.numbers.iter().max().map_or(1, |n| n + 1));
        i
    }

    /// 补一条「其他」，比如 Boss 的：有长有短，不按别的条估（2026-12-27 用户要求）。
    ///
    /// `total` 是从画面里量的整条长度；没量到就等人拖右头或者填，先不写剩多少。
    /// 不套用别的「其他」的长度：长的 Boss 条 796，短的那条才 105（2026-12-27 用户截图）。
    pub fn add_boss(&mut self, fill: Rect, total: Option<i32>) -> usize {
        let known = total;
        let i = self.add(fill, (Kind::Boss, None));
        self.follows[i] = false;
        self.measured[i] = known.unwrap_or(fill.w).max(fill.w);
        self.bars[i].total = self.measured[i];
        // 量到的右头不跟着左头动
        (self.pulled[i], self.endless[i]) = (known.is_some(), known.is_none());
        self.other = known.or(self.other);
        i
    }

    /// 右头还没有，等人拖。固定的那条没找到颜色时整条多长是知道的，不算。
    pub fn is_endless(&self, i: usize) -> bool {
        self.endless[i] && self.bars[i].fill >= self.bars[i].total
    }

    /// 按着 `part` 往右拖时该拖哪根线：满血的两根叠着，往外是拖整条的右头。
    pub fn outward(&self, i: usize, part: Part) -> Part {
        let b = &self.bars[i];
        let ends = b.kind == Kind::Boss || self.is_locked(i);
        let full = ends && b.fill >= b.total;
        if part == Part::Fill && full {
            Part::Right
        } else {
            part
        }
    }

    /// 「其他」的整条多长；一条都没有就是 `None`。
    pub fn other(&self) -> Option<i32> {
        self.other
    }

    /// 有没有「其他」，有才用得上填它长度的格子。
    pub fn has_other(&self) -> bool {
        self.bars.iter().any(|b| b.kind == Kind::Boss)
    }

    /// 填了像素：原来那么长的「其他」一起变。
    pub fn set_other(&mut self, total: i32) {
        let same = |i: &usize| {
            self.is_endless(*i) || self.other.is_none_or(|o| same_length(self.measured[*i], o))
        };
        let which = (0..self.bars.len()).filter(same);
        let which: Vec<usize> = which.collect();
        self.change_other(&which, total);
    }

    /// 改了第 `i` 条「其他」的整条长度：和它一样长的一起变，长短不同的不动。
    fn set_other_of(&mut self, i: usize, old: i32, total: i32) {
        let same =
            |j: &usize| *j == i || !self.is_endless(*j) && same_length(self.measured[*j], old);
        let which: Vec<usize> = (0..self.bars.len()).filter(same).collect();
        self.change_other(&which, total);
    }

    fn change_other(&mut self, which: &[usize], total: i32) {
        self.other = Some(total);
        for i in which.iter().copied() {
            if self.bars[i].kind == Kind::Boss {
                self.endless[i] &= !self.is_endless(i);
                self.pulled[i] = true;
                self.measured[i] = total;
                self.refit(i);
            }
        }
    }

    /// 第 `i` 条这一种的整条多长，人在右键菜单里填的：同一种的一起变（2026-12-27 用户要求）。
    ///
    /// 干员的血、技力、技能算同一种长度。
    pub fn set_kind_length(&mut self, i: usize, total: i32) {
        let kind = self.bars[i].kind;
        let ours = self.known_full(Kind::Operator);
        match kind {
            Kind::Boss => return self.set_other_of(i, self.bars[i].total, total),
            Kind::Enemy => {
                self.length = Some(total);
                self.ours = ours.map(|o| (total, o));
            }
            _ => {
                let usual = (f64::from(total) / OPERATOR_LONGER).round() as i32;
                let usual = *self.length.get_or_insert(usual);
                self.ours = Some((usual, total));
            }
        }
        self.leader = Leader::Nobody;
        let operator = kind != Kind::Enemy;
        for j in 0..self.bars.len() {
            let same = match self.bars[j].kind {
                Kind::Boss => false,
                Kind::Enemy => !operator,
                _ => operator,
            };
            if same {
                (self.follows[j], self.measured[j]) = (true, total);
                self.bars[j].fill = self.bars[j].fill.min(total);
                self.refit(j);
            }
        }
    }

    /// 最后一条「其他」没有了，它的长度也不留。
    fn forget_other(&mut self) {
        self.other = self.other.filter(|_| self.has_other());
    }

    /// 这一种的整条多长；还不知道就按粗细估。
    pub fn full_of(&self, kind: Kind, thick: i32) -> i32 {
        let guess = || full_length(thick * USUAL_RATIO, kind);
        self.known_full(kind).unwrap_or_else(guess)
    }

    /// 这一种的整条多长，不知道就是 `None`。干员的有满血的条就照量到的，按敌人的倍数算会差一像素。
    fn known_full(&self, kind: Kind) -> Option<i32> {
        if kind == Kind::Boss {
            return self.other;
        }
        let usual = self.length?;
        let ours = self.ours.filter(|o| o.0 == usual).map(|o| o.1);
        let operator = matches!(kind, Kind::Operator | Kind::Skill { .. });
        Some(
            ours.filter(|_| operator)
                .unwrap_or_else(|| full_length(usual, kind)),
        )
    }

    /// 人在右键菜单里选了种类放下的：整条和同类的一样长，左头在 `at`，剩下的血没找到就先当成满的。
    ///
    /// 那里已经有一条同类的就不动它。返回它是第几条、是不是新的。
    pub fn put(&mut self, at: Rect, found: bool, kind: Kind) -> (usize, bool) {
        if let Some(i) = self.already(at, kind) {
            return (i, false);
        }
        let full = self.full_of(kind, at.h);
        let w = if found { at.w.min(full) } else { full };
        let i = self.add(Rect { w, ..at }, (kind, None));
        // 还不知道同类多长时不锁，右头仍能拖
        self.chosen[i] = self.length.is_some();
        if kind == Kind::Boss {
            self.set_other_of(i, full, full);
        }
        (i, true)
    }

    /// `at` 那里已经有的一条同一种的。
    pub fn already(&self, at: Rect, kind: Kind) -> Option<usize> {
        self.bars.iter().position(|b| {
            same_kind(b.kind, kind)
                && 2 * (b.y - at.y).abs() <= b.thick.max(at.h)
                && (b.x - at.x).abs() <= 2 * b.thick.max(at.h)
        })
    }

    /// 人从左端拉到右端的一条，`sure` 是找到了颜色。
    ///
    /// 只有「其他」照拉的长度，而且所有「其他」一起变；敌人、干员这些知道多长的，
    /// 拉多长都按同类的（2026-12-27 用户要求）。没找到颜色的算「其他」。
    ///
    /// 拉在标过的条上就是改它，不多出一条。返回它是第几条。
    pub fn add_pulled(
        &mut self,
        fill: Rect,
        what: (Kind, Option<Skill>),
        total: i32,
        sure: bool,
    ) -> usize {
        let (left, right) = (fill.x, fill.x + total);
        let same = |b: &HpBar| {
            let shared = right.min(b.x + b.total) - left.max(b.x);
            3 * (b.y - fill.y).abs() <= b.thick.max(fill.h) && 2 * shared >= total.min(b.total)
        };
        let there = self.bars.iter().position(same);
        let kind = match there {
            Some(i) if self.chosen[i] || !sure => self.bars[i].kind,
            None if !sure => Kind::Boss,
            _ => what.0,
        };
        let i = match there {
            Some(i) => {
                if group_of(kind) != self.group(i) {
                    self.picked[i] = None;
                }
                if self.leader == Leader::Bar(i) {
                    self.leader = Leader::Waiting;
                }
                self.cut[i] = false;
                i
            }
            None => self.add(fill, (kind, what.1)),
        };
        let before = there.map_or(total, |i| self.bars[i].total);
        let bar = &mut self.bars[i];
        (bar.x, bar.y, bar.thick, bar.fill) = (fill.x, fill.y, fill.h, fill.w);
        bar.kind = kind;
        bar.total = total.max(bar.fill);
        bar.sure = sure;
        self.measured[i] = bar.total;
        self.follows[i] = false;
        (self.pulled[i], self.touched[i]) = (true, true);
        self.endless[i] = false;
        if kind == Kind::Boss {
            self.set_other_of(i, before, total);
        } else {
            self.fit_kind(i); // 还不知道同类多长时，仍旧是拉的长度
        }
        self.forget_other();
        i
    }

    /// 人说第 `i` 条是哪一种：整条就和同类的一样长（2026-12-26 用户要求）。
    ///
    /// 还没有看清的条可以比、和上次的长度也差得多时，反过来拿这条人拉的当标准。
    pub fn set_kind(&mut self, i: usize, kind: Kind) {
        self.endless[i] = false; // 别的几种整条都一样长
        if kind == Kind::Boss {
            if self.leader == Leader::Bar(i) {
                self.leader = Leader::Waiting;
            }
            self.bars[i].kind = kind;
            (self.chosen[i], self.touched[i], self.follows[i]) = (true, true, false);
            let total = self.bars[i].total;
            return self.set_other_of(i, total, total);
        }
        if self.bars[i].kind == kind && !self.pulled[i] && !self.stretched(i) {
            // 自己量准的大敌人不改短，只锁住；血拖过头撑长了的变回来
            let full = self.known_full(kind);
            let own = self.measured[i];
            let usual = full.filter(|l| self.follows[i] && close_to(own, *l));
            let bar = &mut self.bars[i];
            bar.total = bar.total.min(usual.unwrap_or(own).max(1));
            bar.fill = bar.fill.min(bar.total);
            (self.chosen[i], self.touched[i]) = (true, true);
            return;
        }
        if group_of(kind) != self.group(i) {
            self.picked[i] = None;
        }
        if self.leader == Leader::Bar(i) && kind != Kind::Enemy {
            self.leader = Leader::Waiting;
        }
        self.bars[i].kind = kind;
        (self.chosen[i], self.touched[i]) = (true, true);
        let usual = (f64::from(self.bars[i].total) / longer(kind)).round() as i32;
        let known = self.length.is_some_and(|l| close_to(usual, l));
        if self.leader == Leader::Waiting && self.pulled[i] && !known {
            self.length = Some(usual);
            self.leader = Leader::Nobody;
            (0..self.bars.len()).for_each(|other| self.refit(other));
        }
        self.fit_kind(i);
        self.forget_other();
    }

    /// 右头是人拖成现在这样的。
    fn stretched(&self, i: usize) -> bool {
        self.touched[i] && !self.follows[i] && self.right_moved[i]
    }

    /// 整条多长定死了，只能改剩下多少：只有「其他」能调（2026-12-27 用户要求）。
    ///
    /// 还不知道敌人多长时没法定，仍旧能拖；拖的那条带着大家变，可以接着微调。
    pub fn is_locked(&self, i: usize) -> bool {
        if self.bars[i].kind == Kind::Boss {
            return false;
        }
        let leads = self.leader == Leader::Bar(i) && !self.chosen[i];
        self.length.is_some() && !leads || self.chosen[i] && !self.pulled[i]
    }

    /// 选过种类的，整条改成同类那么长。
    fn fit_kind(&mut self, i: usize) {
        let Some(full) = self.known_full(self.bars[i].kind) else {
            return;
        };
        let bar = &mut self.bars[i];
        // 没找到颜色的先当成满的；颜色只比整条长一点点是糊的
        let guessed = self.pulled[i] && !bar.sure && bar.fill == bar.total;
        if guessed || bar.fill > full && close_to(bar.fill, full) {
            bar.fill = full;
        }
        self.measured[i] = full;
        self.follows[i] = true;
        self.refit(i);
    }

    /// 删掉标错的第 `i` 条，其他的不变。
    pub fn remove(&mut self, i: usize) -> HpBar {
        self.measured.remove(i);
        self.follows.remove(i);
        self.picked.remove(i);
        self.cut.remove(i);
        self.pulled.remove(i);
        self.chosen.remove(i);
        self.right_moved.remove(i);
        self.endless.remove(i);
        self.origin.remove(i);
        self.touched.remove(i);
        self.pinned.remove(i);
        let gone = self.numbers.remove(i);
        if !self.renumbered {
            // 没改过就接着连号；人排好的不动
            let after = self.numbers.iter_mut().filter(|n| **n > gone);
            after.for_each(|n| *n -= 1);
        }
        self.leader = match self.leader {
            Leader::Bar(l) if l == i => Leader::Waiting,
            Leader::Bar(l) if l > i => Leader::Bar(l - 1),
            other => other,
        };
        let gone = self.bars.remove(i);
        self.forget_other();
        gone
    }

    /// 第 `i` 条的序号。
    pub fn number(&self, i: usize) -> usize {
        self.numbers[i]
    }

    /// 给第 `i` 条改序号；别的血条在用就和它互换。
    pub fn renumber(&mut self, i: usize, number: usize) {
        if let Some(other) = self.numbers.iter().position(|n| *n == number) {
            self.numbers[other] = self.numbers[i];
        }
        self.numbers[i] = number;
        self.renumbered = true;
    }

    /// 按序号从小到大，是第几条血条。
    pub fn order(&self) -> Vec<usize> {
        let mut all: Vec<usize> = (0..self.bars.len()).collect();
        all.sort_by_key(|i| self.numbers[*i]);
        all
    }

    /// 这个画面里血条一般多粗。
    pub fn usual_thick(&self) -> Option<i32> {
        let mut all: Vec<i32> = self.bars.iter().map(|b| b.thick).collect();
        all.sort_unstable();
        all.get(all.len() / 2).copied()
    }

    /// 把第 `i` 条的一处拖到截图里的第 `x` 列。
    ///
    /// 拖右端：不会比剩下的血还短，人看过了就算有把握。拖另外两处只改剩下的血，整条长度不变：
    /// 左头拖到头也不会撑长（2026-12-26 用户要求），除非右端是人拉的、种类也没选。
    pub fn drag(&mut self, i: usize, part: Part, x: f64) {
        let mut x = x.round() as i32;
        if self.is_locked(i) {
            // 整条不变，血不会比整条还长
            let (left, total) = (self.bars[i].x, self.bars[i].total);
            match part {
                Part::Left => x = x.max(left + self.bars[i].fill - total),
                Part::Fill => x = x.min(left + total),
                Part::Right => return self.drag_locked_end(i, x),
            }
        }
        let known = !self.is_endless(i);
        let before = self.bars[i].total;
        let bar = &mut self.bars[i];
        let other = bar.kind == Kind::Boss;
        if part == Part::Fill && other && known {
            x = x.min(bar.x + bar.total);
        }
        if part == Part::Left && !self.pulled[i] {
            x = x.max(bar.x + bar.fill - bar.total);
        }
        (self.cut[i], self.touched[i]) = (false, true); // 人看过了
        match part {
            Part::Left => {
                let end = bar.x + bar.fill;
                let old = bar.x;
                bar.x = x.clamp(0, end - 1);
                bar.fill = end - bar.x;
                if self.pulled[i] {
                    // 右端是人拉的，留在原地
                    self.measured[i] = (self.measured[i] + old - bar.x).max(bar.fill);
                }
            }
            Part::Fill => {
                self.endless[i] = false; // 固定的那条没找到颜色，人自己拖了
                let old = bar.fill;
                bar.fill = (x - bar.x).max(1);
                if bar.shield > 0 {
                    // 护盾的右头留在原地
                    bar.shield = (bar.shield + old - bar.fill).max(0);
                }
            }
            Part::Right => {
                bar.total = (x - bar.x).max(bar.fill);
                self.right_moved[i] = true;
                self.measured[i] = bar.total;
                if other {
                    // 固定的、没找到颜色的那条，定了整条也还是不知道剩多少
                    bar.sure = !(self.endless[i] && known);
                    self.endless[i] &= known;
                    let total = bar.total;
                    return self.set_other_of(i, before, total);
                }
                (bar.sure, self.endless[i]) = (true, false);
                // 干员的长度和别的不一样，不能让别的跟着它
                if self.leader == Leader::Waiting && bar.kind == Kind::Enemy {
                    self.leader = Leader::Bar(i);
                }
                if self.leader == Leader::Bar(i) {
                    self.length = Some(bar.total);
                    for other in (0..self.bars.len()).filter(|o| *o != i) {
                        self.refit(other);
                    }
                } else {
                    self.follows[i] = false;
                }
                return;
            }
        }
        if self.follows[i] {
            self.refit(i);
        } else {
            bar.total = self.measured[i].max(bar.fill);
            let total = bar.total;
            if other && known {
                self.set_other_of(i, before, total);
            }
        }
    }

    /// 整条多长定死了的，右头拖到第 `x` 列：长度不变，左头跟着走，剩下的血的头留在原地；
    /// 满血的整条一起挪（2026-12-27 用户要求：右头要和左头一样能左右拖）。
    fn drag_locked_end(&mut self, i: usize, x: i32) {
        (self.cut[i], self.touched[i]) = (false, true);
        let bar = &mut self.bars[i];
        let (end, left) = (bar.x + bar.fill, (x - bar.total).max(0));
        if bar.fill >= bar.total {
            bar.x = left;
        } else {
            bar.x = left.clamp((end - bar.total).max(0), end - 1);
            bar.fill = end - bar.x;
        }
    }

    /// 把第 `i` 条整个挪到左上角在 (`x`, `y`)，整条多长、剩多少都不变（2026-12-27 用户要求）。
    pub fn move_to(&mut self, i: usize, (x, y): (i32, i32)) {
        let bar = &mut self.bars[i];
        (bar.x, bar.y, bar.sure) = (x, y, false);
        (self.cut[i], self.touched[i]) = (false, true);
    }

    /// 一像素值多少：填了最大值是几点，没填是百分之几。
    fn step(&self, i: usize) -> f64 {
        let percent = margin(&self.bars[i]);
        match &self.picked[i] {
            Some(full) => full.most as f64 * percent / 100.0,
            None => percent,
        }
    }

    /// 列表里的大字：填了最大值就是还剩多少，没填是百分比；有护盾的是血加护盾。
    /// 误差只算像素精度；没看清的由窗口标成黄色，字里不写。
    pub fn label(&self, i: usize) -> String {
        if self.endless[i] {
            return "--%".into();
        }
        // 贴边、没截全的说不出误差
        if !self.errors || self.remark(i).is_some() {
            return self.short(i);
        }
        let step = self.step(i);
        format!("{}±{:.*}", self.short(i), decimals(step), step)
    }

    /// 有护盾的，血和护盾各多少：「（1410+1620）」（2026-12-26 用户定的写法）。
    pub fn parts(&self, i: usize) -> Option<String> {
        let (hp, shield) = self.left(i);
        shield.map(|s| {
            let (hp, shield) = (self.number_text(i, hp), self.number_text(i, s));
            format!("（{hp}+{shield}）")
        })
    }

    /// 画面上写在条里的：大字和括号连着。
    pub fn whole_label(&self, i: usize) -> String {
        self.label(i) + &self.parts(i).unwrap_or_default()
    }

    /// 只有剩多少，不带误差。
    pub fn short(&self, i: usize) -> String {
        let (hp, shield) = self.left(i);
        self.number_text(i, hp + shield.unwrap_or(0.0))
    }

    /// 剩的血和护盾，已经凑到要写的那一位，加起来正好对得上。填了最大值是点数，没填是百分之几。
    fn left(&self, i: usize) -> (f64, Option<f64>) {
        let bar = &self.bars[i];
        let white = bar.white();
        let shield = f64::from(white) / f64::from(bar.most());
        let round = |share: f64| self.rounded(i, share);
        (round(share(bar)), (white > 0).then(|| round(shield)))
    }

    /// 占最大值的几成换成要写的数。
    fn rounded(&self, i: usize, share: f64) -> f64 {
        let step = self.step(i);
        let least = 0.1f64.powi(decimals(step) as i32);
        let most = self.picked[i].as_ref().map_or(100.0, |f| f.most as f64);
        // 填了数、又说不出误差的，只写到误差那一位，免得看着很准
        let rough = self.picked[i].is_some() && self.remark(i).is_some();
        let unit = if rough {
            10f64.powf(step.log10().floor())
        } else {
            least
        };
        ((most * share / unit).round() * unit).max(least)
    }

    fn number_text(&self, i: usize, number: f64) -> String {
        let unit = if self.picked[i].is_some() { "" } else { "%" };
        format!("{number:.*}{unit}", decimals(self.step(i)))
    }

    /// 可能不准的原因。
    pub fn remark(&self, i: usize) -> Option<&'static str> {
        if self.cut[i] {
            Some("没截全")
        } else {
            at_edge(&self.bars[i], self.size).then_some("贴边")
        }
    }

    /// 列表里跟在大字后面的：最大值和名字，没填就没有。
    pub fn full_label(&self, i: usize) -> Option<String> {
        let full = self.picked[i].as_ref()?;
        Some(format!("/ {} {}", full.most, full.name).trim().into())
    }

    /// 第 `i` 条填的最大值。
    pub fn picked(&self, i: usize) -> Option<&Full> {
        self.picked[i].as_ref()
    }

    /// 给第 `i` 条填最大值；`None` 是不填，写回百分比。
    pub fn pick(&mut self, i: usize, full: Option<Full>) {
        self.picked[i] = full;
    }

    pub fn group(&self, i: usize) -> Group {
        group_of(self.bars[i].kind)
    }

    /// 下面框里改了某个名字的数，填着它的条跟着改。
    pub fn follow(&mut self, group: Group, old: &[Full], new: &[Full]) {
        for i in 0..self.bars.len() {
            let Some(full) = self.picked[i].as_ref().filter(|_| self.group(i) == group) else {
                continue;
            };
            if full.name.is_empty() || !old.contains(full) || new.contains(full) {
                continue;
            }
            let same = new.iter().find(|f| f.name == full.name).cloned();
            self.picked[i] = same.or(self.picked[i].take());
        }
    }
}

/// 窗口里的一块：左、上、右、下。
pub type Area = (i32, i32, i32, i32);

fn overlap(a: Area, b: Area, gap: i32) -> bool {
    a.0 < b.2 + gap && b.0 < a.2 + gap && a.1 < b.3 + gap && b.1 < a.3 + gap
}

/// 编号写在哪。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Label {
    pub area: Area,
    /// 没有紧挨着血条，要连一条线
    pub moved: bool,
}

/// 给每条血条的编号找地方：先左边，再右边、上面、下面，都占了就挪到附近的空位。
///
/// `bars` 是露在画面里的部分，`sizes` 是编号的宽高，`room` 是画面的宽高。
/// 编号不压别的编号，也尽量不压血条。
pub fn place_labels(bars: &[Area], sizes: &[(i32, i32)], room: (i32, i32)) -> Vec<Label> {
    const FAR: i32 = 120; // 最远挪到这么远，再远就看不出是谁的了
    let mut done: Vec<Label> = Vec::new();
    for (&(x0, y0, x1, y1), &(w, h)) in bars.iter().zip(sizes) {
        let at = |x: i32, y: i32| (x, y, x + w, y + h);
        let home = [
            at(x0 - w - 3, (y0 + y1 - h) / 2),
            at(x1 + 4, (y0 + y1 - h) / 2),
            at(x0, y0 - h - 3),
            at(x0, y1 + 3),
        ];
        let fits = |a: &Area| a.0 >= 0 && a.1 >= 0 && a.2 <= room.0 && a.3 <= room.1;
        let free = |a: &Area| fits(a) && done.iter().all(|l| !overlap(*a, l.area, 1));
        let clear = |a: &Area| free(a) && bars.iter().all(|b| !overlap(*a, *b, 0));
        let spots: Vec<Area> = (-FAR..=FAR)
            .step_by((h / 2).max(4) as usize)
            .flat_map(|dy| {
                let row = (-FAR..=FAR).step_by((w / 2).max(4) as usize);
                row.map(move |dx| at(x0 + dx, y0 + dy))
            })
            .collect();
        let far = |a: &Area| {
            let gap = |lo: i32, hi: i32, from: i32, to: i32| (from - hi).max(lo - to).max(0);
            let (dx, dy) = (gap(a.0, a.2, x0, x1), gap(a.1, a.3, y0, y1));
            3 * (dx + dy) + (a.0 - x0).abs()
        };
        let nearest = |ok: &dyn Fn(&Area) -> bool| {
            let spots = spots.iter().filter(|a| ok(a));
            spots.min_by_key(|a| far(a)).map(|a| (*a, true))
        };
        let (area, moved) = home
            .into_iter()
            .find(clear)
            .map(|a| (a, false))
            .or_else(|| nearest(&clear))
            .or_else(|| nearest(&free))
            .unwrap_or((home[0], false));
        done.push(Label { area, moved });
    }
    done
}

/// 条里的字比条高的时候，往哪边伸出去：血和技能条上下挨着，要错开。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lean {
    Middle,
    Up,
    Down,
}

/// 写在条外面的字离条多远；竖线伸出来 4，再加一圈黑边。
const BESIDE: i32 = 6;

/// 百分比写在条里（放不下就在旁边）的什么地方：先正中间，被占了就往两头挪，都占了就不写，列表里还有。
///
/// `bars` 是露在画面里的部分，`sizes` 是字的宽高。
pub fn place_texts(bars: &[(Area, Lean)], sizes: &[(i32, i32)]) -> Vec<Option<Area>> {
    let mut done: Vec<Option<Area>> = Vec::new();
    for (&((x0, y0, x1, y1), lean), &(w, h)) in bars.iter().zip(sizes) {
        // 条太细、字放不进去就写到外面，不挡住条；再让开竖线伸出来的那一点
        let y = match lean {
            _ if h <= y1 - y0 => (y0 + y1 - h) / 2,
            Lean::Down => y1 + BESIDE,
            Lean::Up | Lean::Middle => y0 - h - BESIDE,
        };
        let middle = (x0 + x1 - w) / 2;
        let ends = [x0 + 4, x1 - w - 4].map(|x| x.clamp(x0.min(middle), middle.max(x1 - w)));
        let spots = [middle, ends[0], ends[1]].map(|x| (x, y, x + w, y + h));
        let free = |a: &Area| done.iter().flatten().all(|o| !overlap(*a, *o, 0));
        let spot = spots.into_iter().find(free);
        done.push(spot);
    }
    done
}

/// 列表里的一处：第几行、第几个字前面。
pub type TextAt = (usize, usize);

/// 从一处选到另一处时，第 `row` 行（共 `len` 个字）选中了第几个到第几个。
pub fn part_of_line(row: usize, len: usize, (a, b): (TextAt, TextAt)) -> Option<(usize, usize)> {
    let (a, b) = (a.min(b), a.max(b));
    let from = if row == a.0 { a.1 } else { 0 };
    let to = if row == b.0 { b.1.min(len) } else { len };
    ((a.0..=b.0).contains(&row) && from < to).then_some((from, to))
}

/// 选中的字，每行一条。
pub fn selected_text(lines: &[String], selection: (TextAt, TextAt)) -> String {
    let one = |(row, line): (usize, &String)| {
        let (a, b) = part_of_line(row, line.chars().count(), selection)?;
        Some(line.chars().skip(a).take(b - a).collect::<String>())
    };
    let all: Vec<String> = lines.iter().enumerate().filter_map(one).collect();
    all.join("\r\n")
}

/// 写进日志的一行。
pub fn describe(bars: &[HpBar]) -> String {
    if bars.is_empty() {
        return "没找到血条".into();
    }
    let one = |b: &HpBar| {
        let unsure = if b.sure { "" } else { " 没把握" };
        let shield = match b.white() {
            0 => String::new(),
            n => format!(" 护盾 {n}"),
        };
        let what = match (b.kind, b.skill) {
            (Kind::Enemy, _) => String::new(),
            (Kind::Boss, _) => "其他 ".into(),
            (Kind::Operator, None) => "干员 ".into(),
            (Kind::Operator, Some(s)) if s.active => format!("干员 技能 {} ", s.fill),
            (Kind::Operator, Some(s)) => format!("干员 技力 {} ", s.fill),
            (Kind::Skill { active: true }, _) => "技能 ".into(),
            (Kind::Skill { active: false }, _) => "技力 ".into(),
        };
        format!(
            "{what}({},{}) {}/{}={}%{shield}{unsure}",
            b.x,
            b.y,
            b.fill,
            b.total,
            b.percent()
        )
    };
    bars.iter().map(one).collect::<Vec<_>>().join("；")
}
