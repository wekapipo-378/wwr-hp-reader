//! 知道整条多长以后，再照样子找一遍：颜色、粗细、整条长度都是定死的。
//!
//! 条的颜色比例几乎不变，同一张画面里同一种条一样亮；整条的长度也只有一个。
//! 三样都对得上、两头又断得干脆的，才算。数是 2026-12-28 拿放大核对过的四百多条定的。

use super::enemy::{bright, middle, Color};
use super::seen::{by_rows, in_order};
use super::{HpBar, Image, Kind, Rect, OPERATOR_LONGER};
use std::ops::Range;

const ACTIVE: Kind = Kind::Skill { active: true };
const CHARGE: Kind = Kind::Skill { active: false };

/// 一种条的样子：最亮的那种颜色当 1，三种颜色各占多少、允许差多少；平常多亮。
struct Look {
    kind: Kind,
    color: Color,
    slack: Color,
    light: f64,
}

/// 蓝、绿、红的顺序。
const LOOKS: [Look; 4] = [
    Look {
        kind: Kind::Operator,
        color: [1.0, 0.85, 0.50],
        slack: [0.03, 0.09, 0.12],
        light: 222.0,
    },
    Look {
        kind: Kind::Enemy,
        color: [0.28, 0.47, 1.0],
        slack: [0.11, 0.10, 0.03],
        light: 214.0,
    },
    Look {
        kind: CHARGE,
        color: [0.38, 1.0, 0.87],
        slack: [0.16, 0.05, 0.16],
        light: 168.0,
    },
    Look {
        kind: ACTIVE,
        color: [0.08, 0.68, 1.0],
        slack: [0.20, 0.13, 0.03],
        light: 212.0,
    },
];

impl Look {
    /// 颜色对不对，不管多亮。
    fn is(&self, c: Color) -> bool {
        let most = bright(c).max(1.0);
        (0..3).all(|i| (c[i] / most - self.color[i]).abs() <= self.slack[i])
    }
}

/// `c` 像不像这种条的颜色，不管多亮；底下透上来的也算，放宽一些。
pub fn is_like(kind: Kind, c: Color) -> bool {
    let most = bright(c).max(1.0);
    look(kind).is_some_and(|l| (0..3).all(|i| (c[i] / most - l.color[i]).abs() <= 1.6 * l.slack[i]))
}

/// 头断得多干脆才算（亮度的对数，扣掉上下背景本来就有的）。
const EDGE: f64 = 0.3;
/// 断口比这还弱就是没有断口。
const NO_END: f64 = 0.05;
/// 平常最亮的东西也就 255，比这还亮的（按画面压暗了多少算）是盖在上面的字。
const LIT: f64 = 290.0;
/// 盖着半透明白字的头，断口淡得多。
const UNDER_WHITE: f64 = 0.1;
/// 空槽尽头，外面至少比里面亮这么多。
const SLOT_ENDS: f64 = 0.25;

fn look(kind: Kind) -> Option<&'static Look> {
    LOOKS.iter().find(|l| l.kind == kind)
}

/// 认准的一条：`y` 是第一行，`fill` 是剩下的那段。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Fit {
    pub kind: Kind,
    pub x: i32,
    pub y: i32,
    pub fill: i32,
    pub total: i32,
    pub thick: i32,
}

struct Ground<'a> {
    image: &'a Image<'a>,
    thick: i32,
}

