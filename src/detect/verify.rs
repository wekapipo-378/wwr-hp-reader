//! 最后核对：不管前面用哪种办法找到的条，都回头看一遍颜色到底在哪一列断开、像不像真的条。
//! 对不上的改正，改不了的标成没把握，不像的去掉。
//!
//! 门槛是 2026-12-27 从录像里新抽的 87 张、824 条，加上以前的画面逐条量出来的。

use super::operators::kind_at;
use super::{is_letter, median, to_hsv, HpBar, Image, Kind, Rect};

pub(super) type Color = [f64; 3];

/// 干员的蓝：真条的色相 95～102、饱和度 96～136（各去掉头尾 1%）
const HUE: std::ops::RangeInclusive<f64> = 95.0..=103.0;
const FAR_HUE: std::ops::RangeInclusive<f64> = 93.0..=105.0;
const SATURATION: std::ops::RangeInclusive<f64> = 100.0..=145.0;
/// 低清画面里蓝条只有两三行，和上下的颜色混在一起，淡得多、偏绿
/// （2026-12-27 六十张 480p～720p：按上面的去掉了 34 条，全是真的）
const SMALL_HUE: std::ops::RangeInclusive<f64> = 84.0..=107.0;
const SMALL_SATURATION: std::ops::RangeInclusive<f64> = 55.0..=150.0;
/// 从左到右颜色差这么多就不是一整条；真条 99% 在 29 以下
const UNEVEN: f64 = 30.0;
/// 上面或下面紧挨着的颜色只差这么一点，多半是大块颜色中间的一截
const EDGE: f64 = 25.0;

pub(super) fn verify(image: &Image, region: Rect, bars: &mut Vec<HpBar>) {
    let others: Vec<(i32, i32, i32)> = bars.iter().map(|b| (b.x, b.y, b.x + b.fill)).collect();
    for b in bars.iter_mut() {
        go_on(image, b, &others);
        align(image, b, &others);
        super::slot::trim(image, b);
    }
    same_whole(bars);
    super::slot::drop_ground(image, bars);
    super::slot::drop_labels(image, bars);
    bars.retain(|b| !is_pure_red(image, b));
    super::screen::settle(image, bars);
    for b in bars.iter_mut() {
        reach_end(image, b);
    }
    super::pairs::mend_left(image, bars);
    super::missed::add(image, region, bars);
    let guessed = super::covered::join(image, bars);
    for b in bars.iter_mut() {
        drop_grass(image, b);
    }
    // 技能条量得比整条还长，又正好和别的干员的整条一样长：整条估短了
    // （2026-12-27 录像：149 估成 139）。光是长出几列不算，那是右边的背景碰巧像
    let operator = |b: &&HpBar| b.kind == Kind::Operator && b.sure;
    let wholes: Vec<(i32, i32)> = bars
        .iter()
        .filter(operator)
        .map(|b| (b.x, b.total))
        .collect();
    for b in bars.iter_mut().filter(|b| b.kind == Kind::Operator) {
        let longer = b.skill.filter(|s| 30 * (s.fill - b.total) > b.total);
        let alike = |s: &super::Skill| {
            let same = |(x, total): &(i32, i32)| *x != b.x && (total - s.fill).abs() <= 1;
            wholes.iter().any(same)
        };
        if let Some(s) = longer.filter(alike) {
            b.total = s.fill;
        }
    }
    bars.retain_mut(|b| {
        let odd = oddities(image, b);
        if odd >= 1 {
            b.sure = false;
        }
        odd < 2 || (b.skill.is_some() && odd < LAMP)
    });
    // 同一个画面里条都差不多粗，细一半的多半是地图上的边线
    let long = |b: &&HpBar| b.kind != Kind::Boss && b.fill >= 3 * b.thick;
    let mut thick: Vec<i32> = bars.iter().filter(long).map(|b| b.thick).collect();
    thick.sort_unstable();
    if let Some(usual) = thick.get(thick.len() / 2).copied() {
        for b in bars.iter_mut() {
            b.sure &= 2 * b.thick > usual;
        }
    }
    let starts: Vec<(i32, i32)> = bars.iter().map(|b| (b.x, b.y)).collect();
    for b in bars.iter_mut().filter(|b| b.sure) {
        b.sure = !covered_after(image, b, &starts) && !super::slot::covered(image, b);
    }
    super::pairs::check(image, bars);
    super::confirm::confirm(image, bars);
    super::confirm::doubt(image, bars);
    super::twins::settle(image, bars);
    super::tidy::tidy(image, bars);
    super::confirm::drop_specks(image, bars);
    super::confirm::drop_corners(image, bars);
    super::abreast::align_heads(image, bars);
    for b in bars.iter_mut() {
        look_lower(image, b);
    }
    // 位置对准了再复核一遍：差一个像素时，看着就不干脆
    super::confirm::confirm(image, bars);
    super::confirm::doubt(image, bars);
    // 中间被盖住、接起来的，一律算没把握
    let near = |b: &HpBar| {
        let same = |(x, y): &(i32, i32)| (b.x - x).abs() <= 3 && (b.y - y).abs() <= 3;
        guessed.iter().any(same)
    };
    for b in bars.iter_mut() {
        b.sure &= !near(b);
    }
    super::covered::mend_shaded(image, bars);
    drop_parts(bars);
    for b in bars.iter_mut() {
        super::tail::cut(image, b);
        super::tail::cut_rim(image, b);
        super::tail::cut_ground(image, b);
        super::slot::drop_patch(image, b);
    }
}

