//! 糊的、压缩过的画面里认条：先沿横向抹平颜色，再一整条一整条地找。

use super::seen::{by_rows, in_order};
use super::solid::{letters, LOOKS};
use super::verify::{apart, Strip};
use super::weights::{ONE, TWO};
use super::{unletter, HpBar, Image, Kind, Rect, Skill};

/// 一段像血条的颜色。
#[derive(Clone, Copy, Debug)]
struct Band {
    pub kind: Kind,
    pub paused: bool,
    /// 左右两头，按深浅过半的地方算，带小数
    pub from: f32,
    pub to: f32,
    /// 上下两边，也带小数
    pub top: f32,
    pub bottom: f32,
    pub y: usize,
    /// 比上下两边突出多少，平均
    pub score: f32,
    /// 中间有多像这种颜色
    pub core: f32,
    /// 平均颜色离标准色多远（换算到没暂停的亮度）
    pub tint: f32,
    /// 平均是标准色的几倍亮
    pub level: f32,
    /// 沿横向深浅差多少
    pub uneven: f32,
    /// 左头、右头外面掉下去多少，0～1
    pub drop: (f32, f32),
    /// 右头往外，这几行比上下暗多少（空槽），1 是一样
    pub slot: f32,
    /// 空槽到哪一列为止，和那里亮了多少
    pub slot_end: (f32, f32),
    /// 蓝的后面有多长一截白的（刚挨打）
    pub tail: f32,
}

struct Map {
    m: Vec<f32>,
    w: usize,
    h: usize,
}

impl Map {
    fn at(&self, x: usize, y: usize) -> f32 {
        self.m[y * self.w + x]
    }
    fn rows(&self, x: usize, a: usize, b: usize) -> f32 {
        (a..b).map(|y| self.at(x, y)).sum::<f32>() / (b - a).max(1) as f32
    }
}

/// 没抹平的画面，用到哪里才算哪里有多像。
struct Sharp<'a> {
    clean: &'a [[f32; 4]],
    w: usize,
    color: [f64; 3],
    off: f32,
    size: f32,
}

impl Sharp<'_> {
    fn rows(&self, x: usize, a: usize, b: usize) -> f32 {
        let one = |y: usize| likeness(self.clean[y * self.w + x], self.color, self.off, self.size);
        (a..b).map(one).sum::<f32>() / (b - a).max(1) as f32
    }
}

/// 沿横向抹平 `r` 列；字的边不算进去。每个像素三个颜色加一个「有没有数」。
fn smooth(clean: &[[f32; 4]], w: usize, h: usize, r: usize) -> Vec<[f32; 4]> {
    by_rows(w, h, |y, out| {
        let row = &clean[y * w..(y + 1) * w];
        let mut sum = [0.0f32; 4];
        for x in 0..w + r {
            if x < w {
                (0..4).for_each(|k| sum[k] += row[x][k]);
            }
            if x > 2 * r {
                (0..4).for_each(|k| sum[k] -= row[x - 2 * r - 1][k]);
            }
            if x >= r {
                let n = sum[3].max(0.001);
                out[x - r] = [sum[0] / n, sum[1] / n, sum[2] / n, sum[3]];
            }
        }
    })
}

fn likeness(p: [f32; 4], color: [f64; 3], off: f32, size: f32) -> f32 {
    if p[3] < 0.5 {
        return -1.0;
    }
    let c = color.map(|v| v as f32);
    let s = (p[0] * c[0] + p[1] * c[1] + p[2] * c[2]) / size;
    let far = (0..3).map(|k| (p[k] - s * c[k]).abs()).fold(0.0, f32::max);
    if s > 1.35 {
        return 0.0;
    }
    s.min(1.0) * (2.0 - far / off).clamp(0.0, 1.0)
}

/// 所有像条的段。`thick` 是条可能有多粗，`r` 是横向抹平几列。
fn bands(
    image: &Image,
    thick: std::ops::RangeInclusive<usize>,
    r: usize,
    loose: f32,
    old: &[HpBar],
) -> Vec<Band> {
    let (w, h) = (image.width, image.height);
    let mark = letters(image);
    let clean = |paused: bool| -> Vec<[f32; 4]> {
        by_rows(w, h, |y, row| {
            for (x, to) in row.iter_mut().enumerate() {
                let p = image.bgr(x, y);
                let p = match mark[y * w + x] {
                    1 if paused => unletter(p),
                    2 if paused => continue,
                    _ => p,
                };
                let p = p.map(f32::from);
                *to = [p[0], p[1], p[2], 1.0];
            }
        })
    };
    let (dark, light) = (clean(true), clean(false));
    let (dark_s, light_s) = (smooth(&dark, w, h, r), smooth(&light, w, h, r));
    let mut all: Vec<Band> = std::thread::scope(|scope| {
        let jobs: Vec<_> = LOOKS
            .iter()
            .map(|look| {
                let (thick, clean, flat) = if look.paused {
                    (thick.clone(), &dark, &dark_s)
                } else {
                    (thick.clone(), &light, &light_s)
                };
                scope.spawn(move || {
                    let size = look.color.iter().map(|v| (v * v) as f32).sum::<f32>();
                    let off = look.off as f32 * loose;
                    let map = |src: &[[f32; 4]]| Map {
                        m: by_rows(w, h, |y, row| {
                            for (to, p) in row.iter_mut().zip(&src[y * w..]) {
                                *to = likeness(*p, look.color, off, size);
                            }
                        }),
                        w,
                        h,
                    };
                    let soft = map(flat);
                    let sharp = Sharp {
                        clean,
                        w,
                        color: look.color,
                        off,
                        size,
                    };
                    let mut all: Vec<Band> = find(&soft, thick)
                        .into_iter()
                        .map(|(x0, x1, y, t, score)| {
                            measure(&sharp, h, look, (x0, x1, y, t), score)
                        })
                        .collect();
                    all.extend(old.iter().filter_map(|b| known(b, look, &soft, &sharp)));
                    all
                })
            })
            .collect();
        jobs.into_iter().flat_map(|j| j.join().unwrap()).collect()
    });
    all.sort_by_key(|b| (b.y, b.from as i32));
    all
}

/// 去掉台面、部署框的边：很像满的蓝条，留着会把整条长度也推错。
fn without_fakes(image: &Image, all: &[Band]) -> Vec<Band> {
    let rect = |b: &Band| Rect {
        x: b.from.round() as i32,
        y: b.top.round() as i32,
        w: b.w().round() as i32,
        h: b.t().round() as i32,
    };
    let below = |b: &Band| {
        all.iter().any(|s| {
            let apart = s.middle() - b.middle();
            matches!(s.kind, Kind::Skill { .. })
                && (s.from - b.from).abs() <= 3.0
                && apart > 0.5 * b.t()
                && apart < 2.0 * b.t()
                && s.strong() >= 0.15
        })
    };
    let fake = |b: &Band| {
        b.kind == Kind::Operator
            && b.w() >= 6.0 * b.t()
            && super::fakes::is_not_hp(image, rect(b), below(b))
    };
    all.iter().filter(|b| !fake(b)).copied().collect()
}

