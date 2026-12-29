//! 干员的条：浅蓝是血，紧贴在它下面、一样长的是技能条，绿色是技力、橙黄色是技能还剩多久。
//!
//! 下面的颜色是 2026-12-26 从用户两张暂停截图量的。不暂停时色相、饱和度一样，亮度翻倍
//! （同一天用户的 B 站视频截图），所以先把亮度减半，再用同一套颜色。

use super::{
    common_thickness, find_fills, inner_rows, is_letter, level_against_ground, measure, median,
    skip_lost_hp, to_hsv, unletter, without_repeats, Fill, HpBar, Image, Kind, Rect, Skill,
    FINE_REAL, MAX_RATIO, MIN_THICK, UNIFORM_DIFF,
};

type Range = ([u8; 3], [u8; 3]);
/// 在哪种画面里找哪种颜色
type Look = (Light, Range);
const HP: Range = ([92, 84, 92], [106, 160, 126]);
const CHARGE: Range = ([30, 100, 76], [46, 180, 100]);
const ACTIVE: Range = ([17, 195, 92], [26, 255, 124]);
/// 视频压缩后，两条中间有这么多行颜色是混的
const BLUR: usize = 2;
/// 上面已经有蓝条作证的，颜色放宽些：视频压过、盖着特效时会变淡
const CHARGE_LOOSE: Range = ([28, 75, 68], [48, 190, 110]);
const ACTIVE_LOOSE: Range = ([15, 100, 78], [27, 255, 128]);
/// 只有技能条的是半透明的，底下暗的地方跟着暗；已经认出一段、往两头量时才用
const CHARGE_DIM: Range = ([28, 75, 55], [48, 190, 110]);
const ACTIVE_DIM: Range = ([15, 100, 62], [27, 255, 128]);
/// 干员的满条比普通敌人长这么多倍：缩放 100% 是 125 对 104，90% 是 112 对 94
pub const OPERATOR_LONGER: f64 = 1.195;
/// 条短过粗细的这么多倍、旁边又没有另一条作证，多半是别的东西
const CLEAR: usize = 6;
/// 暂停画面里三种颜色都有这么亮的，是「PAUSE」或它糊掉的边；干员的条总有一种颜色暗得多
const LETTER_EDGE: u8 = 80;
/// 弹药类技能的条是一格一格的，中间断开这么宽也算连着
const GAP: usize = 5;

/// 画面暂停时整个暗一半。
#[derive(Clone, Copy, PartialEq, Eq)]
enum Light {
    Paused,
    Running,
}

impl Light {
    /// 暂停时的颜色范围，在这种画面里是多少。
    fn range(self, (low, high): Range) -> Range {
        let up = |[h, s, v]: [u8; 3], more: u8| match self {
            Light::Paused => [h, s, v],
            // 视频压过的更浓一点（量到 169），亮的地方也到顶了（255）
            Light::Running => {
                let v = v.saturating_mul(2).saturating_add(more);
                [h, s.saturating_add(4 * more), v]
            }
        };
        (up(low, 0), up(high, 3))
    }

    /// 从蓝条中间的亮度看是哪种。
    fn of(image: &Image, fill: Rect) -> Light {
        let y = (fill.y + fill.h / 2).clamp(0, image.height as i32 - 1) as usize;
        let xs = fill.x.max(0)..(fill.x + fill.w).min(image.width as i32);
        let all = xs.len();
        let bright = xs.filter(|x| to_hsv(image.bgr(*x as usize, y))[2] >= 150);
        if 2 * bright.count() > all {
            Light::Running
        } else {
            Light::Paused
        }
    }
}

fn in_range([h, s, v]: [u8; 3], (low, high): Range) -> bool {
    (low[0]..=high[0]).contains(&h)
        && (low[1]..=high[1]).contains(&s)
        && (low[2]..=high[2]).contains(&v)
}

/// 中间几行大多是这种颜色。「PAUSE」有点透，盖住的地方看底下的颜色。
fn column_is(image: &Image, x: usize, rows: std::ops::Range<usize>, look: Look) -> bool {
    let all = rows.len();
    let (light, range) = look;
    let range = light.range(range);
    let (mut same, mut blurred) = (0, 0);
    // 旁边真有字，才可能是字糊掉的边
    let by_letter = |y: usize| {
        let ys = y.saturating_sub(3)..(y + 4).min(image.height);
        let mut near =
            ys.flat_map(|y| [x.saturating_sub(2), x, (x + 2).min(image.width - 1)].map(|x| (x, y)));
        near.any(|(x, y)| is_letter(image.bgr(x, y)))
    };
    for y in rows {
        let p = image.bgr(x, y);
        let under = || is_letter(p) && in_range(to_hsv(unletter(p)), range);
        if in_range(to_hsv(p), range) || light == Light::Paused && under() {
            same += 1;
        } else if light == Light::Paused && p.iter().all(|v| *v >= LETTER_EDGE) && by_letter(y) {
            blurred += 1; // 字的边算不出底下是什么，看别的行
        }
    }
    same > 0 && 2 * same > all - blurred
}

