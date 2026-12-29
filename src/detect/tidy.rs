//! 收尾：框的四边对准颜色变到一半的地方。
//!
//! 前面几步差一两列就不管了，百分比差不多；可框歪了一眼就看得出来，短的技能条差两列就是 2%
//! （2026-12-27 用户的 1080p 截图，13 条里 6 条歪了 1～2 像素）。

use super::verify::{apart, brightest, Color, Strip};
use super::{HpBar, Image, Kind};

/// 最多挪几像素；差得更多的不是没对准，是认错了，不在这里管
const REACH: i32 = 3;

pub(super) fn tidy(image: &Image, bars: &mut [HpBar]) {
    let others: Vec<(i32, i32, i32)> = bars.iter().map(|b| (b.x, b.y, b.x + b.fill)).collect();
    // 同一画面里条都差不多粗：别的都有 5 像素，只有 3 像素的是上下没量全
    let mut thick: Vec<i32> = bars.iter().map(|b| b.thick).collect();
    thick.sort_unstable();
    let usual = thick.get(thick.len() / 2).copied().unwrap_or(0);
    for b in bars.iter_mut() {
        if usual.max(b.thick) < 5 || b.thick < 3 || b.fill < 10 || b.kind == Kind::Boss {
            continue;
        }
        // 先对上下：技能条紧接在血下面，行错了左右也量不准
        rows(image, b, if b.thick + 1 < usual { 2 } else { 1 });
        sides(image, b, &others);
    }
}

/// 往外 `n` 格才是最后一格条，负的是往里；看不清楚是 `None`。`far(i)` 是往外第 `i` 格和条差多少。
fn edge(far: impl Fn(i32) -> Option<f64>, least: f64, reach: i32) -> Option<i32> {
    let step = |n: i32| -> Option<f64> {
        let d = |i: i32| far(n + i);
        let (inner, near, last) = (d(-2)?, d(-1)?, d(0)?);
        let (next, out, more) = (d(1)?, d(2)?, d(3)?);
        let change = out.max(more);
        let clear = change > least && out.min(more) >= 0.7 * change;
        // 视频压缩会让头上一两列发亮，差到一半也还是条
        // 但不会和条差得太多，那是旁边的光（用户截图：左头外三列白光算进去了）
        let still = inner <= 0.45 * change && near <= 0.55 * change && last < 0.5 * change;
        let still = still && inner.max(near) <= least;
        (clear && still && next >= 0.5 * change).then_some(next - last)
    };
    // 慢慢变淡的边有几处都像，挑变得最陡的；一样的挑离现在近的
    let mut best: Option<(i32, f64)> = None;
    for n in (0..=reach).flat_map(|n| [n, -n]) {
        if let Some(c) = step(n).filter(|c| best.is_none_or(|(_, most)| *c > most)) {
            best = Some((n, c));
        }
    }
    best.map(|(n, _)| n)
}

/// 两条紧挨着，中间只隔一列暗的：条从暗的后面一列开始。
fn seam(far: impl Fn(i32) -> Option<f64>, least: f64) -> Option<i32> {
    let dark = |n: &i32| {
        let d = |i: i32| far(n + i).unwrap_or(f64::MAX);
        d(1) > least && [-2, -1, 0, 3, 4].iter().all(|i| 2.0 * d(*i) < d(1))
    };
    (0..=REACH).flat_map(|n| [n, -n]).find(dark)
}

fn least(body: Color) -> f64 {
    (0.25 * brightest(body)).max(20.0)
}

/// 这一头附近条的颜色；和整条差得多的是被别的东西盖着，不算。
fn body_near(strip: &Strip, b: &HpBar, xs: std::ops::Range<i32>) -> Option<Color> {
    let whole = strip.middle(b.x + 2..b.x + b.fill - 2)?;
    let near = strip.middle(xs)?;
    (apart(whole, near) <= (0.2 * brightest(whole)).max(16.0)).then_some(near)
}