/// 一条被字母、鼠标隔开，后半截先单独认出来了，后来整条又认出来了：那半截就在整条里面，不是另一条
/// （2026-12-28 用户截图：同一条技能条读成了两条）。
fn drop_parts(bars: &mut Vec<HpBar>) {
    let whole = bars.iter().filter(|b| b.kind == Kind::Operator);
    let whole: Vec<HpBar> = whole.copied().collect();
    let within = |part: &HpBar, b: &HpBar, fill: i32| {
        part.x >= b.x - 3 && part.x + part.fill <= b.x + fill + 3
    };
    bars.retain(|part| {
        !whole.iter().any(|b| {
            let down = part.y - b.y;
            match (part.kind, b.skill) {
                (Kind::Skill { .. }, Some(skill)) => {
                    2 * down > b.thick && down <= 2 * b.thick && within(part, b, skill.fill)
                }
                (Kind::Operator, _) => {
                    // 同一排的干员不会叠着：有把握的也是同一条认了两遍
                    // （2026-12-28 录像：弹药条的第二格起又当成了一条）
                    let shorter = (!part.sure || b.sure) && part.fill < b.fill;
                    shorter && down.abs() <= 1 && within(part, b, b.fill)
                }
                _ => false,
            }
        })
    });
}

/// 一条里相邻的地方颜色差这么多以内
const STILL: f64 = 12.0;

/// 一条的中间几行，每列颜色的中位数。
pub(super) struct Strip<'a> {
    image: &'a Image<'a>,
    rows: std::ops::Range<usize>,
}

impl<'a> Strip<'a> {
    pub(super) fn new(image: &'a Image<'a>, y: i32, thick: i32) -> Option<Self> {
        let (y, h) = (usize::try_from(y).ok()?, usize::try_from(thick).ok()?);
        let rows = y + h / 3..(y + h - h / 3).max(y + h / 3 + 1);
        (rows.end <= image.height).then_some(Self { image, rows })
    }

    pub(super) fn at(&self, x: i32) -> Option<Color> {
        let x = usize::try_from(x).ok().filter(|x| *x < self.image.width)?;
        let of = |k: usize| {
            let rows = self.rows.clone();
            rows.map(|y| f64::from(self.image.bgr(x, y)[k])).collect()
        };
        Some([0, 1, 2].map(|k| median(of(k))))
    }

    pub(super) fn middle(&self, xs: std::ops::Range<i32>) -> Option<Color> {
        let clear = xs.filter(|x| !self.letter(*x));
        let all: Vec<Color> = clear.filter_map(|x| self.at(x)).collect();
        (!all.is_empty()).then(|| [0, 1, 2].map(|k| median(all.iter().map(|c| c[k]).collect())))
    }

    /// 这一列有三分之一的行还是条的颜色：头不齐，或是半透明的条透出了底下的背景
    pub(super) fn still(&self, x: i32, body: Color, limit: f64, kind: Kind) -> bool {
        let Some(x) = usize::try_from(x).ok().filter(|x| *x < self.image.width) else {
            return false;
        };
        let rows = self.rows.start.saturating_sub(1)..(self.rows.end + 1).min(self.image.height);
        let all = rows.len();
        let like = |y: &usize| {
            let p = self.image.bgr(x, *y);
            let shows = matches!(kind, Kind::Skill { .. }) && kind_at(to_hsv(p)) == Some(kind);
            shows || apart(p.map(f64::from), body) <= limit
        };
        3 * rows.filter(like).count() >= all
    }