/// 暂停后的画面不会这么亮：是盖在上面的「PAUSE」。
fn column_covered(image: &Image, x: usize, rows: std::ops::Range<usize>) -> bool {
    let all = rows.len();
    let white = rows.filter(|y| image.bgr(x, *y).iter().all(|v| *v >= 118));
    2 * white.count() > all
}

fn middle(y: usize, h: usize) -> std::ops::Range<usize> {
    y + h / 3..y + h - h / 3
}

/// 红色的伤害数字盖在上面（2026-12-26 用户的视频截图）。
fn column_digit(image: &Image, x: usize, rows: std::ops::Range<usize>, light: Light) -> bool {
    let all = rows.len();
    let bright = if light == Light::Running { 140 } else { 70 };
    let red = rows.filter(|y| {
        let [h, s, v] = to_hsv(image.bgr(x, *y));
        (h <= 10 || h >= 172) && s >= 130 && v >= bright
    });
    // 笔画细、边上又糊，有三分之一是红的就算
    3 * red.count() >= all.max(1)
}

/// 从第 `x` 列往一边走，走到这种颜色的头；盖着字的地方跳过去。返回最后一列，和头是不是挨着字。
///
/// 伤害数字后面还是这种颜色才算跳过去了，免得接到别的东西上。
fn walk(
    image: &Image,
    x: usize,
    right: bool,
    rows: &std::ops::Range<usize>,
    look: Look,
    limit: usize,
) -> (usize, bool) {
    let (mut end, mut gap, mut covered) = (x, 0, false);
    // 从 `end` 起走过了几列、其中几列是数字
    let (mut passed, mut digits) = (0, 0);
    // 几个数字连着、叠着，最多这么宽
    let widest = 7 * rows.len().max(1) * 3;
    for d in 1..=limit {
        let at = if right { x + d } else { x.wrapping_sub(d) };
        if at >= image.width {
            break;
        }
        passed += 1;
        if column_is(image, at, rows.clone(), look) {
            if gap <= GAP || 3 * digits >= passed {
                (end, gap, covered) = (at, 0, false);
                (passed, digits) = (0, 0);
            }
            continue;
        }
        if look.0 == Light::Paused && column_covered(image, at, rows.clone()) {
            covered = true;
            passed -= 1; // 「PAUSE」多宽都能跳
            continue;
        }
        if column_digit(image, at, rows.clone(), look.0) {
            covered |= gap <= GAP;
            digits += 1;
        } else {
            gap += 1;
        }
        if passed > widest || (gap > GAP && digits == 0 && passed > 2 * GAP) {
            break;
        }
    }
    (end, covered)
}

fn longest(h: usize) -> usize {
    // 量出来 3 像素粗的，真正可能快到 4（1280×800 里满条 75 像素）
    (MAX_RATIO * OPERATOR_LONGER * h.max(4) as f64) as usize + 1
}

/// 蓝条下面那一条。看不到颜色（没有技能，或刚好是空的）就返回 `None`。
pub(super) fn skill_under(image: &Image, fill: Rect) -> Option<Skill> {
    skill_rows(image, fill, false)
}