/// 别的办法认出来的条，也照样量一遍；两头用它原来的。
fn known(b: &HpBar, look: &super::solid::Look, soft: &Map, sharp: &Sharp) -> Option<Band> {
    let (y, fill) = match (look.kind, b.kind, b.skill) {
        (Kind::Skill { active }, Kind::Operator, Some(s)) if s.active == active => {
            (b.y + b.thick, s.fill)
        }
        (a, k, _) if a == k => (b.y, b.fill),
        _ => return None,
    };
    let (w, h, t) = (soft.w as i32, soft.h as i32, b.thick);
    if fill < 2 || t < 2 || b.x < 0 || b.x + fill > w || y < 2 || y + t + 2 >= h {
        return None;
    }
    let (x0, x1, y, t) = (
        b.x as usize,
        (b.x + fill - 1) as usize,
        y as usize,
        t as usize,
    );
    let trim = usize::from(t >= 5);
    let (mut sum, mut good) = (0.0, 0.0);
    for x in x0..=x1 {
        let core = soft.rows(x, y + trim, y + t - trim);
        let near = soft
            .rows(x, y - 2, y)
            .max(soft.rows(x, y + t, y + t + 2))
            .max(0.0);
        let one = if core < 0.45 { 0.0 } else { core - near };
        if one >= 0.15 {
            (sum, good) = (sum + one, good + 1.0);
        }
    }
    let one = measure(sharp, soft.h, look, (x0, x1, y, t), sum / 1.0f32.max(good));
    Some(Band {
        from: x0 as f32,
        to: (x1 + 1) as f32,
        ..one
    })
}

type Run = (usize, usize, usize, usize, f32);

fn find(map: &Map, thick: std::ops::RangeInclusive<usize>) -> Vec<Run> {
    let lines: Vec<(usize, usize)> = thick
        .flat_map(|t| (2..map.h.saturating_sub(t + 2)).map(move |y| (t, y)))
        .collect();
    let scan = |part: std::ops::Range<usize>| {
        let mut found: Vec<(f32, Run)> = Vec::new();
        for &(t, y) in &lines[part] {
            let trim = usize::from(t >= 5);
            let mut run: Option<(usize, usize, usize, f32)> = None;
            let mut close = |run: &mut Option<(usize, usize, usize, f32)>| {
                if let Some((a, b, n, sum)) = run.take() {
                    if n >= 4 {
                        found.push((sum * (t as f32).sqrt(), (a, b, y, t, sum / n as f32)));
                    }
                }
            };
            for x in 0..map.w {
                let mid = map.at(x, y + t / 2);
                if mid < 0.0 {
                    // 字的边：接着走
                    if let Some(r) = &mut run {
                        r.1 = x;
                    }
                    continue;
                }
                let score = if mid < 0.35 {
                    0.0
                } else {
                    let core = map.rows(x, y + trim, y + t - trim);
                    let up = map.rows(x, y - 2, y).max(0.0);
                    let down = map.rows(x, y + t, y + t + 2).max(0.0);
                    if core < 0.45 {
                        0.0
                    } else {
                        core - up.max(down)
                    }
                };
                if score >= 0.15 {
                    match &mut run {
                        Some(r) if x <= r.1 + 4 => (r.1, r.2, r.3) = (x, r.2 + 1, r.3 + score),
                        _ => {
                            close(&mut run);
                            run = Some((x, x, 1, score));
                        }
                    }
                } else if run.is_some_and(|r| x > r.1 + 4) {
                    close(&mut run);
                }
            }
            close(&mut run);
        }
        found
    };
    let mut found = in_order(lines.len(), scan);
    found.sort_by(|a, b| b.0.total_cmp(&a.0));
    let mut kept: Vec<Run> = Vec::new();
    for (_, r) in found {
        let same = |k: &Run| {
            let x = k.1.min(r.1) as i32 + 1 - k.0.max(r.0) as i32;
            let y = (k.2 + k.3).min(r.2 + r.3) as i32 - k.2.max(r.2) as i32;
            let small = ((r.1 + 1 - r.0) * r.3).min((k.1 + 1 - k.0) * k.3) as i32;
            x > 0 && y > 0 && 5 * x * y > 2 * small
        };
        if !kept.iter().any(same) {
            kept.push(r);
        }
    }
    kept
}

/// 几个像素的平均颜色；全是字的边就没有。
fn average(all: impl Iterator<Item = [f32; 4]>) -> Option<[f32; 3]> {
    let mut sum = [0.0f32; 4];
    for p in all.filter(|p| p[3] > 0.0) {
        (0..3).for_each(|k| sum[k] += p[k]);
        sum[3] += 1.0;
    }
    (sum[3] > 0.0).then(|| [sum[0] / sum[3], sum[1] / sum[3], sum[2] / sum[3]])
}

fn middle(all: Vec<[f32; 3]>) -> [f32; 3] {
    [0, 1, 2].map(|k| {
        let mut v: Vec<f32> = all.iter().map(|c| c[k]).collect();
        v.sort_by(f32::total_cmp);
        v.get(v.len() / 2).copied().unwrap_or(0.0)
    })
}

/// 从 `at` 往 `step` 那边，颜色从里面的变到外面的，过半的地方在哪；还有里外差多少。
///
/// 糊掉的边左右对称，过半的地方就是原来的边。返回的是像素边界：第 n 个像素占 n～n+1。
fn edge(
    at: i32,
    step: i32,
    long: i32,
    inner: [f32; 3],
    color: impl Fn(i32) -> Option<[f32; 3]>,
) -> (f32, f32) {
    let plain = if step > 0 { at as f32 + 1.0 } else { at as f32 };
    let outer = (3..6)
        .filter_map(|d| color(at + step * d))
        .fold(([0.0f32; 3], 0.0f32), |(s, n), c| {
            ([s[0] + c[0], s[1] + c[1], s[2] + c[2]], n + 1.0)
        });
    if outer.1 == 0.0 {
        return (plain, 0.0);
    }
    let outer = outer.0.map(|v| v / outer.1);
    let diff = [0, 1, 2].map(|k| inner[k] - outer[k]);
    let size = diff.iter().map(|v| v * v).sum::<f32>();
    let deep = (size / inner.iter().map(|v| v * v).sum::<f32>().max(1.0)).sqrt();
    if size < 100.0 {
        return (plain, deep);
    }
    let share =
        |x: i32| color(x).map(|c| (0..3).map(|k| (c[k] - outer[k]) * diff[k]).sum::<f32>() / size);
    let mut before: Option<f32> = None;
    for d in -(long / 2).min(4)..6 {
        let Some(v) = share(at + step * d) else {
            before = None;
            continue;
        };
        if v < 0.5 {
            // 两个像素的正中间之间按比例插
            let part = before.map_or(0.5, |b| ((b - 0.5) / (b - v).max(0.01)).clamp(0.0, 1.0));
            let center = (at + step * (d - 1)) as f32 + 0.5;
            return (center + step as f32 * part, deep);
        }
        before = Some(v);
    }
    (plain, deep)
}