    /// 这一列是白字、数字盖着的，看不出条在哪断
    fn letter(&self, x: i32) -> bool {
        let of = |c: Color| is_letter(c.map(|v| v as u8)) || c.iter().all(|v| *v > 190.0);
        self.at(x).is_none_or(of)
    }
}

pub(super) fn apart(a: Color, b: Color) -> f64 {
    (0..3).map(|k| (a[k] - b[k]).abs()).fold(0.0, f64::max)
}

pub(super) fn brightest(c: Color) -> f64 {
    c.into_iter().fold(0.0, f64::max)
}

/// 从 `start` 往一边找颜色断开的地方：先看里面有没有几列其实不是条，再看外面是不是还接着。
/// 返回头该挪几列，正的是往里。`step` 是往里的方向。看不清楚就不动。
fn shift(
    strip: &Strip,
    (start, step): (i32, i32),
    (body, kind): (Color, Kind),
    (inward, outward): (i32, i32),
) -> i32 {
    let limit = (0.2 * brightest(body)).max(16.0);
    let far = |i: i32| strip.at(start + step * i).map(|c| apart(c, body) > limit);
    let is = |i: i32, want: bool| far(i) == Some(want);
    if is(0, true) && is(1, true) {
        let inside = |i: &i32| (0..3).all(|k| is(i + k, false));
        let Some(n) = (2..=inward).find(inside) else {
            return 0;
        };
        // 白字盖着的看不出来；一点点变淡的是影子、光，也不算断开
        let gone = |x: i32| !strip.letter(x) && !strip.still(x, body, limit, kind);
        let seen = (0..n - 1).all(|i| gone(start + step * i));
        let at = |i: i32| strip.at(start + step * i);
        let change = |i: i32, j: i32| at(i).zip(at(j)).map_or(0.0, |(a, b)| apart(a, b));
        let sharp = change(n - 2, n) > (0.8 * limit).max(0.7 * change(0, n + 1));
        return if seen && sharp { n } else { 0 };
    }
    if is(-1, false) && is(-2, false) {
        let stop = (3..=outward + 1).find(|i| is(-i, true));
        // 外面要一下子变掉，慢慢变的是背景碰巧像
        return stop.filter(|i| is(-i - 1, true)).map_or(0, |i| 1 - i);
    }
    0
}

/// 两头对准颜色断开的地方。
fn align(image: &Image, b: &mut HpBar, others: &[(i32, i32, i32)]) {
    if b.fill < 3 * b.thick || b.fill < 15 || b.kind == Kind::Boss {
        return;
    }
    let Some(strip) = Strip::new(image, b.y, b.thick) else {
        return;
    };
    // 头上那一段的颜色要和整条的一样，不然是被「PAUSE」压着；一格一格的弹药条也不好这样看
    let Some(whole_body) = strip.middle(b.x + 2..b.x + b.fill - 2) else {
        return;
    };
    let shown = (b.x + 2..b.x + b.fill - 2).filter(|x| !strip.letter(*x));
    if 10 * shown.count() as i32 <= 7 * b.fill {
        return;
    }
    let same = |c: &Color| apart(*c, whole_body) <= (0.2 * brightest(whole_body)).max(16.0);
    let columns = (b.x + 2..b.x + b.fill - 2).filter_map(|x| strip.at(x));
    let (like, all) = columns.fold((0, 0), |(n, all), c| (n + i32::from(same(&c)), all + 1));
    if matches!(b.kind, Kind::Skill { .. }) && 10 * like < 9 * all {
        return;
    }
    let (from, y, thick) = (b.x, b.y, b.thick);
    let near = |x: i32| {
        let level = |(ox, oy, _): &&(i32, i32, i32)| (oy - y).abs() <= thick && *ox != from;
        let touches =
            |(ox, _, end): &(i32, i32, i32)| (ox - x).abs() <= thick || (end - x).abs() <= thick;
        others.iter().filter(level).any(touches)
    };
    let (out, room) = (b.thick / 2 + 1, b.thick + 1);
    // 写成满的，差一两列不影响百分比，也分不清是空槽还是条四周的黑边，不动
    let (full, whole) = (b.fill + 1 >= b.total, b.total);
    let slack = if full { (whole / 30).max(2) } else { 1 };
    // 下面的技能条也从左头量起，它没满的话差几列就要紧
    let skill = b.skill.is_some_and(|s| s.fill + 1 < whole);
    let end = b.x + b.fill;
    if b.x >= 4 && !near(b.x) {
        let inside = strip
            .middle(b.x + room + 1..(b.x + 3 * room).min(end - 2))
            .filter(same);
        let n = inside.map_or(0, |c| {
            match shift(&strip, (b.x, 1), (c, b.kind), (room, out)) {
                0 => below_starts(image, b, &strip, c, room),
                n => n,
            }
        });
        let agreed = n == 0 || !below_disagrees(image, b, n, room);
        let n = if agreed { n } else { 0 };
        if n.abs() > if skill { 2 } else { slack } {
            b.x += n;
            b.fill -= n;
            if let Some(s) = &mut b.skill {
                s.fill = (s.fill - n).max(0);
            }
        }
    }
    if !near(end) {
        let inside = strip
            .middle((end - 3 * room).max(b.x + 2)..end - room - 1)
            .filter(same);
        let n = inside.map_or(0, |c| {
            shift(&strip, (end - 1, -1), (c, b.kind), (room, out))
        });
        if n.abs() > slack {
            b.fill -= n;
        }
        // 只多出一两列的照原来的整条，不然带得别的条也跟着变长
        if b.fill > b.total && b.fill - b.total <= whole / 30 {
            b.fill = b.total;
        }
        b.total = b.total.max(b.fill);
    }
}