fn sides(image: &Image, b: &mut HpBar, others: &[(i32, i32, i32)]) {
    let Some(strip) = Strip::new(image, b.y, b.thick) else {
        return;
    };
    let (x, end, room) = (b.x, b.x + b.fill, 2 * b.thick);
    let full = b.fill + 1 >= b.total;
    let level = |(ox, oy, _): &&(i32, i32, i32)| *ox != x && (oy - b.y).abs() <= b.thick;
    // 另一条的右头就在左边：颜色一样，要找中间那一列暗的
    let joined = others
        .iter()
        .filter(level)
        .any(|(ox, _, stop)| *ox < x && *stop + 6 >= x);
    let left = body_near(&strip, b, x + 3..(x + 3 + room).min(end - 1)).and_then(|body| {
        let far = |i: i32| strip.at(x - i).map(|c| apart(c, body));
        // 蓝、绿、红都更亮的是白字盖在条上，不往里切
        let washed = |x: i32| {
            let c = strip.at(x);
            c.is_some_and(|c| (0..3).all(|k| c[k] > body[k] + 8.0))
        };
        let found = edge(far, least(body), REACH);
        let found = found.filter(|n| !(x..x - n).any(washed));
        found.or_else(|| {
            let found = joined.then(|| seam(far, 0.1 * brightest(body)));
            found.flatten()
        })
    });
    // 下面技能条的左头和血是齐的：两边说的不一样，多半是有一边沾着光，挪得少的才对
    let below = b.skill.filter(|s| s.fill >= 10).and_then(|s| {
        let strip = Strip::new(image, b.y + b.thick, b.thick)?;
        let body = strip.middle(x + 3..(x + 3 + room).min(x + s.fill - 1))?;
        edge(
            |i| strip.at(x - i).map(|c| apart(c, body)),
            least(body),
            REACH,
        )
    });
    let left = match (left, below) {
        (Some(a), Some(b)) if b.abs() < a.abs() => Some(b),
        _ => left,
    };
    // 满的条正好是整条的长度，头上缺的几列是被影子、线盖着，不往里切
    // 差两列也多半是满的，显示时会补成满的，别再切
    let nearly = b.fill + 2 >= b.total;
    let skill_nearly = b.skill.is_some_and(|s| s.fill + 2 >= b.total);
    let left = left.filter(|n| *n >= 0 || !(nearly || skill_nearly));
    let right = body_near(&strip, b, (end - 3 - room).max(x + 1)..end - 3).and_then(|body| {
        let far = |i: i32| strip.at(end - 1 + i).map(|c| apart(c, body));
        let n = edge(far, least(body), REACH)?;
        // 右头上下不齐的按长的算，不往里切
        let limit = (0.2 * brightest(body)).max(16.0);
        let uneven = (end + n..end).any(|x| strip.still(x, body, limit, b.kind));
        (!uneven && (n >= 0 || !nearly)).then_some(n)
    });
    let skill_end = b.skill.filter(|s| s.fill >= 6).and_then(|s| {
        let strip = Strip::new(image, b.y + b.thick, b.thick)?;
        let stop = x + s.fill;
        let body = strip.middle((stop - 3 - room).max(x + 1)..stop - 2)?;
        let far = |i: i32| strip.at(stop - 1 + i).map(|c| apart(c, body));
        edge(far, least(body), REACH)
    });
    let skill_end = skill_end.filter(|n| *n >= 0 || !skill_nearly);
    b.x = x - left.unwrap_or(0);
    let fill = end + right.unwrap_or(0) - b.x;
    // 整条是拿颜色的长度估的，两头都看清了、比它长：整条跟着变长
    if !b.sure && left.is_some() && right.is_some() && fill >= b.total + 2 {
        (b.fill, b.total) = (fill, fill);
    }
    // 满的还是满的：右头看不清时只是整条跟着左头挪
    b.fill = if full && (right.is_none() || (fill - b.total).abs() <= 1) {
        fill.max(b.fill).min(b.total)
    } else {
        fill.min(b.total)
    };
    if let Some(s) = &mut b.skill {
        let whole = s.fill + 1 >= b.total;
        let stop = x + s.fill + skill_end.unwrap_or(0);
        if !(whole && (skill_end.is_none() || stop - b.x + 1 >= b.total)) {
            s.fill = (stop - b.x).clamp(0, b.total);
        }
    }
}

/// 上下两边。
fn rows(image: &Image, b: &mut HpBar, reach: i32) {
    let Some(body) =
        Strip::new(image, b.y, b.thick).and_then(|strip| strip.middle(b.x + 2..b.x + b.fill - 2))
    else {
        return;
    };
    let row = |y: i32| -> Option<f64> {
        let y = usize::try_from(y).ok().filter(|y| *y < image.height)?;
        let xs = b.x + 2..(b.x + b.fill - 2).min(image.width as i32);
        let far = xs.map(|x| apart(image.bgr(x as usize, y).map(f64::from), body));
        Some(super::median(far.collect()))
    };
    let (top, bottom) = (b.y, b.y + b.thick);
    let up = edge(|i| row(top - i), least(body), reach).unwrap_or(0);
    let down = edge(|i| row(bottom - 1 + i), least(body), reach).unwrap_or(0);
    (b.y, b.thick) = (top - up, b.thick + up + down);
}

#[cfg(test)]
mod tests {
    use super::*;

    const W: usize = 400;
    const BLUE: [u8; 3] = [200, 160, 90];
    const SLOT: [u8; 3] = [60, 60, 60];

    /// 灰底，按「左、上、宽、高、颜色」一块块画上去。
    fn draw(parts: &[(usize, usize, usize, usize, [u8; 3])]) -> Vec<u8> {
        let mut data = vec![110; W * 100 * 3];
        for (left, top, w, h, color) in parts {
            for y in *top..top + h {
                for x in *left..left + w {
                    data[3 * (y * W + x)..][..3].copy_from_slice(color);
                }
            }
        }
        data
    }

    fn after(data: &[u8], (x, y, thick, fill): (i32, i32, i32, i32)) -> (i32, i32, i32, i32) {
        let mut bars = [HpBar {
            x,
            y,
            thick,
            fill,
            total: 125,
            sure: true,
            kind: Kind::Operator,
            skill: None,
            shield: 0,
        }];
        tidy(&Image::new(data, W, 100, 3), &mut bars);
        let b = bars[0];
        (b.x, b.y, b.thick, b.fill)
    }

    #[test]
    fn a_crooked_box_is_put_straight() {
        let data = draw(&[(100, 40, 80, 7, BLUE), (180, 40, 45, 7, SLOT)]);
        let right = (100, 40, 7, 80);
        assert_eq!(after(&data, right), right);
        assert_eq!(after(&data, (102, 41, 6, 76)), right);
        assert_eq!(after(&data, (98, 40, 7, 84)), right);
    }

    #[test]
    fn light_beside_the_head_is_not_blood() {
        // 用户截图：左头外面三列白光，框多出去 3 像素
        let light = (97, 40, 3, 7, [230, 215, 180]);
        let data = draw(&[(100, 40, 80, 7, BLUE), (180, 40, 45, 7, SLOT), light]);
        assert_eq!(after(&data, (100, 40, 7, 80)), (100, 40, 7, 80));
    }

    #[test]
    fn a_full_bar_is_never_cut() {
        // 右头两列盖着影子：还是满的
        let data = draw(&[(100, 40, 125, 7, BLUE), (223, 40, 2, 7, SLOT)]);
        assert_eq!(after(&data, (100, 40, 7, 125)).3, 125);
    }
}
