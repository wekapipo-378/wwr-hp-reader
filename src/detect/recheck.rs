//! 选中干员的画面里，干员的条再量一遍两头。
//!
//! 立绘、头发、白线常盖住条的一头。整条有多长，看左栏「生命」条在多高就知道，所以左头、整条的右头、
//! 血的右头后面是什么，三样要互相对得上：对得上就照对上的位置摆，算有把握；对不上的照旧标黄。
//! 数是 2026-12-28 拿录像里 281 条干员的条试出来的，其中标黄的一百多条都放大看过。

use super::bullet::is_over;
use super::screen::lengths_in;
use super::{median, tail, HpBar, Image, Kind, Skill};
use std::ops::Range;

type Color = [f64; 3];
type Test = fn(Color) -> bool;

/// 整条长在这个范围里的才试过（1080p，界面缩放 90%、100%）
const TRIED: Range<f64> = 111.0..127.0;
/// 没选中干员的画面：1080p 到 2K
const TRIED_PLAIN: Range<i32> = 111..152;
/// 两头至少断得这么干脆（亮度差的对数）
const CLEAR: f64 = 0.45;
/// 比别的位置至少好这么多
const MARGIN: f64 = 0.2;
/// 原来有把握的，要好这么多才改
const FAR_BETTER: f64 = 0.4;
/// 或者两头压得比原来准这么多
const FAR_SHARPER: f64 = 0.6;

pub(super) struct Found {
    pub x: i32,
    pub y: i32,
    pub fill: i32,
    pub whole: i32,
    pub skill: Option<Skill>,
    /// 左头、血的右头、技能条的右头各有没有把握
    pub headed: bool,
    pub sure: bool,
    pub skill_sure: bool,
    /// 比原来有把握的还清楚得多
    pub better: bool,
    /// 血、技能条看得见的两头是不是正好在量出来的地方
    pub heads: (bool, bool),
    /// 原来的读数两头也对得上，差的一两列不用改
    pub kept: bool,
    /// 左头要挪的，看得清那里就是左头
    pub moved: bool,
    /// 血、技能条看得见的有多长
    pub seen: (i32, i32),
}

/// 几行压成一行：每列每种颜色取中间的。
struct Strip {
    from: i32,
    cells: Vec<Color>,
}

impl Strip {
    fn new(image: &Image, columns: &Range<i32>, rows: Range<i32>) -> Self {
        let rows = rows.start.max(0)..rows.end.min(image.height as i32);
        // 伸到画面外的那截没有
        let columns = columns.start.max(0)..columns.end.min(image.width as i32);
        let one = |x: i32| {
            [0, 1, 2].map(|c| {
                let all = rows
                    .clone()
                    .map(|y| f64::from(image.bgr(x as usize, y as usize)[c]));
                median(all.collect())
            })
        };
        let cells = if rows.is_empty() {
            Vec::new()
        } else {
            columns.clone().map(one).collect()
        };
        let from = columns.start;
        Self { from, cells }
    }

    fn at(&self, x: i32) -> Option<Color> {
        let i = usize::try_from(x - self.from).ok()?;
        self.cells.get(i).copied()
    }

    /// 从 `x` 起往 `step` 那边连着 `n` 列。
    fn run(&self, x: i32, step: i32, n: i32) -> Option<Vec<Color>> {
        (0..n).map(|i| self.at(x + step * i)).collect()
    }
}

/// 白线、白字、鼠标、图标的白边盖在上面：几乎是纯白，护盾、掉血的白段没这么白。
fn covered(out: &[Color]) -> bool {
    out.iter().any(|c| c[0].min(c[1]).min(c[2]) >= 240.0)
}

/// 还是条的颜色，只是暗了一些。空槽要暗得多。
fn goes_on(c: Color, own: Color, ok: Test) -> bool {
    ok(c) && tint(c, own, 0.12) && bright(c) >= 0.5 * bright(own)
}

fn bright(c: Color) -> f64 {
    c[0].max(c[1]).max(c[2])
}

fn middle(all: &[Color]) -> Color {
    [0, 1, 2].map(|i| median(all.iter().map(|c| c[i]).collect()))
}

/// 干员血条的蓝，暗的、被冲淡一点的都算。
fn blue([b, g, r]: Color) -> bool {
    b >= 36.0 && b > g && g > r && (0.3 * b..=0.86 * b).contains(&r) && g - r >= 0.3 * (b - r)
}

/// 技能条的黄绿、橙。
fn warm([b, g, r]: Color) -> bool {
    let most = g.max(r);
    most >= 40.0 && b <= 0.75 * most && g.min(r) >= 0.42 * most
}

/// 白线、白字、护盾、掉血的白段：灰白，不比条暗。
fn white(c: Color, level: f64) -> bool {
    c[0].min(c[1]).min(c[2]) >= 0.7 * bright(c) && bright(c) >= 0.95 * level
}

/// 和旁边几列差不多。
fn alike(c: Color, m: Color) -> bool {
    let slack = (0.15 * bright(m)).max(10.0);
    (0..3).all(|i| (c[i] - m[i]).abs() <= slack)
}

