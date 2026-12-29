//! 高清画面里一条一条地认：血条的颜色几乎是固定的，同一张图里粗细也一样。
//!
//! 叠着的条之间有一道暗缝（上面那条自带一圈黑边），靠它把几条拆开。

use std::borrow::Cow;

use super::operators::fits;
use super::seen::{by_rows, in_order, once};
use super::{common_thickness, is_letter, measure, unletter, Fill, HpBar, Image, Kind, Skill};
use super::{FINE_THICK, OPERATOR_LONGER};

/// 一种颜色的条在一种画面里的样子。
#[derive(Clone, Copy)]
pub(super) struct Look {
    pub(super) kind: Kind,
    /// 标准色，蓝、绿、红
    pub(super) color: [f64; 3],
    /// 每个颜色最多差多少
    pub(super) off: f64,
    pub(super) paused: bool,
}

const ACTIVE: Kind = Kind::Skill { active: true };
const CHARGE: Kind = Kind::Skill { active: false };
/// 2026-12-26 从 500 张录像画面里量的中位数：暂停、不暂停
pub(super) const LOOKS: [Look; 8] = [
    look(Kind::Enemy, [27.0, 49.0, 106.0], 11.0, true),
    look(Kind::Enemy, [55.0, 103.0, 217.0], 20.0, false),
    look(Kind::Operator, [111.0, 93.0, 56.0], 11.0, true),
    look(Kind::Operator, [223.0, 188.0, 112.0], 20.0, false),
    look(ACTIVE, [8.0, 70.0, 104.0], 14.0, true),
    look(ACTIVE, [13.0, 146.0, 214.0], 24.0, false),
    look(CHARGE, [34.0, 87.0, 76.0], 14.0, true),
    look(CHARGE, [84.0, 182.0, 156.0], 26.0, false),
];
/// 录像里颜色会花，放宽这么多倍再找一遍
const LOOSE: f64 = 1.5;
/// 亮度可以是标准色的几倍
const SHADE: (f32, f32) = (0.62, 1.2);
/// 边上那行至少比中间暗这么多，才算是边
const SEAM: f32 = 0.08;

const fn look(kind: Kind, color: [f64; 3], off: f64, paused: bool) -> Look {
    Look {
        kind,
        color,
        off,
        paused,
    }
}

/// 一段左右都量到头的颜色。
#[derive(Clone, Copy, Debug)]
pub(super) struct Piece {
    pub x: usize,
    pub y: usize,
    pub w: usize,
    pub h: usize,
    pub kind: Kind,
    pub paused: bool,
    /// 左头、右头是真的到头了，不是被别的条、字挡住
    pub ends: (bool, bool),
    /// 上下两条边都看得见的有几列
    pub clear: usize,
    /// 边比中间暗多少，平均
    pub contrast: f32,
    /// 中间几行：平均是标准色的几倍亮、深浅差多少
    pub level: f32,
    pub uneven: f32,
    /// 左头、右头有几成的行是齐的
    pub square: (f32, f32),
    /// 平均颜色离标准色多远，三个颜色加起来
    pub tint: f32,
    /// 有一截在「PAUSE」的字底下
    pub lettered: bool,
    /// 放宽颜色才找到的
    pub loose: bool,
    /// 干员血后面紧接着的白色护盾有多长
    pub shield: usize,
}

/// 每个像素是标准色的几倍亮；不是这种颜色的是 0，被字的边盖住的是 -1。
struct Shades<'a> {
    data: Vec<f32>,
    of: Shader<'a>,
    w: usize,
    h: usize,
}

impl Shades<'_> {
    fn at(&self, x: usize, y: usize) -> f32 {
        self.data[y * self.w + x]
    }

    /// 某一列、`rows` 这几行：都是这种颜色就返回平均亮度。
    fn column(&self, x: usize, rows: std::ops::Range<usize>) -> Option<f32> {
        let n = rows.len();
        let mut sum = 0.0;
        let mut known = 0;
        for y in rows {
            let s = self.at(x, y);
            if s == 0.0 {
                return None;
            }
            if s > 0.0 {
                sum += s;
                known += 1;
            }
        }
        (2 * known >= n).then(|| sum / known.max(1) as f32)
    }
}

/// 「PAUSE」的字和它糊掉的边：1 是字，2 是边。
pub(super) fn letters<'a>(image: &Image<'a>) -> Cow<'a, [u8]> {
    once(image, |s| &s.letters, || find_letters(image))
}