/// `thorough`：下面每一行都看，要最长的；不然找到就算。
fn skill_rows(image: &Image, fill: Rect, thorough: bool) -> Option<Skill> {
    let light = Light::of(image, fill);
    let h = usize::try_from(fill.h).ok()?.max(3);
    let (x, y) = (
        usize::try_from(fill.x).ok()?,
        usize::try_from(fill.y).ok()? + h,
    );
    // 蓝和橙混在一起会发绿，像技力，所以先把橙的找一遍；画面放大了混色的行也更多
    let deep = BLUR.max(h / 3);
    let ranges = [(ACTIVE_LOOSE, true), (CHARGE_LOOSE, false)];
    let tries = ranges
        .into_iter()
        .flat_map(|r| (0..=deep).map(move |down| (down, r)));
    let mut longest_seen: Option<Skill> = None;
    for (down, (mut range, active)) in tries {
        if active && light == Light::Running {
            range.0[0] -= 2; // 视频里不暂停的，下边一行更红一点（量到 13）
        }
        if y + down + h > image.height {
            continue;
        }
        let rows = middle(y + down, h);
        let first = (x.saturating_sub(1)..(x + h + 2).min(image.width))
            .find(|at| column_is(image, *at, rows.clone(), (light, range)));
        if let Some(start) = first {
            // 条粗量细了的话，按粗细算的最长会不够（2026-12-26 用户截图：满条 309，走到 234 就停了）；
            // 走到颜色断开为止，多出整条的部分由显示的地方截掉
            let (end, _) = walk(image, start, true, &rows, (light, range), 3 * longest(h));
            let end = same_beyond(image, (start, end), &rows, active, 3 * longest(h));
            let end = without_glow(image, (start, end), &rows);
            let skill = Skill {
                fill: (end + 1 - x.min(end)) as i32,
                active,
            };
            // 条太细时，紧挨着蓝条的那行是混色，常有一小截碰巧像；每一行都看，要最长的
            if !thorough {
                // 橙的只有一两格：可能是绿条最左边那列和沙地混出来的，再看看有没有长的绿条
                let tiny = |s: &Skill| s.fill <= h as i32;
                match longest_seen {
                    None if active && tiny(&skill) => longest_seen = Some(skill),
                    Some(_) if active && tiny(&skill) => {}
                    Some(_) if !active && skill.fill < 2 * h as i32 => {}
                    _ => return Some(skill),
                }
                continue;
            }
            let better = |s: Skill| {
                // 橙的先看：蓝和橙混在一起会发绿，绿的再长也不算
                skill.active == s.active && skill.fill > s.fill
                    || skill.active != s.active && s.fill <= 3 * h as i32
            };
            if longest_seen.is_none_or(better) {
                longest_seen = Some(skill);
            }
        }
    }
    longest_seen
}

/// 右头外面沾了一点条的颜色、可是暗得多的几列是空槽，不算
/// （2026-12-27 用户截图：122 量成 124，写成了满的）。
fn without_glow(
    image: &Image,
    (start, end): (usize, usize),
    rows: &std::ops::Range<usize>,
) -> usize {
    let bright = |x: usize| {
        let of = |y: usize| f64::from(*image.bgr(x, y).iter().max().unwrap_or(&0));
        median(rows.clone().map(of).collect())
    };
    let usual = median((start..=end).map(bright).collect());
    let first = end.saturating_sub(rows.len().max(3)).max(start);
    let last = (first..=end).rev().find(|x| bright(*x) >= 0.5 * usual);
    last.unwrap_or(end)
}

/// 视频里的条偏暗，有时只有头一两列够亮，走过去就停了；右边还是一样的颜色，就接着走到头
/// （2026-12-26 用户截图：技力 75% 读成了 1%）。空槽暗得多，不会走进去。
fn same_beyond(
    image: &Image,
    (start, end): (usize, usize),
    rows: &std::ops::Range<usize>,
    active: bool,
    limit: usize,
) -> usize {
    let color = |x: usize| {
        let of = |k: usize| {
            rows.clone()
                .map(|y| u32::from(image.bgr(x, y)[k]))
                .sum::<u32>()
        };
        [0, 1, 2].map(|k| (of(k) / rows.len().max(1) as u32) as u8)
    };
    let bright = |p: [u8; 3]| u32::from(p[0].max(p[1]).max(p[2]));
    let next = end + 3;
    if rows.is_empty() || next >= image.width {
        return end;
    }
    let seed = color(next);
    let alike = |x: usize| {
        let p = color(x);
        kind_at(super::to_hsv(p)) == Some(Kind::Skill { active })
            && (0..3).all(|k| p[k].abs_diff(seed[k]) <= 28)
    };
    // 和条里面比：最后一列常是和空槽混在一起的
    let inside = color(end.saturating_sub(2).max(start));
    if 5 * bright(seed) < 4 * bright(inside) || !(end + 1..=next).skip(1).all(alike) {
        return end;
    }
    let (mut last, stop) = (next, (end + limit).min(image.width));
    for x in next..stop {
        if alike(x) {
            last = x;
        } else if x - last > GAP {
            break;
        }
    }
    last
}

/// 人标的这一段是不是干员的条。
pub(super) fn kind_at(hsv: [u8; 3]) -> Option<Kind> {
    let [h, s, v] = hsv;
    match h {
        88..=108 if s >= 70 && v >= 75 => Some(Kind::Operator),
        28..=48 if s >= 80 && v >= 62 => Some(Kind::Skill { active: false }),
        17..=27 if s >= 160 && v >= 78 => Some(Kind::Skill { active: true }),
        _ => None,
    }
}

/// 蓝条大多多粗：没有敌人可比时用。
pub(super) fn thickness(image: &Image, region: (usize, usize, usize, usize)) -> Option<f64> {
    let mut all = pieces(image, region, (Light::Paused, HP), false);
    all.extend(pieces(image, region, (Light::Running, HP), false));
    common_thickness(&all)
}

