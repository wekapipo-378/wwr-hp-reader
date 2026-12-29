//! 长度不固定的深红条（Boss 那种）：人按了按钮才找，平时的识别不走这里。
//!
//! 找一整段颜色一样、上下边都平直的深红。整条多长看空槽，看不出来就先当满的，由人去拉。

use super::verify::{apart, Color, Strip};
use super::{long_total, slot_end, steady_ends, to_hsv, HpBar, Image, Kind, Rect};

/// 深红：色相在两头，够艳，也不太暗
fn is_deep_red(p: [u8; 3]) -> bool {
    let [hue, saturation, value] = to_hsv(p);
    (hue <= 4 || hue >= 172) && saturation >= 150 && value >= 90
}

/// `region` 里没标过的深红条，从上到下，一律没把握；后面写着整条多长知不知道。
pub fn find_long(image: &Image, region: Rect, known: &[HpBar]) -> Vec<(HpBar, bool)> {
    let (w, h) = (image.width as i32, image.height as i32);
    let (x0, x1) = (region.x.max(0), region.x.saturating_add(region.w).min(w));
    let (y0, y1) = (
        region.y.max(3),
        region.y.saturating_add(region.h).min(h - 3),
    );
    let least = (w / 32).max(20); // 1920 宽时 60 像素；再短的和红框、花纹分不清
    let red = |x: i32, y: i32| is_deep_red(image.bgr(x as usize, y as usize));
    let mut found: Vec<(HpBar, bool)> = Vec::new();
    for y in (y0..y1).step_by(2) {
        let mut x = x0;
        while x < x1 {
            let start = x;
            while x < x1 && (red(x, y) || (x + 1 < x1 && red(x + 1, y) && x > start)) {
                x += 1;
            }
            if x - start >= least {
                let there = |b: &HpBar| {
                    (b.y - 1..=b.y + b.thick).contains(&y) && start < b.x + b.total && b.x < x
                };
                if !found.iter().map(|f| &f.0).chain(known).any(there) {
                    found.extend(outline(image, (start, x), y));
                }
            }
            x += 1;
        }
    }
    found
}

/// 从一行里的一段量出整条。
fn outline(image: &Image, (from, to): (i32, i32), y: i32) -> Option<(HpBar, bool)> {
    let (w, h) = (image.width as i32, image.height as i32);
    let red = |x: i32, y: i32| is_deep_red(image.bgr(x as usize, y as usize));
    let share = |y: i32, l: i32, r: i32| {
        f64::from((l..r).filter(|x| red(*x, y)).count() as i32) / f64::from(r - l)
    };
    let row = |y: &i32| share(*y, from, to) >= 0.85;
    let top = (0..=y).rev().take_while(row).last()?;
    let bottom = (y..h).take_while(row).last()? + 1;
    let thick = bottom - top;
    // 普通血条在 1920 宽时粗 6～8，这种更粗；红色警示框的边只有 5～7
    let least = f64::from(w) / 1920.0 * 7.5;
    let thin = f64::from(thick) < least;
    if thin || thick > (w / 80).max(8) || to - from < 6 * thick || top < 3 || bottom + 3 > h {
        return None;
    }
    // 上下每一行的两头都要对齐：花纹、特效的边是斜的
    let ends = |y: i32| {
        let left = (from - 6..to).find(|x| *x >= 0 && red(*x, y))?;
        let right = (from..(to + 6).min(w)).rev().find(|x| red(*x, y))?;
        Some((left, right))
    };
    let even = (top + 1..bottom - 1)
        .all(|y| ends(y).is_some_and(|(l, r)| (l - from).abs() <= 2 && (r + 1 - to).abs() <= 2));
    let strip = Strip::new(image, top, thick)?;
    let body = strip.middle(from + 2..to - 2)?;
    let of = |x: i32, y: i32| image.bgr(x as usize, y as usize).map(f64::from);
    // 紧挨着上下就不是这个红了
    let clear = |y: i32| {
        let other = (from + 2..to - 2).filter(|x| apart(of(*x, y), body) >= 25.0);
        10 * other.count() as i32 >= 8 * (to - from - 4)
    };
    if !even || !clear(top - 2) || !clear(bottom + 1) {
        return None;
    }
    let fill = Rect {
        x: from,
        y: top,
        w: to - from,
        h: thick,
    };
    let fill = steady_ends(image, fill);
    if in_frame(image, fill, body) {
        return None;
    }
    let whole = whole_length(image, fill);
    let bar = HpBar {
        x: fill.x,
        y: fill.y,
        thick: fill.h,
        fill: fill.w,
        total: whole.unwrap_or(fill.w),
        sure: false,
        kind: Kind::Boss,
        skill: None,
        shield: 0,
    };
    Some((bar, whole.is_some()))
}