/// 不管明暗，只比是不是一种颜色。
fn tint(a: Color, b: Color, slack: f64) -> bool {
    let part = |c: Color, i: usize| c[i] / bright(c).max(1.0);
    (0..3).all(|i| (part(a, i) - part(b, i)).abs() <= slack)
}

/// 从 `from` 往一边走：慢慢变亮变暗的跟着走，一下子变了就是头；白线、白字盖着的，
/// 后面还是同一条就跨过去。返回走到的最后一列，和头一回跨过去之前的那一列。
fn walk(
    line: &Strip,
    from: i32,
    step: i32,
    limit: i32,
    ok: Test,
    slack: f64,
) -> Option<(i32, i32)> {
    let mut seen = vec![line.at(from)?];
    let (mut own, mut last, mut first) = (seen[0], from, None);
    let mut x = from + step;
    while (x - from).abs() <= limit {
        let Some(c) = line.at(x) else { break };
        let near = middle(&seen[seen.len().saturating_sub(5)..]);
        if seen.len() == 10 {
            own = middle(&seen);
        }
        if alike(c, near) && ok(c) && tint(c, own, slack) {
            seen.push(c);
            last = x;
            x += step;
            continue;
        }
        // 断了：看看后面二十列里有没有接着的
        let again = (0..=20).map(|gap| x + step * gap).find(|k| {
            let Some(run) = line.run(*k, step, 5) else {
                return false;
            };
            let next = middle(&run);
            if !run.iter().all(|c| ok(*c) && alike(*c, next)) || !tint(next, near, 0.17) {
                return false;
            }
            let apart = (k - last).abs();
            let ratio = bright(next) / bright(near).max(1.0);
            let level = bright(near).min(bright(next));
            // 贴着两边的一列颜色是混的，不看
            let covers = (2..apart - 1).filter_map(|i| line.at(last + step * i));
            let covers: Vec<Color> = covers.collect();
            let covered = !covers.is_empty()
                && covers
                    .iter()
                    .all(|c| white(*c, level) || bright(*c) >= 1.05 * level);
            let speck = apart <= 4 && (0.8..=1.25).contains(&ratio) && tint(next, own, slack);
            speck || covered && (0.45..=2.2).contains(&ratio) && tint(next, own, 0.2)
        });
        let Some(k) = again else { break };
        if (k - last).abs() > 4 {
            first = first.or(Some(last));
        }
        own = line.at(k)?;
        seen = vec![own];
        last = k;
        x = k + step;
    }
    Some((last, first.unwrap_or(last)))
}

/// 从量过的那一截出发，往两边走到头。返回左头，和右头外面第一列。
fn trace(line: &Strip, (a, z): (i32, i32), whole: i32, ok: Test, slack: f64) -> Option<(i32, i32)> {
    let good = |r: Range<i32>| -> Vec<(i32, Color)> {
        r.filter_map(|x| line.at(x).filter(|c| ok(*c)).map(|c| (x, c)))
            .collect()
    };
    let mut all = good(a + 1..z - 1);
    if all.is_empty() {
        all = good(a..z);
    }
    if all.is_empty() {
        return None;
    }
    let usual = middle(&all.iter().map(|p| p.1).collect::<Vec<_>>());
    let center = |p: &&(i32, Color)| (2 * p.0 - a - z).abs();
    let start = all.iter().filter(|p| alike(p.1, usual)).min_by_key(center);
    let start = start.or_else(|| all.iter().min_by_key(center))?.0;
    let (l, l0) = walk(line, start, -1, whole + 12, ok, slack)?;
    let (r, r0) = walk(line, start, 1, whole + 12, ok, slack)?;
    // 跨过去以后比整条还长的，跨错了
    let fits = |l: i32, r: i32| r + 1 - l <= whole + 3;
    let (l, r) = [(l, r), (l0, r), (l, r0)]
        .into_iter()
        .find(|(l, r)| fits(*l, *r))
        .unwrap_or((l0, r0));
    Some((l, r + 1))
}

/// 一条条附近的几行。
struct Rows<'a> {
    image: &'a Image<'a>,
    y: i32,
    thick: i32,
    blood: Strip,
    skill: Strip,
    above: Strip,
}

/// 血的右头后面是什么。
#[derive(Clone, Copy, PartialEq)]
enum After {
    /// 满的，后面就是外面
    Full,
    Slot,
    /// 看着像空槽，其实被另一条压着：血到哪不知道
    Pressed,
    /// 护盾，或者掉血留下的白段
    White,
}

impl<'a> Rows<'a> {
    fn new(image: &'a Image, columns: &Range<i32>, y: i32, thick: i32) -> Self {
        let strip = |a: i32, z: i32| Strip::new(image, columns, a..z);
        Self {
            image,
            y,
            thick,
            blood: strip(y + 2, y + thick - 2),
            skill: strip(y + thick + 2, y + 2 * thick - 2),
            above: strip(y - 5, y - 2),
        }
    }

