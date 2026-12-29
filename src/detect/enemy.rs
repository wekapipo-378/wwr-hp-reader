//! 标黄的敌人血条，两头和空槽再核对一遍，都对得上的算有把握。
//!
//! 三样各看各的：红色从中间往两边走到头，两头都断得干脆；从左头数一整条的长度，
//! 那里正好是空槽的尽头；空槽比上下的背景暗。
//! 数是 2026-12-28 拿录像里一千七百多条敌人血条试出来的：有把握的四百多条过得了，没有一条挪过两像素；
//! 标黄转过来的都放大看过。

use super::bullet::is_over;
use super::screen::lengths_in;
use super::{median, HpBar, Image, Kind, OPERATOR_LONGER};
use std::ops::Range;

pub(super) type Color = [f64; 3];
pub(super) type Test = fn(Color) -> bool;

/// 两头里外至少差这么多（亮度的对数）。
const CLEAR: f64 = 0.3;
/// 看不出空槽尽头的，两头要差这么多。
const SHARP: f64 = 0.45;
/// 空槽尽头，外面比里面至少亮这么多。
const SLOT_ENDS: f64 = 0.25;

pub(super) fn bright(c: Color) -> f64 {
    c[0].max(c[1]).max(c[2])
}

pub(super) fn middle(all: &[Color]) -> Color {
    [0, 1, 2].map(|i| median(all.iter().map(|c| c[i]).collect()))
}

/// 血条的橙红，暗的也算。
pub(super) fn red([b, g, r]: Color) -> bool {
    r >= 45.0 && r >= 1.55 * g && r >= 1.7 * b && g >= 0.75 * b
}

fn alike(c: Color, m: Color) -> bool {
    let slack = (0.15 * bright(m)).max(10.0);
    (0..3).all(|i| (c[i] - m[i]).abs() <= slack)
}

/// 不管明暗，只比是不是一种颜色。
pub(super) fn tint(a: Color, b: Color, slack: f64) -> bool {
    let part = |c: Color, i: usize| c[i] / bright(c).max(1.0);
    (0..3).all(|i| (part(a, i) - part(b, i)).abs() <= slack)
}

/// 几行压成一行，每列每种颜色取中间的。`from` 是第一列在画面里的位置。
pub(super) struct Line {
    from: i32,
    cells: Vec<Color>,
}

impl Line {
    pub(super) fn new(image: &Image, columns: &Range<i32>, rows: Range<i32>) -> Self {
        let one = |x: i32| {
            let of = |y: i32| image.bgr(x as usize, y as usize).map(f64::from);
            middle(&rows.clone().map(of).collect::<Vec<_>>())
        };
        Self {
            from: columns.start,
            cells: columns.clone().map(one).collect(),
        }
    }

    pub(super) fn at(&self, x: i32) -> Option<Color> {
        let i = usize::try_from(x - self.from).ok()?;
        self.cells.get(i).copied()
    }

    /// `columns` 这几列平均多亮。
    pub(super) fn light(&self, columns: Range<i32>) -> Option<f64> {
        let n = f64::from(columns.end - columns.start);
        let all: Option<Vec<f64>> = columns.map(|x| self.at(x).map(bright)).collect();
        Some((all?.iter().sum::<f64>() / n + 8.0).ln())
    }

    /// 从 `from` 往 `step` 那边走到头，`ok` 说颜色对不对。中间被盖住 `gap` 列以上的不算数。
    pub(super) fn walk(
        &self,
        from: i32,
        (step, limit): (i32, i32),
        gap: i32,
        ok: Test,
    ) -> Option<i32> {
        let mut seen = vec![self.at(from)?];
        let (mut own, mut last, mut x) = (seen[0], from, from + step);
        while (x - from).abs() <= limit {
            let Some(c) = self.at(x) else { break };
            let near = middle(&seen[seen.len().saturating_sub(5)..]);
            if seen.len() == 10 {
                own = middle(&seen);
            }
            if ok(c) && alike(c, near) && tint(c, own, 0.12) {
                seen.push(c);
                last = x;
                x += step;
                continue;
            }
            // 断了：后面三十列里有没有接着的
            let again = (0..=30).map(|gap| x + step * gap).find(|k| {
                let run: Option<Vec<Color>> = (0..4).map(|i| self.at(k + step * i)).collect();
                run.is_some_and(|run| {
                    let next = middle(&run);
                    run.iter().all(|c| ok(*c) && alike(*c, next))
                        && tint(next, near, 0.14)
                        && (0.75..=1.33).contains(&(bright(next) / bright(near)))
                })
            });
            let Some(k) = again else { break };
            if (k - last).abs() > gap {
                return None;
            }
            seen = vec![self.at(k)?];
            last = k;
            x = k + step;
        }
        Some(last)
    }