fn find_letters(image: &Image) -> Vec<u8> {
    let (w, h) = (image.width, image.height);
    let mut mark: Vec<u8> = by_rows(w, h, |y, row| {
        (0..w).for_each(|x| row[x] = u8::from(is_letter(image.bgr(x, y))));
    });
    // 只认大块的：字的笔画有十几像素粗，零星的白点不算
    let solid = |mark: &[u8], x: usize, y: usize| {
        let d = 4;
        x >= d
            && y >= d
            && x + d < w
            && y + d < h
            && [(x - d, y), (x + d, y), (x, y - d), (x, y + d), (x, y)]
                .iter()
                .filter(|(x, y)| mark[y * w + x] == 1)
                .count()
                >= 4
    };
    let inside: Vec<(usize, usize)> = in_order(h, |ys| {
        ys.flat_map(|y| (0..w).map(move |x| (x, y)))
            .filter(|(x, y)| solid(&mark, *x, *y))
            .collect()
    });
    let mut near = vec![false; w * h];
    for (x, y) in inside {
        for y in y.saturating_sub(7)..(y + 8).min(h) {
            near[y * w + x.saturating_sub(7)..y * w + (x + 8).min(w)].fill(true);
        }
    }
    for i in 0..w * h {
        if !near[i] {
            mark[i] = 0;
        }
    }
    let edge = |x: usize, y: usize| {
        let i = y * w + x;
        near[i]
            && (2..w.saturating_sub(2)).contains(&x)
            && (2..h.saturating_sub(2)).contains(&y)
            && [i - 1, i + 1, i - 2, i + 2, i - w, i + w]
                .iter()
                .any(|j| mark[*j] != mark[i])
    };
    by_rows(w, h, |y, row| {
        (0..w).for_each(|x| row[x] = if edge(x, y) { 2 } else { mark[y * w + x] });
    })
}

/// 每个像素有多像 `look` 这种颜色。
#[derive(Clone, Copy)]
struct Shader<'a> {
    image: &'a Image<'a>,
    look: Look,
    letters: &'a [u8],
}

impl Shader<'_> {
    /// 是标准色的几倍亮（不是这种颜色是 0，字的边是 -1），和不管颜色有多亮。
    fn look_at(&self, x: usize, y: usize) -> (f32, f32) {
        let (look, c) = (&self.look, self.look.color);
        let mut p = self.image.bgr(x, y);
        let mut off = look.off;
        match self.letters[y * self.image.width + x] {
            1 if look.paused => {
                p = unletter(p);
                off *= 1.8;
            }
            2 if look.paused => return (-1.0, 0.0),
            _ => {}
        }
        let p = p.map(f64::from);
        let size = c.iter().map(|v| v * v).sum::<f64>();
        let s = (0..3).map(|k| p[k] * c[k]).sum::<f64>() / size;
        let light = s as f32;
        let far = (0..3).any(|k| (p[k] - s * c[k]).abs() > off);
        let like = !far && (SHADE.0..=SHADE.1).contains(&light);
        (if like { light } else { 0.0 }, light)
    }
}

fn shades<'a>(image: &'a Image<'a>, look: Look, letters: &'a [u8]) -> Shades<'a> {
    let (w, h) = (image.width, image.height);
    let of = Shader {
        image,
        look,
        letters,
    };
    let data = by_rows(w, h, |y, row| {
        (0..w).for_each(|x| row[x] = of.look_at(x, y).0);
    });
    Shades { data, of, w, h }
}

/// 从 `x` 往一边走到颜色断开或者碰到竖的暗缝。返回最后一列，和是不是真的到头了。
fn walk(s: &Shades, x: usize, right: bool, core: &std::ops::Range<usize>) -> (usize, bool) {
    let step = |x: usize, d: usize| {
        let to = if right { x + d } else { x.wrapping_sub(d) };
        (to < s.w).then_some(to)
    };
    let mut end = x;
    let level = |x: usize| s.column(x, core.clone());
    loop {
        let Some(next) = step(end, 1) else {
            return (end, false);
        };
        if let Some(here) = level(next) {
            // 竖的暗缝：前后三列都比它亮
            let before = step(next, 3).and_then(level);
            let after = if right {
                next.checked_sub(3)
            } else {
                Some(next + 3).filter(|x| *x < s.w)
            };
            let after = after.and_then(level);
            if let (Some(a), Some(b)) = (before, after) {
                if here < a.min(b) - SEAM {
                    return (end, false);
                }
            }
            end = next;
            continue;
        }
        // 断开一两列又接上的是噪点
        let again = (2..=3).find_map(|d| step(end, d).filter(|x| level(*x).is_some()));
        match again {
            Some(x) => end = x,
            None => {
                let covered = core.clone().any(|y| s.at(next, y) < 0.0);
                return (end, !covered);
            }
        }
    }
}

/// 录像里头上几列的颜色会糊掉，亮度还在：亮着的接上，再外面得一下子暗下去才算。
fn blurred_end(s: &Shades, end: usize, right: bool, core: &std::ops::Range<usize>) -> usize {
    let light = |d: usize, inside: bool| {
        let x = if right == inside {
            end.checked_sub(d)
        } else {
            Some(end + d)
        };
        let x = x.filter(|x| *x < s.w)?;
        let sum: f32 = core.clone().map(|y| s.of.look_at(x, y).1).sum();
        Some(sum / core.len() as f32)
    };
    let Some(full) = light(4, true).filter(|v| *v > 0.0) else {
        return end;
    };
    let part = |d: usize| light(d, false).map(|v| v / full);
    let more = (1..=4)
        .take_while(|d| part(*d).is_some_and(|v| (0.55..1.15).contains(&v)))
        .count();
    if more == 0 || more == 4 || part(more + 1).is_none_or(|v| v > 0.4) {
        return end;
    }
    if right {
        end + more
    } else {
        end - more
    }
}