    /// `x` 是条里最靠边的一列，`side` 是往哪边出去：里外差得多不多。条上面的背景在这里本来就有边的扣掉。
    fn edge(&self, line: &Strip, x: i32, side: i32) -> f64 {
        let change = |line: &Strip| {
            let pair = |a: i32, b: i32| {
                let (a, b) = (line.at(x + side * a)?, line.at(x + side * b)?);
                Some([0, 1, 2].map(|i| ((a[i] + b[i]) / 2.0 + 8.0).ln()))
            };
            let (inside, outside) = (pair(-1, -2)?, pair(2, 3)?);
            Some([0, 1, 2].map(|i| outside[i] - inside[i]))
        };
        let Some(own) = change(line) else { return 0.0 };
        let most = |a: &usize, b: &usize| own[*a].abs().total_cmp(&own[*b].abs());
        let i = (0..3).rev().max_by(most).unwrap_or(0);
        let behind = change(&self.above).map_or(0.0, |c| (c[i] * own[i].signum()).max(0.0));
        own[i].abs().min(1.0) - 0.7 * behind.min(1.0)
    }

    /// 从 `x` 到 `end` 的血，靠右头的二十来列是什么颜色。
    fn own(&self, x: i32, end: i32) -> Option<Color> {
        let near = (end - 26).max(x)..end - 1;
        let all = near.clone().filter_map(|x| self.blood.at(x));
        let all: Vec<Color> = all.filter(|c| blue(*c)).collect();
        let enough = all.len() >= 3 && 2 * all.len() >= near.len();
        enough.then(|| middle(&all[all.len().saturating_sub(20)..]))
    }

    fn left(&self, x: i32) -> [f64; 2] {
        [&self.blood, &self.skill].map(|line| self.edge(line, x, -1))
    }

    /// `end`：整条右头外面第一列，准不准差一列。
    fn right(&self, end: i32) -> [f64; 2] {
        [&self.blood, &self.skill].map(|line| {
            [0, -1, 1]
                .map(|d| self.edge(line, end - 1 + d, 1) - 0.06 * f64::from(d.abs()))
                .into_iter()
                .fold(f64::MIN, f64::max)
        })
    }

    /// 左头摆在 `x`，两头正好压在颜色变的那一列上有多准：糊了的头，变到一半的那一列最准。
    fn seam(&self, x: i32, long: i32) -> f64 {
        let change = |line: &Strip, x: i32, side: i32| {
            let pair = |a: i32, b: i32| {
                let (a, b) = (line.at(x + side * a)?, line.at(x + side * b)?);
                Some([0, 1, 2].map(|i| (a[i] + b[i]) / 2.0))
            };
            let (Some(inside), Some(outside)) = (pair(0, -1), pair(1, 2)) else {
                return 0.0;
            };
            let most = (0..3).map(|i| (inside[i] - outside[i]).abs());
            most.fold(0.0, f64::max) / bright(inside).max(bright(outside)).max(40.0)
        };
        let both = |x: i32, side: i32| change(&self.blood, x, side) + change(&self.skill, x, side);
        let right =
            [0, -1, 1].map(|d| both(x + long - 1 + d, 1) * (1.0 - 0.05 * f64::from(d.abs())));
        both(x, -1) + right.into_iter().fold(0.0, f64::max)
    }

    fn light(&self, x: i32, rows: Range<i32>) -> Option<f64> {
        let inside = x >= 0 && (x as usize) < self.image.width && rows.start >= 0;
        if !inside || rows.end > self.image.height as i32 {
            return None;
        }
        let n = f64::from(rows.end - rows.start);
        let one = |y: i32| f64::from(*self.image.bgr(x as usize, y as usize).iter().max().unwrap());
        Some(rows.map(one).sum::<f64>() / n + 3.0)
    }

    /// `from..to` 是白段。技能条在这附近也有几列是白的：是白字、斜着的白线盖着。
    fn under_letter(&self, from: i32, to: i32, own: Color) -> bool {
        let level = 0.8 * bright(own);
        let washed = |x: i32| self.skill.at(x).is_some_and(|c| white(c, level));
        (from - 12..to + 10).any(|x| (x..x + 3).all(washed))
    }

    fn slanted(&self, end: i32, own: Color) -> bool {
        let next = self.blood.run(end + 2, 1, 3).map(|run| middle(&run));
        next.is_some_and(|next| slanted(self.image, (self.y, self.thick), end, (own, next)))
    }

    /// 条里面有一行还和血一样亮：被另一条压着，不是空槽。
    fn pressed(&self, x: i32, level: f64) -> bool {
        let (y, t) = (self.y, self.thick);
        let one = |y: i32| self.light(x, y..y + 1).unwrap_or(0.0);
        (y + 2..y + t - 2).any(|y| one(y) >= 0.85 * level)
    }