fn measure(
    sharp: &Sharp,
    h: usize,
    look: &super::solid::Look,
    (x0, x1, y, t): (usize, usize, usize, usize),
    score: f32,
) -> Band {
    let (w, clean) = (sharp.w, sharp.clean);
    let trim = usize::from(t >= 4) + usize::from(t >= 8);
    let rows = (y + trim, y + t - trim);
    let core = {
        let mut v: Vec<f32> = (x0..=x1)
            .map(|x| sharp.rows(x, rows.0, rows.1).max(0.0))
            .collect();
        v.sort_by(f32::total_cmp);
        v[v.len() / 2]
    };
    // 抹平以后两头多带了几列，先收到颜色够的地方
    let solid = |x: &usize| sharp.rows(*x, rows.0, rows.1) >= 0.6 * core;
    let near = |x: usize| x.abs_diff(x0).min(x.abs_diff(x1)) <= 12;
    let x0 = (x0..x1).find(solid).filter(|x| near(*x)).unwrap_or(x0);
    let x1 = (x0 + 1..=x1)
        .rev()
        .find(solid)
        .filter(|x| near(*x))
        .unwrap_or(x1);
    // 上下和背景分不开的地方断开了，中间的颜色还连着就接着走
    let go = |mut x: usize, right: bool| {
        let mut skipped = 0;
        let mut last = x;
        while skipped <= 2 {
            let next = if right { x + 1 } else { x.wrapping_sub(1) };
            if next >= w {
                break;
            }
            x = next;
            let v = sharp.rows(x, rows.0, rows.1);
            if v >= 0.8 * core || v < 0.0 {
                (last, skipped) = (if v < 0.0 { last } else { x }, 0);
                if v < 0.0 && x.abs_diff(last) > 14 {
                    break;
                }
            } else {
                skipped += 1;
            }
        }
        last
    };
    let (x0, x1) = (go(x0, false), go(x1, true));
    let column = |x: usize| average((rows.0..rows.1).map(|yy| clean[yy * w + x]));
    let inner = middle((x0..=x1).filter_map(column).collect());
    let left = edge(x0 as i32, -1, (x1 - x0) as i32, inner, |x| {
        (x >= 0 && x < w as i32)
            .then(|| column(x as usize))
            .flatten()
    });
    let right = edge(x1 as i32, 1, (x1 - x0) as i32, inner, |x| {
        (x >= 0 && x < w as i32)
            .then(|| column(x as usize))
            .flatten()
    });
    // 上下边只看中间那截，两头糊掉的不要
    let part = (x1 - x0) / 8;
    let row = |yy: i32| {
        let inside = yy >= 0 && yy < h as i32;
        inside
            .then(|| average((x0 + part..=x1 - part).map(|x| clean[yy as usize * w + x])))
            .flatten()
    };
    let (mid, half_h) = ((y + t / 2) as i32, (t / 2) as i32);
    let best = row(mid).unwrap_or(inner);
    let (top, _) = edge(y as i32, -1, half_h, best, row);
    let (bottom, _) = edge((y + t - 1) as i32, 1, half_h, best, row);
    // 刚挨打的干员，右边那截白的也有点像蓝：把它让出来，从真的蓝到头的地方算
    let pale = |x: usize| {
        column(x).is_some_and(|c| c[2] > 0.72 * c[1] && c[2] > inner[2] + 0.18 * inner[1])
    };
    let n = (x0..=x1).rev().take_while(|x| pale(*x)).count();
    let right = if look.kind == Kind::Operator && n >= 3 && 2 * n < x1 - x0 {
        let end = x1 - n;
        let cut = edge(end as i32, 1, (end - x0) as i32, inner, |x| {
            (x >= 0 && x < w as i32)
                .then(|| column(x as usize))
                .flatten()
        });
        let color = |x: usize, yy: i32| {
            let p = clean[yy.clamp(0, h as i32 - 1) as usize * w + x];
            [p[0], p[1], p[2]]
        };
        // 被「PAUSE」的字母盖住的也会发白，后面不是一截白血的就不让
        let white = |to: f32| white_tail(color, (left.0, to, w), (top, bottom), inner[1]) > 0.0;
        if white(cut.0) || white(right.0) {
            cut
        } else {
            right
        }
    } else {
        right
    };
    let ((from, a), (to, b)) = (left, right);
    // 平均颜色
    let mut sum = [0.0f32; 4];
    let mut shades = Vec::new();
    let size = look.color.iter().map(|v| (v * v) as f32).sum::<f32>();
    let c = look.color.map(|v| v as f32);
    for x in x0..=x1 {
        let mut one = [0.0f32; 4];
        for yy in rows.0..rows.1 {
            let p = clean[yy * w + x];
            (0..4).for_each(|k| one[k] += p[k] * if k < 3 { p[3] } else { 1.0 });
        }
        if one[3] > 0.0 {
            shades.push((0..3).map(|k| one[k] / one[3] * c[k]).sum::<f32>() / size);
            (0..4).for_each(|k| sum[k] += one[k]);
        }
    }
    let n = sum[3].max(1.0);
    let level = (0..3).map(|k| sum[k] / n * c[k]).sum::<f32>() / size;
    let half = if look.paused { 1.0 } else { 2.0 };
    let tint = (0..3)
        .map(|k| (sum[k] / n / level.max(0.01) - c[k]).abs())
        .sum::<f32>()
        / half;
    let mean = shades.iter().sum::<f32>() / shades.len().max(1) as f32;
    let uneven = (shades.iter().map(|v| (v - mean).powi(2)).sum::<f32>()
        / shades.len().max(1) as f32)
        .sqrt();
    // 空槽：右头外面这几行比上下两边暗，一直暗到整条的头
    let light = |x: usize, yy: i32| {
        let p = clean[(yy.clamp(0, h as i32 - 1)) as usize * w + x];
        p[0] + p[1] + p[2]
    };
    let (up, low) = (top.round() as i32, bottom.round() as i32);
    let outside: &[i32] = &match look.kind {
        Kind::Operator => vec![up - 4, up - 3],
        Kind::Skill { .. } => vec![low + 2, low + 3],
        _ => vec![up - 4, up - 3, low + 2, low + 3],
    };
    let begin = (to + 2.0).max(0.0) as usize;
    let ratio: Vec<f32> = (begin..(begin + 26 * t).min(w))
        .map(|x| {
            let band = (rows.0..rows.1).map(|yy| light(x, yy as i32)).sum::<f32>()
                / (rows.1 - rows.0) as f32;
            let near = outside.iter().map(|yy| light(x, *yy)).sum::<f32>() / outside.len() as f32;
            ((band + 6.0) / (near + 6.0)).ln()
        })
        .collect();
    let mean = |a: usize, b: usize| ratio[a..b].iter().sum::<f32>() / (b - a) as f32;
    let slot = if ratio.len() > 3 {
        mean(0, ratio.len().min(3 * t)).exp()
    } else {
        1.0
    };
    let mut slot_end = (0.0, 0.0);
    let span = t.max(4);
    for e in 2..ratio.len().saturating_sub(span + 1) {
        let inside = mean(e.saturating_sub(span), e);
        if inside > -0.1 {
            break;
        }
        let rise = mean(e + 1, e + 1 + span) - inside;
        if rise > slot_end.1 {
            slot_end = ((begin + e) as f32 + 0.5, rise);
        }
    }
    let tail = if look.kind == Kind::Operator {
        let color = |x: usize, yy: i32| {
            let p = clean[yy.clamp(0, h as i32 - 1) as usize * w + x];
            [p[0], p[1], p[2]]
        };
        white_tail(color, (from, to, w), (top, bottom), inner[1])
    } else {
        0.0
    };
    Band {
        kind: look.kind,
        paused: look.paused,
        from,
        to,
        top,
        bottom,
        y,
        score,
        core,
        tint,
        level,
        uneven,
        drop: (a, b),
        slot,
        slot_end,
        tail,
    }
}