impl Ground<'_> {
    /// `x` 这一列、这几行，每种颜色取中间的。
    fn column(&self, x: i32, rows: Range<i32>) -> Color {
        let of = |y: i32| self.image.bgr(x as usize, y as usize).map(f64::from);
        middle(&rows.map(of).collect::<Vec<_>>())
    }

    fn body(&self, y: i32) -> Range<i32> {
        y + 1..y + self.thick - 1
    }

    /// 条的上面、下面（隔开技能条和黑影）各几行。
    fn around(&self, y: i32, near: bool) -> [Range<i32>; 2] {
        let (up, down) = if near { (5, 2) } else { (6, 2) };
        let from = (y + 2 * self.thick + down).min(self.image.height as i32 - 3);
        // 贴着图的上边：上面没有几行可看，只看下面
        let above = if y < up { from } else { y - up };
        [above..above + 3, from..from + 3]
    }

    /// 条最靠边的一列是 `x`，往 `side` 出去断得多干脆；上下的背景也一起变的扣掉。
    fn edge(&self, y: i32, x: i32, side: i32) -> f64 {
        let xs = [x - side, x - 2 * side, x + 2 * side, x + 3 * side];
        if xs.iter().any(|x| !(0..self.image.width as i32).contains(x)) {
            return 0.0;
        }
        let change = |rows: Range<i32>| {
            let c = xs.map(|x| self.column(x, rows.clone()));
            [0, 1, 2].map(|i| {
                ((c[2][i] + c[3][i]) / 2.0 + 8.0).ln() - ((c[0][i] + c[1][i]) / 2.0 + 8.0).ln()
            })
        };
        let own = change(self.body(y));
        let i = (0..3)
            .max_by(|a, b| own[*a].abs().total_cmp(&own[*b].abs()))
            .unwrap_or(0);
        let behind = self
            .around(y, false)
            .map(|r| change(r)[i] * own[i].signum());
        own[i].abs() - behind[0].max(behind[1]).max(0.0)
    }

    /// 从 `x` 往 `side` 迈一列，条的那几行颜色变了多少。
    fn step(&self, y: i32, x: i32, side: i32) -> f64 {
        if x.min(x + side) < 0 || x.max(x + side) >= self.image.width as i32 {
            return 0.0;
        }
        let (a, b) = (
            self.column(x, self.body(y)),
            self.column(x + side, self.body(y)),
        );
        (0..3).map(|i| (a[i] - b[i]).abs()).sum()
    }

    /// 在 `near` 里挑一列当头：迈出去颜色变得最多的；第一个数是断得多干脆。
    fn sharpest(&self, y: i32, near: Range<i32>, x: i32, side: i32) -> (f64, i32) {
        let (_, at) = near
            .map(|c| {
                (
                    self.step(y, c, side) * (1.0 - 0.06 * f64::from((c - x).abs())),
                    c,
                )
            })
            .fold((0.0, x), |a, b| if b.0 > a.0 { b } else { a });
        (self.strength(y, at, side), at)
    }

    /// 头在 `x`（差一列也算）断得多干脆。
    fn strength(&self, y: i32, x: i32, side: i32) -> f64 {
        let all = (x - 1..=x + 1).map(|x| self.edge(y, x, side));
        all.fold(f64::MIN, f64::max)
    }

    fn light(&self, columns: Range<i32>, rows: &Range<i32>) -> f64 {
        let n = f64::from(columns.end - columns.start);
        let sum: f64 = columns.map(|x| bright(self.column(x, rows.clone()))).sum();
        (sum / n + 8.0).ln()
    }

    /// 空槽尽头在 `end`：外面比里面亮多少。
    fn slot_end(&self, y: i32, end: i32) -> f64 {
        let step = |e: i32, rows: &Range<i32>| {
            self.light(e + 2..e + 5, rows) - self.light(e - 4..e - 1, rows)
        };
        let around = self.around(y, true);
        (end - 1..=end + 1)
            .map(|e| {
                let behind = step(e, &around[0]).max(step(e, &around[1])).max(0.0);
                step(e, &self.body(y)) - 0.7 * behind
            })
            .fold(f64::MIN, f64::max)
    }
}

/// 一段一段连着的，中间断开不超过 `gap` 列的算连着。
fn runs(on: &[bool], gap: usize, least: usize) -> Vec<(i32, i32)> {
    let mut all: Vec<(usize, usize, usize)> = Vec::new();
    for (x, _) in on.iter().enumerate().filter(|(_, on)| **on) {
        match all.last_mut() {
            Some((_, end, n)) if x <= *end + gap => (*end, *n) = (x + 1, *n + 1),
            _ => all.push((x, x + 1, 1)),
        }
    }
    let long = all.into_iter().filter(|r| r.2 >= least);
    long.map(|(a, b, _)| (a as i32, b as i32)).collect()
}