    /// 最靠边的一列是 `x`，往 `side` 出去每种颜色变多少。
    pub(super) fn change(&self, x: i32, side: i32) -> Option<Color> {
        let pair = |a: i32, b: i32| {
            let (a, b) = (self.at(x + side * a)?, self.at(x + side * b)?);
            Some([0, 1, 2].map(|i| ((a[i] + b[i]) / 2.0 + 8.0).ln()))
        };
        let (inside, outside) = (pair(-1, -2)?, pair(2, 3)?);
        Some([0, 1, 2].map(|i| outside[i] - inside[i]))
    }

    pub(super) fn edge(&self, x: i32, side: i32) -> f64 {
        let change = self.change(x, side).unwrap_or_default();
        change.into_iter().map(f64::abs).fold(0.0, f64::max)
    }
}

/// 重新量 `b`：左头在哪一列、剩多少。有一样对不上就是 `None`。
fn measure(image: &Image, b: &HpBar) -> Option<(i32, i32)> {
    let (y, whole) = (b.y, b.total);
    let thick = ((f64::from(whole) * OPERATOR_LONGER / 18.0).round() as i32).max(4);
    let (width, height) = (image.width as i32, image.height as i32);
    if y < 6 || y + 2 * thick + 6 >= height || b.fill < 1 {
        return None;
    }
    let columns = (b.x - whole - 20).max(0)..(b.x + 2 * whole + 30).min(width);
    let line = Line::new(image, &columns, y + 1..y + thick - 1);
    let own = b.x..b.x + b.fill;
    let own: Vec<i32> = own.filter(|x| line.at(*x).is_some_and(red)).collect();
    if own.len() < 3 {
        return None;
    }
    let start = own[own.len() / 2];
    let left = line.walk(start, (-1, whole + 30), 4, red)?;
    let right = line.walk(start, (1, whole + 30), 4, red)? + 1;
    let blood: Vec<Color> = ((right - 20).max(left)..right)
        .filter_map(|x| line.at(x))
        .collect();
    let blood = middle(&blood);
    let level = bright(blood);
    let usual =
        (0.18..=0.42).contains(&(blood[0] / level)) && (0.36..=0.55).contains(&(blood[1] / level));
    let clear = line.edge(left, -1) >= CLEAR && line.edge(right - 1, 1) >= CLEAR;
    // 左头外面暗一些还是红的：是被别的条的空槽压暗的，不是头
    let on = (left - 6..left - 1).filter(|x| {
        let c = line.at(*x);
        c.is_some_and(|c| red(c) && tint(c, blood, 0.12) && bright(c) >= 0.45 * level)
    });
    if !usual || !clear || on.count() >= 3 {
        return None;
    }
    // 差两列的，是头上那一列颜色混了一半，取中间；差一列的照原来的
    let settle = |old: i32, new: i32| match new - old {
        d @ -2..=2 => old + d / 2,
        _ => new,
    };
    if is_stagger(image, (left, right), y + 2, y + thick - 3) {
        return None;
    }
    let (x, stop) = (settle(b.x, left), settle(b.x + b.fill, right));
    let end = x + whole;
    if (end - right).abs() <= 2 {
        // 满的
        return ((right - left - whole).abs() <= 1).then_some((x, whole));
    }
    if right > end || left < 6 || end + 10 >= width {
        return None;
    }
    let up = Line::new(image, &columns, y - 4..y - 1);
    let down = Line::new(image, &columns, y + thick + 1..y + thick + 4);
    // 空槽尽头：外面比里面亮多少，背景本来就有的扣掉
    let ends = |e: i32| {
        let step = |l: &Line| Some(l.light(e + 2..e + 5)? - l.light(e - 4..e - 1)?);
        let behind = step(&up)?.max(step(&down)?).max(0.0);
        Some(step(&line)? - 0.7 * behind)
    };
    let ended = (end - 1..=end + 1).filter_map(ends).any(|e| e > SLOT_ENDS);
    // 掉血留下的白段先跳过去
    let mut from = right + 1;
    let white = |c: Color| c[0].min(c[1]).min(c[2]) >= 0.7 * bright(c) && bright(c) >= 0.8 * level;
    while from < end - 1 && line.at(from).is_some_and(white) {
        from += 1;
    }
    if from - right < 3 {
        from = right + 1;
    }
    let slot: Vec<i32> = (from..end - 1).collect();
    let share = |all: &[i32], ok: &dyn Fn(i32) -> bool| {
        let n = all.iter().filter(|x| ok(**x)).count();
        n as f64 / all.len().max(1) as f64
    };
    let around = |x: i32| Some((bright(up.at(x)?) + 3.0, bright(down.at(x)?) + 3.0));
    let own = |x: i32| line.at(x).map(|c| bright(c) + 3.0);
    let dark =
        |x: i32| matches!((own(x), around(x)), (Some(o), Some((u, d))) if o < 0.9 * u.max(d));
    let on = |x: i32| matches!((own(x), around(x)), (Some(o), Some((u, d))) if o < 0.85 * u.min(d));
    let is_red = |x: i32| line.at(x).is_some_and(red);
    let beyond: Vec<i32> = (end + 2..end + 9).collect();
    // 过了尽头还暗着：同一行叠着两条
    if share(&beyond, &on) > 0.5 {
        return None;
    }
    let found = Some((x, (stop - x).min(whole)));
    if ended && (slot.is_empty() || share(&slot, &dark) > 0.8 && share(&slot, &is_red) <= 0.1) {
        return found;
    }
    // 看不出空槽到哪为止：两头要更干脆，血后面紧跟着掉血的白段，或者明显压暗的一截
    let sharp = line.edge(left, -1) >= SHARP && line.edge(right - 1, 1) >= SHARP;
    let shade = |x: i32| {
        let (Some(o), Some((u, d))) = (own(x), around(x)) else {
            return false;
        };
        let dim = line.at(x).is_some_and(|c| red(c) && tint(c, blood, 0.12)) && o <= 0.72 * level;
        dim || o < 0.88 * u.min(d)
    };
    let next: Vec<i32> = (from..(from + 24).min(end - 1)).collect();
    let shaded = next.len() >= 6 && share(&next, &shade) >= 0.8;
    let lost = from - right >= 4 && from < end - 1;
    let longer = has_skill(image, &columns, (left, y + thick, thick));
    (sharp && (shaded || lost) && !longer).then_some(found)?
}