/// 找上下两条边都看得见的段。`thick` 是条可能有多粗。
fn pieces(s: &Shades, look: Look, thick: std::ops::RangeInclusive<usize>) -> Vec<Piece> {
    let lines: Vec<(usize, usize)> = thick
        .flat_map(|h| (1..s.h.saturating_sub(h + 1)).map(move |y| (h, y)))
        .collect();
    let scan = |part: std::ops::Range<usize>| {
        let mut found: Vec<(f32, Piece)> = Vec::new();
        for &(h, y) in &lines[part] {
            let core = y + 1..y + h - 1;
            let mut run: Option<(usize, usize, usize, f32)> = None; // 左、右、几列、差
            let mut close = |run: &mut Option<(usize, usize, usize, f32)>| {
                if let Some((a, b, n, sum)) = run.take().filter(|r| r.2 >= 3) {
                    found.push((
                        sum,
                        Piece {
                            x: a,
                            y,
                            w: b + 1 - a,
                            h,
                            kind: look.kind,
                            paused: look.paused,
                            ends: (false, false),
                            clear: n,
                            contrast: sum / n as f32,
                            level: 0.0,
                            uneven: 0.0,
                            square: (0.0, 0.0),
                            tint: 0.0,
                            lettered: false,
                            loose: false,
                            shield: 0,
                        },
                    ));
                }
            };
            for x in 0..s.w {
                if s.at(x, y + h / 2) == 0.0 {
                    if run.is_some_and(|r| x > r.1 + 3) {
                        close(&mut run);
                    }
                    continue;
                }
                let ok = s.column(x, core.clone()).and_then(|m| {
                    let (up, down) = (s.at(x, y - 1).max(0.0), s.at(x, y + h).max(0.0));
                    let edges = (s.at(x, y).max(0.0) + s.at(x, y + h - 1).max(0.0)) / 2.0;
                    (m - up >= SEAM && m - down >= SEAM && edges > 0.3)
                        .then_some((m + edges) / 2.0 - (up + down) / 2.0)
                });
                match (ok, &mut run) {
                    (Some(d), Some(r)) if x <= r.1 + 3 => {
                        (r.1, r.2, r.3) = (x, r.2 + 1, r.3 + d);
                    }
                    (Some(d), _) => {
                        close(&mut run);
                        run = Some((x, x, 1, d));
                    }
                    (None, Some(r)) if x > r.1 + 3 => close(&mut run),
                    _ => {}
                }
            }
            close(&mut run);
        }
        found
    };
    let mut found = in_order(lines.len(), scan);
    found.sort_by(|a, b| b.0.total_cmp(&a.0));
    let mut kept: Vec<Piece> = Vec::new();
    for (_, mut p) in found {
        let core = p.y + 1..p.y + p.h - 1;
        let (left, a) = walk(s, p.x, false, &core);
        let (right, b) = walk(s, p.x + p.w - 1, true, &core);
        (p.x, p.w, p.ends) = (left, right + 1 - left, (a, b));
        let same = |k: &Piece| {
            let x = (k.x + k.w).min(p.x + p.w) as i32 - k.x.max(p.x) as i32;
            let y = (k.y + k.h).min(p.y + p.h) as i32 - k.y.max(p.y) as i32;
            x > 0 && y > 0 && 2 * x * y > (p.w * p.h).min(k.w * k.h) as i32
        };
        if !kept.iter().any(same) {
            describe(s, &mut p);
            let left = if a {
                blurred_end(s, left, false, &core)
            } else {
                left
            };
            let right = if b {
                blurred_end(s, right, true, &core)
            } else {
                right
            };
            (p.x, p.w) = (left, right + 1 - left);
            kept.push(p);
        }
    }
    kept
}

/// 量一量深浅匀不匀、两头齐不齐。
fn describe(s: &Shades, p: &mut Piece) {
    let core = p.y + 1..p.y + p.h - 1;
    let all: Vec<f32> = core
        .clone()
        .flat_map(|y| (p.x + 1..(p.x + p.w).saturating_sub(1).max(p.x + 2)).map(move |x| (x, y)))
        .map(|(x, y)| s.at(x.min(s.w - 1), y))
        .filter(|v| *v > 0.0)
        .collect();
    let n = all.len().max(1) as f32;
    p.level = all.iter().sum::<f32>() / n;
    p.uneven = (all.iter().map(|v| (v - p.level).powi(2)).sum::<f32>() / n).sqrt();
    let edge = |inside: usize, outside: Option<usize>| {
        let Some(outside) = outside.filter(|x| *x < s.w) else {
            return 0.0;
        };
        let good = core.clone().filter(|y| {
            let (a, b) = (s.at(inside, *y), s.at(outside, *y));
            a > 0.0 && b < a - SEAM
        });
        good.count() as f32 / core.len() as f32
    };
    let end = p.x + p.w;
    p.square = (
        edge(p.x + 1, p.x.checked_sub(2)),
        edge(end.saturating_sub(2), Some(end + 1)),
    );
}