/// 画面里现在多亮：暂停时压暗一半。看有把握的条，没有的话不知道。
fn light_of(ground: &Ground, bars: &[HpBar]) -> Option<f64> {
    let mut all: Vec<f64> = bars
        .iter()
        .filter(|b| b.sure && b.fill >= 12)
        .filter_map(|b| {
            let c = (b.x + 3..b.x + b.fill - 3).map(|x| ground.column(x, ground.body(b.y)));
            Some(bright(middle(&c.collect::<Vec<_>>())) / look(b.kind)?.light)
        })
        .collect();
    all.sort_by(f64::total_cmp);
    all.get(all.len() / 2).copied()
}

/// 干员整条 `whole` 那么长的画面里，`region` 里照样子找到的。`bars` 只拿来看多亮。
pub fn find(image: &Image, region: Rect, whole: i32, bars: &[HpBar]) -> Vec<Fit> {
    let thick = (f64::from(whole) / 18.0).round() as i32;
    let (w, h) = (image.width as i32, image.height as i32);
    let ground = Ground { image, thick };
    let level = light_of(&ground, bars);
    let left = region.x.max(0);
    let right = (region.x + region.w).min(w);
    let top = region.y.max(8);
    let bottom = (region.y + region.h).min(h) - 2 * thick - 8;
    if thick < 6 || right - left < 20 || bottom <= top {
        return Vec::new();
    }
    let n = (right - left) as usize;
    let one = |look: &Look| -> Vec<Fit> {
        let total = match look.kind {
            Kind::Enemy => (f64::from(whole) / OPERATOR_LONGER).round() as i32,
            _ => whole,
        };
        let least = 0.33 * look.light;
        // 每列从上往下连着几行像
        let from = top - 3;
        let rows = (bottom + thick + 3 - from) as usize;
        let like: Vec<bool> = by_rows(n, rows, |y, row| {
            for (x, l) in row.iter_mut().enumerate() {
                let c = image.bgr(left as usize + x, from as usize + y);
                let c = c.map(f64::from);
                *l = bright(c) >= least && look.is(c);
            }
        });
        let at = |x: usize, y: i32| like[(y - from) as usize * n + x];
        let mut high = vec![0i32; n];
        let mut on = vec![false; n];
        let mut all = Vec::new();
        for y in from..bottom {
            // high：到 y + thick - 2 这行为止连着几行
            let last = y + thick - 2;
            for (x, high) in high.iter_mut().enumerate() {
                *high = if at(x, last) { *high + 1 } else { 0 };
            }
            if y < top {
                continue;
            }
            for (x, on) in on.iter_mut().enumerate() {
                *on = high[x] >= thick - 2 && !at(x, y - 2) && !at(x, y + thick + 1);
            }
            let runs = runs(&on, 4, 4);
            let mut i = 0;
            while i < runs.len() {
                // 被字盖住断成几截的：左头起一整条以内的算一条
                let from = runs[i].0;
                let mut last = i;
                while last + 1 < runs.len() && runs[last + 1].1 <= from + total + 2 {
                    last += 1;
                }
                let covered: i32 = runs[i..=last].iter().map(|r| r.1 - r.0).sum();
                all.push((left + from, y, left + runs[last].1, covered, last - i));
                // 两个挨着的干员，技能条连成一片：从有把握的血条左头那里分开
                let seams = bars
                    .iter()
                    .filter(|b| i == last && pairs(b, look.kind, y, thick));
                for x in seams
                    .map(|b| b.x - left)
                    .filter(|x| (from + 6..runs[i].1 - 6).contains(x))
                {
                    all.push((left + from, y, left + x, x - from, 0));
                    all.push((left + x, y, left + runs[i].1, runs[i].1 - x, 0));
                }
                i = last + 1;
            }
        }
        // 第一次找的时候 high 还没攒够，不影响：上面多看了几行
        let mut kept: Vec<(f64, Fit)> = Vec::new();
        for (x0, y, x1, covered, gaps) in all {
            let left = beside(bars, look.kind, (x0, y), thick);
            let Some((score, fit)) = check(
                &ground,
                look,
                (x0, y, x1),
                total,
                (covered, gaps),
                (level, left),
            ) else {
                continue;
            };
            let same = |o: &(f64, Fit)| (o.1.y - fit.y).abs() <= 3 && (o.1.x - fit.x).abs() <= 6;
            match kept.iter_mut().find(|o| same(o)) {
                Some(o) if o.0 < score => *o = (score, fit),
                Some(_) => {}
                None => kept.push((score, fit)),
            }
        }
        kept.into_iter().map(|k| k.1).collect()
    };
    // 四种颜色互不相干，同时找
    in_order(LOOKS.len(), |part| {
        LOOKS[part].iter().flat_map(one).collect()
    })
}