fn pieces(
    image: &Image,
    region: (usize, usize, usize, usize),
    look: Look,
    fine: bool,
) -> Vec<Fill> {
    // 亮一倍，同一条里的颜色差得也大一倍
    let uneven = match look.0 {
        Light::Paused => UNIFORM_DIFF,
        Light::Running => 2.0 * UNIFORM_DIFF,
    };
    let range = look.0.range(look.1);
    without_repeats(find_fills(image, region, &[range], uneven, fine))
}

/// 上下两边都和条的颜色断开；草地、按钮只有一边断开，或两边都是同一种颜色。
pub(super) fn stands_out(image: &Image, f: &Fill) -> bool {
    let middle = f.y + f.h / 2;
    // 条的边是糊的，量出来的粗细会差一两行，往外多看两行
    let differs = |y: usize| {
        let xs = f.x..f.x + f.w;
        let far = |x: &usize| {
            let [a, b] = [middle, y].map(|y| {
                let p = image.bgr(*x, y);
                if is_letter(p) {
                    unletter(p)
                } else {
                    p
                }
            });
            (0..3).any(|c| a[c].abs_diff(b[c]) > 25)
        };
        10 * xs.filter(far).count() >= 9 * f.w
    };
    let above = (2..=4).any(|d| f.y >= d && differs(f.y - d));
    above && (1..=3).any(|d| f.y + f.h + d < image.height && differs(f.y + f.h + d))
}

/// 两头都是竖直的边：每一行都在同一处变颜色。叶子、箭头的头是斜的、弯的。
fn straight_ends(image: &Image, f: &Fill) -> bool {
    let end = f.x + f.w;
    if f.x < 3 || end + 2 >= image.width {
        return false;
    }
    let edge = |inside: usize, outside: usize| {
        let rows = inner_rows(f).filter(|y| {
            let (a, b) = (image.bgr(inside, *y), image.bgr(outside, *y));
            is_letter(a) || is_letter(b) || (0..3).any(|c| a[c].abs_diff(b[c]) > 25)
        });
        rows.count()
    };
    // 右头外面可能正好有颜色差不多的东西，大半行对得上就行
    let all = inner_rows(f).len();
    edge(f.x + 2, f.x - 3) == all && 2 * edge(end - 3, end + 2) > all
}

/// 被字盖断的接回一条。返回接好的，和右头是不是还挨着字。
fn joined(image: &Image, fills: Vec<Fill>, look: Look) -> Vec<(Fill, bool)> {
    let mut all: Vec<(Fill, bool)> = Vec::new();
    // 左右紧挨着、有一定长度的另一段
    let beside = |a: &Fill, b: &Fill| {
        let end = a.x + a.w;
        a.y.abs_diff(b.y) <= 2 && (end..=end + GAP).contains(&b.x)
    };
    let long = |f: &Fill| f.w >= CLEAR * f.h.max(MIN_THICK);
    for f in fills.iter().copied() {
        let rows = middle(f.y, f.h);
        let (left, _) = walk(image, f.x, false, &rows, look, longest(f.h));
        let (right, hidden) = walk(image, f.x + f.w - 1, true, &rows, look, longest(f.h));
        let new = Fill {
            x: left,
            w: right + 1 - left,
            ..f
        };
        let same = |(o, _): &(Fill, bool)| {
            o.y.abs_diff(new.y) <= 2 && o.x.abs_diff(new.x) <= 2 && o.w.abs_diff(new.w) <= 3
        };
        if new.w <= longest(new.h) {
            if !all.iter().any(same) {
                all.push((new, hidden));
            }
            continue;
        }
        // 接起来比整条还长：是左右紧挨着的两名干员（2026-12-26 用户截图），各算各的；
        // 右头可能被下一条压着，看不准。技能条不这么拆，网页的播放进度条也像
        let pressed = fills.iter().any(|n| long(n) && beside(&f, n));
        let after = fills.iter().any(|n| long(n) && beside(n, &f));
        let known = |(o, _): &(Fill, bool)| o.y.abs_diff(f.y) <= 2 && o.x.abs_diff(f.x) <= 2;
        if look.1 == HP && (pressed || after) && !all.iter().any(known) {
            all.push((f, pressed));
        }
    }
    all
}