/// 这张图里是暂停还是没暂停：看哪种颜色的长条多。
fn all_pieces(image: &Image) -> Vec<Piece> {
    let most = image.width / 260 + 2;
    let thick = 5..=most.max(10);
    let letters = letters(image);
    let hp = LOOKS
        .iter()
        .filter(|l| !matches!(l.kind, Kind::Skill { .. }));
    let again = hp.map(|l| {
        let off = l.off * LOOSE;
        (Look { off, ..*l }, true)
    });
    let looks: Vec<(Look, bool)> = LOOKS.iter().map(|l| (*l, false)).chain(again).collect();
    let found: Vec<Vec<Piece>> = std::thread::scope(|scope| {
        let jobs: Vec<_> = looks
            .iter()
            .map(|(look, loose)| {
                let (letters, thick) = (&letters, thick.clone());
                scope.spawn(move || {
                    let mut found = pieces(&shades(image, *look, letters), *look, thick);
                    found.iter_mut().for_each(|p| p.loose = *loose);
                    found
                })
            })
            .collect();
        jobs.into_iter().map(|j| j.join().unwrap()).collect()
    });
    let long = |paused: bool| -> usize {
        let all = found.iter().flatten();
        all.filter(|p| p.paused == paused && p.w >= 5 * p.h && p.is_bar())
            .map(|p| p.w)
            .sum()
    };
    let paused = long(true) > long(false);
    let mut all: Vec<Piece> = found.into_iter().flatten().collect();
    all.retain(|p| p.paused == paused);
    for p in &mut all {
        p.tint = tint(image, p, &letters);
        let row = (p.y + p.h / 2) * image.width;
        p.lettered = (p.x..p.x + p.w).any(|x| letters[row + x] != 0);
        if p.kind == Kind::Operator && p.w >= 2 * p.h {
            p.shield = shield(image, p);
        }
    }
    all
}

/// 干员血后面的白色护盾：灰白一片，和血一样粗、差不多亮。没有就是 0。
fn shield(image: &Image, p: &Piece) -> usize {
    let mean = |x: usize, rows: std::ops::Range<usize>| {
        let n = rows.len() as f64;
        let mut sum = [0.0; 3];
        for y in rows {
            let c = image.bgr(x, y);
            (0..3).for_each(|k| sum[k] += f64::from(c[k]) / n);
        }
        sum
    };
    let end = p.x + p.w;
    let core = p.y + 1..p.y + p.h - 1;
    if p.y < 3 || p.y + p.h + 3 >= image.height || end <= p.h {
        return 0;
    }
    let [_, green, _] = mean(end - p.h, core.clone());
    let white = |x: usize| {
        let [b, g, r] = mean(x, core.clone());
        let above = mean(x, p.y - 3..p.y - 1)[1];
        (0.95..1.4).contains(&(g / green))
            && (b - g).abs() <= 0.12 * g
            && (0.75..0.95).contains(&(r / g))
            && above < 0.85 * g
    };
    // 颜色交界的几列是糊的
    let last = image.width.min(end + 25 * p.h);
    let Some(start) = (end + 1..last.min(end + 6)).find(|x| white(*x)) else {
        return 0;
    };
    match (start..last).take_while(|x| white(*x)).count() {
        n if n >= p.h => start + n - end,
        _ => 0,
    }
}

/// 平均颜色离标准色多远。被字盖住的地方不算。
fn tint(image: &Image, p: &Piece, letters: &[u8]) -> f32 {
    let mut sum = [0.0; 3];
    for y in p.y + 1..p.y + p.h - 1 {
        for x in p.x..p.x + p.w {
            if letters[y * image.width + x] == 0 {
                let c = image.bgr(x, y);
                (0..3).for_each(|k| sum[k] += f64::from(c[k]));
            }
        }
    }
    let look = LOOKS
        .iter()
        .find(|l| l.kind == p.kind && l.paused == p.paused);
    let Some(c) = look.map(|l| l.color) else {
        return 0.0;
    };
    let size = c.iter().map(|v| v * v).sum::<f64>();
    let s = (0..3).map(|k| sum[k] * c[k]).sum::<f64>() / size;
    if s == 0.0 {
        return f32::MAX; // 全在字底下，看不到颜色
    }
    (0..3).map(|k| (sum[k] / s - c[k]).abs()).sum::<f64>() as f32 / if p.paused { 1.0 } else { 2.0 }
}

impl Piece {
    fn is_skill(&self) -> bool {
        matches!(self.kind, Kind::Skill { .. })
    }

    /// 有多不像血条的颜色，超过 1 就不像了。
    ///
    /// 颜色偏一点、深浅差一点都行，两样一起就多半是卡片底、布料、火焰。
    fn odd(&self) -> f32 {
        match self.kind {
            ACTIVE => (self.tint / 18.0).max(self.uneven / 0.08),
            CHARGE => (self.tint / 18.0 + self.uneven / 0.06) / 1.1,
            _ => (self.tint / 14.0 + self.uneven / 0.06) / 1.27,
        }
    }

