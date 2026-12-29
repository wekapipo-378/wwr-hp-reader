//! 子弹时间：选中干员时，左边出来一栏，旁边的条被它的影子压暗。
//!
//! 条还是平的、整条长度也不变，只有颜色要补亮。左栏那条长长的蓝色「生命」条在，才算选中了干员；
//! 别的画面一个像素都不动。数都是 2026-12-28 从录像里 160 多张选中干员的画面量的。

use super::{ends_empty, recheck, screen_lengths, to_hsv, HpBar, Image, Kind, Rect};
use std::ops::Range;

/// 「生命」条在画面多高的地方、多粗（占画面高的几成）、至少多长（占画面宽的几成）。
/// 满血时长 0.26～0.3，残血会短
const LINE_ROWS: (f64, f64) = (0.445, 0.475);
const LINE_THICK: (f64, f64) = (0.0055, 0.012);
const LINE_LONG: f64 = 0.04;
/// 影子：画面这么宽的地方（占几成），亮度剩几成。再往左一样暗，再往右没有影子
const SHADE: [(f64, f64); 7] = [
    (0.208, 0.74),
    (0.240, 0.77),
    (0.270, 0.84),
    (0.290, 0.88),
    (0.320, 0.92),
    (0.354, 0.96),
    (0.385, 1.0),
];
/// 选朝向时整个画面再暗到这么多
const TURNING: f64 = 0.61;
/// 选朝向时「生命」条的蓝也暗到这以下
const DIMMED: u8 = 200;
/// 界面缩放 100% 时，「生命」条在画面正中往上这么多（占画面宽的几成）；缩放小了就近一些
const LINE_UP: f64 = 48.0 / 1920.0;

/// 左栏在画面里的位置。
pub(super) struct Panel {
    game: Rect,
    /// 「生命」条也暗了：在拖着放干员、选朝向
    turning: bool,
    /// 干员的整条有多长：从「生命」条的高低看出界面缩放
    whole: Option<f64>,
}

/// 整张画面，或者框住的游戏窗口里，有没有左栏。
pub(super) fn panel(image: &Image, region: Rect) -> Option<Panel> {
    let whole = Rect {
        x: 0,
        y: 0,
        w: image.width as i32,
        h: image.height as i32,
    };
    let inside = region.x >= 0
        && region.y >= 0
        && region.x + region.w <= whole.w
        && region.y + region.h <= whole.h;
    in_game(image, whole).or_else(|| in_game(image, region).filter(|_| inside))
}

fn in_game(image: &Image, game: Rect) -> Option<Panel> {
    let shape = f64::from(game.w) / f64::from(game.h.max(1));
    if !(1.5..=1.85).contains(&shape) || game.w < 640 {
        return None;
    }
    let row = |part: f64| game.y + (part * f64::from(game.h)) as i32;
    let tall = |part: f64| (part * f64::from(game.h)).ceil() as i32;
    let long = (LINE_LONG * f64::from(game.w)) as i32;
    let at = |x: i32, y: i32| image.bgr((game.x + x) as usize, y as usize);
    // 这一行有几成是「生命」条的蓝。最左边两列可能糊了
    let blue = |y: i32| {
        let n = (2..long).filter(|x| is_line(at(*x, y))).count() as i32;
        f64::from(n) / f64::from(long - 2)
    };
    // 视频压缩的杂点会让一小片颜色偏一点
    let is_top = |y: &i32| (0..tall(LINE_THICK.0)).all(|i| blue(y + i) >= 0.75);
    let top = (row(LINE_ROWS.0)..row(LINE_ROWS.1)).find(is_top)?;
    // 上下都要断开：一大片蓝的是地图
    if blue(top - 3) >= 0.5 || blue(top + tall(LINE_THICK.1)) >= 0.5 {
        return None;
    }
    let up = f64::from(game.h) / 2.0 - f64::from(top - game.y);
    let known = screen_lengths(game.w as usize);
    let whole = match up / (LINE_UP * f64::from(game.w)) {
        0.86..0.93 => Some(known[0]),
        0.94..=1.04 => Some(known[1]),
        _ => None,
    };
    let turning = at(long / 2, top + tall(LINE_THICK.0) - 1)[0] < DIMMED;
    Some(Panel {
        game,
        turning,
        whole,
    })
}

