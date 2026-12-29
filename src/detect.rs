//! 从一张截图里读敌人血条的百分比。
//!
//! 只看血条自己，不靠暂停键、费用条等界面，所以录像、视频、只截了一部分的画面都能读。
//!
//! 血条长什么样（2026-12-25 用 1920×1080 录像量的）：
//! - 左边橙红是剩余血量，刚掉的血是紧跟着的一小段白色，再往右是半透明的暗色空槽。
//! - 粗约 6 像素；总长同一张图里也不一样（普通敌人 94，大的 113，另一张图 105），要逐条量。
//! - 游戏暂停时颜色不变、亮度正好减半（217 -> 108）。
//! - 没受伤的敌人没有血条。
//!
//! 单张图里空槽会和暗的地面混在一起，右端可能看不清，这时 `sure = false`，由人来改。

mod abreast;
mod bullet;
mod confirm;
mod covered;
mod ends;
mod enemy;
mod fakes;
mod fit;
mod long;
mod missed;
mod operators;
mod over;
mod pairs;
mod recheck;
mod screen;
mod seen;
mod shield;
mod slot;
mod soft;
mod solid;
mod stagger;
mod tail;
mod tidy;
mod twins;
mod verify;
mod weights;
pub use ends::confirm_ends;
pub use enemy::{confirm_enemies, is_pattern};
pub use fit::{find as find_fits, goes_on, odd_ends, under_slot, Fit};
pub use long::find_long;
pub use operators::OPERATOR_LONGER;
pub use over::{doubt_covered, doubt_operators};
pub use recheck::confirm;
pub use screen::{playing_width, screen_lengths};
pub use shield::shield;

/// 色相、饱和度、亮度的上下限（色相 0～179，和 OpenCV 一样）：正常亮度和暂停两档。
const FILL_RANGES: [([u8; 3], [u8; 3]); 2] = [
    ([4, 140, 165], [15, 225, 250]),
    ([5, 160, 88], [12, 215, 126]),
];
/// Boss 的满条大约比普通敌人长这么多倍：同一张图里 117 对 94 像素。
/// 各个 Boss 不一样长（用户 2026-12-26 说的），这只是估的
pub const BOSS_LONGER: f64 = 1.245;
const MIN_THICK: usize = 3;
const MAX_THICK: usize = 30;
/// 条最粗到这么多，才去找只剩两行颜色的
const FINE_THICK: f64 = 4.5;
/// 只剩两行颜色的条，真正大约粗这么多：1280×800 里整条 62～70 像素
const FINE_REAL: f64 = 3.8;
/// 总长 ÷ 粗细
const MIN_RATIO: f64 = 12.5;
const MAX_RATIO: f64 = 19.5;
/// 空槽亮度 ÷ 上下背景亮度的对数，约 0.66 倍
const EMPTY_LEVEL: f64 = -0.42;
/// 单列差得再多也只算这么多，免得一小块特效带歪
const LEVEL_CLIP: f64 = 0.35;
/// 空槽至少要比背景暗这么多
const MIN_DARK: f64 = -0.12;
/// 第二好的右端比最好的差这么多才算有把握（每像素粗细，拿 4 段录像定的）
const SURE_MARGIN: f64 = 0.1;
/// 血条上下两边最多有这么多列还是橙红色；叠在一起的会被邻居占掉一截，放宽些
const EDGE_SAME: f64 = 0.149;
const EDGE_SAME_STACKED: f64 = 0.35;
/// 血条颜色均匀：`UNIFORM_PART` 的列和中间色差不超过 `UNIFORM_DIFF`
const UNIFORM_DIFF: f64 = 25.0;
const UNIFORM_PART: f64 = 0.75;
/// 暂停时盖在画面上的「PAUSE」是半透明的白：底下的颜色剩这么多，再加上这么亮
/// （2026-12-26 用 2-5 的截图量的，橙红、空槽、地面都对得上）
const LETTER_KEEP: f64 = 0.48;
const LETTER_ADD: f64 = 137.0;
/// 橙红段长过粗细的这么多倍，就算看不见空槽也认，只是没把握
const CLEAR_FILL: f64 = 6.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Enemy,
    /// 深红的条。红门、特效都像它，自动认老出错，只认人标的（用户 2026-12-26 定）
    Boss,
    /// 干员，条是蓝色的血
    Operator,
    /// 只有技能条、没有血条的装置；`active` 是技能正在放
    Skill {
        active: bool,
    },
}

/// 干员血条下面那一条。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Skill {
    /// 有颜色的部分多长，从血条左端算起
    pub fill: i32,
    /// 技能正在放，是还剩多久；不然就是技力
    pub active: bool,
}

/// 一条血条，坐标都是整张截图里的像素。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HpBar {
    pub x: i32,
    pub y: i32,
    pub thick: i32,
    /// 橙红部分的长度
    pub fill: i32,
    /// 整条的长度
    pub total: i32,
    /// 右端有没有把握
    pub sure: bool,
    pub kind: Kind,
    pub skill: Option<Skill>,
    /// 血后面的白色护盾，量出来几个像素；画面上的长度用 `white`
    pub shield: i32,
}

impl HpBar {
    /// 护盾占整条的几个像素。差一点就到头的算到头，超出整条一截的不是护盾。
    pub fn white(&self) -> i32 {
        let (room, slack) = ((self.total - self.fill).max(0), 3.max(self.total / 40));
        match self.shield {
            0 => 0,
            s if s > room + slack => 0,
            s if s + slack.min(3) >= room => room,
            s => s,
        }
    }

    /// 最大血量占整条的几个像素：有护盾时整条是「最大血量 + 护盾」。
    pub fn most(&self) -> i32 {
        (self.total - self.white()).max(1)
    }

    /// 剩余血量，1～100。还有橙红就不会显示 0。
    pub fn percent(&self) -> i32 {
        let exact = 100.0 * f64::from(self.fill) / f64::from(self.most());
        (exact.round_ties_even() as i32).clamp(1, 100)
    }
}

/// 截图：一行接一行，每个像素先是蓝、绿、红；`step` 是每个像素占几个字节（3 或 4）。
#[derive(Clone, Copy)]
pub struct Image<'a> {
    data: &'a [u8],
    pub width: usize,
    pub height: usize,
    step: usize,
    seen: Option<&'a seen::Seen>,
}

impl<'a> Image<'a> {
    pub fn new(data: &'a [u8], width: usize, height: usize, step: usize) -> Self {
        assert!(
            step >= 3 && data.len() >= width * height * step,
            "截图数据不够长"
        );
        Self {
            data,
            width,
            height,
            step,
            seen: None,
        }
    }

    pub(crate) fn bgr(&self, x: usize, y: usize) -> [u8; 3] {
        let i = (y * self.width + x) * self.step;
        [self.data[i], self.data[i + 1], self.data[i + 2]]
    }