/// 有把握的 `b` 和第 `y` 行的 `kind` 是不是同一排干员的血条、技能条：上下正好挨着。
fn pairs(b: &HpBar, kind: Kind, y: i32, thick: i32) -> bool {
    let skill = |k: Kind| matches!(k, Kind::Skill { .. });
    let down = match kind {
        Kind::Operator if skill(b.kind) => b.y - y,
        k if skill(k) && b.kind == Kind::Operator => y - b.y,
        _ => return false,
    };
    b.sure && (down - thick).abs() <= 2
}

/// 同一个干员的血条、技能条左头对齐：有一条有把握的，另一条的左头就知道了。
fn beside(bars: &[HpBar], kind: Kind, (x, y): (i32, i32), thick: i32) -> Option<i32> {
    let mut near = bars
        .iter()
        .filter(|b| pairs(b, kind, y, thick) && (b.x - x).abs() <= 6);
    near.next().map(|b| b.x)
}

/// 两头断得干脆，长度又正好是整条，或者空槽正好在整条的地方到头。
/// 立绘、背景上渐变的一片红：上下、左右都由暗到亮。条是一整块一样亮的。
///
/// 2026-12-28 录像：选中干员时右边立绘上的红光当成了敌人。
fn is_shading(ground: &Ground, look: &Look, (x0, x1): (i32, i32), y: i32) -> bool {
    let of = |x: i32, y: i32| ground.image.bgr(x as usize, y as usize).map(f64::from);
    let own: Vec<i32> = (x0 + 1..x1 - 1)
        .filter(|x| look.is(ground.column(*x, ground.body(y))))
        .collect();
    if own.len() < 6 {
        return false;
    }
    let row = |y: i32| super::median(own.iter().map(|x| bright(of(*x, y))).collect());
    let (up, down) = (row(y + 2), row(y + ground.thick - 3));
    let mut along: Vec<f64> = own
        .iter()
        .map(|x| bright(ground.column(*x, ground.body(y))))
        .collect();
    along.sort_by(f64::total_cmp);
    let (low, high) = (along[along.len() / 10], along[along.len() * 9 / 10]);
    up.min(down) < 0.88 * up.max(down) && low < 0.88 * high
}