/// 右头外面颜色还原样接着的，接到断开的地方；断得不干脆就只算没把握
/// （2026-12-27 录像：40 列的敌人第 8 列变了一点点颜色，读成了 6%）。
fn go_on(image: &Image, b: &mut HpBar, others: &[(i32, i32, i32)]) {
    if !b.sure || !matches!(b.kind, Kind::Enemy | Kind::Operator) || b.fill < 5 {
        return;
    }
    let end = b.x + b.fill;
    let Some(strip) = Strip::new(image, b.y, b.thick) else {
        return;
    };
    let Some(body) = strip.middle((end - 2 * b.thick).max(b.x + 1)..end - 1) else {
        return;
    };
    let off = |x: i32| strip.at(x).map(|c| apart(c, body));
    let same = |x: &i32| off(*x).is_some_and(|d| d <= STILL);
    let more = (end..b.x + b.total).take_while(same).count() as i32;
    if more < b.thick.max(4) {
        return;
    }
    let to = end + more;
    let other = |(x, y, stop): &(i32, i32, i32)| {
        *x != b.x && (y - b.y).abs() <= b.thick && *x <= to && *stop >= end
    };
    if others.iter().any(other) {
        return;
    }
    let limit = (0.2 * brightest(body)).max(16.0);
    let cut = |x: i32| off(x).is_some_and(|d| d > limit);
    if cut(to + 1) && cut(to + 2) {
        b.fill = (to + i32::from(!cut(to)) - b.x).min(b.total);
    } else {
        b.sure = false;
    }
}

/// 差两三列就满的，右头照颜色掉到一半的地方再量一遍：视频压缩会让最后两三列的颜色淡一点，
/// 满血的读成 98%（2026-12-27 用户的 1080p 视频截图）。真掉了一点血的量出来还是没满，不动。
fn reach_end(image: &Image, b: &mut HpBar) {
    let short = b.total - b.fill;
    if !(2..=4).contains(&short) || b.kind == Kind::Boss || b.fill < 5 * b.thick {
        return;
    }
    let Some(strip) = Strip::new(image, b.y, b.thick) else {
        return;
    };
    let end = b.x + b.fill;
    let Some(body) = strip.middle(end - 3 * b.thick..end - 4) else {
        return;
    };
    // 淡掉的只差一成；后面露出来的空槽要差得多（150 差 5 列的改成过满的）
    let limit = (0.14 * brightest(body)).max(16.0);
    let off = |x: i32| strip.at(x).is_none_or(|c| apart(c, body) > limit);
    let stop = (end - 1..=b.x + b.total + 2).find(|x| off(*x));
    if stop.is_some_and(|x| (x - b.x - b.total).abs() <= 1) {
        b.fill = b.total;
    }
}