    /// 右边被别人的技能条从上面压着，血条最下面常露出一行：从 `end` 起这一行蓝到哪一列。
    /// 空槽只会比外面暗，所以到了整条的右头 `stop` 才一下子暗下来的，就是满的。
    ///
    /// 2026-12-28 用户截图：读成 84%，露出来的一行其实一直蓝到头。
    fn peeks_out(&self, (x, end, stop): (i32, i32, i32)) -> Option<i32> {
        let inside = end + 2..stop - 2;
        if inside.len() < 6 || end - x < 20 || stop + 6 >= self.image.width as i32 {
            return None;
        }
        let of = |x: i32, y: i32| self.image.bgr(x as usize, y as usize).map(f64::from);
        let mean = |r: Range<i32>, y: i32| middle(&r.map(|x| of(x, y)).collect::<Vec<_>>());
        // 最下面一行和技能条混在一起，不那么蓝
        let low = (self.y + self.thick - 3..self.y + self.thick + 1).rev();
        let rows = low.filter(|y| *y < self.image.height as i32);
        let reach = |y: i32| {
            let own = mean(end - 20..end - 3, y);
            if own[0] < 1.3 * own[2] {
                return None;
            }
            let same = |x: &i32| {
                let c = of(*x, y);
                c[0] >= 0.42 * own[0] && c[0] >= 0.9 * c[2] && bright(c) >= 0.6 * bright(own)
            };
            let last = inside.clone().rev().find(same)?;
            let seen = (end + 2..=last).filter(same).count() as i32;
            if last - end < 6 || 10 * seen < 9 * (last - end - 1) {
                return None;
            }
            // 灰的、绿的是浅色背景上的空槽
            let all = mean(end + 2..last, y);
            if all[0] < 1.18 * all[2] {
                return None;
            }
            let to = if last + 3 >= stop { stop } else { last + 1 };
            let (own, out) = (mean(to - 6..to - 2, y), mean(to + 2..to + 5, y));
            (own[0] >= 2.0 * out[0] && bright(own) >= 1.6 * bright(out)).then_some(to)
        };
        rows.filter_map(reach).max()
    }

    /// 比上下外面都暗一截。
    fn dark(&self, x: i32) -> bool {
        let (y, t) = (self.y, self.thick);
        let own = self.light(x, y + 2..y + t - 1);
        let up = self.light(x, y - 4..y - 2);
        let down = self.light(x, y + 2 * t + 2..y + 2 * t + 4);
        matches!((own, up, down), (Some(o), Some(u), Some(d)) if o < 0.9 * u.min(d))
    }

    /// `end` 是血的右头外面第一列，`own` 是血的颜色，`clear` 是整条右头 `stop` 那里有多干脆。
    fn after(&self, end: i32, stop: i32, own: Color, clear: f64) -> Option<After> {
        let line = &self.blood;
        let level = bright(own);
        let out = line.run(end + 1, 1, 8)?;
        if covered(&out) {
            return None;
        }
        // 盖着的东西后面又是这条，只是暗一些：不是空槽，也不是右头
        let again = |x: i32| line.at(x).is_some_and(|c| goes_on(c, own, blue));
        if stop - end <= 2 {
            let covers = out[1..7].iter().filter(|c| white(**c, 1.1 * level));
            let more = (end + 1..end + 9).filter(|x| again(*x));
            return (covers.count() < 3 && more.count() < 4).then_some(After::Full);
        }
        let share = |r: Range<i32>, ok: &dyn Fn(i32) -> bool| {
            let n = (r.end - r.start).max(1);
            f64::from(r.filter(|x| ok(*x)).count() as i32) / f64::from(n)
        };
        let below = |x: i32, part: f64| line.at(x).is_some_and(|c| bright(c) < part * level);
        let slot = end + 2..(stop - 2).max(end + 4);
        if share(slot.clone(), &again) >= 0.2 {
            return None;
        }
        // 真的空槽：和血一样蓝的都不到一半亮
        let still = |x: i32| {
            line.at(x)
                .is_some_and(|c| blue(c) && bright(c) >= 0.5 * level)
        };
        if share(slot.clone(), &|x| below(x, 0.85)) >= 0.95
            && share(slot.clone(), &still) < 0.2
            && below(end + 1, 0.92)
            && (share(slot.clone(), &|x| self.dark(x)) >= 0.8 || clear >= 0.4)
        {
            let pressed = share(slot, &|x| self.pressed(x, level)) >= 0.2;
            return Some(if pressed { After::Pressed } else { After::Slot });
        }
        let next = middle(&line.run(end + 1, 1, 3)?);
        let pale = next[0].min(next[1]).min(next[2]) >= 0.7 * bright(next);
        if pale && (0.8..=1.25).contains(&(bright(next) / level)) && !tint(next, own, 0.12) {
            let same = |x: &i32| {
                let c = line.at(*x);
                c.is_some_and(|c| (0..3).all(|i| (c[i] - next[i]).abs() <= 0.16 * bright(next)))
            };
            let over = (end + 1..stop + 4).find(|x| !same(x)).unwrap_or(stop + 4);
            let rest = over + 2..stop - 2;
            let dark = |x: i32| line.at(x).is_some_and(|c| bright(c) < 0.8 * bright(next));
            let ends = stop - over <= 3 || share(rest, &dark) >= 0.9;
            let letter = self.under_letter(end, over, own) || self.slanted(end, own);
            if over - end >= 5 && over <= stop + 2 && ends && !letter {
                return Some(After::White);
            }
        }
        None
    }
}