    /// 第 `x` 列、`rows` 这几行的平均亮度。
    fn column_mean(&self, x: usize, rows: std::ops::Range<usize>) -> f64 {
        let n = rows.len() * 3;
        let sum: u32 = rows.flat_map(|y| self.bgr(x, y)).map(u32::from).sum();
        f64::from(sum) / n as f64
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Fill {
    x: usize,
    y: usize,
    w: usize,
    h: usize,
    /// 从叠在一起的色块里拆出来的，粗细不太准
    stacked: bool,
    /// 只剩两行颜色、粗细是补出来的
    blurred: bool,
}

/// 找出左端在 `region` 里的血条，从上到下、从左到右排。
///
/// 右端可以伸到 `region` 外面，框窄了也能量总长。
///
/// 画面糊（放大过的视频）或条很细（小窗口）时，再按 `soft` 的办法重新认一遍。
pub fn find_hp_bars(image: &Image, region: Rect) -> Vec<HpBar> {
    find(image, region).0
}

/// `region` 里的，和整张画面里的。糊的画面两个一起找，省一半时间。
///
/// 选中干员时（子弹时间）先把左栏影子里的补亮再认，别的画面不动。
pub fn find_here_and_all(image: &Image, region: Rect) -> (Vec<HpBar>, Vec<HpBar>) {
    let Some(panel) = bullet::panel(image, region) else {
        return find_both(image, region);
    };
    let good = |bars: &[HpBar]| bars.iter().filter(|b| b.sure).map(|b| b.fill).sum::<i32>();
    let mut best: Option<(Vec<HpBar>, Vec<HpBar>)> = None;
    for mut data in panel.lit(image) {
        let lit = Image::new(&data, image.width, image.height, 3);
        let mut new = find_both(&lit, region);
        if let Some(even) = panel.even_out(&lit, &new.1) {
            data = even;
            new = find_both(&Image::new(&data, image.width, image.height, 3), region);
        }
        let lit = Image::new(&data, image.width, image.height, 3);
        panel.check(&lit, &mut new.0);
        panel.check(&lit, &mut new.1);
        if best.as_ref().is_none_or(|old| good(&new.1) > good(&old.1)) {
            best = Some(new);
        }
    }
    best.expect("至少有一张")
}

fn find_both(image: &Image, region: Rect) -> (Vec<HpBar>, Vec<HpBar>) {
    let (here, all) = find(image, region);
    let whole = || {
        let (w, h) = (image.width as i32, image.height as i32);
        find_hp_bars(image, Rect { x: 0, y: 0, w, h })
    };
    let all = all.unwrap_or_else(whole);
    (here, all)
}

/// 是不是选中了干员（子弹时间）：左边有干员那一栏。
pub fn in_bullet_time(image: &Image, region: Rect) -> bool {
    bullet::panel(image, region).is_some()
}

/// 顺手找了整张画面的话，第二个是整张的。
fn find(image: &Image, region: Rect) -> (Vec<HpBar>, Option<Vec<HpBar>>) {
    let seen = seen::Seen::default();
    let image = &Image {
        seen: Some(&seen),
        ..*image
    };
    if let Some(bars) = find_small_window(image, region) {
        return (bars.clone(), Some(bars));
    }
    let (mut here, mut all, fair) = find_any(image, region);
    let (w, h) = (image.width as i32, image.height as i32);
    let whole = Rect { x: 0, y: 0, w, h };
    if region == whole && all.as_ref() == Some(&here) {
        verify::verify(image, whole, &mut here);
        all = Some(here.clone());
    } else {
        std::thread::scope(|s| {
            s.spawn(|| verify::verify(image, region, &mut here));
            if let Some(all) = &mut all {
                verify::verify(image, whole, all);
            }
        });
    }
    add_fair(image, region, &mut here, &fair);
    if let Some(all) = &mut all {
        add_fair(image, whole, all, &fair);
    }
    (here, all)
}

/// 都认完了，再往空着的地方补分数差一点的敌人。
///
/// 一起认的话会带坏旁边的：被费用图标隔开的干员接不回去（2026-12-29 试出来的），
/// 所以另外认一遍，只拿补的那几条，原来的一条都不动。
fn add_fair(image: &Image, region: Rect, bars: &mut Vec<HpBar>, fair: &[HpBar]) {
    let touch = |a: &HpBar, b: &HpBar| {
        let rows = |b: &HpBar| if b.skill.is_some() { 2 } else { 1 } * b.thick;
        let level = a.y < b.y + rows(b) + 2 && b.y < a.y + rows(a) + 2;
        level && a.x < b.x + b.total && b.x < a.x + a.total
    };
    let mut new = fair.to_vec();
    let clip = |v: i32| v.max(0) as usize;
    let x1 = region.x.saturating_add(region.w);
    let y1 = region.y.saturating_add(region.h);
    keep_inside(
        &mut new,
        (clip(region.x), clip(region.y), clip(x1), clip(y1)),
    );
    new.retain(|n| !bars.iter().any(|b| touch(b, n)));
    if new.is_empty() {
        return;
    }
    let mut again = bars.clone();
    again.extend(&new);
    verify::verify(image, region, &mut again);
    again.retain(|a| new.iter().any(|n| touch(a, n)) && !bars.iter().any(|b| touch(a, b)));
    bars.extend(again);
    bars.sort_by_key(|b| (b.y, b.x));
}

/// 大屏幕上框了一个小视频窗口：框的形状和游戏画面一样、里面的条又细，
/// 就只把框里当一张小画面来认，用低清的办法。框的是全屏游戏里的一块，条粗，不走这里。
fn find_small_window(image: &Image, region: Rect) -> Option<Vec<HpBar>> {
    let clip = |v: i32, max: usize| v.clamp(0, max as i32) as usize;
    let (x0, y0) = (clip(region.x, image.width), clip(region.y, image.height));
    let x1 = clip(region.x.saturating_add(region.w), image.width);
    let y1 = clip(region.y.saturating_add(region.h), image.height);
    let (w, h) = (x1.saturating_sub(x0), y1.saturating_sub(y0));
    // 小图片本身、大图里框一小块的都不算
    if h == 0 || image.width <= 1280 || !(800..=1290).contains(&w) {
        return None;
    }
    // 手框的总会差几个像素：凑成游戏画面的形状
    let shape = w as f64 / h as f64;
    let ratio = [16.0 / 9.0, 1.6]
        .into_iter()
        .find(|r| (shape - r).abs() < 0.035)?;
    let (w, exact) = (w.min(1280), (w.min(1280) as f64 / ratio).round() as usize);
    let y0 = (y0 + h / 2)
        .saturating_sub(exact / 2)
        .min(image.height.checked_sub(exact)?);
    let (y1, h) = (y0 + exact, exact);
    let x1 = x0 + w;
    let fine = |area| thickness(image, area).map(|t| t <= FINE_THICK);
    let all = (0, 0, image.width, image.height);
    if !fine((x0, y0, x1, y1)).or_else(|| fine(all)).unwrap_or(true)
    // 条太细时量不出粗细，也算细
    {
        return None;
    }
    let data: Vec<u8> = (y0..y1)
        .flat_map(|y| (x0..x1).flat_map(move |x| image.bgr(x, y)))
        .collect();
    let (dx, dy) = (x0 as i32, y0 as i32);
    let whole = Rect {
        x: 0,
        y: 0,
        w: w as i32,
        h: h as i32,
    };
    let (mut bars, _) = find(&Image::new(&data, w, h, 3), whole);
    // 全屏游戏里框的一块碰巧也是这个形状：里面凑不出几条像样的，照原来的办法认
    if bars.len() < 3 {
        return None;
    }
    for b in &mut bars {
        b.x += dx;
        b.y += dy;
    }
    keep_inside(
        &mut bars,
        (
            clip(region.x, image.width),
            clip(region.y, image.height),
            x1,
            y1,
        ),
    );
    Some(bars)
}

///
/// 第三个是分数差一点的敌人，最后才看补不补。
fn find_any(image: &Image, region: Rect) -> (Vec<HpBar>, Option<Vec<HpBar>>, Vec<HpBar>) {
    let whole = Rect {
        x: 0,
        y: 0,
        w: image.width as i32,
        h: image.height as i32,
    };
    let area = |r: Rect| {
        let clip = |v: i32, max: usize| v.clamp(0, max as i32) as usize;
        (
            clip(r.x, image.width),
            clip(r.y, image.height),
            clip(r.x.saturating_add(r.w), image.width),
            clip(r.y.saturating_add(r.h), image.height),
        )
    };
    let (here, all) = (area(region), area(whole));
    // 能看整张就看整张：框得小，里面没几条可参照的
    let (place, blurry) = if soft::is_blurry(image, all) {
        (whole, true)
    } else if soft::is_blurry(image, here) {
        (region, true)
    } else if thickness(image, all).is_none_or(|t| t <= FINE_THICK) {
        (whole, false)
    } else {
        return find_clear(image, region, here);
    };
    let old = find_sharp(image, place);
    let Some(mut bars) = soft::again(image, area(place), &old, blurry) else {
        let mut bars = find_sharp(image, region);
        pairs::add(image, &mut bars);
        keep_inside(&mut bars, here);
        soft::mend_full(&mut bars, image.width);
        split_joined(image, here, &mut bars);
        abreast::fill_hidden(image, &mut bars);
        return (bars, None, Vec::new());
    };
    pairs::add(image, &mut bars);
    fakes::drop(image, &mut bars);
    stagger::add_staggered(image, &mut bars, if blurry { 1.6 } else { 1.0 });
    split_joined(image, area(place), &mut bars);
    abreast::fill_hidden(image, &mut bars);
    bars.sort_by_key(|b| (b.y, b.x));
    let all = (place == whole).then(|| bars.clone());
    keep_inside(&mut bars, here);
    (bars, all, Vec::new())
}

/// 清楚的画面：原来的办法为主，低清的办法补它漏掉的（2026-12-26 用户的 1080p 视频截图）。
fn find_clear(
    image: &Image,
    region: Rect,
    here: (usize, usize, usize, usize),
) -> (Vec<HpBar>, Option<Vec<HpBar>>, Vec<HpBar>) {
    let all = (0, 0, image.width, image.height);
    let whole = Rect {
        x: 0,
        y: 0,
        w: image.width as i32,
        h: image.height as i32,
    };
    // 框里的和整张的同时找
    let (mut everywhere, mut bars) = std::thread::scope(|s| {
        let bars = s.spawn(|| (here != all).then(|| find_sharp(image, region)));
        let everywhere = find_sharp(image, whole);
        let bars = bars.join().unwrap().unwrap_or_else(|| everywhere.clone());
        (everywhere, bars)
    });
    let (mut more, fair) = soft::sure_ones(image, all, &everywhere);
    fakes::drop(image, &mut more);
    let finish = |bars: &mut Vec<HpBar>, area| {
        mend_pale_heads(image, bars);
        stagger::add_staggered(image, bars, 1.0);
        split_joined(image, area, bars);
        add_clear(image, bars, &more);
        abreast::fill_hidden(image, bars);
        keep_inside(bars, area);
    };
    finish(&mut bars, here);
    if here == all {
        everywhere.clone_from(&bars);
    } else {
        finish(&mut everywhere, all);
    }
    (bars, Some(everywhere), fair)
}

/// 把低清的办法很有把握的 `more` 补进 `bars`：没有的加上，没看清的按它的改，看清了的不动。
fn add_clear(image: &Image, bars: &mut Vec<HpBar>, more: &[HpBar]) {
    let level = |a: &HpBar, b: &HpBar| (a.y - b.y).abs() <= 1 + a.thick.max(b.thick) / 2;
    let shared = |a: &HpBar, b: &HpBar| {
        let x = (a.x + a.fill).min(b.x + b.fill) - a.x.max(b.x);
        20 * x > 7 * a.fill.min(b.fill)
    };
    // `s` 是不是紧挨在 `b` 下面、左头对齐的技能条
    let under = |b: &HpBar, s: &HpBar| {
        let apart = s.y - b.y;
        let skill = matches!(s.kind, Kind::Skill { .. });
        skill && (s.x - b.x).abs() <= 4 && 2 * apart > b.thick && apart <= 2 * b.thick
    };
    // 一格一格的技能条，后面几格不是另一条
    let piece = |b: &HpBar, s: &HpBar| {
        let apart = s.y - b.y;
        let skill = b.skill.is_some() && matches!(s.kind, Kind::Skill { .. });
        let inside = s.x >= b.x && s.x + s.fill <= b.x + b.total + 2;
        skill && inside && 2 * apart > b.thick && apart <= 2 * b.thick
    };
    let moved = |from: i32, fill: i32, to: &HpBar| skill_from(from, fill, to.x);
    let as_skill = |s: &HpBar, b: &HpBar| match s.kind {
        Kind::Skill { active } => Some(Skill {
            fill: moved(s.x, s.fill, b),
            active,
        }),
        _ => None,
    };
    for new in more {
        let new = &HpBar {
            sure: new.sure && ends_at_slot(image, new),
            ..*new
        };
        // 干员的条中间被图标挡住，后面又露出来的半截：接回去
        let rest = |b: &&mut HpBar| {
            let inside = new.x > b.x + b.fill && new.x + new.fill <= b.x + b.total + 3;
            let same = b.kind == Kind::Operator && new.kind == b.kind && b.total <= new.total + 3;
            same && inside && (b.y - new.y).abs() <= 1
        };
        if let Some(b) = bars.iter_mut().find(rest) {
            (b.fill, b.sure) = ((new.x + new.fill - b.x).min(b.total), false);
            let whole = *b;
            // 那半截原来单独认成一条的，不要了
            bars.retain(|o| {
                let inside = o.x > whole.x && o.x + o.fill <= whole.x + whole.total + 3;
                o.kind != whole.kind || (o.y - whole.y).abs() > 1 || !inside
            });
            continue;
        }
        let found = bars
            .iter()
            .position(|b| b.kind == new.kind && level(b, new) && shared(b, new));
        if let Some(i) = found {
            let b = &mut bars[i];
            let skill_on = |b: &HpBar| {
                let on = |s: Skill| Skill {
                    fill: moved(new.x, s.fill, b),
                    ..s
                };
                new.skill.map(on)
            };
            // 短了一大截的，是被「PAUSE」之类的白字切成了几段，血按原来的，只改整条长度
            let cut = 10 * new.fill < 9 * b.fill;
            if !b.sure && cut && b.fill <= new.total + 2 {
                (b.fill, b.total) = (b.fill.min(new.total), new.total);
            }
            if cut {
                b.skill = b.skill.or(skill_on(b).filter(|_| (b.x - new.x).abs() <= 4));
                continue;
            }
            // 新的只是原来这条缺了一小截头的：糊了、有白光的头会少量几列，照原来的
            // （2026-12-27 用户截图：651 起的改成了 655 起，还标着有把握）
            let clipped = b.kind == Kind::Operator
                && b.x <= new.x
                && b.x + b.fill >= new.x + new.fill
                && (b.total - new.total).abs() <= 4
                && b.fill <= b.total
                && 10 * b.fill >= 9 * b.total
                && b.fill - new.fill <= 2 * b.thick;
            // 差不多的不用改；没把握的原因可能是右头被旁边的压着，仍旧标着
            if !b.sure
                && !clipped
                && ((b.fill - new.fill).abs() > 3 || (b.total - new.total).abs() > 4)
            {
                (b.x, b.fill, b.total) = (new.x, new.fill, new.total.max(new.fill));
                (b.sure, b.skill) = (new.sure, new.skill.or(b.skill));
            }
            if let (Some(a), Some(c)) = (b.skill, skill_on(b)) {
                if (a.fill - c.fill).abs() > 2 * b.thick {
                    if a.fill <= 2 * b.thick || a.fill > b.total + 3 {
                        // 只有头上碰巧像，或走到条外面去了：不是真的
                        b.skill = Some(c);
                    } else {
                        b.sure = false; // 不知道谁对
                    }
                }
            }
            b.skill = b.skill.or(skill_on(b));
        } else if let Some(b) = bars
            .iter_mut()
            .find(|b| b.kind == Kind::Operator && under(b, new))
        {
            b.skill = b.skill.or(as_skill(new, b));
        } else if !bars
            .iter()
            .any(|b| level(b, new) && shared(b, new) || piece(b, new))
        {
            // 单独一条绿的，右头又不是空槽：多半是地块的黄绿边
            if new.sure || new.kind != (Kind::Skill { active: false }) {
                bars.push(*new);
            }
        }
    }
    // 单独认出来的技能条，上面的血后来找到了，就合成一条
    let alone: Vec<HpBar> = bars
        .iter()
        .filter(|s| bars.iter().any(|b| b.kind == Kind::Operator && under(b, s)))
        .copied()
        .collect();
    bars.retain(|b| !alone.contains(b));
    for s in alone {
        let above = |b: &&mut HpBar| b.kind == Kind::Operator && under(b, &s);
        if let Some(b) = bars.iter_mut().find(above) {
            b.skill = b.skill.or(as_skill(&s, b));
        }
    }
}

/// 从 `from` 量起长 `fill` 的技能条，改从血条的左头 `x` 量起是多长。两条的左头会量得差一两列，
/// 右头在哪才是准的（2026-12-26 用户截图：右头画偏了 3 像素）。差不多满的也一样算
/// （2026-12-27 用户截图：左头早了 2 列，122 写成了满的）。
fn skill_from(from: i32, fill: i32, x: i32) -> i32 {
    (from + fill - x).max(0)
}

/// 血条右头接着的真是空槽（或者是满的）。被图标、特效挡住半截的不是，不知道后面还有没有。
fn ends_at_slot(image: &Image, b: &HpBar) -> bool {
    if 40 * b.fill >= 39 * b.total {
        return true;
    }
    let [x, y, end, right] = [b.x, b.y, b.x + b.fill, b.x + b.total].map(|v| v.max(0) as usize);
    let rows = y + 1..(y + b.thick as usize).saturating_sub(1).max(y + 2);
    if rows.end > image.height || end + 7 > image.width || b.fill < 3 {
        return false;
    }
    let color = |columns: std::ops::Range<usize>| {
        [0, 1, 2].map(|k| {
            let of = |x| rows.clone().map(move |y| f64::from(image.bgr(x, y)[k]));
            median(columns.clone().flat_map(of).collect())
        })
    };
    let bright = |p: [f64; 3]| p.into_iter().fold(0.0, f64::max);
    let own = color(end.saturating_sub(12).max(x)..end - 1);
    if bright(color(end + 2..end + 7)) > 0.85 * bright(own) {
        return false;
    }
    // 后面又出现一样的颜色：中间只是被挡住了
    let near = 0.12 * bright(own);
    let again = |x: usize| {
        let p = color(x..x + 4);
        (0..3).all(|k| (p[k] - own[k]).abs() <= near)
    };
    !(end + 3..right.min(image.width).saturating_sub(5)).any(again)
}

/// 拆开左右接成一长条的干员。框里看不出整条多长时，参照整张截图里的。
fn split_joined(image: &Image, area: (usize, usize, usize, usize), bars: &mut Vec<HpBar>) {
    let length = |bars: &[HpBar]| {
        let of = |bars: &[HpBar]| operators::length_of(bars, operator_length(bars));
        let whole = (0, 0, image.width, image.height);
        let elsewhere = || {
            let all = Rect {
                x: 0,
                y: 0,
                w: image.width as i32,
                h: image.height as i32,
            };
            of(&find_sharp(image, all))
        };
        of(bars).or_else(|| (area != whole).then(elsewhere)?)
    };
    abreast::split_joined(image, area, bars, length);
}

/// 只留左端在框里的，从上到下、从左到右排。
fn keep_inside(bars: &mut Vec<HpBar>, here: (usize, usize, usize, usize)) {
    let inside = |v: i32, a: usize, b: usize| (a as i32..b as i32).contains(&v);
    bars.retain(|b| inside(b.x, here.0, here.2) && inside(b.y, here.1, here.3));
    bars.sort_by_key(|b| (b.y, b.x));
}

fn find_sharp(image: &Image, region: Rect) -> Vec<HpBar> {
    match image.seen {
        Some(seen) => seen.sharp.get(region, || find_sharp_new(image, region)),
        None => find_sharp_new(image, region),
    }
}

fn find_sharp_new(image: &Image, region: Rect) -> Vec<HpBar> {
    let clip = |v: i32, max: usize| v.clamp(0, max as i32) as usize;
    let (x0, y0) = (clip(region.x, image.width), clip(region.y, image.height));
    let x1 = clip(region.x.saturating_add(region.w), image.width);
    let y1 = clip(region.y.saturating_add(region.h), image.height);
    if x1 <= x0 || y1 <= y0 {
        return Vec::new();
    }
    let (here, whole) = ((x0, y0, x1, y1), (0, 0, image.width, image.height));
    let fine = is_fine(image, whole);
    let mut fills = find_fills(image, here, &FILL_RANGES, UNIFORM_DIFF, fine);
    // 只剩两行颜色的，亮的画面里门框、地面的边也像；太短的多半是花瓣、火星（2026-12-26 逐条看过）
    fills.retain(|f| !f.blurred || (f.w >= 4 * f.h && image.bgr(f.x + f.w / 2, f.y + 1)[2] < 150));
    join_faded(image, &mut fills);
    // 粗细先定好，接长以后就不会影响别的血条
    let thick = common_thickness(&fills);
    let lifted = lift_letters(image, &fills);
    let mut joined = Vec::new();
    if let Some(l) = &lifted {
        (fills, joined) = join_under_letters(&l.image(image), &l.touched, fills, x0);
    }
    if let Some(t) = thick {
        // 视频缩放后，同一画面里有的显示成 5 像素、有的 7 像素（2026-12-25 用户截图），
        // 压在干员血条上的会显得更粗（9 和 12）。
        // 够长的放宽些；短的容易是碎块，还是要对得准
        fills.retain(|f| {
            let (part, slack) = if f.w >= 4 * f.h {
                (0.35, 2.0)
            } else {
                (0.25, 1.3)
            };
            (f.h as f64 - t).abs() <= (part * t).max(slack)
        });
    }
    fills.retain(|f| !is_digit_stroke(image, f));
    let measured: Vec<(Fill, HpBar)> = fills
        .iter()
        .filter_map(|f| {
            let thick = thick.unwrap_or(f.h as f64);
            let thick = if f.blurred {
                thick.max(FINE_REAL)
            } else {
                thick
            };
            // 只有接长了的才看擦掉字的画面，别的一点不受影响
            let bar = match lifted.as_ref().filter(|_| joined.contains(f)) {
                Some(l) => measure(&l.image(image), f, thick, &fills, 0),
                None => measure(image, f, thick, &fills, 0),
            };
            Some((*f, bar?))
        })
        .collect();
    // 都量完了才去掉重复的：先去掉的话，留下的那条要是量不成，真血条就没了
    let kept = without_repeats(measured.iter().map(|m| m.0).collect());
    let mut bars: Vec<HpBar> = kept
        .iter()
        .filter_map(|f| measured.iter().find(|m| m.0 == *f).map(|m| m.1))
        .collect();
    // 框里没有普通血条就拿整张画面里的比粗细，不然红框线、绿草边也像
    let thick = thick
        .or_else(|| common_thickness(&find_fills(image, whole, &FILL_RANGES, UNIFORM_DIFF, fine)));
    let usual = operator_length(&bars);
    // 框里没有看清的，就参照整张截图里的
    let elsewhere = || {
        let whole = Rect {
            x: 0,
            y: 0,
            w: image.width as i32,
            h: image.height as i32,
        };
        if (x0, y0, x1, y1) == (0, 0, image.width, image.height) {
            return None;
        }
        let all = find_sharp(image, whole);
        operators::length_of(&all, operator_length(&all))
    };
    let operators = operators::find(image, here, thick, usual, &elsewhere, fine);
    bars.retain(|b| {
        !too_thick(b, &operators) && !in_enemy_icon(image, b) && !redder_than_hp(image, b)
    });
    bars.extend(operators);
    let thin: Vec<bool> = (0..bars.len()).map(|i| too_thin(&bars, i)).collect();
    let mut thin = thin.into_iter();
    bars.retain(|_| !thin.next().unwrap_or(false));
    if fine {
        bars.iter_mut().for_each(|b| mend_ends(image, b));
    }
    solid::add_missed(image, here, &mut bars);
    fakes::drop(image, &mut bars);
    bars.sort_by_key(|b| (b.y, b.x));
    bars.dedup_by_key(|b| (b.x, b.y, b.fill, b.kind)); // 同一段可能找到两次
    bars
}

/// 画面小、条只有 3～4 像素粗的：有的条上下两行都和背景混了，颜色纯的只剩两行。
///
/// 敌人和干员的条都得这么细才算：大画面里红框线、草边也只有 3 像素粗。
fn is_fine(image: &Image, region: (usize, usize, usize, usize)) -> bool {
    thickness(image, region).is_some_and(|t| t <= FINE_THICK)
}

/// 条大约多粗；一条看清的都没有就不知道。
fn thickness(image: &Image, region: (usize, usize, usize, usize)) -> Option<f64> {
    let fills = find_fills(image, region, &FILL_RANGES, UNIFORM_DIFF, false);
    let enemy = common_thickness(&fills);
    if enemy.is_some_and(|t| t > FINE_THICK) {
        return enemy;
    }
    operators::thickness(image, region).or(enemy)
}

/// 整块里正好有两行是满的，别的行只有零星几点（混色时深时浅）。返回那两行。
fn two_full_rows(mask: &[bool], w: usize, part: &Fill) -> Option<Fill> {
    if !(2..=4).contains(&part.h) {
        return None;
    }
    let full = |y: usize| {
        let row = &mask[y * w + part.x..y * w + part.x + part.w];
        10 * row.iter().filter(|m| **m).count() >= 8 * part.w
    };
    let rows: Vec<usize> = (part.y..part.y + part.h).filter(|y| full(*y)).collect();
    (rows.len() == 2 && rows[1] == rows[0] + 1).then(|| Fill {
        y: rows[0],
        h: 2,
        ..*part
    })
}

/// 颜色纯的只有两行、上下有一行是和背景混的，算上混的那行，粗 3 像素。
fn with_blurred_row(image: &Image, f: &Fill) -> Option<Fill> {
    if f.h != 2 || f.w < 2 * MIN_THICK || f.y < 2 || f.y + 4 > image.height {
        return None;
    }
    let row = |y: usize| -> [f64; 3] {
        [0, 1, 2].map(|c| {
            median(
                (f.x..f.x + f.w)
                    .map(|x| f64::from(image.bgr(x, y)[c]))
                    .collect(),
            )
        })
    };
    // 混的那行，颜色在条和外面之间：混进来多少，0 是外面、1 是条
    let mixed = |inside: usize, edge: usize, outside: usize| {
        let (a, b, c) = (row(inside), row(edge), row(outside));
        let (mut along, mut far) = (0.0, 0.0);
        for i in 0..3 {
            along += (b[i] - c[i]) * (a[i] - c[i]);
            far += (a[i] - c[i]).powi(2);
        }
        if far < 400.0 {
            return 0.0;
        }
        along / far
    };
    let above = mixed(f.y, f.y - 1, f.y - 2);
    let below = mixed(f.y + 1, f.y + 2, f.y + 3);
    let y = if above > below { f.y - 1 } else { f.y };
    // 粗细是补出来的，不能拿它定别的条该多粗
    (above.max(below) >= 0.2).then(|| {
        let (left, right) = blurred_ends(image, f);
        Fill {
            x: f.x - left,
            y,
            w: left + f.w + right,
            h: 3,
            stacked: true,
            blurred: true,
        }
    })
}

/// 画面小的时候，条的两头也混掉一两列，补上。放在最后做，不影响认不认得出。
fn mend_ends(image: &Image, bar: &mut HpBar) {
    // 3 像素粗的可能是补过的，再补一次也不会多：头已经到了，外面不像条
    if bar.fill < 4 * bar.thick {
        return;
    }
    let (left, right) = blurred_ends(
        image,
        &Fill {
            x: bar.x as usize,
            y: bar.y as usize + usize::from(bar.thick > 3),
            w: bar.fill as usize,
            h: 2,
            stacked: false,
            blurred: false,
        },
    );
    let (left, right) = (left as i32, right as i32);
    bar.x -= left;
    bar.fill += left + right;
    bar.total = (bar.total + left).max(bar.fill);
    if let Some(s) = &mut bar.skill {
        s.fill += left;
    }
}

/// 只剩两行颜色的条，中间有一两列颜色浅一点就断成两截：缝里颜色还是差不多的，接回去。
fn join_faded(image: &Image, fills: &mut Vec<Fill>) {
    const SEAM: usize = 4;
    let same = |a: [u8; 3], b: [u8; 3]| (0..3).all(|c| a[c].abs_diff(b[c]) <= 25);
    fills.sort_by_key(|f| f.x);
    let mut i = 0;
    while i < fills.len() {
        let a = fills[i];
        let end = a.x + a.w;
        let next = (0..fills.len()).find(|&j| {
            let b = &fills[j];
            let y = a.y.max(b.y) + 1;
            j != i
                && (a.blurred || b.blurred)
                && a.y.abs_diff(b.y) <= 1
                && b.x > a.x
                && b.x <= end + SEAM
                && b.x + b.w > end
                && (end.saturating_sub(2)..b.x + 2)
                    .all(|x| same(image.bgr(x, y), image.bgr(a.x + a.w / 2, y)))
        });
        let Some(j) = next else {
            i += 1;
            continue;
        };
        let b = fills[j];
        fills[i] = Fill {
            w: b.x + b.w - a.x,
            stacked: true,
            blurred: true,
            ..a
        };
        fills.remove(j);
        i = i.saturating_sub(usize::from(j < i));
    }
}

/// 压过的视频，颜色在两头也会混掉一两列：更像条里、不像外面的，也算条里。返回左右各补几列。
fn blurred_ends(image: &Image, f: &Fill) -> (usize, usize) {
    const REACH: usize = 3;
    let at = |x: usize| {
        [0, 1, 2]
            .map(|c| (f64::from(image.bgr(x, f.y)[c]) + f64::from(image.bgr(x, f.y + 1)[c])) / 2.0)
    };
    let apart = |a: [f64; 3], b: [f64; 3]| (0..3).map(|c| (a[c] - b[c]).powi(2)).sum::<f64>();
    let more = |inside: usize, outside: usize, next: &dyn Fn(usize) -> usize| {
        let (inside, outside) = (at(inside), at(outside));
        (1..=REACH)
            .take_while(|i| {
                let p = at(next(*i));
                // 条外面有一圈黑边，也不像外面，所以还要和条里差得不多
                (0..3).all(|c| (p[c] - inside[c]).abs() <= 40.0)
                    && apart(inside, outside) >= 400.0
                    && apart(p, inside) < apart(p, outside)
            })
            .count()
    };
    let end = f.x + f.w - 1;
    let left = if f.x > REACH + 1 {
        more(f.x + 2, f.x - REACH - 2, &|i| f.x - i)
    } else {
        0
    };
    let right = if end + REACH + 2 < image.width {
        more(end - 2, end + REACH + 2, &|i| end + i)
    } else {
        0
    };
    (left, right)
}

/// 按看清的小怪算，干员的整条该多长。
fn operator_length(bars: &[HpBar]) -> Option<usize> {
    let clear = |b: &&HpBar| b.kind == Kind::Enemy && b.sure && b.fill >= 2 * b.thick;
    let mut all: Vec<i32> = bars.iter().filter(clear).map(|b| b.total).collect();
    all.sort_unstable();
    let middle = all.get(all.len().saturating_sub(1) / 2)?;
    Some((f64::from(*middle) * operators::OPERATOR_LONGER).round() as usize)
}

/// 没看清、又比干员的条粗一大截的，是地图上的红框线（2026-12-26 用户截图：6 和 12）。
/// 紧挨着干员条的会连成一片显得粗，那种不算。
fn too_thick(bar: &HpBar, operators: &[HpBar]) -> bool {
    let mut proved: Vec<i32> = operators
        .iter()
        .filter(|o| o.skill.is_some_and(|s| s.fill >= o.thick))
        .map(|o| o.thick)
        .collect();
    proved.sort_unstable();
    let Some(usual) = proved.get(proved.len() / 2) else {
        return false;
    };
    let touches = |o: &HpBar| {
        let near = 2 * o.thick;
        bar.x < o.x + o.total
            && o.x < bar.x + bar.total
            && bar.y < o.y + o.thick + near
            && o.y < bar.y + bar.thick + near
    };
    !bar.sure && 2 * bar.thick > 3 * usual + 2 && !operators.iter().any(touches)
}

/// 只有别的条一半左右细的，是场地边框、细线这类。
///
/// 只能卡在一半：真血条之间也会差到 4 和 6 像素（2026-12-26 拿 276 张画面数过）。
/// 画面小、别的条不到 6 像素粗时永远不判：最细只认到 3 像素，够不上一半。
fn too_thin(bars: &[HpBar], at: usize) -> bool {
    let bar = &bars[at];
    if matches!(bar.kind, Kind::Skill { .. }) {
        return false;
    }
    let mut others: Vec<i32> = bars
        .iter()
        .enumerate()
        .filter(|(i, b)| *i != at && b.fill >= 4 * b.thick)
        .map(|(_, b)| b.thick)
        .collect();
    others.sort_unstable();
    let Some(usual) = others.get(others.len() / 2) else {
        return false;
    };
    20 * bar.thick <= 11 * usual
}

/// 是不是顶上「ENEMY」准星图标里的一小段横线。
///
/// 和它连着的橙色凑成一个左右对称、宽是高 1.5 倍左右的图案；血条旁边连着的特效不会这样
/// （2026-12-26 数过：图标的对称程度 0.77 以上，形状差不多的特效不到 0.4）。
fn in_enemy_icon(image: &Image, bar: &HpBar) -> bool {
    let (x, y) = (bar.x.max(0) as usize, bar.y.max(0) as usize);
    let (w, h) = (bar.fill.max(1) as usize, bar.thick.max(1) as usize);
    let orange = |x: usize, y: usize| {
        let [h, s, v] = to_hsv(image.bgr(x, y));
        (h <= 16 || h >= 175) && s >= 130 && v >= 70
    };
    // 图标宽约是画面宽的 1/29，往外看到 1/16 就够，免得把一大片特效都走一遍
    let reach = image.width / 16;
    let (x0, y0) = (x.saturating_sub(reach), y.saturating_sub(reach));
    let x1 = (x + w + reach).min(image.width);
    let y1 = (y + h + reach).min(image.height);
    let (across, down) = (x1 - x0, y1 - y0);
    let mut seen = vec![false; across * down];
    let mut queue: Vec<(usize, usize)> = (y..(y + h).min(y1))
        .flat_map(|y| (x..(x + w).min(x1)).map(move |x| (x, y)))
        .filter(|&(x, y)| orange(x, y))
        .collect();
    for &(x, y) in &queue {
        seen[(y - y0) * across + x - x0] = true;
    }
    let (mut left, mut right, mut top, mut bottom) = (x1, x0, y1, y0);
    while let Some((x, y)) = queue.pop() {
        (left, right) = (left.min(x), right.max(x));
        (top, bottom) = (top.min(y), bottom.max(y));
        for ny in y.saturating_sub(1).max(y0)..(y + 2).min(y1) {
            for nx in x.saturating_sub(1).max(x0)..(x + 2).min(x1) {
                let at = (ny - y0) * across + nx - x0;
                if !seen[at] && orange(nx, ny) {
                    seen[at] = true;
                    queue.push((nx, ny));
                }
            }
        }
    }
    if right < left || bottom < top {
        return false;
    }
    let (wide, high) = (right - left + 1, bottom - top + 1);
    if high < 6 * h || 4 * w > wide || 10 * wide < 14 * high || 10 * wide > 17 * high {
        return false;
    }
    let (mut same, mut any) = (0, 0);
    for y in top..=bottom {
        for x in left..=right {
            let on = |x: usize| seen[(y - y0) * across + x - x0];
            let (a, b) = (on(x), on(left + right - x));
            same += usize::from(a && b);
            any += usize::from(a || b);
        }
    }
    20 * same >= 13 * any
}

/// 压过的视频里，蓝条右头几列会发白，少量了：还偏蓝的补回去（2026-12-27 用户截图：51% 读成 49%）。
///
/// 真的刚掉的血是灰白的，三种颜色差不多，碰到就一列都不补。
fn mend_pale_heads(image: &Image, bars: &mut [HpBar]) {
    for b in bars.iter_mut().filter(|b| b.kind == Kind::Operator) {
        let rows = b.y + b.thick / 3..b.y + b.thick - b.thick / 3;
        let end = b.x + b.fill;
        let most = (b.thick + 1) / 2;
        let inside = 1.max(b.fill / 3)..b.fill - 1;
        if b.x < 0 || rows.start < 0 || rows.is_empty() || inside.is_empty() {
            continue;
        }
        if rows.end > image.height as i32 || end + most + 1 >= image.width as i32 {
            continue;
        }
        let color = |x: i32| {
            [0, 1, 2].map(|k| {
                let of = |y: i32| f64::from(image.bgr(x as usize, y as usize)[k]);
                median(rows.clone().map(of).collect())
            })
        };
        let light = |p: [f64; 3]| p.iter().sum::<f64>();
        let own = median(inside.map(|i| light(color(b.x + i))).collect());
        let share = |p: [f64; 3]| p[2] / p[0].max(1.0);
        let bright = |x: &i32| light(color(*x)) >= 0.8 * own;
        let more = (end..=end + most).take_while(bright).count() as i32;
        // 一直亮下去的是地面；灰白的是刚掉的血
        let blue = (end..end + more).all(|x| share(color(x)) < 0.76);
        // 只差一列是正常的边，不动
        if (2..=most).contains(&more) && blue && b.fill + more <= b.total {
            b.fill += more;
        }
    }
}

/// 条的两头外面那一列各混了多少条的颜色，加起来有几列宽。看不清的头算 0。
///
/// 条常常不是正好压在整列上：左边多出大半列淡的，数整列就少了一列
/// （2026-12-28 录像：满血的 125 数成 124）。
pub fn half_columns(image: &Image, bar: &HpBar) -> f64 {
    let part = |edge: i32, out: i32| -> Option<f64> {
        let [inside, mixed, outside] = [-2, 0, 1].map(|d| column_color(image, bar, edge + out * d));
        let (inside, mixed, outside) = (inside?, mixed?, outside?);
        let whole: f64 = (0..3).map(|k| (inside[k] - outside[k]).powi(2)).sum();
        // 里外差不多亮，看不出混了多少
        if whole < 30.0 * 30.0 {
            return None;
        }
        let along = (0..3).map(|k| (inside[k] - outside[k]) * (mixed[k] - outside[k]));
        Some((along.sum::<f64>() / whole).clamp(0.0, 1.0))
    };
    let left = part(bar.x - 1, -1).unwrap_or(0.0);
    left + part(bar.x + bar.fill, 1).unwrap_or(0.0)
}

/// 条的中间几行在第 `x` 列的颜色；出了画面就没有。
fn column_color(image: &Image, bar: &HpBar, x: i32) -> Option<[f64; 3]> {
    let rows = bar.y + bar.thick / 3..bar.y + bar.thick - bar.thick / 3;
    let inside = rows.start >= 0 && rows.end <= image.height as i32 && !rows.is_empty();
    if !inside || x < 0 || x >= image.width as i32 {
        return None;
    }
    Some([0, 1, 2].map(|k| {
        let of = |y: i32| f64::from(image.bgr(x as usize, y as usize)[k]);
        median(rows.clone().map(of).collect())
    }))
}

/// 从 `from` 到 `to` 都还是蓝的：和条中间比，亮度有 `light`，红的不到蓝的 `red`。
fn still_blue(image: &Image, bar: &HpBar, (from, to): (i32, i32), light: f64, red: f64) -> bool {
    let sum = |c: [f64; 3]| c.iter().sum::<f64>();
    let Some(own) = column_color(image, bar, bar.x + bar.fill / 2).map(sum) else {
        return false;
    };
    let blue = |c: [f64; 3]| sum(c) >= light * own && c[2] < red * c[0];
    (from..to).all(|x| column_color(image, bar, x).is_some_and(blue))
}

/// 蓝条右头和右边另一条（左头在 `next`）之间只隔着一道浅浅的缝，还是蓝的：中间没有空槽。
pub fn touches(image: &Image, bar: &HpBar, next: i32) -> bool {
    still_blue(image, bar, (bar.x + bar.fill, next), 0.72, 0.62)
}

/// 条的右头糊了，少算了几列：后面还是条的颜色，只是淡了。空槽要暗得多，刚掉的血是灰白的。
///
/// 蓝条要后面两列都是（2026-12-27 录像：满的 135 量成 132）；技能条一列就算。
pub fn fades_out(image: &Image, bar: &HpBar) -> bool {
    let end = bar.x + bar.fill;
    if bar.kind == Kind::Operator {
        return still_blue(image, bar, (end, end + 2), 0.85, 0.72);
    }
    let colors = column_color(image, bar, end - 5).zip(column_color(image, bar, end));
    let most = |p: [f64; 3]| p.iter().copied().fold(1.0, f64::max);
    colors
        .filter(|_| bar.fill >= 8)
        .is_some_and(|(body, head)| {
            let same = |k: usize| (body[k] / most(body) - head[k] / most(head)).abs() <= 0.2;
            most(head) >= 0.55 * most(body) && (0..3).all(same)
        })
}

/// 整条的最右边是不是空槽：比再往右的地面暗一截。
pub fn ends_empty(image: &Image, bar: &HpBar) -> bool {
    let (Ok(end), Ok(y)) = (usize::try_from(bar.x + bar.total), usize::try_from(bar.y)) else {
        return false;
    };
    let h = bar.thick.max(1) as usize;
    let rows = y + h / 3..(y + h - h / 3).min(image.height);
    if end < 1 || end + 3 >= image.width || rows.is_empty() {
        return false;
    }
    let log = |x: usize| (image.column_mean(x, rows.clone()) + 3.0).ln();
    log(end - 1) - (log(end + 1) + log(end + 2)) / 2.0 < -0.25
}

/// 血的右头后面是不是一下子暗下来：那里没有数字、特效盖着。
pub fn darker_after(image: &Image, bar: &HpBar) -> bool {
    let y = bar.y + bar.thick / 2;
    let light = |x: i32| {
        let (x, y) = (usize::try_from(x).ok()?, usize::try_from(y).ok()?);
        (x < image.width && y < image.height).then(|| image.column_mean(x, y..y + 1) + 3.0)
    };
    let end = bar.x + bar.fill;
    let both = light(end + 2).zip(light(end - 3));
    both.is_some_and(|(after, body)| after < 0.75 * body)
}

/// 整条可能估短了一两列，右边紧挨着的还是空槽：再往右看，干员的头后面真有两列以上一样暗的才算
/// （2026-12-27 用户截图：后面三列空槽，写成了满的）。
pub fn slot_beyond(image: &Image, bar: &HpBar) -> bool {
    let (Ok(end), Ok(y)) = (usize::try_from(bar.x + bar.total), usize::try_from(bar.y)) else {
        return false;
    };
    let h = bar.thick.max(1) as usize;
    let rows = y + h / 3..(y + h - h / 3).min(image.height);
    if rows.is_empty() {
        return false;
    }
    let log = |x: usize| (image.column_mean(x, rows.clone()) + 3.0).ln();
    let from = (bar.x + bar.fill).max(0) as usize;
    if bar.kind != Kind::Operator || end + 6 >= image.width || from + 1 >= end {
        return false;
    }
    let body = log(from.saturating_sub(3));
    let slot = (from + 1..=end).map(log).fold(f64::MIN, f64::max);
    let ground = (log(end + 4) + log(end + 5)) / 2.0;
    slot - body < -0.7 && slot - ground < -0.25
}

/// 橙红段还没有自己的粗细宽、上下又连着红的：是伤害数字的一笔，不是只剩一点血。
fn is_digit_stroke(image: &Image, f: &Fill) -> bool {
    if f.w >= f.h {
        return false;
    }
    let red = |x: usize, y: usize| {
        let [h, s, v] = to_hsv(image.bgr(x, y));
        (h <= 12 || h >= 172) && s >= 120 && v >= 70
    };
    let row = |y: usize| {
        let xs = f.x.saturating_sub(4)..(f.x + f.w + 4).min(image.width);
        y < image.height && xs.filter(|x| red(*x, y)).count() >= 2
    };
    let above = (2..=4).all(|d| f.y >= d && row(f.y - d));
    let below = (2..=4).all(|d| row(f.y + f.h - 1 + d));
    above || below
}

/// 人标的这一段是哪种条；是干员的血就连下面的技能条一起读。
pub fn kind_of(image: &Image, fill: Rect) -> (Kind, Option<Skill>) {
    let y = (fill.y + fill.h / 2).clamp(0, image.height as i32 - 1) as usize;
    let xs = fill.x.max(0)..(fill.x + fill.w).min(image.width as i32);
    let mut votes: Vec<(Kind, usize)> = Vec::new();
    for kind in xs
        .clone()
        .filter_map(|x| operators::kind_at(to_hsv(image.bgr(x as usize, y))))
    {
        match votes.iter_mut().find(|v| v.0 == kind) {
            Some(v) => v.1 += 1,
            None => votes.push((kind, 1)),
        }
    }
    if let Some((kind, _)) = votes.iter().find(|v| 2 * v.1 > xs.len()) {
        let skill = (*kind == Kind::Operator).then(|| operators::skill_under(image, fill));
        return (*kind, skill.flatten());
    }
    let colored = xs
        .map(|x| to_hsv(image.bgr(x as usize, y)))
        .filter(|p| (p[0] <= 18 || p[0] >= 170) && p[1] >= 90 && p[2] >= 75);
    let (red, all) = colored.fold((0, 0), |(red, all), p| {
        (red + i32::from(is_red(p[0])), all + 1)
    });
    let kind = if 2 * red > all {
        Kind::Boss
    } else {
        Kind::Enemy
    };
    (kind, None)
}

/// 比敌人血条的橙色偏红：红门的框、变红的干员卡片。
///
/// 2026-12-26 量了 580 张画面里认成敌人的 1312 条：真的色相都在 5.6 以上（暂停画面里 5.8 以上），
/// 比这更红的 28 条逐条看过，全是假的。
fn redder_than_hp(image: &Image, bar: &HpBar) -> bool {
    let (x, y, h) = (bar.x as usize, bar.y as usize, bar.thick as usize);
    let rows = y + h / 4..(y + h / 4 + 1).max(y + h - h / 4);
    // 两头糊的一列不要；太短的全要
    let ends = if bar.fill >= 3 { 1 } else { 0 };
    let cols = x + ends..x + bar.fill as usize - ends;
    let middle = |c: usize| {
        let all = rows.clone().flat_map(|y| cols.clone().map(move |x| (x, y)));
        median(all.map(|(x, y)| f64::from(image.bgr(x, y)[c])).collect())
    };
    let [b, g, r] = [0, 1, 2].map(middle);
    let hue = 30.0 * (g - b) / (r - g.min(b)).max(1.0);
    hue < if r >= 140.0 { 5.5 } else { 5.75 }
}

/// 橙色的色相从 4 起，深红的在 176～3。
fn is_red(hue: u8) -> bool {
    !(4..170).contains(&hue)
}

/// 人点了一下橙红段，从那里往四周找它的边。人已经说了这是血条，所以颜色和粗细都放宽。
///
/// `thick` 是这个画面里血条一般多粗，叠在一起时靠它分开。点的不是橙红色就返回 `None`。
pub fn fill_at(image: &Image, x: i32, y: i32, thick: Option<i32>) -> Option<Rect> {
    let fill = from_middle(image, fill_near(image, (x, y), 2, thick)?, thick);
    let seed = to_hsv(image.bgr(
        (fill.x + fill.w / 2) as usize,
        (fill.y + fill.h / 2) as usize,
    ));
    let longer = if operators::kind_at(seed).is_some() {
        OPERATOR_LONGER
    } else if is_red(seed[0]) {
        BOSS_LONGER
    } else {
        1.0
    };
    // 长得不像血条，多半是点到了别的；深红的有的横贯半个屏幕，不限
    let long = MAX_RATIO * longer * f64::from(thick.unwrap_or(fill.h).max(fill.h));
    (is_red(seed[0]) || f64::from(fill.w) <= long).then(|| steady_ends(image, fill))
}

/// 从找到的这条的正中间再找一遍，点在哪里结果就都一样。
///
/// 找出来的不是同一条（中间压着数字、别的条）、或者更细了，就照原来的：太细会漏掉下面的技能条。
fn from_middle(image: &Image, fill: Rect, thick: Option<i32>) -> Rect {
    const NEAR: i32 = 3;
    let middle = (fill.x + fill.w / 2, fill.y + fill.h / 2);
    let same = |f: &Rect| {
        let ends = (f.x - fill.x).abs() <= NEAR && (f.x + f.w - fill.x - fill.w).abs() <= NEAR;
        ends && (f.y - fill.y).abs() <= 2 && (0..=2).contains(&(f.h - fill.h))
    };
    fill_near(image, middle, 0, thick)
        .filter(same)
        .unwrap_or(fill)
}

/// 两头重新量：拿整条中间的颜色当标准，边上每一列看它更像条还是更像外面。
///
/// `fill_near` 拿点的那个像素当标准，边上糊掉的一列有时算有时不算，
/// 同一条点左边和点中间会差一个像素（2026-12-27 用户反馈）。
/// 太短的、中间颜色不一致的（几条叠着、很花的）说不准，照原来的。
fn steady_ends(image: &Image, fill: Rect) -> Rect {
    const SAME: f64 = 45.0;
    const MOVE: i32 = 3; // 最多挪这么多列，再多就不是边糊了
    const BLUR: i32 = 3; // 离边这么远才是外面真正的颜色
    const NEARER: f64 = 0.55; // 对半分会偏外一个像素（拿 851 条试出来的）
    if fill.w < 12 {
        return fill;
    }
    let width = image.width as i32;
    let rows =
        (fill.y + fill.h / 4).max(0)..(fill.y + fill.h - fill.h / 4).min(image.height as i32);
    let column = |x: i32| -> Option<[f64; 3]> {
        if !(0..width).contains(&x) || rows.is_empty() {
            return None;
        }
        let mut sum = [0.0; 3];
        for y in rows.clone() {
            let p = image.bgr(x as usize, y as usize);
            (0..3).for_each(|c| sum[c] += f64::from(p[c]));
        }
        Some(sum.map(|v| v / rows.len() as f64))
    };
    let away = |a: [f64; 3], b: [f64; 3]| {
        let gap = |c: usize| (a[c] - b[c]).abs();
        gap(0).max(gap(1)).max(gap(2))
    };
    let inner: Vec<[f64; 3]> = (fill.x + fill.w / 4..fill.x + fill.w - fill.w / 4)
        .filter_map(column)
        .collect();
    let middle = |c: usize| {
        let mut all: Vec<f64> = inner.iter().map(|p| p[c]).collect();
        all.sort_unstable_by(f64::total_cmp);
        all[all.len() / 2]
    };
    let bar = [middle(0), middle(1), middle(2)];
    let alike = inner.iter().filter(|p| away(**p, bar) <= SAME).count();
    if 5 * alike < 4 * inner.len() {
        return fill;
    }
    // 从 `end` 附近往 `step` 那边找最后一列更像条的
    let settle = |end: i32, step: i32| -> Option<i32> {
        let solid = (0..=MOVE)
            .map(|d| end + step * (MOVE - d))
            .chain((1..=MOVE).map(|d| end - step * d))
            .find(|x| column(*x).is_some_and(|p| away(p, bar) <= SAME))?;
        let ground = column(solid + step * (BLUR + 1))?;
        if away(ground, bar) <= SAME {
            return None; // 外面也是差不多的颜色，分不出来
        }
        let inside = |x: &i32| column(*x).is_some_and(|p| away(p, bar) < NEARER * away(p, ground));
        let last = (-MOVE..=BLUR)
            .rev()
            .map(|d| solid + step * d)
            .find(inside)?;
        ((last - end).abs() <= MOVE).then_some(last)
    };
    let (left, right) = (fill.x, fill.x + fill.w - 1);
    let left = settle(left, -1).unwrap_or(left);
    let right = settle(right, 1).unwrap_or(right);
    Rect {
        x: left,
        w: right + 1 - left,
        ..fill
    }
}

/// 同 `fill_at`，多长都行；点偏 `near` 个像素以内也认。
fn fill_near(image: &Image, (x, y): (i32, i32), near: i32, thick: Option<i32>) -> Option<Rect> {
    const COLOR_DIFF: u8 = 45;
    const ALIGN: i32 = 3;
    let (width, height) = (image.width as i32, image.height as i32);
    let color = |x: i32, y: i32| {
        let inside = (0..width).contains(&x) && (0..height).contains(&y);
        let p = inside.then(|| image.bgr(x as usize, y as usize))?;
        let [h, s, v] = to_hsv(p);
        let enemy = (h <= 18 || h >= 174) && s >= 90 && v >= 75;
        (enemy || operators::kind_at([h, s, v]).is_some()).then_some(p)
    };
    let (x, y) = (-near..=near)
        .flat_map(|dy| (-near..=near).map(move |dx| (dx, dy)))
        .filter(|(dx, dy)| color(x + dx, y + dy).is_some())
        .min_by_key(|(dx, dy)| dx * dx + dy * dy)
        .map(|(dx, dy)| (x + dx, y + dy))?;
    let limit = thick.map_or(MAX_THICK as i32, |t| (t * 7 / 5).max(t + 2));
    // 点在边上时颜色发暗，量出来会短一截：能看出上下边就先挪到正中间
    let (mut top, mut bottom) = (y, y);
    while bottom - top < limit && color(x, top - 1).is_some() {
        top -= 1;
    }
    while bottom - top < limit && color(x, bottom + 1).is_some() {
        bottom += 1;
    }
    let y = if bottom - top < limit {
        i32::midpoint(top, bottom)
    } else {
        y
    };
    let seed = color(x, y)?;
    let same = |x: i32, y: i32| {
        color(x, y).is_some_and(|p| (0..3).all(|c| p[c].abs_diff(seed[c]) <= COLOR_DIFF))
    };
    // 往一边走到头，中间断一两个像素不算断
    let walk = |y: i32, step: i32| {
        let (mut end, mut at) = (x, x);
        while (at - end).abs() <= 2 {
            at += step;
            if same(at, y) {
                end = at;
            }
        }
        end
    };
    (top, bottom) = (y, y);
    while same(x, top - 1) {
        top -= 1;
    }
    while same(x, bottom + 1) {
        bottom += 1;
    }
    // 只有一条时从正中间量最准；连着别的血条时只能信人点的那一行
    let y = if bottom - top < limit {
        i32::midpoint(top, bottom)
    } else {
        y
    };
    let (left, right) = (walk(y, -1), walk(y, 1));
    let alike = |row: i32| {
        same(x, row)
            && (walk(row, -1) - left).abs() <= ALIGN
            && (walk(row, 1) - right).abs() <= ALIGN
    };
    (top, bottom) = (y, y);
    while bottom - top < limit && alike(top - 1) {
        top -= 1;
    }
    while bottom - top < limit && alike(bottom + 1) {
        bottom += 1;
    }
    // 被别的血条压着的只露出几行，往还是橙色的那边补到该有的粗细
    while bottom - top + 1 < thick.unwrap_or(0) {
        if same(x, top - 1) {
            top -= 1;
        } else if same(x, bottom + 1) {
            bottom += 1;
        } else {
            break;
        }
    }
    // 干员的条画面放大后上下是渐变的，按颜色相近量会太细，改成数同一种颜色有几行
    if let Some(kind) = operators::kind_at(to_hsv(seed)) {
        let kind_is = |row| color(x, row).and_then(|p| operators::kind_at(to_hsv(p))) == Some(kind);
        let (mut up, mut down) = (y, y);
        while down - up < limit && kind_is(up - 1) {
            up -= 1;
        }
        while down - up < limit && kind_is(down + 1) {
            down += 1;
        }
        if down - up < limit && down - up > bottom - top {
            (top, bottom) = (up, down);
        }
    }
    let (w, h) = (right - left + 1, bottom - top + 1);
    (w >= 2).then_some(Rect {
        x: left,
        y: top,
        w,
        h,
    })
}

/// 人按住从 `from` 拖到第 `to_x` 列，画出来的橙红段。左右照人拖的。
///
/// 上下只看按下的那一行：从按下的地方往拖的方向，碰到的第一处橙色在哪几行就是哪几行，
/// 定了就不再变。鼠标上下歪了不管，不然框会跟着跳（2026-12-26 用户反馈）。
pub fn fill_from_drag(
    image: &Image,
    from: (f64, f64),
    to_x: f64,
    thick: Option<i32>,
    guess: i32,
) -> Rect {
    let (start, end, y) = (from.0.round() as i32, to_x.round() as i32, from.1 as i32);
    let step = if end < start { -1 } else { 1 };
    let found = (0..=(end - start).abs())
        .step_by(2)
        .find_map(|d| fill_at(image, start + step * d, y, thick));
    let h = thick.or(found.map(|f| f.h)).unwrap_or(guess);
    Rect {
        x: start.min(end),
        // 后面碰到的可能是别的条，没盖住按下的那一行就不跟它
        y: found
            .filter(|f| (f.y..f.y + f.h).contains(&y))
            .map_or(y - h / 2, |f| f.y),
        w: (end - start).abs().max(1),
        h,
    }
}

/// 人在第 `y` 行按下、拉过 `left` 到 `right`，拉的是哪条有颜色的段。
///
/// 按下的那一行有条就只认它：血和技能条上下挨着，不能跳到另一条上（2026-12-26 用户反馈）。
/// 没按在条上才找 `reach` 行以内最近的，又短又薄的是画面里的碎点，不算。
fn pulled_fill(
    image: &Image,
    (left, right): (i32, i32),
    y: i32,
    h: i32,
    thick: Option<i32>,
    reach: i32,
) -> Option<Rect> {
    const EDGE: i32 = 2; // 条最上最下的一两行会糊，按在上面时往里看这么多行
    let whole = |f: &Rect| 5 * f.h >= 3 * h;
    let sliver = |f: &Rect| 5 * f.h < 2 * h; // 只有条边上糊掉的一两行这么薄
    let same_left = |f: &Rect, g: &Rect| (f.x - g.x).abs() <= 2;
    // 剩下的血总在左头
    let on_row = |y: i32| {
        let xs = left..right.min(left + 2 * h.max(4));
        let ok = |f: &Rect| f.x < right && f.x + f.w > left && (whole(f) || f.w >= 2 * h);
        let found: Vec<Rect> = xs
            .filter_map(|x| fill_near(image, (x, y), 0, thick).filter(ok))
            .collect();
        let first = *found.first()?;
        // 左头糊掉的一两列颜色不一样，会单独成一小截，紧接着的才是条
        let end = first.x + first.w;
        let next = found.iter().find(|f| f.x + f.w > end);
        let one = next
            .filter(|f| first.w < h && f.x <= end + 1 && f.w >= 2 * h)
            .unwrap_or(&first);
        // 拿糊掉的那一列当标准会半路断开（79% 读成 39%），同一个左头的里面走得最远的才对
        found
            .iter()
            .filter(|f| same_left(f, one))
            .min_by_key(|f| -f.w) // 一样长的用头一个
            .copied()
    };
    let far = reach.max(EDGE);
    let rows = (0..=far).flat_map(|d| [y - d, y + d]);
    let all: Vec<Rect> = rows.filter_map(on_row).collect();
    let away = |f: &Rect| (f.y - y).max(y - (f.y + f.h - 1)).max(0);
    let here = |f: &&Rect| away(f) == 0;
    let near = all.iter().filter(|f| away(f) <= reach);
    let f = all
        .iter()
        .filter(here)
        .find(|f| whole(f))
        .or_else(|| all.iter().filter(here).find(|f| !sliver(f)))
        .or_else(|| near.min_by_key(|f| (sliver(f), away(f), !whole(f))))
        .or_else(|| all.iter().find(here))?;
    // 上下边的颜色也是糊的，到正中间那一行再量一遍
    let middle = on_row(f.y + f.h / 2).filter(|g| same_left(f, g) && g.w > f.w);
    Some(middle.unwrap_or(*f))
}

/// 人从条的左端拉到右端，整条就是这么长。返回有颜色的那段、整条多长、颜色找没找到。
///
/// 手偏了 `reach` 个像素以内，上下和两头都吸到真的边上。
/// 什么颜色的条都行：找不到颜色时先当成满的，由人去拖中间那根线。
pub fn pull_bar(
    image: &Image,
    from: (f64, f64),
    to_x: f64,
    thick: Option<i32>,
    guess: i32,
    reach: i32,
) -> (Rect, i32, bool) {
    const NEAR: i32 = 4; // 手拉的左端和真的差这么多以内，用真的
    let whole = fill_from_drag(image, from, to_x, thick, guess);
    let (left, right) = (whole.x, whole.x + whole.w);
    let y = from.1 as i32;
    let Some(f) = pulled_fill(image, (left, right), y, whole.h, thick, reach) else {
        return (whole, whole.w, false);
    };
    let x = if (f.x - left).abs() <= NEAR.max(reach) {
        f.x
    } else {
        left
    };
    let end = f.x + f.w;
    let right = slot_end(image, f, right, reach)
        .or((end.abs_diff(right) <= reach as u32).then_some(end))
        .unwrap_or(right)
        .max(x + 1);
    let w = (end.min(right) - x).max(1);
    let fill = Rect { x, w, ..f };
    (fill, right - x, true)
}

/// 从血的右头顺着空槽往右量，返回整条多长；看不出来就是 `None`，不猜。
///
/// Boss 的条有长有短，不能按别的条算（2026-12-27 用户要求）。空槽是半透明的黑，
/// 紧贴着上下边比，里面总比外面暗同样的比例；出了槽就一样亮。找最说得通的断点。
pub fn long_total(image: &Image, fill: Rect) -> Option<i32> {
    const DARKEST: f64 = -1.6; // 槽最多、最少比外面暗这么多（取对数）
    const LIGHTEST: f64 = -0.2;
    const FLAT: f64 = 0.06; // 差这么少是一样亮
    const SEEN: f64 = 50.0; // 地面至少这么亮，才看得出有没有槽
    let (x0, y, h) = (fill.x + fill.w, fill.y, fill.h);
    let (width, height) = (image.width as i32, image.height as i32);
    // 顶上横贯屏幕的那种左右对称：血的两头离屏幕两边一样远，就是满的（2026-12-27 用户截图）
    if 4 * fill.w >= width && (fill.x + x0 - width).abs() <= 4 {
        return Some(fill.w);
    }
    if h < 5 || y < 3 || y + h + 3 > height {
        return None;
    }
    let bright = |x: i32, rows: std::ops::Range<i32>| {
        let rows = rows.start as usize..rows.end as usize;
        (image.column_mean(x as usize, rows) + 3.0).ln()
    };
    // 每一列上边、下边各暗多少；紧挨着边的一行是糊的，不看
    let steps: Vec<[f64; 2]> = (x0..width)
        .map(|x| {
            [
                bright(x, y + 1..y + 3) - bright(x, y - 3..y - 1),
                bright(x, y + h - 3..y + h - 1) - bright(x, y + h + 1..y + h + 3),
            ]
        })
        .collect();
    // 血的右头糊掉的两列不看
    let start = 2;
    let first: Vec<f64> = steps
        .iter()
        .skip(start)
        .take(12)
        .flatten()
        .copied()
        .collect();
    if first.len() < 24 {
        return None;
    }
    let dark = median(first);
    if dark.abs() < FLAT {
        // 右边和上下一样亮，没有空槽：是满的。地面本来就黑的看不出来
        let ground = |x: i32| bright(x, y - 3..y - 1).min(bright(x, y + h + 1..y + h + 3));
        let mut near: Vec<f64> = (x0 + 2..x0 + 14).map(ground).collect();
        near.sort_unstable_by(f64::total_cmp);
        return (near[2] > SEEN.ln()).then_some(fill.w);
    }
    if !(DARKEST..=LIGHTEST).contains(&dark) {
        return None;
    }
    // 这一列像槽里就加分，像外面就扣分；一列说了不算太多
    let score = |s: &[f64; 2]| -> f64 {
        let one = |d: f64| ((d.abs() - (d - dark).abs()) / dark.abs()).clamp(-1.0, 1.0);
        one(s[0]) + one(s[1])
    };
    let (mut sum, mut best, mut all) = (0.0, (0.0, start), Vec::new());
    for (i, s) in steps.iter().enumerate().skip(start) {
        sum += score(s);
        all.push((sum, i + 1));
        if sum > best.0 {
            best = (sum, i + 1);
        }
        if best.0 - sum > 60.0 {
            break; // 早就出了槽
        }
    }
    let end = best.1;
    // 别的断点也差不多说得通的，就是分不清
    let rival = |(sum, i): &(f64, usize)| i.abs_diff(end) > 4 && best.0 - sum < 6.0;
    if end < start + 3 || end + 6 > steps.len() || all.iter().any(rival) {
        return None;
    }
    // 里面亮起来最多、外面又没变的那一列才是边
    let level = |i: usize| steps[i][0] + steps[i][1];
    let edge = (end.saturating_sub(2).max(start + 1)..=end + 2).max_by(|a, b| {
        let step = |i: usize| level(i) - level(i - 1);
        step(*a).total_cmp(&step(*b))
    })?;
    Some(fill.w + edge as i32)
}

/// 空槽的右端：在第 `at` 列左右 `reach` 列里，找左边是暗的槽、右边亮起来最多的那一列。
fn slot_end(image: &Image, fill: Rect, at: i32, reach: i32) -> Option<i32> {
    const STEP: f64 = 0.2; // 右边至少亮这么多（取对数）
    const LOOK: usize = 3; // 两边各看几列
    let f = Fill {
        x: usize::try_from(fill.x).ok()?,
        y: usize::try_from(fill.y).ok()?,
        w: fill.w as usize,
        h: fill.h as usize,
        stacked: false,
        blurred: false,
    };
    // 干员的血下面紧挨着技能条，要越过它才是地面
    let operator = kind_of(image, fill).0 == Kind::Operator;
    let last = image.width.min((at + reach) as usize + LOOK);
    let level = level_against_ground(image, &f, last, if operator { f.h } else { 0 });
    let mean = |part: &[f64]| part.iter().sum::<f64>() / part.len() as f64;
    let first = (at - reach - fill.x).max(fill.w + 1) as usize;
    let ends = first..=(at + reach - fill.x).max(0) as usize;
    let steps = ends.filter_map(|end| {
        let left = mean(level.get(end.saturating_sub(LOOK).max(f.w)..end)?);
        let right = mean(level.get(end..end + LOOK)?);
        (left <= MIN_DARK && right - left >= STEP).then_some((end, right - left))
    });
    let best = steps.max_by(|a, b| a.1.total_cmp(&b.1))?;
    Some(fill.x + best.0 as i32)
}

/// 和 OpenCV 的 8 位 BGR→HSV 一样的整数算法，上面的门槛是按它量的。
fn to_hsv([b, g, r]: [u8; 3]) -> [u8; 3] {
    let (b, g, r) = (i32::from(b), i32::from(g), i32::from(r));
    let v = b.max(g).max(r);
    let diff = v - b.min(g).min(r);
    if diff == 0 {
        return [0, 0, v as u8];
    }
    let ratio =
        |top: i32, bottom: i32| (f64::from(top << 12) / f64::from(bottom)).round_ties_even() as i32;
    let s = (diff * ratio(255, v) + (1 << 11)) >> 12;
    let raw = if v == r {
        g - b
    } else if v == g {
        b - r + 2 * diff
    } else {
        r - g + 4 * diff
    };
    let h = (raw * ratio(180, 6 * diff) + (1 << 11)) >> 12;
    [
        (if h < 0 { h + 180 } else { h }) as u8,
        s.min(255) as u8,
        v as u8,
    ]
}

/// 擦掉「PAUSE」以后的画面，和哪些像素改过。
struct Lifted {
    data: Vec<u8>,
    touched: Vec<bool>,
}

impl Lifted {
    fn image(&self, from: &Image) -> Image<'_> {
        Image::new(&self.data, from.width, from.height, 3)
    }
}

/// 暂停后画面暗了一半，不会比 128 亮，所以这么亮、颜色又这么淡的就是「PAUSE」的字。
fn is_letter(p: [u8; 3]) -> bool {
    let (low, high) = (p[0].min(p[1]).min(p[2]), p[0].max(p[1]).max(p[2]));
    low >= 130 && high <= 205 && high - low <= 65
}

/// 字底下本来是什么颜色。
fn unletter(p: [u8; 3]) -> [u8; 3] {
    p.map(|v| ((f64::from(v) - LETTER_ADD) / LETTER_KEEP).clamp(0.0, 255.0) as u8)
}

/// 暂停画面里把「PAUSE」几个字擦掉，露出底下的颜色。没有哪条血条挨着字就不用擦。
fn lift_letters(image: &Image, fills: &[Fill]) -> Option<Lifted> {
    let (w, h) = (image.width, image.height);
    let beside_letter = |f: &&Fill| {
        let y = f.y + f.h / 2;
        let paused = image.bgr(f.x + f.w / 2, y).iter().max() < Some(&FILL_RANGES[0].0[2]);
        let near = f.h / 2 + 1;
        let mut ends = (f.x.saturating_sub(near)..f.x).chain(f.x + f.w..(f.x + f.w + near).min(w));
        paused && ends.any(|x| is_letter(image.bgr(x, y)))
    };
    let thick = fills.iter().filter(beside_letter).map(|f| f.h).max()?;
    let letter: Vec<bool> = seen::by_rows(w, h, |y, row| {
        (0..w).for_each(|x| row[x] = is_letter(image.bgr(x, y)));
    });
    // 字的边是糊的，算不出底下是什么，用同一行旁边的补
    let blur = (thick / 5).max(1);
    let mut edge = vec![false; w * h];
    for i in 0..w * h {
        let (x, y) = (i % w, i / w);
        let differs =
            (x + 1 < w && letter[i] != letter[i + 1]) || (y + 1 < h && letter[i] != letter[i + w]);
        if differs {
            for y in y.saturating_sub(blur - 1)..(y + blur + 1).min(h) {
                let row = y * w;
                edge[row + x.saturating_sub(blur - 1)..row + (x + blur + 1).min(w)].fill(true);
            }
        }
    }
    let under = |i: usize| {
        let p = image.bgr(i % w, i / w);
        if letter[i] {
            unletter(p)
        } else {
            p
        }
    };
    let from = |i: usize| {
        let x = i % w;
        let near = (1..=3 * blur + 2).find_map(|d| {
            let left = (x >= d && !edge[i - d]).then(|| i - d);
            left.or_else(|| (x + d < w && !edge[i + d]).then(|| i + d))
        });
        near.unwrap_or(i)
    };
    let data = seen::by_rows(w * 3, h, |y, row| {
        for (x, to) in row.chunks_mut(3).enumerate() {
            let i = y * w + x;
            let i = if edge[i] { from(i) } else { i };
            to.copy_from_slice(&under(i));
        }
    });
    let touched = (0..w * h).map(|i| letter[i] || edge[i]).collect();
    Some(Lifted { data, touched })
}

/// 橙红段一头伸进字里的，接着往里量；断成几截的就连回一条。
///
/// 只有字底下也是同样的橙红色才接，底下是空槽就停，所以同一行的两条血条不会并成一条。
/// 返回所有的橙红段，和其中接长了的。
fn join_under_letters(
    image: &Image,
    touched: &[bool],
    fills: Vec<Fill>,
    x0: usize,
) -> (Vec<Fill>, Vec<Fill>) {
    const SKIP: usize = 2; // 中间有这么多列看不准也接着走
    let longer = |f: &Fill| {
        let rows = inner_rows(f);
        let color = |x: usize| {
            let mut sum = [0.0; 3];
            for p in rows.clone().map(|y| image.bgr(x, y)) {
                (0..3).for_each(|c| sum[c] += f64::from(p[c]));
            }
            sum.map(|v| v / rows.len() as f64)
        };
        let own: Vec<[f64; 3]> = (f.x..f.x + f.w).map(color).collect();
        let middle = [0, 1, 2].map(|c| median(own.iter().map(|p| p[c]).collect()));
        let same = |x: usize| {
            let p = color(x);
            // 两头糊掉的那一两列红得不够，不算
            let red = (p[2] - p[0]) / (middle[2] - middle[0]).max(1.0);
            (0..3).all(|c| (p[c] - middle[c]).abs() <= UNIFORM_DIFF) && red >= 0.75
        };
        let row = (f.y + f.h / 2) * image.width;
        let walk = |from: usize, step: &dyn Fn(usize, usize) -> Option<usize>| {
            let covered = |d| step(from, d).is_some_and(|x| touched[row + x]);
            let mut end = from;
            if (1..=SKIP).any(covered) {
                let mut gap = 1;
                while let Some(x) = step(end, gap).filter(|_| gap <= SKIP + 1) {
                    if same(x) {
                        (end, gap) = (x, 1);
                    } else {
                        gap += 1;
                    }
                }
            }
            end
        };
        let left = walk(f.x, &|x, d| x.checked_sub(d).filter(|x| *x >= x0));
        let right = walk(f.x + f.w - 1, &|x, d| {
            Some(x + d).filter(|x| *x < image.width)
        });
        let w = right - left + 1;
        // 长得不像血条，多半是别的橙色东西
        if w as f64 > MAX_RATIO * f.h as f64 {
            *f
        } else {
            Fill { x: left, w, ..*f }
        }
    };
    // 接长了的，把它盖住的那几截去掉
    let mut all: Vec<(Fill, bool)> = fills
        .iter()
        .map(|f| {
            let new = longer(f);
            (new, new.w > f.w)
        })
        .collect();
    all.sort_by_key(|(f, _)| std::cmp::Reverse(f.w));
    let mut kept: Vec<(Fill, bool)> = Vec::new();
    for (f, joined) in all {
        let inside = |(k, longer): &(Fill, bool)| {
            let rows = (k.y + k.h).min(f.y + f.h).saturating_sub(k.y.max(f.y));
            *longer && k.x <= f.x + SKIP && f.x + f.w <= k.x + k.w + SKIP && 2 * rows > f.h.min(k.h)
        };
        if !kept.iter().any(inside) {
            kept.push((f, joined));
        }
    }
    let joined = kept.iter().filter(|k| k.1).map(|k| k.0).collect();
    (kept.into_iter().map(|(f, _)| f).collect(), joined)
}

/// 框里所有像「橙红段」的长方块。
/// 找颜色在 `ranges` 里的条，一条里的颜色最多差 `uneven`。
fn find_fills(
    image: &Image,
    area: (usize, usize, usize, usize),
    ranges: &[([u8; 3], [u8; 3])],
    uneven: f64,
    fine: bool,
) -> Vec<Fill> {
    let new = || find_fills_new(image, area, ranges, uneven, fine);
    match image.seen {
        Some(seen) => {
            let of = (area, ranges.to_vec(), uneven.to_bits(), fine);
            seen.fills.get(of, new)
        }
        None => new(),
    }
}

fn find_fills_new(
    image: &Image,
    (x0, y0, x1, y1): (usize, usize, usize, usize),
    ranges: &[([u8; 3], [u8; 3])],
    uneven: f64,
    fine: bool,
) -> Vec<Fill> {
    // 右边多看一截，免得框的右边线把橙红段切短；右边线外开始的不要
    let x_end = image
        .width
        .min(x1 + (MAX_THICK as f64 * MAX_RATIO) as usize);
    let (w, h) = (x_end - x0, y1 - y0);
    let hsv = seen::hsv(image, x0..x_end, y0..y1);
    let mut found: Vec<Fill> = Vec::new();
    let mut unsolved = Vec::new();
    for &(low, high) in ranges {
        let mask: Vec<bool> = seen::by_rows(w, h, |y, row| {
            for (m, p) in row.iter_mut().zip(hsv.row(&(x0..x_end), y0 + y)) {
                *m = (0..3).all(|c| (low[c]..=high[c]).contains(&p[c]));
            }
        });
        for (part, area) in connected_parts(&mask, w, h) {
            if let Some(two) = two_in_line(&mask, w, &part) {
                let whole = two.map(|f| Fill {
                    x: f.x + x0,
                    y: f.y + y0,
                    ..f
                });
                if whole.iter().all(|f| is_uniform(image, f, uneven))
                    && corners_missing(image, &whole)
                {
                    found.extend(whole.into_iter().filter(|f| f.x < x1));
                    continue;
                }
            }
            // 整块就是一条最好；不方正的可能是几条叠在一起，按行拆开看
            let is_bar = bar_shaped(&part) && area as f64 >= 0.8 * (part.w * part.h) as f64;
            let (pieces, allowed) = if is_bar {
                (vec![part], EDGE_SAME)
            } else {
                (split_stacked(&mask, w, &part), EDGE_SAME_STACKED)
            };
            let before = found.len();
            for &piece in &pieces {
                let whole = Fill {
                    x: piece.x + x0,
                    y: piece.y + y0,
                    ..piece
                };
                if whole.x < x1
                    && edges_clear(&mask, w, h, &piece, allowed)
                    && is_uniform(image, &whole, uneven)
                {
                    found.push(whole);
                }
            }
            // 照原来的办法认不出，才看是不是只剩两行颜色的
            let nothing = fine && found.len() == before;
            if let Some(core) = two_full_rows(&mask, w, &part).filter(|_| nothing) {
                let whole = Fill {
                    x: core.x + x0,
                    y: core.y + y0,
                    ..core
                };
                let ok = whole.x < x1
                    && edges_clear(&mask, w, h, &core, EDGE_SAME)
                    && is_uniform(image, &whole, uneven);
                found.extend(with_blurred_row(image, &whole).filter(|_| ok));
            }
            if !is_bar && without_repeats(found[before..].to_vec()).len() < 2 {
                unsolved.push((without_repeats(pieces), part, area));
            }
        }
    }
    // 两条错开压着、互相挡住的，要知道该多粗才拆得开
    if let Some(t) = common_thickness(&found) {
        for (pieces, part, area) in unsolved {
            let two = two_overlapped(&pieces, &part, area, t.round() as usize).map(|two| {
                two.map(|f| Fill {
                    x: f.x + x0,
                    y: f.y + y0,
                    ..f
                })
            });
            if let Some(two) = two {
                // 其中一小截可能已经单独当成一条了
                found.retain(|f| !two.iter().any(|k| is_part_of(f, k)));
                found.extend(two.into_iter().filter(|f| f.x < x1));
            }
        }
    }
    found
}

/// 几乎在同一行、头尾压着连成一长条的两条（2026-12-26 用户截图：131 像素，比整条还长）。
/// 左头齐的那几行是一条，右头齐的那几行是另一条；只错开一两行也分得出来。
/// 最上、最下的边会糊，短一点，两边都不算。
fn two_in_line(mask: &[bool], w: usize, part: &Fill) -> Option<[Fill; 2]> {
    const ALIGN: usize = 2;
    const STEP: usize = 4; // 两条的头、尾至少各错开这么宽
    if part.h <= MIN_THICK || part.w < 4 * MIN_THICK {
        return None;
    }
    let right = part.x + part.w;
    let rows: Vec<(usize, usize, usize)> = (part.y..part.y + part.h)
        .filter_map(|y| {
            let row = &mask[y * w + part.x..y * w + right];
            let first = row.iter().position(|m| *m)?;
            let last = row.iter().rposition(|m| *m)?;
            let filled = row[first..=last].iter().filter(|m| **m).count();
            let solid = 10 * filled >= 9 * (last + 1 - first);
            solid.then_some((y, part.x + first, part.x + last + 1))
        })
        .collect();
    let in_a = |r: &&(usize, usize, usize)| r.1 <= part.x + ALIGN;
    let in_b = |r: &&(usize, usize, usize)| r.2 + ALIGN >= right;
    let a_end = rows
        .iter()
        .filter(|r| in_a(r) && !in_b(r))
        .map(|r| r.2)
        .max()?;
    let b_start = rows
        .iter()
        .filter(|r| in_b(r) && !in_a(r))
        .map(|r| r.1)
        .min()?;
    if b_start < part.x + STEP || a_end + STEP > right || b_start >= a_end {
        return None;
    }
    let range = |of: &dyn Fn(&&(usize, usize, usize)) -> bool| {
        let ys = || rows.iter().filter(|r| of(r)).map(|r| r.0);
        Some((ys().min()?, ys().max()? + 1))
    };
    let (ya, yb) = (range(&in_a)?, range(&in_b)?);
    let shifted = (ya.0 < yb.0 && ya.1 < yb.1) || (ya.0 > yb.0 && ya.1 > yb.1);
    let touching = ya.0.max(yb.0) <= ya.1.min(yb.1);
    let same_thick = (ya.1 - ya.0).abs_diff(yb.1 - yb.0) <= 2;
    let fill = |x: usize, end: usize, (y, y_end): (usize, usize)| Fill {
        x,
        y,
        w: end - x,
        h: y_end - y,
        stacked: true,
        blurred: false,
    };
    let two = [fill(part.x, a_end, ya), fill(b_start, right, yb)];
    let shaped = two.iter().all(|f| bar_shaped(f) && f.w >= 4 * f.h);
    (shifted && touching && same_thick && shaped).then_some(two)
}

/// 缺的两个角要明显不是橙色：压缩过的录像里，单独一条的角也会糊一点、颜色不够橙。
fn corners_missing(image: &Image, [a, b]: &[Fill; 2]) -> bool {
    let mean = |x: std::ops::Range<usize>, y: std::ops::Range<usize>| -> [f64; 3] {
        let n = (x.len() * y.len()).max(1) as f64;
        let mut sum = [0.0; 3];
        for p in y.flat_map(|y| x.clone().map(move |x| image.bgr(x, y))) {
            (0..3).for_each(|c| sum[c] += f64::from(p[c]) / n);
        }
        sum
    };
    // 左边那条缺的是另一条单独占的那几行
    let only = |f: &Fill, other: &Fill| {
        if other.y > f.y {
            f.y + f.h..other.y + other.h
        } else {
            other.y..f.y
        }
    };
    [
        (a, a.x..b.x, only(a, b)),
        (b, a.x + a.w..b.x + b.w, only(b, a)),
    ]
    .into_iter()
    .all(|(f, x, rows)| {
        let (fill, corner) = (mean(x.clone(), inner_rows(f)), mean(x, rows));
        let far = (0..3)
            .map(|c| (fill[c] - corner[c]).abs())
            .fold(0.0, f64::max);
        far >= 0.3 * fill[2]
    })
}

/// 上下错开、互相压住一部分的两条：各按整条的粗细画回去，要和整块橙色基本重合才算。
/// 地面花纹也会拆出长条，但拼不回原样。
fn two_overlapped(pieces: &[Fill], part: &Fill, area: usize, thick: usize) -> Option<[Fill; 2]> {
    let mut two = pieces.to_vec();
    two.sort_by_key(|f| f.y);
    let [mut a, mut b] = two[..] else {
        return None;
    };
    let enough = |f: &Fill| 10 * f.h >= 4 * thick && f.h <= thick + 2 && f.w >= 4 * thick;
    let bottom = b.y + b.h;
    if !enough(&a) || !enough(&b) || bottom < part.y + thick || bottom <= a.y + thick {
        return None;
    }
    a.h = thick;
    b.y = bottom - thick;
    b.h = thick;
    let cols = (a.x + a.w).min(b.x + b.w).saturating_sub(a.x.max(b.x));
    let both = cols * (a.y + a.h).saturating_sub(b.y);
    let drawn = a.w * a.h + b.w * b.h - both;
    let ratio = area as f64 / drawn as f64;
    if both == 0 || !(0.7..=1.15).contains(&ratio) {
        return None;
    }
    Some([a, b])
}

fn bar_shaped(f: &Fill) -> bool {
    (MIN_THICK..=MAX_THICK).contains(&f.h)
        && f.w >= 2
        && f.w as f64 >= 0.3 * f.h as f64
        && f.w <= 26 * f.h
}

/// 几条血条的橙红段叠在一起、连成一块时，拆成一条一条：左右两端都对齐的连续几行是一条。
/// 只要够长的，太短的分不清是血条还是碎块。
fn split_stacked(mask: &[bool], w: usize, part: &Fill) -> Vec<Fill> {
    const ALIGN: usize = 2;
    let mut groups: Vec<Fill> = Vec::new();
    for y in part.y..part.y + part.h {
        let mut x = part.x;
        while x < part.x + part.w {
            let run = mask[y * w + x..y * w + part.x + part.w]
                .iter()
                .take_while(|m| **m)
                .count();
            if run >= 4 * MIN_THICK {
                let same = groups.iter_mut().find(|g| {
                    g.y + g.h == y
                        && g.x.abs_diff(x) <= ALIGN
                        && (g.x + g.w).abs_diff(x + run) <= ALIGN
                });
                match same {
                    Some(g) => g.h += 1,
                    None => groups.push(Fill {
                        x,
                        y,
                        w: run,
                        h: 1,
                        stacked: true,
                        blurred: false,
                    }),
                }
            }
            x += run.max(1);
        }
    }
    // 和别的血条连着的那几行更长、对不齐，但也盖满了这一条，要算回它的粗细里
    let covers = |g: &Fill, y: usize| {
        let row = &mask[y * w + g.x..y * w + g.x + g.w];
        row.iter().filter(|m| **m).count() * 10 >= 9 * g.w
    };
    groups.retain(|g| g.h >= 2);
    for g in &mut groups {
        while g.y > part.y && covers(g, g.y - 1) {
            g.y -= 1;
            g.h += 1;
        }
        while g.y + g.h < part.y + part.h && covers(g, g.y + g.h) {
            g.h += 1;
        }
    }
    groups.retain(|g| bar_shaped(g) && g.w >= 4 * g.h);
    groups
}

/// 叠着的血条按行拆时，同一条会拆出好几段，只留最长的。
fn without_repeats(mut fills: Vec<Fill>) -> Vec<Fill> {
    fills.sort_by_key(|f| std::cmp::Reverse(f.w));
    let mut kept: Vec<Fill> = Vec::new();
    for f in fills {
        if !f.stacked || !kept.iter().any(|k| is_part_of(&f, k)) {
            kept.push(f);
        }
    }
    kept
}

/// 右端毛糙、被特效盖住一块、中间一截变亮时，同一条会分成几组：短的那组在长的那条里面。
fn is_part_of(short: &Fill, long: &Fill) -> bool {
    const ALIGN: usize = 2;
    let rows = (long.y + long.h)
        .min(short.y + short.h)
        .saturating_sub(long.y.max(short.y));
    short.x + ALIGN >= long.x
        && short.x + short.w <= long.x + long.w + ALIGN
        && 10 * rows >= 8 * long.h.min(short.h)
}

/// 上下左右相连的色块：外框和面积。
fn connected_parts(mask: &[bool], w: usize, h: usize) -> Vec<(Fill, usize)> {
    let mut seen = vec![false; mask.len()];
    let mut stack = Vec::new();
    let mut parts = Vec::new();
    for first in 0..mask.len() {
        if !mask[first] || seen[first] {
            continue;
        }
        let (mut left, mut top, mut right, mut bottom) = (w, h, 0, 0);
        let mut area = 0;
        seen[first] = true;
        stack.push(first);
        while let Some(i) = stack.pop() {
            let (x, y) = (i % w, i / w);
            area += 1;
            (left, right) = (left.min(x), right.max(x));
            (top, bottom) = (top.min(y), bottom.max(y));
            let mut visit = |n: usize| {
                if mask[n] && !seen[n] {
                    seen[n] = true;
                    stack.push(n);
                }
            };
            if x > 0 {
                visit(i - 1);
            }
            if x + 1 < w {
                visit(i + 1);
            }
            if y > 0 {
                visit(i - w);
            }
            if y + 1 < h {
                visit(i + w);
            }
        }
        parts.push((
            Fill {
                x: left,
                y: top,
                w: right - left + 1,
                h: bottom - top + 1,
                stacked: false,
                blurred: false,
            },
            area,
        ));
    }
    parts
}

/// 离血条上下边多远去看背景。
fn side_gap(h: usize) -> usize {
    ((h as f64 * 0.5).round_ties_even() as usize).max(2)
}

/// 上下不能还是同样的橙色（橙色地面、特效）。
fn edges_clear(mask: &[bool], w: usize, h: usize, f: &Fill, allowed: f64) -> bool {
    let gap = side_gap(f.h);
    let is_clear = |row: usize| {
        let same = mask[row * w + f.x..row * w + f.x + f.w]
            .iter()
            .filter(|m| **m)
            .count();
        same as f64 <= allowed * f.w as f64
    };
    let below = f.y + f.h + gap - 1;
    (f.y < gap || is_clear(f.y - gap)) && (below >= h || is_clear(below))
}

fn is_uniform(image: &Image, f: &Fill, uneven: f64) -> bool {
    let y = f.y + f.h / 2;
    // 贴着图片右边、只有一列的，不能往右多看（2026-12-28 随机裁图试出来的）
    let from = (f.x + 1).min(image.width - 1);
    let row: Vec<[u8; 3]> = (from..(from + 1).max(f.x + f.w - 1))
        .map(|x| image.bgr(x, y))
        .collect();
    let middle: Vec<f64> = (0..3)
        .map(|c| median(row.iter().map(|p| f64::from(p[c])).collect()))
        .collect();
    let close = row
        .iter()
        .filter(|p| (0..3).all(|c| (f64::from(p[c]) - middle[c]).abs() <= uneven))
        .count();
    close as f64 / row.len() as f64 >= UNIFORM_PART
}

fn median(mut values: Vec<f64>) -> f64 {
    values.sort_by(f64::total_cmp);
    let n = values.len();
    if n % 2 == 1 {
        values[n / 2]
    } else {
        (values[n / 2 - 1] + values[n / 2]) / 2.0
    }
}

/// 一张画面里血条一样粗：按够长的那些定粗细，短的、杂色块再拿它比。
fn common_thickness(fills: &[Fill]) -> Option<f64> {
    let mut votes: Vec<(usize, usize)> = Vec::new();
    for f in fills.iter().filter(|f| f.w >= 4 * f.h && !f.stacked) {
        match votes.iter_mut().find(|(h, _)| *h == f.h) {
            Some((_, n)) => *n += f.w * f.h,
            None => votes.push((f.h, f.w * f.h)),
        }
    }
    let most = votes.iter().map(|v| v.1).max()?;
    let best = votes.iter().find(|v| v.1 == most)?.0;
    let near = votes.iter().filter(|v| v.0.abs_diff(best) <= 1);
    let (sum, count) = near.fold((0, 0), |(s, n), (h, votes)| (s + h * votes, n + votes));
    Some(sum as f64 / count as f64)
}

/// 量总长；右边没有空槽、长度也不像满血的，不是血条。
/// `skip` 是条下面还要越过几行才是地面。
fn measure(image: &Image, f: &Fill, thick: f64, fills: &[Fill], skip: usize) -> Option<HpBar> {
    let bar = |total: usize, sure: bool| HpBar {
        x: f.x as i32,
        y: f.y as i32,
        thick: f.h as i32,
        fill: f.w as i32,
        total: total as i32,
        sure,
        kind: Kind::Enemy,
        skill: None,
        shield: 0,
    };
    let span = ((MAX_RATIO + 2.0) * thick) as usize + 1;
    // 右边紧挨着另一条血条时，只看到它的左端为止
    let next = fills
        .iter()
        .filter(|o| o.x > f.x + f.w && 2 * o.y.abs_diff(f.y) <= f.h)
        .map(|o| o.x)
        .min()
        .unwrap_or(usize::MAX);
    let x_end = image.width.min(f.x + span).min(next);
    let level = level_against_ground(image, f, x_end, skip);
    let start = skip_lost_hp(image, f, x_end);
    let low = start.max((MIN_RATIO * thick) as usize);
    let high = level.len().min((MAX_RATIO * thick) as usize + 1);
    if high <= low {
        // 右端被另一条血条或画面边挡住：总长只能先按看得见的算，等人来改
        let seen = start.max(x_end - f.x);
        return (seen as f64 >= 3.0 * thick).then(|| bar(seen, false));
    }

    // 右端左边该是空槽那么暗，右边该和背景一样亮：哪个位置最符合就是哪个
    let far_from = |target: f64| {
        let mut sums = vec![0.0];
        for v in &level {
            sums.push(sums[sums.len() - 1] + (v - target).abs().min(LEVEL_CLIP));
        }
        sums
    };
    let (empty_sum, ground_sum) = (far_from(EMPTY_LEVEL), far_from(0.0));
    let cost =
        |end: usize| empty_sum[end] - empty_sum[start] + ground_sum[level.len()] - ground_sum[end];
    let mut total = low;
    for end in low..high {
        if cost(end) < cost(total) {
            total = end;
        }
    }

    let empty = level.get(start + 1..total.saturating_sub(1)).unwrap_or(&[]);
    let seen_empty = (empty.len() as f64) < thick.max(3.0) || median(empty.to_vec()) <= MIN_DARK;
    if !seen_empty && (f.w as f64) < CLEAR_FILL * thick {
        return None; // 又短、右边又没有空槽：不是血条
    }
    let apart = (0.5 * thick).max(3.0);
    let second = (low..high)
        .filter(|end| end.abs_diff(total) as f64 > apart)
        .map(cost)
        .min_by(f64::total_cmp);
    let margin = second.map_or(0.0, |c| (c - cost(total)) / thick);
    // 空槽上、紧挨着的上下有别的血条，亮度就不准了
    let crowded = f.stacked
        || fills.iter().any(|o| {
            o.x < f.x + total
                && o.x + o.w > f.x + f.w
                && (o.x, o.y) != (f.x, f.y)
                && o.y < f.y + f.h + side_gap(f.h) + 1
                && f.y < o.y + o.h + side_gap(f.h) + 1
        });
    let at_edge = total + 1 >= high || (total == low && low > start);
    Some(bar(
        total,
        seen_empty && margin >= SURE_MARGIN && !at_edge && !crowded,
    ))
}

/// 血条中间的几行（粗的去掉上下边，边上的颜色是糊的）。
fn inner_rows(f: &Fill) -> std::ops::Range<usize> {
    if f.h >= 4 {
        f.y + 1..f.y + f.h - 1
    } else {
        f.y..f.y + f.h
    }
}

/// 从血条左端起，每一列「条里」和「条的上下」的亮度比（取对数，0 = 一样亮）。
fn level_against_ground(image: &Image, f: &Fill, x_end: usize, skip: usize) -> Vec<f64> {
    let gap = side_gap(f.h);
    let above = (f.y + 1).saturating_sub(gap + 2)..(f.y + 1).saturating_sub(gap);
    let below = (f.y + f.h + skip + gap - 1).min(image.height)
        ..(f.y + f.h + skip + gap + 1).min(image.height);
    let sides: Vec<_> = [above, below]
        .into_iter()
        .filter(|r| !r.is_empty())
        .collect();
    let log =
        |x: usize, rows: &std::ops::Range<usize>| (image.column_mean(x, rows.clone()) + 3.0).ln();
    let inner = inner_rows(f);
    (f.x..x_end)
        .map(|x| {
            if sides.is_empty() {
                return 0.0;
            }
            let ground: f64 = sides.iter().map(|r| log(x, r)).sum::<f64>() / sides.len() as f64;
            log(x, &inner) - ground
        })
        .collect()
}

/// 跳过刚掉的血（白段），返回空槽从左端起第几列开始。
fn skip_lost_hp(image: &Image, f: &Fill, x_end: usize) -> usize {
    let rows = inner_rows(f);
    let mean = |x: usize, c: usize| {
        let sum: u32 = rows
            .clone()
            .map(|y| u32::from(to_hsv(image.bgr(x, y))[c]))
            .sum();
        f64::from(sum) / rows.len() as f64
    };
    let bright = 0.78 * (f.x..f.x + f.w).map(|x| mean(x, 2)).sum::<f64>() / f.w as f64;
    let mut end = f.w;
    while f.x + end < x_end && mean(f.x + end, 1) < 80.0 && mean(f.x + end, 2) > bright {
        end += 1;
    }
    if end - f.w >= 2 {
        end
    } else {
        f.w
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_single_column_at_the_right_edge_stays_inside() {
        let data = [79; 3 * 8];
        let image = Image::new(&data, 8, 1, 3);
        let f = Fill {
            x: 7,
            y: 0,
            w: 1,
            h: 1,
            stacked: false,
            blurred: false,
        };
        assert!(is_uniform(&image, &f, 10.0));
    }
}