/// 下面的技能条和血一起开头：它的头不在那里，就只是血的头上盖着光、影子，或者背景碰巧像。
fn below_disagrees(image: &Image, b: &HpBar, n: i32, room: i32) -> bool {
    let long = b.skill.filter(|s| s.fill > 4 * room);
    let below = long.and_then(|_| Strip::new(image, b.y + b.thick, b.thick));
    let Some((below, body)) = below.and_then(|s| {
        let from = b.x + room + 1;
        let body = s.middle(from..from + 2 * room)?;
        Some((s, body))
    }) else {
        return false;
    };
    let limit = (0.2 * brightest(body)).max(16.0);
    let hsv = |c: Color| to_hsv(c.map(|v| v as u8)).map(f64::from);
    let [hue, saturation, _] = hsv(body);
    let alike = |i: &i32| {
        below.at(b.x + i).is_some_and(|c| {
            let [h, s, _] = hsv(c);
            // 有影子的只是暗，颜色不变
            apart(c, body) <= limit || (h - hue).abs() <= 4.0 && s >= 0.7 * saturation
        })
    };
    if n > 0 {
        2 * (0..n).filter(alike).count() as i32 > n
    } else {
        !(n..0).all(|i| alike(&i))
    }
}

/// 旁边的背景和血差不多蓝，看不出从哪开始：下面技能条的左头清楚，血在那里也变了一点，就照它。
fn below_starts(image: &Image, b: &HpBar, strip: &Strip, blood: Color, room: i32) -> i32 {
    let Some(skill) = b.skill.filter(|s| s.fill > 4 * room) else {
        return 0;
    };
    let Some(below) = Strip::new(image, b.y + b.thick, b.thick) else {
        return 0;
    };
    let from = b.x + room + 1;
    let inside = below.middle(from..(from + 2 * room).min(b.x + skill.fill - 2));
    let n = inside.map_or(0, |c| shift(&below, (b.x, 1), (c, b.kind), (room, 0)));
    let changes = |i: i32| {
        let c = strip.at(b.x + i);
        c.is_some_and(|c| apart(c, blood) > 0.06 * brightest(blood))
    };
    if n >= 2 && (0..n - 1).all(changes) && !changes(n + 1) {
        n
    } else {
        0
    }
}

/// 正红、偏紫的不是敌人：手牌上的红底、选中的红框。真血条偏橙
/// （2026-12-27 录像里 552 条看清的，色相都在 3 以上；认错的 4 条在 1 以下）。
fn is_pure_red(image: &Image, b: &HpBar) -> bool {
    if b.kind != Kind::Enemy || b.fill < 3 * b.thick {
        return false;
    }
    let strip = Strip::new(image, b.y, b.thick);
    let body = strip.and_then(|s| s.middle(b.x + 2..b.x + b.fill - 2));
    body.is_some_and(|[blue, green, red]| {
        let most = red - blue.min(green);
        // 色相（0～180）= 30 × (绿 − 蓝) ÷ 最大最小差
        most > 0.0 && red > green && 30.0 * (green - blue) < 2.0 * most
    })
}

/// 同一画面里干员的条、技能条都一样长：和大家不一样的，是右头估错了。
fn same_whole(bars: &mut [HpBar]) {
    covered_full(bars);
    let ours = |b: &&HpBar| !matches!(b.kind, Kind::Enemy | Kind::Boss);
    let mut totals: Vec<i32> = bars.iter().filter(ours).map(|b| b.total).collect();
    totals.sort_unstable();
    let near = |a: i32, b: i32| 40 * (a - b).abs() <= a.max(b);
    let same = |t: i32| totals.iter().filter(|o| near(**o, t)).count();
    let Some(most) = totals.iter().copied().max_by_key(|t| same(*t)) else {
        return;
    };
    let group: Vec<i32> = totals.iter().copied().filter(|o| near(*o, most)).collect();
    let whole = group[group.len() / 2];
    if same(whole) < 2 || 2 * same(whole) <= totals.len() {
        return;
    }
    for b in bars.iter_mut() {
        let ours = !matches!(b.kind, Kind::Enemy | Kind::Boss);
        let close = 4 * b.total >= 3 * whole && 4 * b.total <= 5 * whole;
        let fits = b.fill <= whole + whole / 40;
        if ours && !near(b.total, whole) && close && fits {
            // 血或技能条正好到大家的右头，就是作证
            let proved = near(b.fill, whole) || b.skill.is_some_and(|s| near(s.fill, whole));
            (b.total, b.sure) = (whole.max(b.fill), b.sure && proved);
        }
    }
}