/// 「生命」条的蓝色：几乎不带红，选朝向时暗了会多带一点。正在淡入淡出的会透出后面的颜色，不算。
fn is_line([b, g, r]: [u8; 3]) -> bool {
    let red = if b < DIMMED { 30 } else { 16 };
    let part = f64::from(g) / f64::from(b.max(1));
    b >= 135 && r <= red && (0.56..=0.73).contains(&part)
}

impl Panel {
    /// 左栏和立绘再往右就碰不到了。
    fn edge(&self) -> i32 {
        self.game.x + (0.45 * f64::from(self.game.w)) as i32
    }

    /// 补亮以后的画面。拖着放干员时说不准整个暗没暗，两种都给。
    pub(super) fn lit(&self, image: &Image) -> Vec<Vec<u8>> {
        let mut all = vec![self.brighten(image, 1.0)];
        if self.turning {
            all.push(self.brighten(image, 1.0 / TURNING));
        }
        all
    }

    fn brighten(&self, image: &Image, more: f64) -> Vec<u8> {
        let gains: Vec<f64> = (0..image.width as i32)
            .map(|x| {
                let part = f64::from(x - self.game.x) / f64::from(self.game.w);
                more / shade(part)
            })
            .collect();
        (0..image.height)
            .flat_map(|y| (0..image.width).map(move |x| (x, y)))
            .flat_map(|(x, y)| {
                image
                    .bgr(x, y)
                    .map(|v| (f64::from(v) * gains[x]).round().min(255.0) as u8)
            })
            .collect()
    }

    /// 立绘的影子深浅不一，有的条往左还在变暗，只量到半截：顺着蓝条往左走，
    /// 颜色没变、只是慢慢变暗的，补成和右边一样亮。没有这样的条就不用再认。
    pub(super) fn even_out(&self, image: &Image, bars: &[HpBar]) -> Option<Vec<u8>> {
        let most = screen_lengths(self.game.w as usize)[1] as i32 + 2;
        let mut data: Option<Vec<u8>> = None;
        for b in bars {
            let far = b.x >= self.edge() || b.x + b.fill > image.width as i32;
            if b.kind != Kind::Operator || far || b.fill < 40 || b.fill + 3 > most {
                continue;
            }
            let rows = b.y + 2..(b.y + b.thick - 2).max(b.y + 3);
            let light = |x: i32| {
                let all = rows.clone().map(|y| {
                    let [h, s, v] = to_hsv(image.bgr(x as usize, y as usize));
                    let blue = (90..=108).contains(&h) && (75..=140).contains(&s);
                    blue.then_some(f64::from(v))
                });
                let all: Option<Vec<f64>> = all.collect();
                all.map(super::median)
            };
            // 条里面的亮度，从左头里面几列开始往左走
            let mut seen: Vec<(i32, f64)> = Vec::new();
            let from = b.x + 8;
            for x in (0..from).rev() {
                let near: Vec<f64> = seen.iter().rev().take(4).map(|p| p.1).collect();
                let next = light(x).filter(|v| {
                    near.is_empty() || (v / super::median(near.clone()) - 1.0).abs() <= 0.08
                });
                let Some(v) = next else { break };
                if b.x + b.fill - x > most {
                    // 比整条还长，不是条
                    seen.clear();
                    break;
                }
                seen.push((x, v));
            }
            if seen.last().is_none_or(|p| p.0 > b.x - 3) {
                continue;
            }
            let own = light(b.x + b.fill / 2).unwrap_or(seen[0].1);
            let data = data.get_or_insert_with(|| {
                let all = (0..image.height).flat_map(|y| (0..image.width).map(move |x| (x, y)));
                all.flat_map(|(x, y)| image.bgr(x, y)).collect()
            });
            // 左头外面几列也跟着补，免得凭空多出一条边
            let (last, v) = *seen.last()?;
            seen.extend((1..=8).map(|d| (last - d, v)).filter(|p| p.0 >= 0));
            let down = (b.y + 2 * b.thick + 3).min(image.height as i32);
            for (x, v) in seen {
                for y in (b.y - 3).max(0)..down {
                    let at = 3 * (y as usize * image.width + x as usize);
                    for c in &mut data[at..at + 3] {
                        *c = (f64::from(*c) * own / v).round().min(255.0) as u8;
                    }
                }
            }
        }
        data
    }