/// 刚挨打的干员，蓝的后面有几列是白的：一样粗、上面不白，再右边马上暗下去。没有就是 0。
///
/// 2026-12-27 量过 4 条：蓝条的红是 112，白段三种颜色都在 175 以上，有的偏青。
fn white_tail(
    color: impl Fn(usize, i32) -> [f32; 3],
    (from, to, w): (f32, f32, usize),
    (top, bottom): (f32, f32),
    green: f32,
) -> f32 {
    let (y0, y1) = (top.round() as i32, bottom.round() as i32);
    let t = (y1 - y0).max(1);
    // 暂停的画面暗一半，都换算到没暂停时的亮度
    let bright = 188.0 / green.max(1.0);
    let rows = if t >= 4 { y0 + 1..y1 - 1 } else { y0..y1 };
    let low = |x: usize, y: i32| color(x, y).into_iter().fold(999.0, f32::min) * bright;
    let mean = |x: usize| {
        let all = rows.clone().map(|y| color(x, y).iter().sum::<f32>() / 3.0);
        all.sum::<f32>() * bright / rows.len().max(1) as f32
    };
    let white = |x: &usize| rows.clone().all(|y| low(*x, y) >= 140.0) && mean(*x) >= 178.0;
    let end = to.round().max(0.0) as usize;
    let Some(start) = (end..(end + 4).min(w)).find(white) else {
        return 0.0;
    };
    let long = (start..w).take_while(white).count();
    let stop = start + long;
    if long < 3 || stop + 4 >= w || long as f32 > 22.0 * t as f32 || to - from < 2.0 * t as f32 {
        return 0.0;
    }
    // 白血三种颜色差不多（最暗的有最亮的八成以上），压过的视频里蓝条的头也会发白，最多七成
    let grey = |x: usize| {
        let of = |pick: fn(f32, f32) -> f32, from| -> f32 {
            let all = rows
                .clone()
                .map(|y| color(x, y).into_iter().fold(from, pick));
            all.sum()
        };
        of(f32::min, 999.0) >= 0.8 * of(f32::max, 0.0)
    };
    if !(start..stop).any(grey) {
        return 0.0;
    }
    let level = (start..stop).map(mean).sum::<f32>() / long as f32;
    let dark = (stop + 1..stop + 4).all(|x| mean(x) < 0.6 * level);
    let above = (start..stop).filter(|x| low(*x, y0 - 2 - t / 3) >= 140.0);
    if dark && 3 * above.count() < long {
        stop as f32 - to
    } else {
        0.0
    }
}

/// 挑好了一条：两头、粗细都带小数。
struct Picked {
    band: Band,
    /// 有几成把握是血条
    chance: f32,
    fill: f32,
    total: f32,
}

fn times(kind: Kind) -> f32 {
    match kind {
        Kind::Enemy | Kind::Boss => 1.0,
        _ => super::OPERATOR_LONGER as f32,
    }
}

impl Band {
    fn w(&self) -> f32 {
        self.to - self.from
    }
    fn t(&self) -> f32 {
        (self.bottom - self.top).max(1.0)
    }
    fn middle(&self) -> f32 {
        (self.top + self.bottom) / 2.0
    }
    fn least(&self) -> f32 {
        self.drop.0.min(self.drop.1)
    }
    /// 蓝的后面真的接着刚掉的白血：蓝白交界总是差两三成，2026-12-27 量过 10 条都在 0.21～0.33
    fn has_tail(&self) -> bool {
        self.tail > 0.0
            && self.tint <= 30.0
            && self.core >= 0.85
            && self.level <= 1.07
            && self.drop.0 >= 0.15
            && (0.15..0.42).contains(&self.drop.1)
    }
    /// 大致有多像一条血条，只用来推整条长度、暂没暂停
    fn strong(&self) -> f32 {
        let color = (-(self.tint / 14.0).powi(2) / 1.5).exp();
        let kind = if self.kind == Kind::Enemy { 0.5 } else { 1.0 };
        self.score
            * color
            * kind
            * (self.least() / 0.4).min(1.0)
            * (1.0 - (self.uneven / 0.2).min(1.0))
    }
    /// 两段重叠的地方占小的那段几成
    fn overlap(&self, o: &Band) -> f32 {
        let x = self.to.min(o.to) - self.from.max(o.from);
        let y = self.bottom.min(o.bottom) - self.top.max(o.top);
        let small = (self.w() * self.t()).min(o.w() * o.t()).max(1.0);
        x.max(0.0) * y.max(0.0) / small
    }
}

/// 从最好的开始留，和留下的叠得多的不要。
fn best_first(bands: &[Band], score: &[f32], least: f32, most: f32) -> Vec<usize> {
    let mut order: Vec<usize> = (0..bands.len()).filter(|i| score[*i] >= least).collect();
    order.sort_by(|a, b| score[*b].total_cmp(&score[*a]));
    let mut kept: Vec<usize> = Vec::new();
    for i in order {
        if kept.iter().all(|k| bands[i].overlap(&bands[*k]) < most) {
            kept.push(i);
        }
    }
    kept
}

fn median(mut all: Vec<f32>, none: f32) -> f32 {
    all.sort_by(f32::total_cmp);
    let n = all.len();
    if n == 0 {
        return none;
    }
    (all[n / 2] + all[(n - 1) / 2]) / 2.0
}

/// 画面暂停没有：两种亮度里像条的多的那种。
fn is_paused(bands: &[Band]) -> bool {
    let votes = |paused: bool| {
        let long = |b: &&Band| b.paused == paused && b.w() > 4.0 * b.t() && b.core >= 0.6;
        let vote = |b: &Band| {
            let level = (1.0 - (b.level - 1.0).abs() / 0.35).max(0.0);
            b.strong() * (b.w() / (10.0 * b.t())).min(1.0) * level
        };
        let mut all: Vec<f32> = bands.iter().filter(long).map(vote).collect();
        all.sort_by(|a, b| b.total_cmp(a));
        all.iter().take(12).sum::<f32>()
    };
    votes(true) > votes(false)
}

/// 普通敌人整条多长，有几条对得上。`hints` 是按画面宽度猜的，只是偏向它们，不会硬套。
///
/// `only`：铺满的小画面，条太细，量出来的长度乱跳；整条只会是 `hints` 里的一种，在里面挑。
fn usual_length(bands: &[Band], hints: &[f32], only: bool) -> Option<(f32, usize)> {
    let clear = |b: &&Band| {
        b.w() >= 6.0 * b.t().max(3.0)
            && b.tint <= 30.0
            && b.core >= 0.65
            && b.score >= 0.2
            && b.uneven < 0.15
            && b.least() > 0.08
    };
    let long: Vec<Band> = bands.iter().filter(clear).copied().collect();
    let strong: Vec<f32> = long.iter().map(Band::strong).collect();
    let kept = best_first(&long, &strong, f32::MIN, 0.35);
    if kept.is_empty() {
        return None;
    }
    // 血和技能上下成对的更可信
    let weight: Vec<f32> = kept
        .iter()
        .map(|i| {
            let a = &long[*i];
            let pair = kept.iter().map(|j| &long[*j]).any(|c| {
                let apart = (a.top - c.top).abs();
                let kinds = matches!(
                    (a.kind, c.kind),
                    (Kind::Operator, Kind::Skill { .. }) | (Kind::Skill { .. }, Kind::Operator)
                );
                kinds
                    && (a.from - c.from).abs() <= 2.0
                    && (2.0..=1.8 * a.t() + 2.0).contains(&apart)
            });
            strong[*i] * if pair { 2.0 } else { 1.0 }
        })
        .collect();
    let thick = {
        let mut all: Vec<(f32, f32)> = kept
            .iter()
            .zip(&weight)
            .map(|(i, w)| (long[*i].t(), *w))
            .collect();
        all.sort_by(|a, b| a.0.total_cmp(&b.0));
        let half = weight.iter().sum::<f32>() / 2.0;
        let mut sum = 0.0;
        all.iter()
            .find(|(_, w)| {
                sum += w;
                sum >= half
            })
            .map_or(all[all.len() - 1].0, |v| v.0)
    };
    // 每条投票：满的话是多长，有空槽的话空槽到哪
    let mut votes: Vec<(f32, f32, usize)> = Vec::new();
    let mut tails: Vec<f32> = Vec::new();
    for (m, (i, weight)) in kept.iter().zip(&weight).enumerate() {
        let b = &long[*i];
        votes.push((b.w() / times(b.kind), *weight, m));
        if b.has_tail() {
            // 挨打前多半是满的
            let full = (b.w() + b.tail) / times(b.kind);
            votes.push((full, *weight, m));
            tails.push(full);
        }
        if b.slot_end.1 > 0.25 && b.slot_end.0 - b.to > 3.0 {
            votes.push(((b.slot_end.0 - b.from) / times(b.kind), 0.6 * weight, m));
        }
    }
    let mut best: Option<(f32, f32, usize)> = None;
    for &(v, _, _) in &votes {
        let known = hints.iter().any(|h| (v / h - 1.0).abs() < 0.035);
        if !(only && known || !only && 10.5 * thick < v && v < 24.0 * thick) {
            continue;
        }
        let mut got = vec![0.0f32; kept.len()];
        for &(u, q, m) in &votes {
            got[m] = got[m].max(q * (1.0 - (u - v).abs() / v / 0.03).max(0.0));
        }
        let mut sum = got.iter().sum::<f32>();
        for (m, i) in kept.iter().enumerate() {
            if long[*i].w() / times(long[*i].kind) > 1.04 * v {
                let part = if long[*i].kind == Kind::Enemy {
                    0.4
                } else {
                    1.0
                };
                sum -= 0.6 * weight[m] * part;
            }
        }
        if sum > 0.0 {
            sum *= (-((v / (16.0 * thick)).ln() / 0.35).powi(2)).exp();
            if known {
                sum *= 3.0;
            }
        }
        if best.is_none_or(|b| sum > b.0) {
            best = Some((sum, v, got.iter().filter(|g| **g > 0.0).count()));
        }
    }
    let (_, v, agreed) = best?;
    let near = |(u, _, _): &&(f32, f32, usize)| (u / v - 1.0).abs() < 0.03;
    // 满条和空槽够多，就不用白的那头来算准确的长度
    let plain = |u: &(f32, f32, usize)| !tails.contains(&u.0);
    let enough = votes.iter().filter(near).filter(|u| plain(u)).count() >= 3;
    let used = votes.iter().filter(near).filter(|u| !enough || plain(u));
    let (sum, n) = used.fold((0.0, 0.0), |(s, n), (u, q, _)| (s + u * q, n + q));
    let length = sum / n;
    let nearest = |a: &&f32, b: &&f32| (*a - length).abs().total_cmp(&(*b - length).abs());
    let snap = hints.iter().min_by(nearest).filter(|_| only);
    Some((snap.copied().unwrap_or(length), agreed))
}

