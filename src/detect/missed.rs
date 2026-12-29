//! 最后再找一遍：和画面里已经认出来的条颜色、粗细都一样，却没标出来的，补上，一律算没把握。
//!
//! 2026-12-27 从 360 张录像画面里数漏认：最多的是没有技能条的干员，和紧挨着别的条、只剩一小截的敌人。
//! 它们和同一画面里别的条颜色只差 0～9；红门差 41，壁画差 47。

use super::seen::in_order;
use super::verify::{apart, Color, Strip};
use super::{median, to_hsv, HpBar, Image, Kind, Rect};

/// 和认出来的条颜色差这么多以内才算
const ALIKE: f64 = 10.0;
/// 敌人后面看得见空槽的，颜色差这么多也算：条是半透明的，底下亮一点就差十几
const LOOSE: f64 = 16.0;
/// 找到一段以后往四周量，差这么多以内还算（录像压缩过，一条里也会差十几）
const GROW: f64 = 22.0;
/// 上下要一下子变掉这么多
const EDGE: f64 = 25.0;

struct Like {
    kind: Kind,
    colors: Vec<Color>,
    thick: (i32, i32),
    total: i32,
}

impl Like {
    fn of(image: &Image, bars: &[HpBar], kind: Kind) -> Option<Self> {
        let long = |b: &&HpBar| b.kind == kind && b.fill >= 3 * b.thick && b.thick >= 5;
        let ours: Vec<&HpBar> = bars.iter().filter(long).collect();
        let mut colors: Vec<Color> = Vec::new();
        for b in &ours {
            let strip = Strip::new(image, b.y, b.thick);
            let Some(c) = strip.and_then(|s| s.middle(b.x + 2..b.x + b.fill - 2)) else {
                continue;
            };
            if colors.iter().all(|o| apart(*o, c) > 3.0) {
                colors.push(c);
            }
        }
        let mut totals: Vec<i32> = ours.iter().map(|b| b.total).collect();
        totals.sort_unstable();
        let thick = ours.iter().map(|b| b.thick);
        Some(Self {
            kind,
            thick: ((thick.clone().min()? - 2).max(5), thick.max()? + 1),
            total: *totals.get(totals.len() / 2)?,
            colors,
        })
    }

    fn has(&self, p: [u8; 3], limit: f64) -> bool {
        let p = p.map(f64::from);
        self.colors.iter().any(|c| apart(*c, p) <= limit)
    }
}

/// 暂停变暗以后，门框、地上的线和条的颜色会很接近，要看色相。
///
/// 补出来的 64 条逐条看过：真的干员 97～100、敌人 6～11，假的都在外面，只漏了两条。
fn tinted(body: Color, kind: Kind) -> bool {
    let [hue, saturation, _] = to_hsv(body.map(|v| v as u8)).map(i32::from);
    match kind {
        Kind::Operator => (98..=100).contains(&hue) && (110..=130).contains(&saturation),
        _ => (6..=11).contains(&hue) && saturation >= 145,
    }
}

pub(super) fn add(image: &Image, region: Rect, bars: &mut Vec<HpBar>) {
    for kind in [Kind::Operator, Kind::Enemy] {
        let Some(like) = Like::of(image, bars, kind) else {
            continue;
        };
        let mut found = scan(image, region, &like, bars, false);
        // 从左到右：一条被图标隔成两截时，右边那截算左边那条的
        found.sort_by_key(|b| b.x);
        for b in found {
            if !bars.iter().any(|o| taken(o, &b)) {
                bars.push(b);
            }
        }
        // 只剩一小截的敌人：另外找一遍，前面找到的不受影响
        if kind == Kind::Enemy {
            for b in scan(image, region, &like, bars, true) {
                if !bars.iter().any(|o| taken(o, &b)) {
                    bars.push(b);
                }
            }
        }
    }
}

/// 这个地方已经有一条了。
fn taken(o: &HpBar, b: &HpBar) -> bool {
    let rows = if o.skill.is_some() { 2 } else { 1 } * o.thick;
    let level = b.y < o.y + rows + 1 && o.y < b.y + b.thick + 1;
    level && b.x < o.x + o.total - 3 && o.x < b.x + b.fill - 1
}

/// `short`：找只剩一小截的，颜色放宽，但要看得见后面的空槽。
fn scan(image: &Image, region: Rect, like: &Like, bars: &[HpBar], short: bool) -> Vec<HpBar> {
    let (w, h) = (image.width as i32, image.height as i32);
    let (least, limit) = if short {
        (like.thick.0, LOOSE)
    } else {
        (2 * (like.thick.0 + 1), ALIKE)
    };
    let right = (region.x + region.w).min(w);
    // 颜色像的一段：左头、右头、第几行
    let runs = |y: i32| {
        let mut runs: Vec<(i32, i32, i32)> = Vec::new();
        let mut x = region.x.max(0);
        while x < right {
            let start = x;
            while x < right && like.has(image.bgr(x as usize, y as usize), limit) {
                x += 1;
            }
            if x - start >= least {
                runs.push((start, x, y));
            }
            x += 1;
        }
        runs
    };
    let rows: Vec<i32> = (region.y.max(0)..(region.y + region.h).min(h))
        .step_by(3)
        .collect();
    let runs = in_order(rows.len(), |part| {
        rows[part].iter().flat_map(|y| runs(*y)).collect()
    });
    let mut found: Vec<HpBar> = Vec::new();
    for (start, end, y) in runs {
        let seen = |b: &HpBar| (b.y..b.y + b.thick).contains(&y) && start < b.x + b.fill;
        if !found.iter().any(|b| seen(b) && b.x < end) {
            let bar = outline(image, like, (start, end), y)
                .filter(|b| !short || has_slot(image, (b.x, b.y, b.thick), b.fill, b.total));
            found.extend(bar.filter(|b| !bars.iter().any(|o| taken(o, b))));
        }
    }
    found
}