/// 右头外面第一列是 `end`，里外是 `own`、`next` 两种颜色：是不是斜着的。白段、空槽的左头是竖直的一刀；
/// 特效、头发斜着盖过来的，每行开始的地方不一样。
///
/// 2026-12-28 录像：满血的右头被一朵花盖着，当成掉血的白段，读成 90%。
pub(super) fn slanted(
    image: &Image,
    (y, thick): (i32, i32),
    end: i32,
    (own, next): (Color, Color),
) -> bool {
    if end < 8 || end + 8 >= image.width as i32 {
        return false;
    }
    let far = |a: Color, b: Color| (0..3).map(|i| (a[i] - b[i]).abs()).sum::<f64>();
    let start = |y: i32| {
        let of = |x: i32| image.bgr(x as usize, y as usize).map(f64::from);
        let new = |x: &i32| far(of(*x), next) < far(of(*x), own);
        (end - 8..end + 8).find(new).unwrap_or(end + 8)
    };
    // 靠下的几行会和技能条混在一起，不看
    let rows = (y + 1).max(0)..(y + 1 + (6 * thick / 10).max(3)).min(image.height as i32);
    let all: Vec<i32> = rows.map(start).collect();
    matches!((all.iter().min(), all.iter().max()), (Some(a), Some(z)) if z - a >= 3)
}

/// 四个头加起来有多干脆：两边各取清楚的那一行，差的那边说了算。
fn score(left: [f64; 2], right: [f64; 2]) -> f64 {
    let most = |e: [f64; 2]| (e[0].max(e[1]), e[0].min(e[1]).max(0.0));
    let ((a, a2), (z, z2)) = (most(left), most(right));
    a.min(z) + 0.3 * a.max(z) + 0.12 * (a2 + z2)
}

/// 血的右头可能在 `at`；`white_to`：后面有一截白的，白到哪一列。
struct End {
    at: i32,
    white_to: Option<i32>,
}

struct Place {
    score: f64,
    x: i32,
    row: usize,
    end: i32,
    left: f64,
    right: f64,
    /// 右头后面那截白的，单独找出来过
    tailed: bool,
    pressed: bool,
}

/// 从条里面往外走，头在哪一列，跟前是什么颜色：`at` 是量出来的头（里面最后一列），
/// `step` 是往哪边出去。中间盖着什么不管，只看靠近这一头的。
fn head(line: &Strip, at: i32, step: i32, ok: Test, slack: f64) -> Option<(i32, Color)> {
    let (start, own) = (4..=14).find_map(|d| {
        let x = at - step * d;
        let run = line.run(x - 1, 1, 3)?;
        let same = run.iter().all(|c| ok(*c) && alike(*c, run[1]));
        same.then_some((x, run[1]))
    })?;
    Some((walk(line, start, step, 30, ok, slack)?.1, own))
}

/// 条在 `x..x + fill`，看得见的两头是不是正好在那里、颜色也一样。满的两头各糊一列。
fn both_heads(line: &Strip, (x, fill, whole): (i32, i32, i32), ok: Test, slack: f64) -> bool {
    let (Some((l, a)), Some((r, b))) = (
        head(line, x, -1, ok, slack),
        head(line, x + fill - 1, 1, ok, slack),
    ) else {
        return false;
    };
    let short = if fill == whole { 2 } else { 1 };
    let (from, to) = (l - x, r + 1 - x - fill);
    alike(a, b)
        && (-1..=short).contains(&from)
        && (-short..=1).contains(&to)
        && (-short..=1).contains(&(to - from))
}