/// 铺满画面的小视频：宽 1280 以内，形状和游戏一样。全屏游戏、2K、4K 不是。
pub(super) fn is_small_screen(w: usize, h: usize) -> bool {
    let shape = w as f32 / h as f32;
    let game = [16.0 / 9.0, 1.6].iter().any(|r| (shape - r).abs() < 0.02);
    (800..=1280).contains(&w) && game
}

/// 这张画面里的条大概是什么样，打分时拿来比。
struct Scene {
    length: f32,
    thick: f32,
    tint: f32,
    score: f32,
    core: f32,
}

/// 原来的办法认出来的一条，技能条拆开算。
struct Known {
    kind: Kind,
    from: f32,
    to: f32,
    y: f32,
    sure: bool,
}

const FIRST: usize = 34;
const SECOND: usize = 39;

fn row(kind: Kind) -> usize {
    match kind {
        Kind::Enemy | Kind::Boss => 0,
        Kind::Operator => 1,
        Kind::Skill { active: true } => 2,
        Kind::Skill { active: false } => 3,
    }
}

fn is_pair(a: Kind, b: Kind) -> bool {
    matches!(
        (a, b),
        (Kind::Operator, Kind::Skill { .. }) | (Kind::Skill { .. }, Kind::Operator)
    )
}

/// 干员的血在上、技能条在下，左头对齐，正好挨着。
fn goes_with(a: &Band, b: &Band, s: &Scene) -> bool {
    let down = if a.kind == Kind::Operator { 1.0 } else { -1.0 };
    let apart = (b.middle() - a.middle()) * down;
    is_pair(a.kind, b.kind)
        && (a.from - b.from).abs() <= 0.03 * s.length * times(a.kind) + 1.0
        && apart > 0.6 * s.thick
        && apart < 1.6 * s.thick
}

/// 打分用的数。顺序和 `weights.rs` 里的一样。
fn features(bands: &[Band], i: usize, s: &Scene, old: &[Known]) -> [f32; SECOND] {
    let b = &bands[i];
    let whole = s.length * times(b.kind);
    let part = b.w() / whole;
    let worth = |b: &Band| {
        if b.w() > 0.12 * s.length {
            (2.0 * b.strong()).min(1.0)
        } else {
            0.3 * b.strong()
        }
    };
    let (mut pair, mut full_pair) = (0.0f32, 0.0f32);
    for o in bands.iter().filter(|o| goes_with(b, o, s)) {
        pair = pair.max(worth(o));
        if o.w() > 0.93 * whole {
            full_pair = full_pair.max(worth(o));
        }
    }
    let ends = if part < 0.95 && b.slot_end.1 > 0.12 {
        (1.0 - ((b.slot_end.0 - b.from) / whole - 1.0).abs() / 0.05).max(0.0)
    } else {
        0.0
    };
    let mut same = [0.0f32; 4];
    for o in old {
        if (o.y - b.middle()).abs() > 0.6 * s.thick + 1.0 {
            continue;
        }
        let (l, r, near) = (
            (o.from - b.from).abs(),
            (o.to - b.to).abs(),
            0.03 * whole + 1.0,
        );
        if l < near && r < near {
            if o.kind == b.kind {
                same[0] = same[0].max(1.0 - (l + r) / (4.0 * near));
                same[1] = same[1].max(f32::from(u8::from(o.sure)));
            } else {
                same[2] = 1.0;
            }
        } else if o.to.min(b.to) - o.from.max(b.from) > 0.4 * b.w() {
            same[3] = 1.0;
        }
    }
    let tint = b.tint / 20.0;
    let thick = (b.t() / s.thick).ln();
    let slot = b.slot.max(0.2).ln().clamp(-0.8, 0.5);
    let yes = |v: bool| f32::from(u8::from(v));
    [
        1.0,
        b.score,
        b.core,
        tint,
        tint * tint,
        ((b.tint - s.tint) / 20.0).max(0.0),
        b.level,
        (b.level - 1.0).powi(2),
        b.uneven.min(0.2) * 10.0,
        b.drop.0.min(1.0),
        b.drop.1.min(1.0),
        b.least().min(1.0),
        thick,
        thick * thick,
        part.min(1.0),
        (1.0 - part / 0.12).max(0.0),
        (1.0 - (part - 1.0).abs() / 0.04).max(0.0),
        (part - 1.01).max(0.0) * 20.0,
        slot * yes(part < 0.95),
        ends,
        pair,
        full_pair,
        yes(b.paused),
        (b.score / s.score).min(2.0),
        b.core - s.core,
        part.min(1.0).sqrt(),
        part.min(1.0) * b.score / s.score,
        part.min(1.0) * tint,
        yes(part < 0.3) * tint,
        same[0],
        same[1],
        same[2],
        same[3],
        yes(old.len() >= 4),
        0.0,
        0.0,
        0.0,
        0.0,
        0.0,
    ]
}

fn chance(f: &[f32], weights: &[f32]) -> f32 {
    let sum = f.iter().zip(weights).map(|(a, b)| a * b).sum::<f32>();
    1.0 / (1.0 + (-sum.clamp(-30.0, 30.0)).exp())
}