/// `enemy` 是同一画面里小怪的血条多粗；干员的和它差不多。
/// `usual` 是按小怪算的，干员的整条该多长；`elsewhere` 是框里看不出来时，去别处找的。
pub(super) fn find(
    image: &Image,
    region: (usize, usize, usize, usize),
    enemy: Option<f64>,
    usual: Option<usize>,
    elsewhere: &dyn Fn() -> Option<usize>,
    fine: bool,
) -> Vec<HpBar> {
    let length = |bars: &[HpBar]| length_of(bars, usual).or_else(elsewhere);
    let mut bars = find_in(image, region, enemy, &length, Light::Paused, fine);
    bars.extend(find_in(image, region, enemy, &length, Light::Running, fine));
    // 认不认得出还照原来的，只有报数的时候才细看
    for b in bars.iter_mut().filter(|b| b.thick <= 4) {
        let at = Rect {
            x: b.x,
            y: b.y,
            w: b.fill,
            h: b.thick,
        };
        if b.skill.is_some() {
            b.skill = skill_rows(image, at, true).or(b.skill);
        }
    }
    one_each(bars)
}

/// 同一条有时错开几行认出两遍（特效盖着时，2026-12-26 用户截图），只留一条：
/// 先留看得清的，再留粗细和别的条更像的。
fn one_each(bars: Vec<HpBar>) -> Vec<HpBar> {
    let mut heights: Vec<i32> = bars.iter().map(|b| b.thick).collect();
    heights.sort_unstable();
    let usual = heights.get(heights.len() / 2).copied().unwrap_or(0);
    let mut order: Vec<usize> = (0..bars.len()).collect();
    order.sort_by_key(|i| (!bars[*i].sure, bars[*i].thick.abs_diff(usual)));
    let mut kept: Vec<usize> = Vec::new();
    for i in order {
        let b = &bars[i];
        let same = |o: &HpBar| {
            let near = b.thick.max(o.thick);
            (b.kind == Kind::Operator) == (o.kind == Kind::Operator)
                && (b.y - o.y).abs() < near
                && (b.x - o.x).abs() <= near
        };
        if !kept.iter().any(|k| same(&bars[*k])) {
            kept.push(i);
        }
    }
    kept.sort_unstable();
    kept.into_iter().map(|i| bars[i]).collect()
}