/// 没选中干员的画面：标黄的干员条两头再量一遍，两头都清清楚楚的，照量到的摆，算有把握。
/// 有把握的不动。
///
/// 要等整条多长定好了再做：早做了，转成有把握的会拿去推算整条，别的条跟着变。
/// `bars` 里血和技能条是分开的，各看各的。
pub fn confirm(image: &Image, bars: &mut [HpBar]) {
    let all = bars.to_vec();
    let standard = lengths_in(image).map(|l| l.round() as i32);
    for i in 0..all.len() {
        let b = all[i];
        let usual = |o: &HpBar| o.kind == b.kind && o.sure && o.total == b.total;
        let usual = standard.contains(&b.total) || all.iter().any(usual);
        if b.kind != Kind::Operator || b.sure || !usual || !TRIED_PLAIN.contains(&b.total) {
            continue;
        }
        let below = |o: &HpBar| {
            let next = (o.y - b.y - b.thick).abs() <= 2 && (o.x - b.x).abs() <= 1;
            next && matches!(o.kind, Kind::Skill { .. })
        };
        let under = all.iter().position(below);
        let skill = under.map(|k| Skill {
            fill: all[k].fill,
            active: all[k].kind == Kind::Skill { active: true },
        });
        let old = HpBar { skill, ..b };
        if super::confirm::under_pointer(image, &old) {
            continue;
        }
        let Some(new) = again(image, &old, f64::from(b.total), true) else {
            continue;
        };
        let (x, fill) = if new.kept {
            (b.x, b.fill)
        } else {
            (new.x, new.fill)
        };
        let stop = x + b.total;
        let after = x + fill..stop;
        let over = all.iter().any(|other| is_over(other, &b, &after));
        // 过了整条的右头还蓝着，是整条的长度不对
        let line = Strip::new(image, &(stop - 20..stop + 3), b.y + 2..b.y + b.thick - 2);
        // 条太细、右头伸到画面外，看不了
        let Some(own) = line.cells.get(..15).map(middle) else {
            continue;
        };
        let past = line.at(stop + 2);
        let past = past.is_some_and(|c| blue(c) && bright(c) >= 0.6 * bright(own));
        let longer = skill.is_some_and(|s| {
            let below = b.y + b.thick;
            let line = Strip::new(image, &(x..stop + 6), below + 2..below + b.thick - 2);
            let lit = |x: i32| line.run(x, 1, 4).filter(|run| run.iter().all(|c| warm(*c)));
            let own = lit(x + 4).map(|run| middle(&run));
            let goes = |own: Color| {
                let near = |run: Vec<Color>| run.iter().all(|c| alike(*c, own));
                lit(stop - 5).is_some_and(near) && lit(stop + 2).is_some_and(near)
            };
            b.x + s.fill >= stop - 2 && own.is_some_and(goes)
        });
        if !new.sure || over || longer || fill == b.total && past {
            continue;
        }
        // 看得见的那一截和原来的读数一样长（满的两头各糊一列），也算对得上，读数照原来的
        let same = |seen: i32, fill: i32| {
            let short = if fill == b.total { 2 } else { 1 };
            (-short..=1).contains(&(seen - fill))
        };
        if !new.kept && (!new.heads.0 || (x - b.x).abs() >= 2 && !new.moved) {
            let near = (x - b.x).abs() <= 1 && (new.fill - b.fill).abs() <= 1;
            if !near || !same(new.seen.0, b.fill) || b.fill == b.total && past {
                continue;
            }
            bars[i].sure = true;
            if let (Some(k), Some(s), Some(n)) = (under, skill, new.skill) {
                let near = (n.fill - s.fill).abs() <= 1 && same(new.seen.1, s.fill);
                bars[k].sure |= near && new.skill_sure;
            }
            continue;
        }
        (bars[i].x, bars[i].fill, bars[i].sure) = (x, fill, true);
        if let (Some(k), Some(s), Some(n)) = (under, skill, new.skill) {
            // 右头还在原来的地方，只会往右补：一格一格的弹药条量到第一格就停了
            let keep = (s.fill + b.x - x).clamp(1, b.total);
            let grown = n.fill - keep;
            let agrees = x == b.x && grown.abs() <= 1 && same(new.seen.1, s.fill);
            let good = new.skill_sure && grown >= -1 && (new.heads.1 || agrees);
            let full = s.fill == b.total && n.fill == b.total;
            let fill = if full || good && grown > 1 {
                n.fill
            } else {
                keep
            };
            // 技能条原来就有把握、又没挪地方的不动
            if !bars[k].sure || x != b.x {
                (bars[k].x, bars[k].fill, bars[k].sure) = (x, fill, good);
            }
        }
    }
}

/// 重新量 `b`。`whole` 是这张画面里干员的整条有多长。量不出来是 `None`。
pub(super) fn measure(image: &Image, b: &HpBar, whole: f64) -> Option<Found> {
    TRIED
        .contains(&whole)
        .then(|| again(image, b, whole, false))?
}