    /// 颜色发白，别的样样都对：上下两条边都清楚，两头也齐。
    fn is_pale(&self) -> bool {
        self.kind == Kind::Enemy
            && self.tint <= 17.0
            && self.uneven <= 0.036
            && self.w >= 6 * self.h
            && self.is_neat(0.6)
    }

    /// 颜色对，只是有光扫过，一头亮一头暗。
    fn is_shiny(&self) -> bool {
        !self.is_skill() && self.tint <= 6.0 && self.uneven <= 0.12 && self.is_neat(0.99)
    }

    fn is_neat(&self, square: f32) -> bool {
        !self.is_bar()
            && 10 * self.clear >= 9 * self.w
            && self.ends == (true, true)
            && self.square.0.min(self.square.1) >= square
            && self.contrast >= 0.5
            && self.level >= 0.8
            && !self.lettered
    }

    /// 深浅很匀、又是标准的颜色，至少有一头是齐的。
    ///
    /// 门槛是 2026-12-26 拿 500 张画面里新认出来的条逐条看过定的。
    fn is_bar(&self) -> bool {
        let (a, b) = self.square;
        let ratio = self.w as f32 / self.h as f32;
        let clear = self.clear as f32 / self.w as f32;
        let active = self.kind == ACTIVE;
        let odd = self.odd();
        let bright = if self.is_skill() { 1.12 } else { 1.06 };
        if odd > 1.0
            || self.level > bright
            || self.loose && (ratio < 3.0 || ratio < 8.0 && 3 * self.clear < 2 * self.w)
            || self.contrast < 0.25
            // 水面、台面：颜色偏一点，边又糊
            || self.kind == Kind::Operator
                && self.tint > 9.0
                && (clear < 0.6 || self.contrast < 0.5)
            || self.lettered && self.tint > 9.0
        {
            return false;
        }
        if ratio < 2.0 {
            // 只剩一点点血：样样都要对得准
            return self.kind == Kind::Enemy
                && ratio >= 1.2
                && a.min(b) >= 0.99
                && self.tint <= 6.0
                && self.level >= 0.9
                && self.contrast >= 0.5
                && !self.lettered
                && clear >= 0.6;
        }
        if ratio < 5.0 {
            let low = if active && a.min(b) >= 0.99 {
                0.7
            } else {
                0.86
            };
            return (ratio >= 2.5 || self.kind == Kind::Enemy)
                && self.level >= low
                && a.min(b) >= 0.6
                && clear >= 0.5;
        }
        let low = if active { 0.7 } else { 0.83 };
        let soft =
            self.ends == (true, true) && self.contrast >= 0.6 && self.tint <= 10.0 && clear >= 0.5;
        self.level >= low && clear >= 0.2 && (a.max(b) >= 0.6 || soft && ratio >= 8.0)
    }

    fn fill(&self) -> Fill {
        Fill {
            x: self.x,
            y: self.y,
            w: self.w,
            h: self.h,
            stacked: false,
            blurred: false,
        }
    }

    fn covers(&self, b: &HpBar) -> bool {
        let (x, y, w, h) = (self.x as i32, self.y as i32, self.w as i32, self.h as i32);
        let wide = (x + w).min(b.x + b.fill) - x.max(b.x);
        let high = (y + h).min(b.y + b.thick) - y.max(b.y);
        2 * wide > w.min(b.fill) && 2 * high > h.min(b.thick)
    }
}