    /// 去掉左栏「攻击范围」里的橙色格子；干员的左头可能被左栏、立绘、选朝向的白框盖住，
    /// 剩下的一截看着像没满：右边看得见空槽尽头才算有把握。
    pub(super) fn check(&self, image: &Image, bars: &mut Vec<HpBar>) {
        let g = self.game;
        bars.retain(|b| {
            let x = f64::from(b.x + b.fill / 2 - g.x) / f64::from(g.w);
            let y = f64::from(b.y - g.y) / f64::from(g.h);
            let grid = (0.0..0.15).contains(&x) && (0.35..0.47).contains(&y);
            // 敌人的整条比干员的短
            let long = self.whole.is_some_and(|w| f64::from(b.total) > w);
            let doubtful = b.kind == Kind::Enemy && !b.sure;
            !(grid && b.kind == Kind::Enemy || doubtful && (long || !is_ruled(image, b)))
        });
        let near = |b: &HpBar| self.turning || b.x < self.edge();
        let ours = |b: &HpBar| matches!(b.kind, Kind::Operator | Kind::Skill { .. });
        // 同一张画面里干员的整条都一样长，短一截的也是左头被盖住了
        let most = bars.iter().filter(|b| ours(b) && b.sure).map(|b| b.total);
        let most = most.max().unwrap_or(0);
        for b in bars.iter_mut().filter(|b| ours(b) && near(b)) {
            let whole = b.total - b.fill <= 3 || ends_empty(image, b);
            b.sure &= whole && b.total + 3 >= most;
        }
        if let Some(whole) = self.whole {
            measure_again(image, bars, whole);
            bars.iter_mut().for_each(|b| even_whole(b, whole));
        }
    }
}

/// 条的上下两边是平的：每一列都在同样的高低断开。斜着看的地砖边，红的一截只有几列对得上。
/// 2026-12-28 量过选中干员的 181 张画面：真的敌人血条每 100 列至少有 98 列断开，地砖边多半不到 95。
fn is_ruled(image: &Image, b: &HpBar) -> bool {
    let columns = b.x.max(0) + 1..(b.x + b.fill - 1).max(b.x + 2).min(image.width as i32);
    let n = columns.end - columns.start;
    // 上下隔着边的两行差多少（亮度的对数）
    let breaks = |a: i32, z: i32| {
        let of = |y: i32, x: i32| {
            let y = y.clamp(0, image.height as i32 - 1);
            image
                .bgr(x as usize, y as usize)
                .map(|v| (f64::from(v) + 8.0).ln())
        };
        let cut = |x: &i32| {
            let (p, q) = (of(a, *x), of(z, *x));
            (0..3).any(|i| (p[i] - q[i]).abs() > 0.12)
        };
        columns.clone().filter(cut).count() as i32
    };
    // 量出来的粗细、上边都可能差一行
    let shifts = [-1, 0, 1];
    n < 1
        || shifts.iter().any(|t| {
            shifts.iter().any(|d| {
                let (top, low) = (b.y + d, b.y + d + b.thick + t);
                let both = breaks(top - 2, top + 1).min(breaks(low + 1, low - 2));
                100 * both >= 95 * n
            })
        })
}