fn check(
    ground: &Ground,
    look: &Look,
    (x0, y, x1): (i32, i32, i32),
    total: i32,
    (covered, gaps): (i32, usize),
    (level, known): (Option<f64>, Option<i32>),
) -> Option<(f64, Fit)> {
    let w = ground.image.width as i32;
    if x1 - x0 < 8 {
        return None;
    }
    let colors: Vec<Color> = (x0..x1).map(|x| ground.column(x, ground.body(y))).collect();
    // 被盖住的几列不算，看真的是条的那些
    let own: Vec<Color> = colors.into_iter().filter(|c| look.is(*c)).collect();
    let light = bright(middle(&own));
    let part = light / look.light;
    let usual = match level {
        Some(l) => (0.8..=1.22).contains(&(part / l)),
        None => (0.85..=1.12).contains(&part) || (0.42..=0.6).contains(&part),
    };
    if !usual {
        return None;
    }
    // 猜的头要是真的，头里面那几列得是条的颜色，没被盖住的话
    let inside = |columns: Range<i32>, dim: f64| {
        let mut c = columns
            .filter(|x| (0..w).contains(x))
            .map(|x| ground.column(x, ground.body(y)));
        c.all(|c| {
            let most = bright(c).max(1.0);
            let tint = (0..3).all(|i| (c[i] / most - look.color[i]).abs() <= 1.6 * look.slack[i]);
            tint && (dim..=1.4).contains(&(most / light))
        })
    };
    let (mut before, mut left) = ground.sharpest(y, x0 - 4..x0 + 3, x0, -1);
    let (mut after, right) = ground.sharpest(y, x1 - 4..x1 + 4, x1 - 1, 1);
    let mut right = right + 1;
    // 挪出去的那几列不是条的颜色：旁边背景里的一道线。压着别的条的空槽会暗一些，那还是条
    let exact = (right - left - total).abs() <= 1;
    if !exact && left + 3 <= x0 && !inside(left..x0, 0.4) {
        (left, before) = (x0, ground.strength(y, x0, -1));
    }
    if !exact && right >= x1 + 3 && !inside(x1..right - 1, 0.7) {
        (right, after) = (x1, ground.strength(y, x1 - 1, 1));
    }
    if let Some(l) = known.filter(|l| (left - l).abs() <= 4) {
        (left, before) = (l, 1.0);
        let end = l + total;
        if (x1 - end).abs() <= 2 && inside(end - 5..end - 2, 0.7) {
            (right, after) = (end, 1.0);
        }
    }
    // 差不多正好一整条：两头一起看，摆成正好一整条的地方
    if known.is_none() && (x1 - x0 - total).abs() <= 6 && (right - left - total).abs() > 1 {
        let both =
            |l: i32| ground.step(y, l, -1).min(200.0) + ground.step(y, l + total - 1, 1).min(200.0);
        let near = x0.min(x1 - total) - 2..=x0.max(x1 - total) + 2;
        if let Some(l) = near.max_by(|a, b| both(*a).total_cmp(&both(*b))) {
            let ends = (
                ground.strength(y, l, -1),
                ground.strength(y, l + total - 1, 1),
            );
            // 挪出去的那几列也得是条，空槽发红的会混进来
            let end = l + total - 1;
            let real =
                inside(l + 1..(left + 1).max(l + 4), 0.8) && inside(right.min(end - 3)..end, 0.8);
            if real && ends.0 >= EDGE && ends.1 >= EDGE {
                (left, right, before, after) = (l, l + total, ends.0, ends.1);
            }
        }
    }
    // 中间盖着字、鼠标，右边那截认得断断续续的：右头该在一整条的地方，看那里断没断
    if gaps > 0 && (right - left - total).abs() > 1 && (left + total - x1).abs() <= 20 {
        let at = left + total - 1;
        if ground.strength(y, at, 1) >= EDGE && before >= EDGE && inside(at - 3..at, 0.8) {
            (right, after) = (at + 1, ground.strength(y, at, 1));
        }
    }
    let long = right - left;
    let share = f64::from(covered) / f64::from(x1 - x0);
    // 正好一整条、又没被盖住的，有一头可以淡一点：压着别的条的空槽
    let exact = (long - total).abs() <= 1 && share >= 0.9;
    let least = if exact && before.max(after) >= 0.45 {
        0.22
    } else {
        EDGE
    };
    if before.min(after) < least || long > total + 1 || left < 6 || left + total + 8 >= w {
        return None;
    }
    let fit = Fit {
        kind: look.kind,
        x: left,
        y,
        fill: long.min(total),
        total,
        thick: ground.thick,
    };
    let score = share + before.min(1.0) + after.min(1.0);
    // 上下得和条不一样：蓝底的菜单里也有一截一截的
    let outside = [y - 3..y - 1, y + ground.thick + 1..y + ground.thick + 3];
    let stands = outside.map(|rows| {
        let own = |x: &i32| {
            let (a, b) = (
                ground.column(*x, ground.body(y)),
                ground.column(*x, rows.clone()),
            );
            (0..3).map(|i| (a[i] - b[i]).abs()).sum::<f64>() >= 0.2 * light
        };
        (left..left + fit.fill).filter(own).count() as i32 * 10 >= fit.fill * 6
    });
    if stands != [true; 2] {
        return None;
    }
    // 叠在一起的敌人：上面那条的空槽里透出下面那条的红，看着也像血
    let most = |from: i32| (from..from + 3).filter(|x| inside(*x..x + 1, 0.8)).count() >= 2;
    let bare = most(left + 1) && most(right - 4);
    if look.kind == Kind::Enemy && (!bare || is_shading(ground, look, (x0, x1), y)) {
        return None;
    }
    if (long - total).abs() <= 1 {
        // 断开的地方得真有东西盖着：字、鼠标都亮。只是普通的暗背景，就是两个残血的敌人
        // （2026-12-28 录像：两个 18% 的隔得远，接成了一条 99%）
        let open: Vec<f64> = (left..right)
            .map(|x| ground.column(x, ground.body(y)))
            .filter(|c| !look.is(*c))
            .map(bright)
            .collect();
        let dim = open.iter().filter(|v| **v < 0.65 * light).count();
        if look.kind == Kind::Enemy && share < 0.6 && dim * 2 >= open.len() {
            return None;
        }
        return (share >= 0.25).then_some((score, fit));
    }
    if share <= 0.8 || gaps > 0 && share < 0.9 {
        return None;
    }
    // 头外面是「PAUSE」那样的白字（比画面里能有的都亮）：头可能在字下面
    let lit = LIT * level.unwrap_or(1.0);
    let letters = |x: i32| {
        (x..x + 3)
            .filter(|x| *x < w)
            .all(|x| bright(ground.column(x, ground.body(y))) > lit)
    };
    let paused = level.is_some_and(|l| l < 0.7);
    // 暂停时的鼠标、字
    let pointer =
        (right + 1..(right + 9).min(w)).any(|x| bright(ground.column(x, ground.body(y))) > lit);
    if letters((left - 4).max(0)) || paused && pointer {
        return None;
    }
    // 右边是爆炸标志、光束这样又鲜又亮的：不是空槽，是盖在上面的，不知道下面还有多少
    let sign = |x: i32| {
        let c = ground.column(x, ground.body(y));
        let vivid = c[0].min(c[1]).min(c[2]) < 0.5 * bright(c);
        vivid && bright(c) > 140.0 * level.unwrap_or(1.0)
    };
    if (right + 2..(right + 6).min(w)).filter(|x| sign(*x)).count() >= 2 {
        return None;
    }
    let end = left + total;
    let rest: Vec<i32> = (right + 2..end - 1).collect();
    let around = ground.around(y, true);
    let dark = |x: &&i32| {
        let back = around
            .each_ref()
            .map(|r| bright(ground.column(**x, r.clone())));
        bright(ground.column(**x, ground.body(y))) + 3.0 < 0.9 * (back[0].max(back[1]) + 3.0)
    };
    let shaded = rest.len() <= 3 || rest.iter().filter(dark).count() * 10 >= rest.len() * 8;
    // 左头、整条长度都跟着血条（技能条）走，右头又断得清楚，空槽看不看得见都行
    let white = |x: i32| {
        let c = ground.column(x, ground.body(y));
        c[0].min(c[1]).min(c[2]) >= 235.0
    };
    let covered = (right + 1..(right + 14).min(w)).any(white);
    // 技能条后面紧跟着纯白：空槽里透不出这么亮的，是图标、字盖在上面
    let skill = matches!(look.kind, Kind::Skill { .. });
    let lit = |x: i32| {
        let of = |y: i32| ground.image.bgr(x as usize, y as usize);
        ground
            .body(y)
            .filter(|y| of(*y).iter().all(|v| *v >= 225))
            .count()
            >= 2
    };
    if skill && (right + 1..(right + 6).min(w)).any(lit) {
        return None;
    }
    if known.is_some() && share >= 0.9 && (right - x1).abs() <= 3 && !covered {
        return Some((score, fit));
    }
    // 快满了：两头都断得很清楚，空槽只剩几列，看不清也不会差多少
    let nearly = long * 20 >= total * 19 && before.min(after) >= 0.6;
    if nearly || shaded && ground.slot_end(y, end) >= SLOT_ENDS {
        return Some((score, fit));
    }
    // 干员的护盾：血后面接着白的，一直到整条的头
    if look.kind == Kind::Operator {
        let pale = |x: i32| {
            let c = ground.column(x, ground.body(y));
            c[0].min(c[1]).min(c[2]) >= 0.7 * bright(c) && bright(c) >= 0.85 * light
        };
        let white = rest.iter().take_while(|x| pale(**x)).count() as i32;
        let stop = right + 2 + white;
        if white >= 5 && ground.sharpest(y, stop - 3..stop + 3, stop - 1, 1).0 >= EDGE {
            return Some((score, fit));
        }
    }
    None
}