/// 整条是普通敌人的几倍长。
fn times(kind: Kind) -> f64 {
    if kind == Kind::Enemy {
        1.0
    } else {
        OPERATOR_LONGER
    }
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

/// 高清画面里再认一遍，补上原来没认出来的。
pub(super) fn add_missed(image: &Image, left: (usize, usize, usize, usize), bars: &mut Vec<HpBar>) {
    let mut all = once(image, |s| &s.pieces, || all_pieces(image)).into_owned();
    let hp: Vec<Fill> = all
        .iter()
        .filter(|p| p.is_bar() && matches!(p.kind, Kind::Enemy | Kind::Operator))
        .map(Piece::fill)
        .collect();
    let old: Vec<Fill> = bars.iter().map(fill_of).collect();
    let Some(thick) = drop_odd(image, bars, &all, &old, &hp) else {
        return;
    };
    if thick <= FINE_THICK {
        return;
    }
    let pale = all.iter().copied();
    let pale = pale.filter(|p| p.is_pale() || p.is_shiny());
    let pale: Vec<Piece> = pale.collect();
    all.retain(Piece::is_bar);
    all.retain(|p| {
        (p.h as f64 - thick).abs()
            <= if p.w >= 6 * p.h {
                0.36 * thick
            } else {
                (0.25 * thick).max(1.6)
            }
    });
    // 盖着两条的，多半是前面已经拆开的两条连在一起
    let joined = |p: &Piece| {
        let under = bars.iter().filter(|b| b.kind == p.kind && p.covers(b));
        under.count() >= 2
    };
    let (joined, mut all): (Vec<Piece>, Vec<Piece>) = all.into_iter().partition(joined);
    let length = usual_length(bars, &best_of_both(all.clone(), None), thick);
    let (usual, agreed) = (length.map(|l| l.0), length.is_some_and(|l| l.1));
    // 在同一行、合起来正好一整条的，其实是一条断成了几截
    for p in joined {
        let whole = usual.map(|u| u * times(p.kind));
        let full = whole.is_some_and(|w| (p.w as f64 - w).abs() <= 0.03 * w);
        let part = |b: &HpBar| b.kind == p.kind && p.covers(b);
        let level = |b: &HpBar| b.y.abs_diff(p.y as i32) <= 1;
        if agreed && full && bars.iter().filter(|b| part(b)).all(level) {
            bars.retain(|b| !part(b));
            all.push(p);
        }
    }
    // 这两种要正好满，发白的后面看得见空槽也行
    all.extend(pale.into_iter().filter(|p| {
        let longer = times(p.kind);
        let near = (p.h as f64 - thick).abs() <= 0.25 * thick;
        near && usual.map(|u| u * longer).is_some_and(|w| {
            (p.w as f64 - w).abs() <= 0.02 * w
                || agreed && p.is_pale() && fits(image, &p.fill(), w as usize, p.kind)
        })
    }));
    let mut all = best_of_both(all, usual);
    let inside = |p: &Piece| (left.0..left.2).contains(&p.x) && (left.1..left.3).contains(&p.y);
    all.retain(inside);
    for b in bars.iter_mut().filter(|b| !b.sure) {
        let same = all.iter().filter(|p| p.kind == b.kind && p.covers(b));
        if let Some(p) = same.max_by_key(|p| p.w) {
            lengthen(b, p, usual);
        }
    }
    for p in all
        .iter()
        .filter(|p| matches!(p.kind, Kind::Enemy | Kind::Operator))
    {
        if bars.iter().any(|b| b.kind == p.kind && p.covers(b)) {
            continue;
        }
        let longer = times(p.kind);
        let whole = usual.map(|u| u * longer);
        let guess = whole.unwrap_or(thick * 15.0 * longer) as usize;
        let fill = p.fill();
        // 两头都清清楚楚的，长一点也信：大敌人的条就长
        let clean = p.ends == (true, true) && p.square.0.min(p.square.1) >= 0.99 && p.tint <= 9.0;
        let full = whole.is_some_and(|w| (p.w as f64 - w).abs() <= 0.03 * w);
        if whole.is_some_and(|w| p.w as f64 > if clean { 1.6 } else { 1.06 } * w) {
            continue;
        }
        // 下面紧挨着技能条，或者被别的血条压着，就不用看空槽
        let backed = all.iter().any(|o| {
            let skill = o.is_skill();
            let below = o.y as i32 - p.y as i32;
            let next = p.h as i32;
            (p.kind == Kind::Operator
                && skill
                && o.x.abs_diff(p.x) <= 3
                && (next - 1..next + 4).contains(&below))
                || (p.kind == Kind::Enemy
                    && o.kind == Kind::Enemy
                    && o.w >= 6 * o.h
                    && below != 0
                    && below.abs() <= next + 3
                    && o.x < p.x + p.w + p.h
                    && p.x < o.x + o.w + p.h)
        });
        let long = p.kind == Kind::Enemy && 2 * p.w >= if p.lettered { 20 } else { 13 } * p.h;
        let plain = p.kind == Kind::Enemy || p.tint <= 6.0;
        let measured = measure(image, &fill, thick, &hp, 0);
        let measured = measured.filter(|m| m.sure && p.ends.1 && p.kind == Kind::Enemy);
        // 估的整条不准时，它自己量出来的也行
        let own = measured.as_ref().is_some_and(|m| {
            (f64::from(m.total) - guess as f64).abs() <= 0.15 * guess as f64
                && fits(image, &fill, m.total as usize, p.kind)
        });
        if !(full
            || backed
            || long
            || own
            || p.shield > 0
            || plain && fits(image, &fill, guess, p.kind))
        {
            continue;
        }
        let mut bar = HpBar {
            x: p.x as i32,
            y: p.y as i32,
            thick: p.h as i32,
            fill: p.w as i32,
            total: guess.max(p.w + p.shield) as i32,
            sure: false,
            kind: p.kind,
            skill: None,
            shield: 0,
        };
        if let Some(m) = measured {
            let near = (m.total - guess as i32).abs() <= guess as i32 / 30;
            // 和别的条不一样长的，要那个长度也对得上空槽才信
            if whole.is_none() || near {
                (bar.total, bar.sure) = (m.total, p.square.0 >= 0.6);
            } else if !fits(image, &fill, guess, p.kind)
                && fits(image, &fill, m.total as usize, p.kind)
            {
                bar.total = m.total;
            }
        }
        bars.push(bar);
    }
    let whole = usual.map(|u| u * OPERATOR_LONGER);
    for b in bars
        .iter_mut()
        .filter(|b| b.kind == Kind::Operator && !b.sure)
    {
        let full = |p: &&Piece| {
            let long = (p.w + p.shield) as f64;
            p.kind == b.kind
                && p.covers(b)
                && p.ends == (true, true)
                && p.square.0.min(p.square.1) >= 0.6
                && !p.lettered
                && b.fill.abs_diff(p.w as i32) <= 2
                && whole.is_some_and(|w| (long - w).abs() <= 0.02 * w)
        };
        if let Some(p) = all.iter().find(full) {
            (b.total, b.sure) = ((p.w + p.shield) as i32, agreed);
        }
    }
    for p in &all {
        let Kind::Skill { active } = p.kind else {
            continue;
        };
        let taken = |b: &HpBar| {
            let below = p.y as i32 - b.y;
            let same = (b.x - p.x as i32).abs() <= 3 && (0..=2 * b.thick + 2).contains(&below);
            b.kind != Kind::Enemy && same
        };
        if let Some(b) = bars.iter_mut().find(|b| taken(b)) {
            if b.kind == Kind::Operator && b.skill.is_none() {
                b.skill = Some(Skill {
                    fill: p.w as i32,
                    active,
                });
            }
            continue;
        }
        // 已经算在哪名干员头上了
        let used = bars.iter().any(|b| {
            let row = p.y as i32 - b.y;
            let end = b.skill.map_or(b.fill, |s| s.fill.max(b.fill));
            let apart = (p.x as i32) >= b.x + end || ((p.x + p.w) as i32) <= b.x;
            p.covers(b)
                || b.kind == Kind::Operator && !apart && (-1..=2 * b.thick + 2).contains(&row)
        });
        if used {
            continue;
        }
        let guess = usual.unwrap_or(thick * 15.0) * OPERATOR_LONGER;
        let alone = active
            && p.w >= 4 * p.h
            && p.ends == (true, true)
            && p.square.0.max(p.square.1) >= 0.9
            && p.contrast >= 0.6
            && p.tint <= 12.0
            && 2 * p.clear >= p.w;
        let alone = alone
            || !active
                && p.w >= 6 * p.h
                && p.ends == (true, true)
                && p.square.0.max(p.square.1) >= 0.99
                && p.contrast >= 0.6
                && p.tint <= 14.0
                && p.level >= 0.9
                && 10 * p.clear >= 9 * p.w;
        if p.lettered || p.w < 3 * p.h || !(alone || fits(image, &p.fill(), guess as usize, p.kind))
        {
            continue;
        }
        bars.push(HpBar {
            x: p.x as i32,
            y: p.y as i32,
            thick: p.h as i32,
            fill: p.w as i32,
            total: guess.max(p.w as f64) as i32,
            sure: false,
            kind: p.kind,
            skill: None,
            shield: 0,
        });
    }
}

/// 定一张图里条有多粗；新办法不认的旧条，太细的、整条比大家短一截的去掉（木板、砖缝）。
fn drop_odd(
    image: &Image,
    bars: &mut Vec<HpBar>,
    all: &[Piece],
    old: &[Fill],
    hp: &[Fill],
) -> Option<f64> {
    let near = |b: &HpBar| {
        let (kind, b) = (b.kind, *b);
        all.iter().filter(move |p| p.kind == kind && p.covers(&b))
    };
    let known = |b: &HpBar| near(b).any(Piece::is_bar);
    let both: Vec<Fill> = bars
        .iter()
        .zip(old)
        .filter(|(b, _)| known(b))
        .map(|(_, f)| f)
        .chain(hp)
        .map(|f| Fill { ..*f })
        .collect();
    let first = common_thickness(old);
    // 至少两条够长的新条作证才去
    let long = hp.iter().filter(|f| f.w >= 8 * f.h).count();
    let thick = common_thickness(&both).filter(|t| long >= 2 && *t >= 5.5);
    let Some(thick) = thick else {
        return first.or_else(|| common_thickness(hp));
    };
    let sure: Vec<Piece> = all.iter().copied().filter(Piece::is_bar).collect();
    let usual = usual_length(bars, &best_of_both(sure, None), thick);
    let usual = usual.filter(|(_, agreed)| *agreed).map(|(u, _)| u);
    bars.retain(|b| {
        if !matches!(b.kind, Kind::Enemy | Kind::Operator) {
            return true;
        }
        let longer = times(b.kind);
        let fill = fill_of(b);
        let whole = usual.map(|u| u * longer);
        // 细碎的木纹后面也可能有点暗，自己量的长度只有长一点的才信
        let own = (b.fill >= 2 * b.thick).then_some(f64::from(b.total));
        let slot = || {
            let mut lengths = whole.into_iter().chain(own);
            lengths.any(|w| fits(image, &fill, w as usize, b.kind))
        };
        let thin = f64::from(b.thick) < 0.72 * thick;
        let short = whole.is_some_and(|w| f64::from(b.total) < 0.85 * w);
        let small = b.kind == Kind::Operator || 2 * b.fill < 7 * b.thick;
        let color = || near(b).any(|p| p.odd() <= 1.04);
        // 四面都齐整的一小块，颜色偏一点也留着
        let block = || {
            let mut near = near(b).filter(|p| p.w >= 2 * p.h && p.clear == p.w);
            near.any(|p| p.square.0.min(p.square.1) >= 0.99 && p.odd() <= 1.4)
        };
        let bad = thin && !block() || short && small && !color();
        !bad || b.skill.is_some() || known(b) || slot()
    });
    Some(thick)
}

/// 严的、宽的两遍找到同一条的，留更完整的那段；比整条还长的是和别的连上了，不要。
fn best_of_both(all: Vec<Piece>, usual: Option<f64>) -> Vec<Piece> {
    let too_long = |p: &Piece| {
        let longer = times(p.kind);
        usual.is_some_and(|u| p.w as f64 > 1.04 * u * longer)
    };
    let (loose, mut kept): (Vec<Piece>, Vec<Piece>) = all.into_iter().partition(|p| p.loose);
    for p in loose.into_iter().filter(|p| !too_long(p)) {
        let same = |k: &Piece| {
            let wide = (k.x + k.w).min(p.x + p.w) as i32 - k.x.max(p.x) as i32;
            let high = (k.y + k.h).min(p.y + p.h) as i32 - k.y.max(p.y) as i32;
            k.kind == p.kind && 2 * wide > k.w.min(p.w) as i32 && 2 * high > k.h.min(p.h) as i32
        };
        if kept
            .iter()
            .all(|k| !same(k) || (k.w + 3 < p.w && !k.loose) || too_long(k))
        {
            kept.retain(|k| !same(k));
            kept.push(p);
        }
    }
    kept
}

/// 原来认的头定短了、新认的那一头又是齐的，就接到那里。
fn lengthen(b: &mut HpBar, p: &Piece, usual: Option<f64>) {
    let longer = times(p.kind);
    let Some(most) = usual.map(|u| (1.03 * u * longer) as i32) else {
        return;
    };
    if p.ends != (true, true) || p.lettered {
        return;
    }
    let (left, right) = (p.x as i32, (p.x + p.w) as i32);
    let (old, end) = (b.x, b.x + b.fill);
    let new_left = if p.square.0 >= 0.6 && left < old - 2 {
        left
    } else {
        old
    };
    let new_end = if p.square.1 >= 0.6 && right > end + 2 {
        right
    } else {
        end
    };
    if new_end - new_left > most {
        return;
    }
    if let Some(s) = b.skill.as_mut().filter(|s| s.fill > 0) {
        s.fill += old - new_left;
    }
    b.total = (most as f64 / 1.03).round() as i32;
    b.total = b.total.max(new_end - new_left);
    (b.x, b.fill) = (new_left, new_end - new_left);
}

/// 普通敌人的整条多长：看清了的条、两头都齐的干员条里最常见的；有没有两条以上说得一样。
fn usual_length(bars: &[HpBar], pieces: &[Piece], thick: f64) -> Option<(f64, bool)> {
    let most = |mut all: Vec<f64>| {
        all.sort_by(f64::total_cmp);
        let alike = |t: f64| all.iter().filter(move |o| (**o - t).abs() <= 0.025 * t);
        let best = all.iter().copied().max_by_key(|t| alike(*t).count())?;
        let count = alike(best).count();
        Some((*alike(best).nth(count / 2)?, count))
    };
    let enemies = bars
        .iter()
        .filter(|b| b.sure && b.fill >= 2 * b.thick && b.kind == Kind::Enemy)
        .map(|b| f64::from(b.total));
    let whole = |p: &&Piece| {
        (12 * p.h..=25 * p.h).contains(&(p.w + p.shield)) && p.square.0.min(p.square.1) >= 0.6
    };
    let lengths = |of_skill: bool| {
        let ours = pieces.iter().filter(|p| p.kind != Kind::Enemy);
        ours.filter(whole)
            .filter(move |p| p.is_skill() == of_skill)
            .map(|p| (p.w + p.shield) as f64 / OPERATOR_LONGER)
    };
    let sure = bars.iter().filter(|b| b.sure && b.kind != Kind::Enemy);
    let sure = sure.map(|b| f64::from(b.total) / OPERATOR_LONGER);
    let best: Vec<f64> = enemies.chain(lengths(false)).collect();
    if let Some((total, 2..)) = most(best.clone()) {
        return Some((total, true));
    }
    // 没有两条说得一样，就把别的线索也放进来；太短的是没满的条
    let foes = pieces.iter().filter(|p| p.kind == Kind::Enemy);
    let foes = foes.filter(whole).map(|p| p.w as f64);
    let seen = best.into_iter().chain(foes).chain(lengths(true));
    // 只有五行粗的，量粗细差半行就差一成
    let least = 13.0 * if thick < 5.5 { thick - 0.6 } else { thick };
    let seen: Vec<f64> = seen.filter(|t| *t >= least).collect();
    let every = most(seen.iter().copied().chain(sure).collect());
    match every {
        // 还是各说各的：条只会没满，不会比整条长，取亲眼看到的最长的
        Some((_, 1)) if !seen.is_empty() => {
            let longest = seen.into_iter().max_by(f64::total_cmp);
            longest.map(|total| (total, false))
        }
        _ => every.map(|(total, n)| (total, n >= 2)),
    }
}