/// `after` 是 `b` 的血右头后面那一段：被另一个干员的条压着，就不知道是空的还是盖住了。
pub(super) fn is_over(other: &HpBar, b: &HpBar, after: &Range<i32>) -> bool {
    let ours = matches!(other.kind, Kind::Operator | Kind::Skill { .. });
    let lines = if other.skill.is_some() { 2 } else { 1 };
    // 条的下边还有一道黑影
    let rows = other.y..other.y + lines * other.thick + 3;
    ours && after.len() >= 3
        && (other.y - b.y).abs() > 2
        && (other.y - b.y - b.thick).abs() > 2
        && rows.start < b.y + b.thick
        && b.y < rows.end
        && other.x < after.end
        && after.start < other.x + other.total
}

/// 同一种条的整条都一样长，差两三列是两头糊了。`whole` 是干员的，敌人的是它的六分之五。
fn even_whole(b: &mut HpBar, whole: f64) {
    let long = match b.kind {
        Kind::Enemy => (whole / 1.2).round() as i32,
        _ => (whole - 0.01).ceil() as i32,
    };
    let old = b.total;
    if (old - long).abs() > 3 {
        return;
    }
    let even = |fill: i32| if fill >= old { long } else { fill.min(long) };
    (b.total, b.fill) = (long, even(b.fill));
    if let Some(skill) = &mut b.skill {
        skill.fill = even(skill.fill);
    }
}

/// 整条多长知道了，两头再量一遍：量得清楚的摆准、算有把握，有把握的只改差得明显的。
fn measure_again(image: &Image, bars: &mut Vec<HpBar>, whole: f64) {
    let mut skills = Vec::new();
    let mut moved = Vec::new();
    let all = bars.clone();
    for b in bars.iter_mut().filter(|b| b.kind == Kind::Operator) {
        let Some(mut new) = recheck::measure(image, b, whole) else {
            continue;
        };
        let after = new.x + new.fill..new.x + new.whole;
        new.sure &= !all.iter().any(|other| is_over(other, b, &after));
        let (from, to) = (new.x - b.x, new.x + new.fill - b.x - b.fill);
        let far = from.abs() >= 2 || to.abs() >= 2;
        if b.sure && !(new.sure && new.skill_sure && new.better && far) {
            continue;
        }
        (b.x, b.y, b.fill, b.total) = (new.x, new.y, new.fill, new.whole);
        // 只认出一小截的，粗细也量不准
        let thick = (whole / 18.0).round() as i32;
        if (b.thick - thick).abs() >= 2 {
            b.thick = thick;
        }
        (b.skill, b.sure) = (new.skill, new.sure);
        // 左头看得见，血和技能条只有一条的右头看得清：拆开，各标各的
        if new.headed && new.sure != new.skill_sure {
            skills.extend(b.skill.take().map(|s| HpBar {
                y: b.y + b.thick,
                fill: s.fill.max(1),
                kind: Kind::Skill { active: s.active },
                sure: new.skill_sure,
                shield: 0,
                ..*b
            }));
        }
        moved.push(*b);
    }
    // 同一条原来认成了几截的，只留摆准的；几截都摆到了一处，先留有把握的
    moved.sort_by_key(|m| !m.sure);
    for m in &moved {
        if !bars.contains(m) {
            continue;
        }
        let mut kept = false;
        bars.retain(|b| {
            let blood = b.kind == m.kind && (b.y - m.y).abs() <= 2;
            let skill = matches!(b.kind, Kind::Skill { .. });
            let skill = skill && (b.y - m.y - m.thick).abs() <= 2;
            let inside = b.x >= m.x - 3 && b.x + b.fill <= m.x + m.total + 3;
            if b == m && !kept {
                kept = true;
                return true;
            }
            !((blood || skill) && inside)
        });
    }
    bars.extend(skills);
}

fn shade(part: f64) -> f64 {
    if part < 0.0 {
        return 1.0;
    }
    let Some(i) = SHADE.iter().position(|(x, _)| part < *x) else {
        return 1.0;
    };
    if i == 0 {
        return SHADE[0].1;
    }
    let ((x0, v0), (x1, v1)) = (SHADE[i - 1], SHADE[i]);
    v0 + (v1 - v0) * (part - x0) / (x1 - x0)
}