/// 每一段有几成把握是血条。先单独打一遍分，再看上下成对的、同一处别的打了多少，重打一遍。
fn chances(bands: &[Band], s: &Scene, old: &[Known]) -> Vec<f32> {
    let mut all: Vec<[f32; SECOND]> = (0..bands.len())
        .map(|i| features(bands, i, s, old))
        .collect();
    let first: Vec<f32> = (0..bands.len())
        .map(|i| chance(&all[i][..FIRST], &ONE[row(bands[i].kind)]))
        .collect();
    for (i, f) in all.iter_mut().enumerate() {
        let (b, p) = (&bands[i], first[i]);
        f[FIRST] = (p.max(0.002) / (1.0 - p).max(0.002)).ln();
        if p <= 0.02 {
            continue;
        }
        for (j, o) in bands.iter().enumerate().filter(|(j, _)| *j != i) {
            if goes_with(b, o, s) {
                f[FIRST + 1] = f[FIRST + 1].max(first[j]);
            }
            let level = (o.middle() - b.middle()).abs() < 0.6 * s.thick;
            if level && o.to.min(b.to) - o.from.max(b.from) > 0.5 * b.w() {
                f[FIRST + 2] = f[FIRST + 2].max(first[j] - p);
                if o.kind != b.kind {
                    f[FIRST + 3] = f[FIRST + 3].max(first[j] - p);
                }
            }
        }
    }
    (0..bands.len())
        .map(|i| chance(&all[i], &TWO[row(bands[i].kind)]))
        .collect()
}

/// `clean` 说是的，也当成很有把握。
fn pick(
    bands: Vec<Band>,
    hints: &[f32],
    old: &[Known],
    clean: impl Fn(&Band, &Scene) -> bool,
    prefer_long: bool,
    small: bool,
) -> Option<(f32, bool, Vec<Picked>)> {
    let paused = is_paused(&bands);
    let bands: Vec<Band> = bands
        .into_iter()
        .filter(|b| b.paused == paused && b.w() > 3.0)
        .collect();
    let free = usual_length(&bands, hints, false);
    let known = |(v, _): &(f32, usize)| hints.iter().any(|h| (v / h - 1.0).abs() < 0.035);
    let (length, agreed) = match free {
        Some(f) if !small || known(&f) => f,
        _ if small => usual_length(&bands, hints, true).or(free)?,
        _ => return None,
    };
    let thick = length / 16.3;
    let typical: Vec<&Band> = bands
        .iter()
        .filter(|b| {
            b.strong() > 0.12
                && (0.6 * thick..1.6 * thick).contains(&b.t())
                && b.w() > 4.0 * thick
                && b.w() <= 1.04 * length * times(b.kind)
        })
        .collect();
    let of = |f: fn(&Band) -> f32, none| median(typical.iter().map(|b| f(b)).collect(), none);
    let scene = Scene {
        length,
        thick,
        tint: of(|b| b.tint, 15.0),
        score: of(|b| b.score, 0.4),
        core: of(|b| b.core, 0.9),
    };
    let fits = |b: &Band| {
        b.w() <= 1.05 * length * times(b.kind)
            && b.tint <= 60.0
            && b.t() > 0.45 * thick
            && b.t() < 2.1 * thick
            && b.w() >= (0.4 * thick).max(3.0)
            && b.score > 0.08
    };
    let bands: Vec<Band> = bands.into_iter().filter(fits).collect();
    let mut chance = chances(&bands, &scene, old);
    for (b, c) in bands.iter().zip(&mut chance) {
        if *c < CLEAR_CHANCE && clean(b, &scene) {
            *c = CLEAR_CHANCE;
        }
    }
    // 几个敌人的条错开压着：正好一整条长、上下又挨着认准了的敌人，也是
    let near: Vec<usize> = (0..bands.len())
        .filter(|i| bands[*i].kind == Kind::Enemy && chance[*i] >= 0.8)
        .collect();
    for (b, c) in bands.iter().zip(&mut chance) {
        let whole = b.kind == Kind::Enemy
            && (b.w() / length - 1.0).abs() <= 0.045
            && b.tint <= (scene.tint + 6.0).max(18.0)
            && b.score >= 0.5
            && b.core >= 0.9
            && b.uneven <= 0.1
            && b.least() >= 0.3;
        let beside = near.iter().map(|i| &bands[*i]).any(|o| {
            let apart = (o.middle() - b.middle()).abs() / thick;
            (0.8..4.0).contains(&apart) && o.from < b.to && b.from < o.to
        });
        if whole && beside {
            *c = c.max(0.6);
        }
        if is_hurt(b, length) {
            // 有的把白的也量进去了一截：同一条里短的那个才是蓝色到头的地方
            let same = |o: &Band| {
                (o.from - b.from).abs() <= 2.0 && (o.to + o.tail - b.to - b.tail).abs() <= 3.0
            };
            let shorter = |o: &&Band| is_hurt(o, length) && same(o) && o.to + 2.0 < b.to;
            *c = if bands.iter().any(|o| shorter(&o)) {
                0.0
            } else {
                c.max(0.99)
            };
        }
    }
    // 清楚的画面里，同一条蓝条有长有短、都很像：短的是中途颜色变了一点才断开的
    if prefer_long {
        for i in 0..bands.len() {
            let a = &bands[i];
            let longer = bands.iter().zip(&chance).filter(|(b, c)| {
                a.kind == Kind::Operator
                    && b.kind == a.kind
                    && **c >= 0.9
                    && (b.from - a.from).abs() <= 5.0
                    && (b.top - a.top).abs() <= 2.0
                    && b.w() > a.w() + 3.0
            });
            if let Some(best) = longer.map(|(_, c)| *c).reduce(f32::max) {
                chance[i] = chance[i].min(best - 0.001);
            }
        }
    }
    let picked = best_first(&bands, &chance, 0.5, 0.35).into_iter().map(|i| {
        let (fill, tail) = (bands[i].w(), bands[i].tail);
        let usual = length * times(bands[i].kind);
        // 蓝的加上刚掉的白的，不会比整条还长
        let total = if tail > 0.0 {
            usual.max(fill + tail)
        } else {
            usual
        };
        Picked {
            band: bands[i],
            chance: chance[i],
            // 只差一个来像素的算满；按比例算的话，大画面里真少 3 像素的也成了满的（2026-12-27 用户截图）
            fill: if fill > total - 1.5 { total } else { fill },
            total,
        }
    });
    Some((length, agreed >= 2, picked.collect()))
}

/// 画面糊不糊：一条深浅分明的边，最陡的那一步占了几成。没缩放过的 0.53 以上，
/// 放大过的视频 0.5 以下（2026-12-26 量了 350 张）。
pub(super) fn is_blurry(image: &Image, area: Area) -> bool {
    let mut steep = Vec::new();
    for y in (area.1..area.3).step_by(2) {
        let row: Vec<i32> = (area.0..area.2)
            .map(|x| image.bgr(x, y).iter().map(|v| i32::from(*v)).sum())
            .collect();
        for six in row.windows(6) {
            let all = (six[5] - six[0]).abs();
            if all > 150 {
                let one = six
                    .windows(2)
                    .map(|p| (p[1] - p[0]).abs())
                    .max()
                    .unwrap_or(0);
                steep.push((one as f32 / all as f32).min(1.5));
            }
        }
    }
    steep.len() > 200 && median(steep, 1.0) <= BLURRY
}

/// 左、上、右、下，右和下不含。
type Area = (usize, usize, usize, usize);

const BLURRY: f32 = 0.5;