/// 从一行里的一段量出整条；上下不是平直一刀的、左头不齐的不要。
fn outline(image: &Image, like: &Like, (from, to): (i32, i32), y: i32) -> Option<HpBar> {
    let (w, h) = (image.width as i32, image.height as i32);
    let of = |x: i32, y: i32| image.bgr(x as usize, y as usize).map(f64::from);
    let one = |k: usize| median((from..to).map(|x| of(x, y)[k]).collect());
    let seed = [0, 1, 2].map(one);
    let has = |x: i32, y: i32| apart(of(x, y), seed) <= GROW;
    let row = |y: i32| {
        (0..h).contains(&y) && {
            10 * (from..to).filter(|x| has(*x, y)).count() as i32 >= 8 * (to - from)
        }
    };
    let top = (0..=y).rev().take_while(|y| row(*y)).last()?;
    let bottom = (y..h).take_while(|y| row(*y)).last()? + 1;
    // 头尾各有一行混了背景的颜色，量粗细时差一两行
    let thick = bottom - top;
    if thick < like.thick.0 || thick > like.thick.1 {
        return None;
    }
    let column = |x: i32| 4 * (top..bottom).filter(|y| has(x, *y)).count() as i32 >= 3 * thick;
    // 夹着一两列杂色的接着量
    let more = |x: &i32| column(*x) || column(*x + 1) || column(*x + 2);
    let less = |x: &i32| column(*x) || column(*x - 1) || column(*x - 2);
    let left = (3..from)
        .rev()
        .take_while(less)
        .filter(|x| column(*x))
        .last();
    let end = (to..w - 3).take_while(more).filter(|x| column(*x)).last();
    let (left, end) = (left.unwrap_or(from), end.map_or(to, |x| x + 1));
    let fill = end - left;
    if fill > like.total + 3 || left < 3 || top < 3 || bottom + 2 >= h {
        return None;
    }
    // 每一行都从同一列开始：图标、箭头遮出来的边是斜的
    let first = |y: i32| (left - 3..left + 4).find(|x| has(*x, y) && has(*x + 1, y));
    let straight = (top + 1..bottom - 1).all(|y| first(y).is_some_and(|x| (x - left).abs() <= 1));
    let strip = Strip::new(image, top, thick)?;
    let body = strip.middle(left + 1..end - 1)?;
    let across = |y: i32| {
        let off = (left + 1..end - 1).filter(|x| apart(of(*x, y), body) >= EDGE);
        10 * off.count() as i32 >= 8 * (fill - 2)
    };
    (straight && tinted(body, like.kind) && across(top - 2) && across(bottom + 1)).then_some(
        HpBar {
            x: left,
            y: top,
            thick,
            fill: fill.min(like.total),
            total: like.total,
            sure: false,
            kind: like.kind,
            skill: None,
            shield: 0,
        },
    )
}

/// 颜色后面真有一条空槽：比上下外面都暗，到整条的头为止，再往右又亮了。
pub(super) fn has_slot(
    image: &Image,
    (left, top, thick): (i32, i32, i32),
    fill: i32,
    total: i32,
) -> bool {
    let (w, h) = (image.width as i32, image.height as i32);
    if left + total + 6 >= w || top < 4 || top + thick + 4 >= h || fill + 12 > total {
        return false;
    }
    let light = |x: i32, rows: std::ops::Range<i32>| {
        let n = f64::from(rows.end - rows.start);
        let of = |y: i32| f64::from(*image.bgr(x as usize, y as usize).iter().max().unwrap_or(&0));
        rows.map(of).sum::<f64>() / n
    };
    let slot = |x: i32| light(x, top + 2..top + thick - 2);
    let darker = |x: &i32| {
        let around = light(*x, top - 4..top - 2).min(light(*x, top + thick + 2..top + thick + 4));
        slot(*x) + 3.0 < 0.88 * (around + 3.0)
    };
    let columns = left + fill + 2..left + total - 2;
    let dark = columns.clone().filter(darker).count();
    let mean = |from: i32| (from..from + 3).map(slot).sum::<f64>() / 3.0 + 3.0;
    let ends = (-2..=2).any(|d| mean(left + total + d + 1) > 1.2 * mean(left + total + d - 3));
    10 * dark >= 7 * columns.len() && ends
}
