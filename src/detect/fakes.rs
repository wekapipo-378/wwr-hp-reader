//! 颜色、长短都像血条的别的东西：大块的台面、部署框的边、手牌上的色条。
//!
//! 门槛是 2026-12-27 拿 232 张画面里认出来的 927 条干员血条、191 条单独的技能条逐条量出来的。

use super::{HpBar, Image, Kind, Rect};

/// 上下外面和里面只差这么一点（占亮度的几成），是大块颜色中间的一截。
/// 下面有技能条的真条最少差 0.12；没有的最少 0.16，假的大多不到 0.15
const NO_EDGE: f64 = 0.11;
const FAINT_EDGE: f64 = 0.15;
/// 发动中的技能条都在 22 以下；手牌底边那条黄的是 26
const YELLOW: f64 = 24.0;

/// 去掉不是血条的。
pub(super) fn drop(image: &Image, bars: &mut Vec<HpBar>) {
    bars.retain(|b| {
        let at = Rect {
            x: b.x,
            y: b.y,
            w: b.fill,
            h: b.thick,
        };
        let alone = b.skill.is_none();
        match b.kind {
            Kind::Operator => {
                !(is_slab(image, at, if alone { FAINT_EDGE } else { NO_EDGE })
                    || alone && (is_frame(image, at) || is_card_line(image, at)))
            }
            Kind::Skill { active } => {
                !(is_card_line(image, at) || active && hue(middle(image, at)) >= YELLOW)
            }
            _ => true,
        }
    });
}

/// 推整条长度之前先去掉的蓝条。`paired`：下面有技能条。
pub(super) fn is_not_hp(image: &Image, at: Rect, paired: bool) -> bool {
    is_slab(image, at, NO_EDGE) || !paired && is_frame(image, at)
}

fn at(image: &Image, x: i32, y: i32) -> Option<[f64; 3]> {
    let inside = (0..image.width as i32).contains(&x) && (0..image.height as i32).contains(&y);
    inside.then(|| image.bgr(x as usize, y as usize).map(f64::from))
}

/// 量颜色的几列：两头各去掉八分之一。
fn columns(bar: Rect) -> std::ops::Range<i32> {
    let part = bar.w / 8;
    bar.x + part..bar.x + bar.w - part
}

/// 正中间那行，每种颜色的中位数。
fn middle(image: &Image, bar: Rect) -> [f64; 3] {
    let y = bar.y + bar.h / 2;
    let all: Vec<[f64; 3]> = columns(bar).filter_map(|x| at(image, x, y)).collect();
    if all.is_empty() {
        return [0.0; 3];
    }
    [0, 1, 2].map(|c| super::median(all.iter().map(|p| p[c]).collect()))
}

fn apart(a: [f64; 3], b: [f64; 3]) -> f64 {
    (0..3).map(|c| (a[c] - b[c]).abs()).fold(0.0, f64::max)
}

/// 橙、黄、绿的色相，和 OpenCV 一样 0～180。
fn hue([b, g, r]: [f64; 3]) -> f64 {
    30.0 * (g - b) / (r - g.min(b)).max(1.0)
}

/// 上面或下面出去还是一样的颜色。真的血条上下两边总是分得开的。
///
/// 一列一列比：拿整行的中间值比的话，压在青色头发上的真条也会像。
fn is_slab(image: &Image, bar: Rect, least: f64) -> bool {
    let away = 1 + (bar.h / 3).max(2);
    let mid = bar.y + bar.h / 2;
    let bright = middle(image, bar).into_iter().fold(20.0, f64::max);
    let same = |y: i32| {
        let both = |x| Some(apart(at(image, x, mid)?, at(image, x, y)?));
        let all: Vec<f64> = columns(bar).filter_map(both).collect();
        all.len() >= 3 && all.iter().sum::<f64>() < least * bright * all.len() as f64
    };
    // 隔着的几行都要一样：真条外面暗了一下，再过去又有一条蓝线的不算
    (2..=away).all(|d| same(bar.y - d)) || (2..=away).all(|d| same(bar.y + bar.h - 1 + d))
}

/// 蓝色部署框的底边：两头往上、往下都连着一样蓝的细线。
fn is_frame(image: &Image, bar: Rect) -> bool {
    // 短的是残血，旁边碰巧有蓝线也不算
    if bar.w < 11 * bar.h {
        return false;
    }
    let color = middle(image, bar);
    let line = |end: i32, y: i32| {
        let like = |p: [f64; 3]| p[0] > p[2] + 40.0 && apart(p, color) < 70.0;
        let n = (end - 3 * bar.h..end + 3 * bar.h)
            .filter_map(|x| at(image, x, y))
            .filter(|p| like(*p))
            .count() as i32;
        n >= 1 && 2 * n <= 5 * bar.h
    };
    [bar.x, bar.x + bar.w].into_iter().all(|end| {
        let up = (2..6).filter(|k| line(end, bar.y - k * bar.h / 2));
        let down = (2..6).filter(|k| line(end, bar.y + bar.h - 1 + k * bar.h / 2));
        up.count() >= 3 && down.count() >= 3
    })
}

/// 待部署卡顶上的职业色条：中间被费用的白色菱形断开，菱形后面同样的颜色又接上了。
fn is_card_line(image: &Image, bar: Rect) -> bool {
    let (t, color) = (bar.h, middle(image, bar));
    let y = bar.y + bar.h / 2;
    let end = bar.x + bar.w;
    // 费用不够的卡牌暗一半，菱形是灰的
    let white = |x: i32, y: i32| {
        at(image, x, y).is_some_and(|p| {
            let low = p.into_iter().fold(255.0, f64::min);
            low >= 90.0 && p.into_iter().fold(0.0, f64::max) - low <= 30.0
        })
    };
    let same = |x: i32| at(image, x, y).is_some_and(|p| apart(p, color) <= 45.0);
    let Some(first) = (end - t..=end + t).find(|x| white(*x, y)) else {
        return false;
    };
    // 量右头时会多带一两列白的，所以从菱形的左角往右找接上的地方
    let Some(next) = (first + 2 * t..=first + 9 * t).find(|x| (0..2 * t).all(|d| same(x + d)))
    else {
        return false;
    };
    let peak = |y: i32| (first..next).filter(|x| white(*x, y)).count() as i32;
    let (above, higher) = (peak(bar.y - t / 2 - 1), peak(bar.y - 3 * t));
    let near = (next - 2 * t..next).any(|x| white(x, y));
    near && above >= 2 && higher < above
}