/// 糊的或条很细的画面里重新认一遍，`old` 是原来的办法认出来的。推不出整条多长就不管。
pub(super) fn again(image: &Image, area: Area, old: &[HpBar], blurry: bool) -> Option<Vec<HpBar>> {
    let (dx, dy) = (area.0 as i32, area.1 as i32);
    let Fresh {
        old,
        length,
        picked,
        bars,
    } = fresh(image, area, old, false)?;
    if !blurry && f64::from(length) / 16.3 > super::FINE_THICK + 0.3 {
        return None; // 不糊，条也不细：原来的办法更准
    }
    let few = old.is_empty() && picked.len() < 3;
    // 长度正好是铺满时该有的，条多的话暗一些也信
    let hints = usual_lengths(area.2 - area.0);
    let full =
        |p: &&Picked| p.band.kind == Kind::Operator && (p.band.w() / p.total - 1.0).abs() < 0.015;
    // 原来就认准的，用不着为它把整个画面重算一遍
    let unseen = |b: &Band| {
        !old.iter().any(|o| {
            o.sure
                && o.kind == b.kind
                && (o.x as f32 - b.from).abs() <= 4.0
                && (o.y as f32 - b.top).abs() <= b.t()
        })
    };
    let usual = hints.iter().any(|h| (length / h - 1.0).abs() < 0.035)
        && (picked.len() >= 4
            || picked.iter().filter(full).count() >= 2
            || picked
                .iter()
                .any(|p| is_hurt(&p.band, length) && unseen(&p.band)));
    if !blurry && (few || !usual && !has_real_bars(&picked, length)) {
        return None; // 菜单之类没有血条的画面，也会凑出几条像的
    }
    let mut bars: Vec<HpBar> = bars.into_iter().map(|b| b.0).collect();
    keep_old(&mut bars, &old, (dx, dy), length, blurry);
    Some(bars)
}

/// 这个办法自己认出来的，还没和原来的合在一起。
struct Fresh {
    /// 原来认出来的，坐标从 `area` 的左上角算
    old: Vec<HpBar>,
    length: f32,
    picked: Vec<Picked>,
    /// 每条有几成把握：干员的血和技能条里低的那个
    bars: Vec<(HpBar, f32)>,
}

/// `clean`：干干净净的蓝条也算，见 [`is_clean`]。
fn fresh(image: &Image, area: Area, old: &[HpBar], clean: bool) -> Option<Fresh> {
    let (w, h) = (area.2 - area.0, area.3 - area.1);
    let data: Vec<u8>;
    let part = if (w, h) == (image.width, image.height) {
        *image
    } else {
        data = (area.1..area.3)
            .flat_map(|y| (area.0..area.2).flat_map(move |x| image.bgr(x, y)))
            .collect();
        Image::new(&data, w, h, 3)
    };
    let (dx, dy) = (area.0 as i32, area.1 as i32);
    let old: Vec<HpBar> = old
        .iter()
        .map(|b| HpBar {
            x: b.x - dx,
            y: b.y - dy,
            ..*b
        })
        .collect();
    let mut known: Vec<Known> = Vec::new();
    for b in &old {
        let (from, y, t) = (b.x as f32, b.y as f32, b.thick as f32);
        let mut add = |kind, fill: i32, y| {
            known.push(Known {
                kind,
                from,
                to: from + fill as f32,
                y,
                sure: b.sure,
            })
        };
        add(b.kind, b.fill, y + t / 2.0);
        if let Some(s) = b.skill {
            add(Kind::Skill { active: s.active }, s.fill, y + 1.5 * t);
        }
    }
    let all = bands(&part, 3..=(w / 260 + 2).max(5), 3, 1.8, &old);
    // 清楚的画面里条多，不用靠这个也推得准，去掉了反而动到真的
    let all = if clean {
        all
    } else {
        without_fakes(&part, &all)
    };
    let hints = usual_lengths(w);
    let (length, sure, picked) = pick(
        all,
        &hints,
        &known,
        |b, s| {
            let from = (area.0, area.1);
            clean && (is_clean(image, from, b, s) || is_whole(b, s))
        },
        clean,
        is_small_screen(w, h),
    )?;
    if picked.is_empty() {
        return None;
    }
    let mut bars: Vec<HpBar> = picked
        .iter()
        .map(|p| HpBar {
            x: p.band.from.round() as i32 + dx,
            y: p.band.top.round() as i32 + dy,
            thick: (p.band.bottom - p.band.top).round().max(2.0) as i32,
            fill: p.fill.round().max(1.0) as i32,
            total: p.total.round() as i32,
            sure,
            kind: p.band.kind,
            skill: None,
            shield: 0,
        })
        .collect();
    // 干员的血和下面的技能条合成一条，和原来的办法一样
    let under: Vec<Option<usize>> = (0..bars.len())
        .map(|i| {
            let a = &picked[i].band;
            let near = |j: &usize| {
                let b = &picked[*j].band;
                let apart = b.middle() - a.middle();
                is_pair(a.kind, b.kind)
                    && (a.from - b.from).abs() <= 0.03 * picked[i].total + 1.0
                    && apart > 0.6 * length / 16.3
                    && apart < 1.6 * length / 16.3
            };
            (0..bars.len())
                .filter(|_| a.kind == Kind::Operator)
                .find(near)
        })
        .collect();
    for (i, j) in under.iter().enumerate() {
        let Some(s) = j.map(|j| bars[j]) else {
            continue;
        };
        if let Kind::Skill { active } = s.kind {
            let fill = super::skill_from(s.x, s.fill, bars[i].x);
            bars[i].skill = Some(Skill { fill, active });
        }
    }
    let tint = median(picked.iter().map(|p| p.band.tint).collect(), 15.0);
    let chance = |i: usize| {
        let skill = under[i].map_or(1.0, |j| picked[j].chance);
        // 颜色和这个画面里别的条差很多的敌人，是再部署倒计时的红底之类
        if picked[i].band.kind == Kind::Enemy && picked[i].band.tint > tint + 20.0 {
            return 0.0;
        }
        picked[i].chance.min(skill)
    };
    let bars = (0..bars.len())
        .filter(|i| !under.contains(&Some(*i)))
        .map(|i| (bars[i], chance(i)))
        .collect();
    Some(Fresh {
        old,
        length,
        picked,
        bars,
    })
}

/// 有没有像样的血条：两条很像的，或者两对上下挨着的（2026-12-26 用 60 张小画面定的）。
fn has_real_bars(picked: &[Picked], length: f32) -> bool {
    let mut strong: Vec<f32> = picked.iter().map(|p| p.band.strong()).collect();
    strong.sort_by(|a, b| b.total_cmp(a));
    let thick = length / 16.3;
    let paired = |a: &&Picked| {
        let below = |b: &Picked| {
            let apart = b.band.middle() - a.band.middle();
            is_pair(a.band.kind, b.band.kind)
                && (a.band.from - b.band.from).abs() < 2.0
                && (apart - thick).abs() < 0.5 * thick
        };
        a.band.kind == Kind::Operator && picked.iter().any(below)
    };
    let clear = strong.len() >= 2 && strong[0] >= 0.3 && strong[1] >= 0.15;
    thick >= 2.5 && (clear || picked.iter().filter(paired).count() >= 2)
}

/// 原来认出来、这次没认到的也留着。
fn keep_old(bars: &mut Vec<HpBar>, old: &[HpBar], (dx, dy): (i32, i32), length: f32, blurry: bool) {
    for b in old {
        let whole = (length * times(b.kind)).round() as i32;
        let fits = b.fill as f32 <= 1.02 * whole as f32;
        let measured = b.total;
        let b = HpBar {
            x: b.x + dx,
            y: b.y + dy,
            total: if fits { whole.max(b.fill) } else { b.total },
            ..*b
        };
        let over = |o: &HpBar, fill: i32, y: i32| {
            let x = (b.x + fill).min(o.x + o.fill) - b.x.max(o.x);
            20 * x > 7 * fill.min(o.fill) && 5 * (y - o.y).abs() <= 3 * b.thick.max(o.thick)
        };
        let under = b.y + b.thick;
        let alone = |bars: &[HpBar], s: &Skill| !bars.iter().any(|o| over(o, s.fill, under));
        match bars.iter().position(|o| over(o, b.fill, b.y)) {
            // 血认到了，下面那条没认到
            Some(i) if bars[i].kind == b.kind && bars[i].skill.is_none() => {
                let total = bars[i].total;
                let skill = b.skill.filter(|s| alone(bars, s));
                bars[i].skill = skill.map(|s| Skill {
                    fill: s.fill.min(total),
                    ..s
                });
            }
            Some(_) => {}
            // 糊的画面里，看清了、长度也对得上的才留
            None if blurry && !(b.sure && fits && (measured - whole).abs() * 25 < whole) => {}
            None => {
                // 下面那条单独认到了的，就不重复
                let skill = b.skill.filter(|s| alone(bars, s));
                bars.push(HpBar { skill, ..b });
            }
        }
    }
}