/// 右头后面到 `to` 还是同样的颜色、却暗一截：是压在它空槽下面的另一条，不是它自己的。
pub fn under_slot(image: &Image, b: &HpBar, to: i32) -> bool {
    let end = b.x + b.fill;
    if b.fill < 8 || to > image.width as i32 {
        return false;
    }
    let ground = Ground {
        image,
        thick: b.thick,
    };
    let row = b.y + b.thick / 2;
    let at = |x: i32| ground.column(x, row..row + 1);
    let own = at(end - 4);
    let most = |c: Color| bright(c).max(1.0);
    let shaded = |x: &i32| {
        let c = at(*x);
        let tint = (0..3).all(|i| (c[i] / most(c) - own[i] / most(own)).abs() <= 0.12);
        tint && (0.45..0.85).contains(&(most(c) / most(own)))
    };
    let rest = end + 4..to - 2;
    !rest.is_empty() && 3 * rest.clone().filter(shaded).count() >= 2 * rest.len()
}

/// 右头读短了：从现在的右头到 `to`，颜色和条里最后几列一模一样。
pub fn goes_on(image: &Image, b: &HpBar, to: i32, thick: i32) -> bool {
    let end = b.x + b.fill;
    if b.fill < 14 || to > image.width as i32 || b.y + thick > image.height as i32 {
        return false;
    }
    let ground = Ground { image, thick };
    let last = ground.column(end - 2, ground.body(b.y));
    (end..to).all(|x| {
        let c = ground.column(x, ground.body(b.y));
        (0..3).all(|i| (c[i] - last[i]).abs() <= 0.13 * bright(last))
    })
}