/// 一头有一截，条的上边或者下边那一行不是红的：上下错开几行叠着的两条，连着量成了一条。
///
/// 2026-12-28 录像：错开 3 行的两个敌人，80% 的写成了满的。
fn is_stagger(image: &Image, (left, right): (i32, i32), top: i32, low: i32) -> bool {
    let color = |x: i32, y: i32| image.bgr(x as usize, y as usize).map(f64::from);
    let most = |c: Color| c.into_iter().fold(0.0, f64::max);
    let level = most(color((left + right) / 2, (top + low) / 2));
    // 半透明的白字盖着的不算（674 张旧画面里有一条满血的被「PAUSE」压着左下角）
    let of = |x: i32, y: i32| {
        let c = color(x, y);
        let least = c.into_iter().fold(f64::MAX, f64::min);
        red(c) || (least >= 0.7 * most(c) && most(c) >= 1.15 * level)
    };
    let ends = [left + 1..left + 9, right - 9..right - 1];
    right - left >= 24
        && ends.iter().any(|xs| {
            let miss = |y: i32| xs.clone().filter(|x| !of(*x, y)).count() >= 7;
            miss(top) != miss(low)
        })
}

/// 正下方是不是有技能条，左头对齐：红血带技能条的单位，整条不是普通敌人那么长。
fn has_skill(image: &Image, columns: &Range<i32>, (x, y, thick): (i32, i32, i32)) -> bool {
    let line = Line::new(image, columns, y + 2..y + thick - 1);
    let warm = |c: Color| {
        let most = c[1].max(c[2]);
        most >= 40.0 && c[0] <= 0.6 * most && c[1] >= 0.55 * most
    };
    let share = |r: Range<i32>| {
        let n = r.len();
        r.filter(|x| line.at(*x).is_some_and(warm)).count() * 10 >= n * 8
    };
    share(x + 2..x + 12) && !share(x - 8..x - 2)
}