/// 敌人的颜色正好到大家的右头，整条却估得更长：多半是满的，右头外面盖着特效
/// （2026-12-27 录像：旁边有雪花，113 估成了 142）。
fn covered_full(bars: &mut [HpBar]) {
    let enemy = |b: &&HpBar| b.kind == Kind::Enemy && b.fill >= 2 * b.thick;
    let mut totals: Vec<i32> = bars.iter().filter(enemy).map(|b| b.total).collect();
    totals.sort_unstable();
    let Some(usual) = totals.get(totals.len() / 2).copied() else {
        return;
    };
    let near = |a: i32| 25 * (a - usual).abs() <= usual;
    if totals.iter().filter(|t| near(**t)).count() < 4 {
        return;
    }
    for b in bars.iter_mut().filter(|b| b.kind == Kind::Enemy) {
        if near(b.fill) && 12 * b.total > 13 * usual {
            b.total = b.fill;
        }
    }
}

/// 一看就是灯的，有没有技能条都去掉
const LAMP: u32 = 10;

/// 有几处不像干员的血条。
fn oddities(image: &Image, b: &HpBar) -> u32 {
    if b.kind != Kind::Operator || b.fill < 3 * b.thick {
        return 0;
    }
    let Some(strip) = Strip::new(image, b.y, b.thick) else {
        return 0;
    };
    let columns: Vec<Color> = (b.x + 1..b.x + b.fill - 1)
        .filter(|x| !strip.letter(*x))
        .filter_map(|x| strip.at(x))
        .collect();
    if 2 * columns.len() < b.fill as usize {
        return 1; // 大半被字盖着，或者是灰白的边线，说不准
    }
    let body = [0, 1, 2].map(|k| median(columns.iter().map(|c| c[k]).collect()));
    let [hue, saturation, value] = to_hsv(body.map(|v| v as u8)).map(f64::from);
    let mut off: Vec<f64> = columns.iter().map(|c| apart(*c, body)).collect();
    off.sort_by(f64::total_cmp);
    let uneven = off[off.len() * 4 / 5];
    let beside = |rows: [i32; 2]| {
        let row = |y: i32| {
            let y = usize::try_from(y).ok().filter(|y| *y < image.height)?;
            let of = |x: i32| apart(image.bgr(x as usize, y).map(f64::from), body);
            Some(median((b.x + 1..b.x + b.fill - 1).map(of).collect()))
        };
        rows.into_iter().filter_map(row).fold(0.0, f64::max)
    };
    let above = beside([b.y - 2, b.y - 3]);
    let below = beside([b.y + b.thick + 1, b.y + b.thick + 2]);
    let small = super::slot::is_small(image, b);
    let hue = if small {
        2 * u32::from(!SMALL_HUE.contains(&hue))
    } else if !FAR_HUE.contains(&hue) {
        2
    } else {
        u32::from(!HUE.contains(&hue))
    };
    // 箱子上的蓝灯：真的血条最亮 236、饱和度 122 以上，灯是 240 以上、101 以下
    let lamp = LAMP * u32::from(value >= 238.0 && saturation < 110.0);
    hue + lamp
        + u32::from(!(if small { SMALL_SATURATION } else { SATURATION }).contains(&saturation))
        + u32::from(uneven > UNEVEN)
        + u32::from(above.min(below) < EDGE)
}

/// 没满的条，右头接着的是盖在上面的图标、字，不是空槽，后面还有没有看不出来；
/// 或者隔一段又露出一样的颜色（2026-12-27 录像：满的条被「C 20」盖住，写成了 50%）。
fn covered_after(image: &Image, b: &HpBar, starts: &[(i32, i32)]) -> bool {
    if b.fill < 2 * b.thick || b.shield > 0 || 40 * b.fill >= 39 * b.total {
        return false;
    }
    let Some(strip) = Strip::new(image, b.y, b.thick) else {
        return false;
    };
    let end = b.x + b.fill;
    let Some(own) = strip.middle(end - 2 * b.thick..end - 2) else {
        return false;
    };
    // 刚掉的血、护盾是白的，不是盖着东西
    let pale = |c: Color| c.into_iter().fold(f64::MAX, f64::min) > 0.7 * brightest(c);
    let over = |x: &i32| {
        let c = strip.at(*x);
        c.is_some_and(|c| brightest(c) > 0.8 * brightest(own) && !pale(c))
    };
    let stop = (end + b.thick).min(b.x + b.total - 1);
    if (end + 1..stop).filter(over).count() >= 2 {
        return true;
    }
    // 另一条正好在后面的不算
    let other =
        |(x, y): &(i32, i32)| (y - b.y).abs() <= b.thick && (end - 2..b.x + b.total).contains(x);
    if starts.iter().any(other) {
        return false;
    }
    super::covered::shows_again(&strip, own, b)
}