/// 右头里面连着这么多列都在褪色，才算被白光盖着
const FADED: usize = 5;

/// 有把握的条两头体检：头里面混进了别的颜色，或者头外面还接着同样的颜色。
pub fn odd_ends(image: &Image, b: &HpBar, bars: &[HpBar]) -> bool {
    let longer = if b.kind == Kind::Enemy {
        OPERATOR_LONGER
    } else {
        1.0
    };
    let thick = (f64::from(b.total) * longer / 18.0).round() as i32;
    let (w, h) = (image.width as i32, image.height as i32);
    if b.fill < 14 || thick < 6 || b.y < 2 || b.y + thick >= h || b.kind == Kind::Boss {
        return false;
    }
    let ground = Ground { image, thick };
    let at = |x: i32| {
        (0..w)
            .contains(&x)
            .then(|| ground.column(x, ground.body(b.y)))
    };
    let own: Vec<Color> = (b.x + 3..b.x + b.fill - 3).filter_map(at).collect();
    // 盖着白字的不算，看真的是条的那些
    let like = |c: &&Color| look(b.kind).is_some_and(|l| l.is(**c));
    let bare: Vec<Color> = own.iter().filter(like).copied().collect();
    let own = middle(if bare.len() >= 5 { &bare } else { &own });
    // 1 左右是同一种颜色糊了一点，2 以上肯定不是
    let far = |x: i32| {
        let Some(c) = at(x) else { return 9.0 };
        let (v, o) = (bright(c) + 4.0, bright(own) + 4.0);
        let tint = (0..3)
            .map(|i| (c[i] / v - own[i] / o).abs())
            .fold(0.0, f64::max);
        (tint / 0.10).max((v / o).ln().abs() / 0.22)
    };
    let end = b.x + b.fill;
    let other = |from: i32, step: i32| (0..8).take_while(|i| far(from + step * i) > 2.2).count();
    let same = |from: i32, step: i32| (0..8).take_while(|i| far(from + step * i) < 1.2).count();
    // 旁边紧挨着另一条同样的，外面当然还是这种颜色
    let level = |o: &&HpBar| o.kind == b.kind && (o.y - b.y).abs() <= 3 && *o != b;
    let before = bars
        .iter()
        .filter(level)
        .any(|o| (b.x - 6..=b.x + 2).contains(&(o.x + o.total)));
    let after = bars
        .iter()
        .filter(level)
        .any(|o| (end - 3..=b.x + b.total + 4).contains(&o.x));
    // 半透明的白字盖着头：里面发白，可是断口还看得见
    let pale = |x: i32| {
        at(x).is_some_and(|c| {
            let least = |c: Color| c[0].min(c[1]).min(c[2]) / bright(c).max(1.0);
            let white = least(own) + 0.1..0.93;
            bright(c) > 1.05 * bright(own) && white.contains(&least(c))
        })
    };
    let cut = [(b.x, -1), (end - 1, 1)].map(|(x, side)| ground.strength(b.y, x, side));
    // 正好一整条，有一头断得清楚：另一头外面是挨着的另一个干员的；敌人会叠在一起，两头都得清楚
    let clear = cut.iter().filter(|c| **c >= EDGE).count();
    let whole = (b.fill - b.total).abs() <= 1 && clear >= if b.kind == Kind::Enemy { 2 } else { 1 };
    if (b.fill - b.total).abs() <= 1 && cut.iter().all(|c| *c >= 0.6) {
        return false;
    }
    // 条从上到下一个颜色，血到头的地方断得出来；都不是的是火焰、衣服的花纹
    let uneven = |x: &i32| {
        let v = ground
            .body(b.y)
            .map(|y| bright(ground.column(*x, y..y + 1)));
        let (low, high) = v.fold((f64::MAX, 0.0), |(l, h), v| (v.min(l), v.max(h)));
        low < 0.75 * high
    };
    let inner = (b.x + 1).max(0)..(end - 1).min(w);
    let mottled = inner.filter(uneven).count() as i32 * 8 >= b.fill;
    if b.kind == Kind::Enemy && b.fill + 1 < b.total && cut[1] < NO_END && mottled {
        return true;
    }
    // 右头里面一列列褪掉的，是被半透明的刀光盖着，血到哪看不见（2026-12-28 录像）
    let faded = (0..8).take_while(|i| far(end - 1 - i) >= 0.5).count() >= FADED;
    let glare = (3..6).filter_map(|i| at(end + i)).all(|c| {
        let least = c[0].min(c[1]).min(c[2]);
        least > 0.8 * bright(c) && bright(c) > 0.6 * bright(own)
    });
    if faded && glare && b.fill + 1 < b.total && cut[1] < NO_END {
        return true;
    }
    let hidden = |from: i32, step: i32, cut: f64| {
        let n = other(from, step) as i32;
        let white = (0..n).filter(|i| pale(from + step * i)).count() as i32;
        n >= 3 && !(cut >= UNDER_WHITE && white * 4 >= n * 3)
    };
    hidden(b.x, 1, cut[0])
        || hidden(end - 1, -1, cut[1])
        || !whole && !before && same(b.x - 1, -1) >= 3
        || !whole && !after && same(end, 1) >= 3
}