fn find_in(
    image: &Image,
    region: (usize, usize, usize, usize),
    enemy: Option<f64>,
    length: &dyn Fn(&[HpBar]) -> Option<usize>,
    light: Light,
    fine: bool,
) -> Vec<HpBar> {
    let hp_look = (light, HP);
    let alike = |f: &Fill, t: Option<f64>| t.is_none_or(|t| (f.h as f64 - t).abs() <= 2.0);
    let mut hp = joined(image, pieces(image, region, hp_look, fine), hp_look);
    hp.retain(|(f, _)| {
        // 够长、下面又紧贴着技能条的，本身就是证据，不用和敌人比粗细
        let at = Rect {
            x: f.x as i32,
            y: f.y as i32,
            w: f.w as i32,
            h: f.h as i32,
        };
        let proved = || {
            let skill = skill_under(image, at).is_some_and(|s| s.fill >= at.h);
            skill && f.h >= MIN_THICK && f.w >= CLEAR * f.h
        };
        alike(f, enemy) || proved()
    });
    let skills: Vec<(Vec<(Fill, bool)>, bool)> = [(CHARGE, false), (ACTIVE, true)]
        .into_iter()
        .map(|(range, active)| {
            let look = (light, range);
            (
                joined(image, pieces(image, region, look, fine), look),
                active,
            )
        })
        .collect();
    // 蓝条挨着特效、自己找不到的，从下面的技能条往上找
    for (f, _) in skills.iter().flat_map(|s| &s.0) {
        let known = |(o, _): &(Fill, bool)| {
            f.y < o.y + 3 * o.h && o.y < f.y + f.h && f.x < o.x + longest(o.h) && o.x < f.x + f.w
        };
        if f.h < MIN_THICK || f.y < f.h + BLUR || !alike(f, enemy) || hp.iter().any(known) {
            continue;
        }
        let found = (0..=BLUR).find_map(|up| {
            let y = f.y - f.h - up;
            let rows = middle(y, f.h);
            let mut near = f.x.saturating_sub(1)..(f.x + 3).min(image.width);
            let x = near.find(|x| column_is(image, *x, rows.clone(), hp_look))?;
            let (right, hidden) = walk(image, x, true, &rows, hp_look, longest(f.h));
            let w = right + 1 - x;
            Some((Fill { x, y, w, ..*f }, hidden))
        });
        hp.extend(found);
    }
    let fills: Vec<Fill> = hp.iter().map(|f| f.0).collect();
    let read = |f: &Fill, hidden: bool, kind: Kind, skill: Option<Skill>, all: &[Fill]| {
        let real = if f.blurred { FINE_REAL } else { 0.0 };
        let thick = real.max(f.h as f64) * OPERATOR_LONGER;
        // 蓝条下面紧挨着技能条，要越过它才是地面
        let skip = if kind == Kind::Operator { f.h } else { 0 };
        let bar = measure(image, f, thick, all, skip);
        let bar = bar.or_else(|| {
            skill.map(|_| HpBar {
                x: f.x as i32,
                y: f.y as i32,
                thick: f.h as i32,
                fill: f.w as i32,
                total: longest(f.h) as i32,
                sure: false,
                kind,
                skill,
                shield: 0,
            })
        })?;
        let sure = bar.sure && !hidden;
        Some(HpBar {
            sure,
            kind,
            skill,
            ..bar
        })
    };
    // 右头看不准、下面又没有技能条的，先留着，知道整条多长以后再看
    let mut unclear: Vec<(Fill, Kind, Option<Skill>)> = Vec::new();
    // 蓝色比粗细还短的，多半是地砖、图标的边（2026-12-26 用户截图）；右端没看清的，后面看得到空槽才算
    let mut scraps: Vec<(Fill, HpBar)> = Vec::new();
    let mut bars: Vec<HpBar> = hp
        .iter()
        .filter_map(|(f, hidden)| {
            let at = Rect {
                x: f.x as i32,
                y: f.y as i32,
                w: f.w as i32,
                h: f.h as i32,
            };
            let skill = skill_under(image, at);
            let Some(bar) = read(f, *hidden, Kind::Operator, skill, &fills) else {
                unclear.push((*f, Kind::Operator, skill));
                return None;
            };
            // 下面没有技能条作证的，要够长、右端也看得清才算；两条都只有一丁点的多半是碎块
            let ok = match skill {
                Some(s) if s.fill >= bar.thick => bar.fill.max(s.fill) >= 2 * bar.thick,
                // 下面只有一丁点颜色，多半是卡牌立绘里凑巧的；真的条要够长
                Some(_) => f.w >= if bar.sure { CLEAR } else { 2 * CLEAR } * f.h,
                None => bar.sure && f.w >= CLEAR * f.h,
            };
            if !ok {
                unclear.push((*f, Kind::Operator, skill));
            } else if f.w <= f.h && !bar.sure {
                scraps.push((*f, bar));
                return None;
            }
            ok.then_some(bar)
        })
        .collect();
    // 紧挨着的两条，下面的技能条也接在一起，只算到下一条开始的地方
    let starts: Vec<(i32, i32)> = bars.iter().map(|b| (b.x, b.y)).collect();
    for b in &mut bars {
        let end = b.x + b.fill;
        let near =
            |(x, y): &&(i32, i32)| (y - b.y).abs() <= 2 && (end..=end + GAP as i32).contains(x);
        let next = starts.iter().filter(near).map(|n| n.0).min();
        if let (Some(x), Some(s)) = (next, &mut b.skill) {
            s.fill = s.fill.min(x - b.x);
        }
    }
    // 有的装置只有技能条
    let thick = common_thickness(&fills).or(enemy);
    for (found, active) in skills {
        let alone: Vec<(Fill, bool)> = found
            .into_iter()
            .filter(|(f, _)| {
                let (x, y) = (f.x as i32, f.y as i32);
                let under = |b: &HpBar| {
                    (b.x - 3..b.x + b.total).contains(&x) && (b.y..b.y + 3 * b.thick).contains(&y)
                };
                f.h > MIN_THICK && f.w >= CLEAR * f.h && !bars.iter().any(under) && alike(f, thick)
            })
            .collect();
        let fills: Vec<Fill> = alone.iter().map(|f| f.0).collect();
        for (f, hidden) in &alone {
            let kind = Kind::Skill { active };
            let bar = read(f, *hidden, kind, None, &fills);
            // 右头和地面一样黑、看不出来的，够长也算，标成没看清
            match bar.filter(|b| b.sure || (f.w >= 2 * CLEAR * f.h && stands_out(image, f))) {
                Some(b) => bars.push(b),
                None => unclear.push((*f, kind, None)),
            }
        }
    }
    // 不暂停的画面不放宽，没有要核对的就不用算
    let nothing_left = unclear.is_empty() && scraps.is_empty();
    if light == Light::Running && nothing_left && bars.iter().all(|b| b.sure) {
        return bars;
    }
    let Some(guess) = length(&bars) else {
        return bars;
    };
    // 只有技能条的是半透明的，底下暗的地方颜色也暗，用宽一点的颜色把它量全
    let whole_fill = |f: &Fill, active: bool| {
        if light == Light::Running {
            return *f;
        }
        let dim = if active { ACTIVE_DIM } else { CHARGE_DIM };
        let loose = if active { ACTIVE_LOOSE } else { CHARGE_LOOSE };
        let mut tries = [dim, loose]
            .into_iter()
            .map(|r| longer(image, f, (light, r)));
        tries.find(|new| 12 * new.w <= 13 * guess).unwrap_or(*f)
    };
    let known: Vec<Fill> = bars
        .iter()
        .map(fill_of)
        .chain(unclear.iter().map(|u| u.0))
        .collect();
    // 不暂停的画面太亮，草地、栏杆的颜色也像（2026-12-26 录像），只在暂停画面里放宽
    let paused = light == Light::Paused;
    for active in [false, true].into_iter().filter(|_| paused) {
        let look = (light, if active { ACTIVE_LOOSE } else { CHARGE_LOOSE });
        for (f, _) in joined(image, pieces(image, region, look, fine), look) {
            if f.h >= MIN_THICK && !known.iter().any(|k| touching(k, &f)) {
                unclear.push((f, Kind::Skill { active }, None));
            }
        }
    }
    unclear.retain_mut(|(f, kind, _)| {
        if let Kind::Skill { active } = *kind {
            *f = whole_fill(f, active);
            return f.w >= CLEAR * f.h && stands_out(image, f);
        }
        f.w >= CLEAR * f.h && stands_out(image, f)
    });
    // 粗细要和认出来的一样，两头要齐
    let mut heights: Vec<i32> = bars.iter().map(|b| b.thick).collect();
    heights.sort_unstable();
    let usual_thick = heights.get(heights.len() / 2).map_or(0, |h| *h as usize);
    unclear.retain(|(f, ..)| 3 * f.h >= 2 * usual_thick && straight_ends(image, f));
    for b in &mut bars {
        if let Kind::Skill { active } = b.kind {
            let f = whole_fill(&fill_of(b), active);
            (b.x, b.fill) = (f.x as i32, f.w as i32);
            b.total = b.total.max(b.fill);
        }
    }
    let seen = bars.iter().map(|b| b.fill as usize);
    let whole = full_length(seen, guess).unwrap_or(guess);
    for b in bars.iter_mut().filter(|b| !b.sure) {
        let f = fill_of(b);
        if 40 * b.total.abs_diff(whole as i32) as usize > whole && fits(image, &f, whole, b.kind) {
            b.total = whole.max(f.w) as i32;
        }
    }
    for (f, bar) in scraps {
        if fits(image, &f, whole, Kind::Operator) {
            bars.push(HpBar {
                total: whole as i32,
                sure: false,
                ..bar
            });
        }
    }
    unclear.sort_by_key(|(_, kind, _)| *kind != Kind::Operator);
    for (f, kind, skill) in unclear {
        // 干员蓝条下面那条已经算在它里面了，不能再单独认一遍；紧挨在上面的是朝向箭头
        let taken = |b: &HpBar| {
            let thick = b.thick as usize;
            let (up, deep) = match b.kind {
                Kind::Operator => (2 * thick, 5 * thick),
                _ => (0, thick),
            };
            let area = Fill {
                y: (b.y as usize).saturating_sub(up),
                w: b.total as usize,
                h: deep,
                ..fill_of(b)
            };
            touching(&area, &f)
        };
        if !bars.iter().any(taken) && fits(image, &f, whole, kind) {
            bars.push(HpBar {
                x: f.x as i32,
                y: f.y as i32,
                thick: f.h as i32,
                fill: f.w.min(whole) as i32,
                total: whole as i32,
                sure: false,
                kind,
                skill,
                shield: 0,
            });
        }
    }
    bars
}