/// 蓝条的上边多量了一两行，下面看到的是蓝绿混在一起的那行，技能条就漏了：往下挪一点再看
/// （2026-12-27 用户截图：满的绿条没认出来）。
fn look_lower(image: &Image, b: &mut HpBar) {
    if b.kind != Kind::Operator || b.skill.is_some() || b.thick < 5 {
        return;
    }
    let clear = |down: i32| {
        let at = super::Rect {
            x: b.x,
            y: b.y + down,
            w: b.fill,
            h: b.thick,
        };
        let s = super::operators::skill_under(image, at)?;
        let strip = Strip::new(image, at.y + b.thick, b.thick)?;
        let [hue, saturation, _] =
            to_hsv(strip.middle(b.x + 1..b.x + s.fill - 1)?.map(|v| v as u8));
        let hues = if s.active { 14..=26 } else { 31..=44 };
        let real = hues.contains(&hue) && saturation >= 120;
        (real && s.fill >= 2 * b.thick && s.fill <= b.total + 2).then_some((down, s))
    };
    let Some((down, s)) = (0..=2).find_map(clear) else {
        return;
    };
    let mut new = HpBar {
        y: b.y + down,
        skill: Some(super::Skill {
            fill: s.fill.min(b.total),
            ..s
        }),
        sure: false,
        ..*b
    };
    drop_grass(image, &mut new);
    if new.skill.is_some() {
        *b = new;
    }
}

/// 蓝条下面正好有草、地砖的绿边，像是只有一小截的技力。真的技力是平平的一块，颜色也固定：
/// 720 条真的，色相 34～42、饱和度 126 以上、亮度是蓝条的 0.72～0.94，
/// 至少三成是平的（2026-12-27 量）；压缩过的视频会淡一点。
fn drop_grass(image: &Image, b: &mut HpBar) {
    let Some(s) = b.skill.filter(|s| !s.active && 3 * s.fill < b.total) else {
        return;
    };
    if b.thick < 5 || s.fill < 4 {
        return;
    }
    let strips = Strip::new(image, b.y, b.thick).zip(Strip::new(image, b.y + b.thick, b.thick));
    let Some((above, below)) = strips else {
        return;
    };
    let blood = above.middle(b.x + 2..b.x + b.fill.min(s.fill).max(6) - 1);
    let Some((blood, body)) = blood.zip(below.middle(b.x + 1..b.x + s.fill - 1)) else {
        return; // 白字盖着
    };
    let [hue, saturation, _] = to_hsv(body.map(|v| v as u8)).map(f64::from);
    let light = brightest(body) / brightest(blood).max(1.0);
    let rows = b.y + b.thick + 2..b.y + 2 * b.thick - 1;
    let pixels = (b.x + 1..b.x + s.fill - 1).flat_map(|x| rows.clone().map(move |y| (x, y)));
    let inside = |(x, y): &(i32, i32)| *x < image.width as i32 && *y < image.height as i32;
    let flat = |(x, y): &(i32, i32)| {
        let p = image.bgr(*x as usize, *y as usize).map(f64::from);
        apart(p, body) < 0.15 * brightest(body)
    };
    let (all, even) = pixels
        .filter(inside)
        .fold((0, 0), |(n, k), p| (n + 1, k + i32::from(flat(&p))));
    let odd = [
        !(31.0..=44.0).contains(&hue),
        saturation < 112.0,
        !(0.68..=0.97).contains(&light),
        20 * even < 11 * all,
        10 * even < 3 * all,
    ];
    match odd.iter().filter(|o| **o).count() {
        0 => {}
        1 => b.sure = false,
        _ => b.skill = None,
    }
}

#[cfg(test)]
mod tests {
    use super::super::Skill;
    use super::*;