/// 是红色警示框的一条边：头上连着往上、往下拐的红线。血条的头外面没有。
fn in_frame(image: &Image, fill: Rect, body: Color) -> bool {
    let (w, h) = (image.width as i32, image.height as i32);
    let near = 2 * fill.h; // 框的边是斜的，往两边多看一点
    let like = |x: i32, y: i32| {
        let p = image.bgr(x as usize, y as usize);
        is_deep_red(p) && apart(p.map(f64::from), body) <= 60.0
    };
    let line = |x: i32, y: i32| {
        (0..h).contains(&y)
            && (x - near..=x + near)
                .filter(|x| (0..w).contains(x) && like(*x, y))
                .count()
                >= 3
    };
    let (top, bottom) = (fill.y, fill.y + fill.h);
    [fill.x, fill.x + fill.w].iter().any(|x| {
        let up = (3..3 + fill.h).all(|d| line(*x, top - d));
        let down = (3..3 + fill.h).all(|d| line(*x, bottom - 1 + d));
        up || down
    })
}

/// 整条多长。量得出空槽就用空槽；不然看对称：顶上的沿屏幕正中，别的沿条中间的小图案。
/// 都看不出来就是 `None`，不猜。
fn whole_length(image: &Image, fill: Rect) -> Option<i32> {
    let (w, h) = (image.width as i32, image.height as i32);
    let across = w - 2 * fill.x;
    if 6 * fill.y < h && 4 * across >= w && fill.w <= across + 4 {
        return Some(across.max(fill.w));
    }
    let middle = emblem(image, fill).map(|c| (2.0 * (c - f64::from(fill.x))).round() as i32);
    if let Some(guess) = middle.filter(|t| *t >= fill.w - 4) {
        // 图案的正中差一个像素，整条就差两个：附近看得见槽的头就用它
        let end = slot_end(image, fill, fill.x + guess, fill.h.min(6));
        return Some(end.map_or(guess, |e| e - fill.x).max(fill.w));
    }
    long_total(image, fill)
}

/// 条中间那个暗红小图案（上面像冠，下面是尖的）的正中在哪一列。
fn emblem(image: &Image, fill: Rect) -> Option<f64> {
    let (w, h) = (image.width as i32, image.height as i32);
    let k = f64::from(w) / 1920.0;
    let tall = (9.0 * k).round() as i32;
    let (above, below) = (fill.y - 2 - tall..fill.y - 2, fill.y + fill.h + 2);
    let below = below..below + tall * 2 / 3;
    if above.start < 0 || below.end > h {
        return None;
    }
    let dark = |x: i32, y: i32| {
        let [hue, saturation, value] = to_hsv(image.bgr(x as usize, y as usize));
        (hue <= 6 || hue >= 170) && saturation >= 105 && value >= 45
    };
    let count = |x: i32, rows: &std::ops::Range<i32>| rows.clone().filter(|y| dark(x, *y)).count();
    let last = (fill.x + (110.0 * k) as i32).min(w);
    let columns: Vec<(usize, usize)> = (fill.x..last)
        .map(|x| (count(x, &above), count(x, &below)))
        .collect();
    // 图案差不多这么宽：在这么宽的窗口里上下都有红，两边就没有了
    let wide = (32.0 * k) as usize;
    let sum = |part: &[(usize, usize)]| part.iter().fold((0, 0), |s, c| (s.0 + c.0, s.1 + c.1));
    let best = (0..columns.len().checked_sub(wide)?).max_by_key(|i| {
        let (a, b) = sum(&columns[*i..*i + wide]);
        a.min(2 * b) + b
    })?;
    let part = &columns[best..best + wide];
    let (a, b) = sum(part);
    let area = wide * tall as usize;
    let outside = |r: std::ops::Range<usize>| {
        let part = columns.get(r).unwrap_or(&[]);
        let (a, b) = sum(part);
        (a + b) as f64 / part.len().max(1) as f64
    };
    let sides = outside(best.saturating_sub(wide)..best).max(outside(best + wide..best + 2 * wide));
    let inside = (a + b) as f64 / wide as f64;
    if 6 * a < area || 12 * b < area || sides > 0.4 * inside {
        return None;
    }
    // 上面那半两边对称，正中就是平均的地方
    let weight: usize = part.iter().map(|c| c.0 + c.1).sum();
    let at = part
        .iter()
        .enumerate()
        .map(|(i, c)| (i * (c.0 + c.1)) as f64)
        .sum::<f64>();
    Some(f64::from(fill.x) + best as f64 + at / weight as f64 + 0.5)
}