/// `free`：没选中干员的画面，两头看得见、正好对得上的，门槛放低一点。
fn again(image: &Image, b: &HpBar, whole: f64, free: bool) -> Option<Found> {
    if b.fill < 1 {
        return None;
    }
    let long = (whole - 0.01).ceil() as i32;
    let thick = (whole / 18.0).ceil() as i32;
    let columns = (b.x - long - 60).max(0)..(b.x + b.fill + long + 60).min(image.width as i32);
    let shifts = [0, -1, 1];
    let rows = shifts.map(|d| Rows::new(image, &columns, b.y + d, thick));
    let here = &rows[0];
    let old_end = b.x + b.fill;
    let blood = trace(&here.blood, (b.x, old_end), long, blue, 0.12);
    let skill = b.skill.filter(|s| s.fill >= 3);
    let skill_seen = skill.and_then(|s| trace(&here.skill, (b.x, b.x + s.fill), long, warm, 0.2));

    // 护盾、掉血的白段暗了和血差不多亮，会一起量进去：血到白段的左头为止
    let (from, seen_end) = blood.map_or((b.x, old_end), |(l, r)| (l.min(b.x), r));
    let mut ends: Vec<End> = Vec::new();
    for end in [seen_end, old_end.max(seen_end)] {
        let tail = tail::find(|x| here.blood.at(x), (from, end), long);
        ends.extend(tail.map(|t| End {
            at: t.from,
            white_to: Some(t.to),
        }));
    }
    // 血的右头照原来量的；后面明明还是同一条的，再试走到头的那里。只多出几列的可能是白段的头几列
    let farther = blood.filter(|(l, r)| *r > old_end + 1 && r - l <= long + 3);
    let plain = [farther.map(|t| t.1), Some(old_end)].into_iter().flatten();
    ends.extend(plain.map(|at| End { at, white_to: None }));
    // 各行右头跟前血是什么颜色；多半不蓝的那一行没压在血上
    let owns: Vec<Vec<Option<Color>>> = rows
        .iter()
        .map(|at| ends.iter().map(|end| at.own(from, end.at)).collect())
        .collect();
    let mut starts = vec![b.x];
    starts.extend(ends.iter().map(|end| end.white_to.unwrap_or(end.at) - long));
    starts.extend(blood.map(|t| t.0));
    starts.extend(skill_seen.iter().flat_map(|t| [t.1 - long, t.0]));
    starts.extend(skill.map(|s| b.x + s.fill - long));
    let mut starts: Vec<i32> = starts.iter().flat_map(|x| x - 3..=x + 3).collect();
    starts.sort_unstable();
    starts.dedup();
    let mut places: Vec<Place> = Vec::new();
    for x in starts {
        let stop = x + long;
        // 紧挨着白线、白字的，是被它们断开的，不是左头
        let beside = here
            .blood
            .run(x - 1, -1, 4)
            .is_some_and(|out| covered(&out));
        if x < 4 || stop + 8 >= image.width as i32 || beside {
            continue;
        }
        for (row, at) in rows.iter().enumerate() {
            let (left, right) = (at.left(x), at.right(stop));
            for (&End { at: end, white_to }, own) in ends.iter().zip(&owns[row]) {
                let Some(own) = own.filter(|_| (3..=long + 2).contains(&(end - x))) else {
                    continue;
                };
                let after = match white_to {
                    // 白段的右头就是整条的右头
                    Some(to) => {
                        let ends = (to - stop).abs() <= 3
                            && !at.under_letter(end, to, own)
                            && !at.slanted(end, own);
                        ends.then_some(After::White)
                    }
                    None => at.after(end, stop, own, right[0].max(right[1])),
                };
                let Some(after) = after else { continue };
                let grown = end - old_end;
                if white_to.is_none() && after == After::White && (1..=5).contains(&grown) {
                    continue;
                }
                let gap = f64::from((stop - end).abs());
                // 差一点就满的，多半就是满的
                let mut off = match after {
                    After::Full => 0.03 * gap,
                    After::Slot | After::Pressed if gap <= 4.0 => 0.15,
                    _ => 0.0,
                };
                off += 0.03 * f64::from(shifts[row].abs());
                if grown == 0 && farther.is_some() {
                    off += 0.1;
                }
                if x == b.x && after != After::Full {
                    off -= 0.1;
                }
                places.push(Place {
                    score: score(left, right) - off,
                    x,
                    row,
                    end,
                    left: left[0].max(left[1]),
                    right: right[0].max(right[1]),
                    tailed: white_to.is_some(),
                    pressed: after == After::Pressed,
                });
                // 白段清清楚楚的，就不当成满的了
                if white_to.is_some() {
                    break;
                }
            }
        }
    }
    places.sort_by(|a, b| b.score.total_cmp(&a.score));
    let best = places.first()?;
    let other = places.iter().find(|p| (p.x - best.x).abs() > 3);
    let lead = best.score - other.map_or(0.0, |p| p.score);
    let clear = best.left.min(best.right) >= CLEAR && lead >= MARGIN;
    // 大致的位置定了，旁边几列里挑两头压得最准的
    let near = |p: &&Place| p.row == best.row && p.end == best.end && (p.x - best.x).abs() <= 3;
    // 两头都糊的时候，差三四列就满的当成满的
    let seam = |p: &&Place| {
        let gap = (p.x + long - p.end).abs().min(4);
        rows[p.row].seam(p.x, long) - 0.1 * f64::from(gap)
    };
    let exact = places.iter().filter(near);
    let exact = exact
        .max_by(|a, b| seam(a).total_cmp(&seam(b)))
        .unwrap_or(best);
    let (x, stop) = (exact.x, exact.x + long);
    let (l, r) = blood?;
    let filled = |end: i32| if stop - end <= 2 { long } else { end - x };
    let here_now = &rows[best.row];
    let heads = both_heads(&here_now.blood, (x, filled(best.end), long), blue, 0.12);
    let clear = clear || free && heads && best.left.min(best.right) >= 0.35 && lead >= 0.05;
    // 左头到看得见的地方隔了一截：盖住了。看得见的那里本来就断得很干脆的，那里才是左头
    // 原来就有把握、左头也对得上的不算
    let hidden = l - x > 5 && !(free && heads) && !(b.sure && (x - b.x).abs() <= 1);
    let own_head = {
        let e = here.left(l);
        hidden && e[0].min(e[1]) >= 0.6
    };
    if !clear || l - x < -4 && !(free && heads) || own_head || hidden && 5 * (r - l) < 2 * long {
        return None;
    }
    let up_to = |end: i32| if stop - end <= 2 { long } else { end - x };
    let at = &rows[best.row];
    let mut skill_sure = true;
    let skill = skill.map(|s| {
        // 右头照原来的
        let old = Skill {
            fill: up_to(b.x + s.fill).clamp(0, long),
            ..s
        };
        let line = &here.skill;
        // 一格一格的弹药条走不到头：原来量的就在整条的右头，那里又断得干脆，跟前也亮着
        let lit = |x: i32| line.at(x).map_or(0.0, bright);
        let usual = median((stop - 28..stop - 5).map(lit).collect());
        let to_end = (stop - 5..stop - 1).any(|x| lit(x) >= 0.75 * usual);
        if old.fill == long && to_end && at.right(stop)[1] >= CLEAR {
            return old;
        }
        let seen = skill_seen.filter(|(from, end)| {
            let fits = *end > x && end - x <= long + 3 && from - x <= long / 2;
            // 右头后面要一直暗着
            let own: Vec<Color> = (end - 15..end - 1).filter_map(|x| line.at(x)).collect();
            if !fits || own.is_empty() {
                return false;
            }
            let own = middle(&own);
            let off = |c: Color| {
                bright(c) < 0.88 * bright(own) && !alike(c, own) && !goes_on(c, own, warm)
            };
            let rest: Vec<Color> = (end + 2..stop - 1).filter_map(|x| line.at(x)).collect();
            let gone = rest.iter().filter(|c| off(**c)).count();
            let out = line.run(end + 1, 1, 8).is_some_and(|out| !covered(&out));
            stop - end <= 2 || out && 5 * gone >= 4 * rest.len()
        });
        skill_sure = seen.is_some();
        seen.map_or(old, |(_, end)| {
            // 差几列就满、又看不到空槽：右头糊了
            let level = line.at(end - 2).map_or(0.0, bright);
            let light = |x: i32| line.at(x).is_some_and(|c| bright(c) >= 0.9 * level);
            let full = stop - end <= 4 && (end..stop - 1).all(light);
            // 视频里最后两列的颜色偏一点，会提前停；原来量的右头就在旁边的，取靠右的
            let old_end = b.x + s.fill;
            let near = (old_end - end).abs() <= 3 && old_end <= stop;
            let end = if near { end.max(old_end) } else { end };
            let fill = if full { long } else { up_to(end) };
            Skill { fill, ..s }
        })
    });
    // 技能条满到头、血只差一两列：血也是满的，右头糊了
    let under = best.pressed.then(|| at.peeks_out((x, best.end, stop)));
    let under = under.flatten();
    let mut fill = up_to(under.unwrap_or(best.end));
    let both = skill.filter(|s| skill_sure && s.fill == long);
    if both.is_some() && skill_seen.is_some_and(|t| stop - t.1 <= 2 && t.1 - best.end <= 1) {
        fill = long;
    }
    let kept = free
        && (x - b.x).abs() <= 1
        && (x + fill - old_end).abs() <= 2
        && both_heads(&here_now.blood, (b.x, b.fill, long), blue, 0.12);
    // 盖着的东西的边也像左头：技能条的左头要在同一列。没满的只靠左头定位置，要看得清
    let moved = {
        let line = &here_now.skill;
        let same = |s: Skill| {
            let l = head(line, x, -1, warm, 0.2);
            s.fill < 6 || l.is_some_and(|l| (l.0 - x).abs() <= 1)
        };
        skill.is_none_or(same) && (fill == long || here_now.left(x)[0] >= 0.18)
    };
    let skill_heads =
        skill.is_some_and(|s| both_heads(&here_now.skill, (x, s.fill, long), warm, 0.2));
    Some(Found {
        x,
        y: b.y + shifts[best.row],
        fill,
        whole: long,
        skill,
        headed: !hidden,
        sure: !hidden && (!best.pressed || under == Some(stop)),
        skill_sure,
        heads: (free && heads, free && skill_heads),
        kept,
        moved,
        seen: (r - l, skill_seen.map_or(0, |(from, end)| end - from)),
        better: lead >= FAR_BETTER
            || best.tailed && (x - b.x).abs() <= 2
            || rows[best.row].seam(x, long) - here.seam(b.x, long) >= FAR_SHARPER,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn load(name: &str) -> (Vec<u8>, usize, usize) {
        let path = format!("{}/tests/images/{name}.png", env!("CARGO_MANIFEST_DIR"));
        let file = std::io::BufReader::new(std::fs::File::open(path).unwrap());
        let mut reader = png::Decoder::new(file).read_info().unwrap();
        let mut data = vec![0; reader.output_buffer_size().unwrap()];
        let info = reader.next_frame(&mut data).unwrap();
        data.chunks_mut(3).for_each(|p| p.swap(0, 2));
        (data, info.width as usize, info.height as usize)
    }

    #[test]
    fn a_flower_over_the_end_is_not_a_white_piece() {
        // 2026-12-28 录像：满血的右头被一朵花斜着盖住，标着有把握的 90%
        let (data, w, h) = load("end_under_flower");
        let image = Image::new(&data, w, h, 3);
        let colors = ([116.0, 96.0, 59.0], [127.0, 111.0, 122.0]);
        assert!(slanted(&image, (20, 6), 156, colors));
        // 真的右头是竖直的
        let (data, w, h) = load("skill_on_grass");
        let image = Image::new(&data, w, h, 3);
        let colors = ([223.0, 195.0, 115.0], [55.0, 155.0, 115.0]);
        assert!(!slanted(&image, (21, 7), 184, colors));
    }
}