/// 标黄的敌人血条再核对一遍，对得上的照量到的摆，算有把握。有把握的不动。
pub fn confirm_enemies(image: &Image, bars: &mut [HpBar]) {
    let all = bars.to_vec();
    let standard = lengths_in(image).map(|l| (l / OPERATOR_LONGER).round() as i32);
    for (i, b) in all.iter().enumerate() {
        let same = |o: &HpBar| o.kind == Kind::Enemy && o.sure && o.total == b.total;
        let usual = standard.contains(&b.total) || all.iter().any(same);
        if b.kind != Kind::Enemy || b.sure || !usual || b.total < 90 {
            continue;
        }
        let Some((x, fill)) = measure(image, b) else {
            continue;
        };
        let after = x + fill..x + b.total;
        let taken = |o: &HpBar| {
            o.sure && o.kind == Kind::Enemy && (o.y - b.y).abs() <= 2 && (o.x - x).abs() <= 2
        };
        if all.iter().any(|o| is_over(o, b, &after) || taken(o)) {
            continue;
        }
        (bars[i].x, bars[i].fill, bars[i].sure) = (x, fill, true);
    }
}

/// 标黄的 `b` 其实是地板、木箱、按钮上的花纹：颜色很匀却不是血条的红，或者上下都没有边。
///
/// 2026-12-28 拿录像里有把握的一千一百条试过，没有一条是这样的。
pub fn is_pattern(image: &Image, b: &HpBar) -> bool {
    let thick = ((f64::from(b.total) * OPERATOR_LONGER / 18.0).round() as i32).max(4);
    let (width, height) = (image.width as i32, image.height as i32);
    let outside = b.x < 0 || b.x + b.fill > width || b.y < 3 || b.y + thick + 2 > height;
    if b.kind != Kind::Enemy || b.sure || b.fill < 8 || outside {
        return false;
    }
    let pixel = |x: i32, y: i32| image.bgr(x as usize, y as usize).map(f64::from);
    let rows = b.y + 1..b.y + thick - 1;
    let inner = b.x + 2..b.x + b.fill - 2;
    let all: Vec<Color> = rows
        .clone()
        .flat_map(|y| inner.clone().map(move |x| pixel(x, y)))
        .collect();
    let own = middle(&all);
    let level = bright(own).max(1.0);
    let apart = |a: Color, b: Color| {
        let most = (0..3).map(|i| (a[i] - b[i]).abs()).fold(0.0, f64::max);
        most / level
    };
    let odd = all.iter().filter(|c| apart(**c, own) >= 0.1).count();
    let even = odd * 5 <= all.len();
    if even && (own[1] > 0.56 * level || own[0] < 0.15 * level) {
        return true;
    }
    let line = Line::new(image, &(b.x..b.x + b.fill), rows);
    let rim = |y: i32| {
        let one = |x: i32| line.at(x).map(|c| apart(pixel(x, y), c));
        median(inner.clone().filter_map(one).collect())
    };
    rim(b.y - 3).max(rim(b.y + thick + 1)) < 0.15
}