fn fill_of(b: &HpBar) -> Fill {
    Fill {
        x: b.x as usize,
        y: b.y as usize,
        w: b.fill as usize,
        h: b.thick as usize,
        stacked: false,
        blurred: false,
    }
}

fn touching(a: &Fill, b: &Fill) -> bool {
    a.x < b.x + b.w && b.x < a.x + a.w && a.y < b.y + b.h && b.y < a.y + a.h
}

/// 两头接着往外量。
fn longer(image: &Image, f: &Fill, look: Look) -> Fill {
    let rows = middle(f.y, f.h);
    let left = walk(image, f.x, false, &rows, look, longest(f.h)).0;
    let right = walk(image, f.x + f.w - 1, true, &rows, look, longest(f.h)).0;
    Fill {
        x: left,
        w: right + 1 - left,
        ..*f
    }
}

/// 最常见的长度，和有几条是这么长。
fn common(mut all: Vec<usize>) -> Option<(usize, usize)> {
    all.sort_unstable();
    let near = |a: usize, b: usize| 40 * a.abs_diff(b) <= a.max(b);
    let same = |t: usize| all.iter().copied().filter(move |o| near(*o, t));
    let most = all.iter().copied().max_by_key(|t| same(*t).count())?;
    let n = same(most).count();
    same(most).nth(n / 2).map(|t| (t, n))
}