/// 清楚的画面里也认一遍，只留很有把握的，给原来的办法补漏。
pub(super) fn sure_ones(image: &Image, area: Area, old: &[HpBar]) -> (Vec<HpBar>, Vec<HpBar>) {
    let Some(new) = fresh(image, area, old, true) else {
        return (Vec::new(), Vec::new());
    };
    let hints = usual_lengths(area.2 - area.0);
    let usual = hints.iter().any(|h| (new.length / h - 1.0).abs() < 0.035);
    if !usual && !has_real_bars(&new.picked, new.length) {
        return (Vec::new(), Vec::new());
    }
    let (mut sure, mut fair) = (Vec::new(), Vec::new());
    for (b, chance) in new.bars.into_iter().filter(|b| b.0.sure) {
        if chance >= CLEAR_CHANCE {
            sure.push(b);
        } else if chance >= FAIR_CHANCE && is_plain_enemy(image, &b) {
            fair.push(HpBar { sure: false, ..b });
        }
    }
    (sure, fair)
}

const CLEAR_CHANCE: f32 = 0.8;
/// 分数差一点，但一看就是敌人血条的，也算，只是没把握：特效盖着时会低到 0.73（2026-12-29 用户截图）
const FAIR_CHANCE: f32 = 0.7;

/// 一整条都是血条的橙红色，上下两边又都平直地一下子变掉。
///
/// 光放低分数线，307 张里会多 5 条假的（衣服、「PAUSE」、倒计时的红底），都不满足这个。
fn is_plain_enemy(image: &Image, b: &HpBar) -> bool {
    let (left, right) = (b.x + 1, b.x + b.fill - 1);
    let (above, below) = (b.y - 2, b.y + b.thick + 1);
    let inside = left > 0 && right < image.width as i32 && above >= 0;
    if b.kind != Kind::Enemy || b.fill < 3 * b.thick || !inside || below >= image.height as i32 {
        return false;
    }
    let of = |x: i32, y: i32| image.bgr(x as usize, y as usize).map(f64::from);
    let Some(body) = Strip::new(image, b.y, b.thick).and_then(|s| s.middle(left..right)) else {
        return false;
    };
    let [hue, saturation, value] = super::to_hsv(body.map(|v| v as u8));
    let orange = (4..=11).contains(&hue) && saturation >= 145 && value >= 150;
    // 这一行里和条的颜色一样、不一样的占多少
    let share = |y: i32, other: bool| {
        let n = (left..right).filter(|x| (apart(of(*x, y), body) >= 25.0) == other);
        n.count() as f64 / f64::from(right - left)
    };
    let middle = b.y + b.thick / 2;
    orange && share(middle, false) >= 0.8 && share(above, true) >= 0.8 && share(below, true) >= 0.8
}

/// 刚挨打的干员。右边不暗反亮，打分会很低。
fn is_hurt(b: &Band, length: f32) -> bool {
    let whole = length * times(Kind::Operator);
    b.has_tail()
        && b.score >= 0.2
        && b.uneven <= 0.1
        && (0.7..1.5).contains(&(b.t() * 16.3 / length))
        && b.w() + b.tail <= 1.05 * whole
}

/// 亮的地面上只有一条橙色技能条的：底下透上来，颜色淡了些，但不长不短正好是一整条。
fn is_whole(b: &Band, s: &Scene) -> bool {
    b.kind == (Kind::Skill { active: true })
        && !b.paused
        && (b.w() / (s.length * times(b.kind)) - 1.0).abs() <= 0.02
        && b.tint <= 32.0
        && b.score >= 0.7
        && b.core >= 0.9
        && b.uneven <= 0.1
        && b.least() >= 0.35
}

/// 蓝条是不是规规矩矩的长方形：颜色和这个画面里别的条一样，每一行的两头都在同一列。
/// 蓝色警示框的斜边、三角的底边、界面上的蓝字都不是。
fn is_clean(image: &Image, (dx, dy): (usize, usize), b: &Band, s: &Scene) -> bool {
    let looks = b.kind == Kind::Operator
        && s.thick >= 4.0
        && b.tint <= s.tint + 3.0
        && (0.95..1.32).contains(&(b.t() / s.thick))
        && b.w() >= 0.2 * s.length
        && b.score >= 0.4
        && b.core >= 0.8;
    if !looks {
        return false;
    }
    let (from, to) = (dx + b.from.round() as usize, dx + b.to.round() as usize);
    let rows = dy + b.top.round() as usize + 1..dy + b.bottom.round() as usize - 1;
    if rows.len() < 2 || rows.end > image.height || to > image.width {
        return false;
    }
    let color = [0, 1, 2].map(|k| {
        let all = rows
            .clone()
            .flat_map(|y| (from..to).map(move |x| f32::from(image.bgr(x, y)[k])));
        median(all.collect(), 0.0)
    });
    let alike = |x: usize, y: usize| {
        let p = image.bgr(x, y);
        (0..3).all(|k| (f32::from(p[k]) - color[k]).abs() <= ALIKE)
    };
    let mut heads = [Vec::new(), Vec::new()];
    for y in rows.clone() {
        let mut near = from.saturating_sub(8)..(to + 8).min(image.width);
        let same = (from..to).filter(|x| alike(*x, y)).count();
        let first = near.clone().find(|x| alike(*x, y));
        let last = near.rfind(|x| alike(*x, y));
        if let (Some(first), Some(last), true) = (first, last, 10 * same >= 9 * (to - from)) {
            heads[0].push(first as f32);
            heads[1].push(last as f32 + 1.0);
        }
    }
    // 视频压缩过，最上、最下那行可能糊掉一点，八成的行齐就行；斜边每行都错开一点
    [from, to].iter().zip(&heads).all(|(at, all)| {
        let usual = median(all.clone(), -99.0);
        let level = all.iter().filter(|v| (**v - usual).abs() <= 1.0).count();
        (usual - *at as f32).abs() <= 2.0 && 10 * level >= 8 * rows.len()
    })
}

/// 和条的颜色差这么多以内算一样，三种颜色分开比。
const ALIKE: f32 = 28.0;
/// 铺满画面的，界面缩放多半是 90% 或 100%。
fn usual_lengths(width: usize) -> [f32; 2] {
    [0.9, 1.0].map(|s| 104.4 * width as f32 / 1920.0 * s)
}

/// 铺满的小画面里只有一两条血条，右头外面的背景暗一块，就被当成空槽、把整条量长了：
/// 颜色那段正好是满条该有的长度、量出来的整条却哪种都不是，就是满的。
pub(super) fn mend_full(bars: &mut [HpBar], width: usize) {
    let hints = usual_lengths(width).map(|h| h * times(Kind::Operator));
    let is = |v: i32, h: f32| (v as f32 - h).abs() <= 1.0;
    for b in bars.iter_mut().filter(|b| b.kind == Kind::Operator) {
        let full = hints.iter().any(|h| is(b.fill, *h));
        let real = hints.iter().any(|h| is(b.total, *h));
        if full && !real && b.fill >= 11 * b.thick {
            b.total = b.fill;
        }
    }
}