    #[test]
    fn half_of_a_bar_is_not_another_bar() {
        let bar = |x, y, fill, kind, skill: Option<i32>| HpBar {
            x,
            y,
            thick: 7,
            fill,
            total: 125,
            sure: false,
            kind,
            skill: skill.map(|fill| Skill {
                fill,
                active: false,
            }),
            shield: 0,
        };
        let left = |mut bars: Vec<HpBar>| {
            drop_parts(&mut bars);
            bars.iter().map(|b| b.x).collect::<Vec<_>>()
        };
        // 2026-12-28 用户截图：8 号就是 7 号的后半截
        let whole = bar(688, 483, 125, Kind::Operator, Some(118));
        let (skill, blood) = (Kind::Skill { active: false }, Kind::Operator);
        assert_eq!(left(vec![whole, bar(727, 492, 79, skill, None)]), [688]);
        // 血也一样；有把握的不动
        let mut tail = bar(770, 483, 43, blood, None);
        assert_eq!(left(vec![whole, tail]), [688]);
        tail.sure = true;
        assert_eq!(left(vec![whole, tail]), [688, 770]);
        // 两条都有把握的，是同一条认了两遍
        let sure = HpBar {
            sure: true,
            ..whole
        };
        assert_eq!(left(vec![sure, tail]), [688]);
        // 露到外面去的、上下对不上的，是另一条
        for (x, y, fill, kind) in [
            (727, 492, 95, skill),
            (727, 499, 79, skill),
            (727, 485, 79, skill),
            (770, 483, 60, blood),
            (770, 486, 43, blood),
        ] {
            let other = bar(x, y, fill, kind, None);
            assert_eq!(left(vec![whole, other]), [688, x], "{x},{y} {fill}");
        }
    }

    #[test]
    fn red_card_floor_is_not_an_enemy() {
        // 录像里量到的：手牌红底、敌人血条、色相最偏红的一条真血条
        for (color, red) in [
            ([36, 35, 92], true),
            ([26, 46, 102], false),
            ([36, 43, 98], false),
        ] {
            let data: Vec<u8> = color.repeat(200 * 40);
            let bar = HpBar {
                x: 20,
                y: 10,
                thick: 8,
                fill: 100,
                total: 113,
                sure: true,
                kind: Kind::Enemy,
                skill: None,
                shield: 0,
            };
            assert_eq!(
                is_pure_red(&Image::new(&data, 200, 40, 3), &bar),
                red,
                "{color:?}"
            );
        }
    }

    #[test]
    fn a_faint_change_of_color_is_not_the_end() {
        // 第 8 列变了一点点颜色，真正的头在第 40 列；`tail` 是 40 列以后的颜色
        let read = |tail: [u8; 3], others: &[(i32, i32, i32)]| {
            let mut data: Vec<u8> = Vec::new();
            for _ in 0..40 {
                for x in 0..200 {
                    data.extend(match x {
                        20..28 => [33, 49, 97],
                        28..60 => [39, 47, 98],
                        60..120 => tail,
                        _ => [70, 20, 35],
                    });
                }
            }
            let mut bar = HpBar {
                x: 20,
                y: 10,
                thick: 6,
                fill: 8,
                total: 126,
                sure: true,
                kind: Kind::Enemy,
                skill: None,
                shield: 0,
            };
            go_on(&Image::new(&data, 200, 40, 3), &mut bar, others);
            (bar.fill, bar.sure)
        };
        let slot = [70, 20, 35];
        assert_eq!(read(slot, &[(20, 10, 28)]), (40, true));
        // 断得不干脆：不改数，只标黄
        assert_eq!(read([48, 45, 90], &[(20, 10, 28)]), (8, false));
        // 右边接着的是另一条，不动
        assert_eq!(read(slot, &[(20, 10, 28), (30, 10, 60)]), (8, true));
    }

    #[test]
    fn a_pale_tail_still_counts_as_full() {
        // 125 列的干员；`pale` 列以后颜色淡一点，`stop` 列以后没了
        let read = |pale: i32, stop: i32| {
            let mut data: Vec<u8> = Vec::new();
            for _ in 0..40 {
                for x in 0..200 {
                    let x = x - 20;
                    data.extend(if !(0..stop).contains(&x) {
                        [45, 32, 9]
                    } else if x >= pale {
                        [196, 177, 119]
                    } else {
                        [208, 169, 96]
                    });
                }
            }
            let mut bar = HpBar {
                x: 20,
                y: 10,
                thick: 6,
                fill: pale,
                total: 125,
                sure: true,
                kind: Kind::Operator,
                skill: None,
                shield: 0,
            };
            reach_end(&Image::new(&data, 200, 40, 3), &mut bar);
            bar.fill
        };
        assert_eq!(read(123, 125), 125);
        // 真掉了一点血的不动
        assert_eq!(read(122, 122), 122);
    }
}