/// 同一画面里干员的条都一样长：右头看清了的里面最常见的长度，至少要两条；不然用按小怪算的。
fn guess_length(bars: &[HpBar], usual: Option<usize>) -> Option<usize> {
    let sure = bars.iter().filter(|b| b.sure);
    let measured = common(sure.map(|b| b.total as usize).collect());
    let agreed = measured.filter(|m| m.1 >= 2).map(|m| m.0);
    agreed.or(usual).or(measured.map(|m| m.0))
}

/// 同一画面里干员的整条多长，看不出来就是 `None`。
pub(super) fn length_of(bars: &[HpBar], usual: Option<usize>) -> Option<usize> {
    let ours = bars.iter().filter(|b| b.kind != Kind::Enemy);
    let ours: Vec<HpBar> = ours.copied().collect();
    let fills = || ours.iter().map(|b| b.fill as usize);
    if let Some(guess) = guess_length(&ours, usual) {
        return full_length(fills(), guess).or(Some(guess));
    }
    // 都没看清，可是有两条颜色又长又一样长的，那就是满的
    let long = ours.iter().filter(|b| b.fill >= 14 * b.thick);
    let same = common(long.map(|b| b.fill as usize).collect());
    same.filter(|c| c.1 >= 2).map(|c| c.0)
}

/// 有两条以上颜色一样长、又和估的差不多，那就是满的：比量右头准。
fn full_length(fills: impl Iterator<Item = usize>, guess: usize) -> Option<usize> {
    let near = fills.filter(|w| 12 * w.abs_diff(guess) <= guess).collect();
    common(near).filter(|c| c.1 >= 2).map(|c| c.0)
}

/// 从左头量出整条那么长，条后面的灰底对不对得上：右头里面比地面暗，外面不暗。
pub(super) fn fits(image: &Image, f: &Fill, whole: usize, kind: Kind) -> bool {
    let slack = (whole / 40).max(2);
    if f.w > whole + slack || f.x + whole + 2 * f.h >= image.width {
        return false;
    }
    if f.w + slack >= whole {
        return stands_out(image, f); // 满的：正好和别的条一样长
    }
    let skip = if kind == Kind::Operator { f.h } else { 0 };
    let level = level_against_ground(image, f, f.x + whole + 2 * f.h, skip);
    let start = skip_lost_hp(image, f, f.x + whole + 2 * f.h);
    if start.abs_diff(whole) <= slack && start > f.w {
        return true; // 后面是刚掉的血，正好到整条的头
    }
    let rows = inner_rows(f);
    let clear = |x: &usize| !column_covered(image, f.x + *x, rows.clone());
    let middle = |xs: std::ops::Range<usize>| {
        let seen: Vec<f64> = xs.filter(clear).map(|x| level[x]).collect();
        (seen.len() >= 3).then(|| median(seen))
    };
    let slot = middle((start + 1).max(whole.saturating_sub(3 * f.h))..whole - 1);
    let out = middle(whole + 2..whole + 2 * f.h);
    if let (Some(slot), Some(out)) = (slot, out) {
        if slot <= -0.12 && slot - out <= -0.15 {
            return true;
        }
    }
    // 上下的地面花的时候，看右头那一道坎：里面是平平的灰底，一出去就亮了
    let log = |x: usize| (image.column_mean(f.x + x, rows.clone()) + 3.0).ln();
    let far = whole + 6;
    if start + 8 > whole || (whole - 8..far).any(|x| !clear(&x)) {
        return false;
    }
    let inside: Vec<f64> = (whole - 8..whole - 3).map(log).collect();
    let (low, high) = inside
        .iter()
        .fold((f64::MAX, f64::MIN), |(l, h), v| (l.min(*v), h.max(*v)));
    let outside = median((whole + 2..far).map(log).collect());
    high - low <= 0.12 && high - outside <= -0.2
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_bar_read_twice_is_kept_once() {
        // 2026-12-26 用户截图的日志：(184,867) 和 (184,870) 是同一条
        let bar = |x, y, thick, total, kind| HpBar {
            x,
            y,
            thick,
            fill: total,
            total,
            sure: false,
            kind,
            skill: None,
            shield: 0,
        };
        let bars = vec![
            bar(422, 468, 6, 112, Kind::Operator),
            bar(184, 870, 4, 115, Kind::Operator),
            bar(184, 867, 6, 112, Kind::Operator),
            bar(363, 708, 6, 112, Kind::Operator),
        ];
        let kept: Vec<(i32, i32)> = one_each(bars).iter().map(|b| (b.x, b.y)).collect();
        assert_eq!(kept, [(422, 468), (184, 867), (363, 708)]);
    }
}
