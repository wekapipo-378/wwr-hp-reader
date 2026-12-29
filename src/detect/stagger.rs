//! 两条敌人血条上下错开、叠着一部分：从认出来的那条往上往下看，露出来的那截是不是另一条。

use super::{HpBar, Image, Kind};

/// 补上和 `bars` 叠着的敌人血条。`loose` 是颜色放宽几倍，糊的画面要宽些。
pub(super) fn add_staggered(image: &Image, bars: &mut Vec<HpBar>, loose: f64) {
    let mut from = 0;
    // 新补的那条还可能叠着别的，接着找；最多连着四层
    for _ in 0..4 {
        let until = bars.len();
        for i in from..until {
            if bars[i].kind != Kind::Enemy {
                continue;
            }
            for down in [false, true] {
                for b in beside(image, &bars[i], down, loose) {
                    // 原来只认出了它没被挡住的那半截
                    let part = |o: &HpBar| {
                        let inside = b.x <= o.x + 1 && o.x + o.fill <= b.x + b.fill + 1;
                        inside && o.kind == b.kind && (o.y - b.y).abs() <= 1 && o.fill + 3 < b.fill
                    };
                    if let Some(o) = bars.iter_mut().find(|o| part(o)) {
                        (o.x, o.fill, o.total) = (b.x, b.fill, b.total);
                    } else if !bars.iter().any(|o| same(o, &b)) {
                        bars.push(b);
                    }
                }
            }
        }
        if bars.len() == until {
            return;
        }
        from = until;
    }
}

/// 差不多就是同一条。
fn same(a: &HpBar, b: &HpBar) -> bool {
    let x = (a.x + a.fill).min(b.x + b.fill) - a.x.max(b.x);
    let y = (a.y + a.thick).min(b.y + b.thick) - a.y.max(b.y);
    let close = |p: i32, q: i32| (p - q).abs() <= 3.max(a.thick / 2);
    let ends = close(a.x, b.x) && close(a.x + a.fill, b.x + b.fill);
    // 上下差得很少的，里面那条多半是同一条量歪了
    x > 0 && (10 * y >= 7 * a.thick.min(b.thick) || (ends && y > 0))
        || a.kind != Kind::Enemy && 2 * x > b.fill && 2 * y > b.thick
}

/// 紧贴着 `bar` 下面（`down`）或上面露出来的同色的条。
fn beside(image: &Image, bar: &HpBar, down: bool, loose: f64) -> Vec<HpBar> {
    let (w, h, t) = (image.width as i32, image.height as i32, bar.thick);
    if t < 3 || bar.fill < t || bar.x < 0 || bar.x + bar.fill > w || bar.y < 0 || bar.y + t > h {
        return Vec::new();
    }
    let Some(color) = typical(image, bar) else {
        return Vec::new();
    };
    let most = loose * if color[2] < 160 { 13.0 } else { 24.0 };
    let alike = |x: i32, y: i32| {
        (0..w).contains(&x) && (0..h).contains(&y) && {
            let p = image.bgr(x as usize, y as usize);
            (0..3).all(|k| f64::from(p[k].abs_diff(color[k])) <= most)
        }
    };
    // 每一列从边上往外连着几行同色
    let edge = if down { bar.y + t } else { bar.y - 1 };
    let step = if down { 1 } else { -1 };
    let deep = |x: i32| (0..2 * t).take_while(|d| alike(x, edge + step * d)).count() as i32;
    let (from, to) = ((bar.x - bar.total).max(0), (bar.x + bar.total).min(w));
    let deep: Vec<i32> = (from..to).map(deep).collect();
    let mut found: Vec<HpBar> = Vec::new();
    for shift in (2.max((3 * t + 5) / 10)..=t + 1).rev() {
        for (a, b) in runs(&deep, shift) {
            let (x, fill) = (from + a, b - a);
            // 短的容易是伤害数字、火光的碎块
            if fill < 3 * t || f64::from(fill) > 1.03 * f64::from(bar.total) {
                continue;
            }
            // 伸到外面的看得清楚；整段都在里面的，可能只是这条自己边上糊了几列
            let sticks = (bar.x - x).max(x + fill - bar.x - bar.fill);
            if sticks < 2 + t / 3 && (fill < 6 * t || 5 * shift < 2 * t || !clean_ends(&deep, a, b))
            {
                continue;
            }
            let y = if down { bar.y + shift } else { bar.y - shift };
            let new = HpBar {
                x,
                y,
                fill: fill.min(bar.total),
                skill: None,
                shield: 0,
                ..*bar
            };
            // 没被挡住的地方要有整条那么粗，再往外就不是这个颜色了
            let free = |c: &i32| *c < bar.x - 1 || *c > bar.x + bar.fill;
            let open: Vec<i32> = (x + 1..x + fill - 1).filter(free).collect();
            let solid = |c: &&i32| (y..y + t).filter(|r| alike(**c, *r)).count() as i32 >= t - 1;
            let back = if down { y - 2 } else { y + t + 1 };
            let over = |c: &&i32| alike(**c, back);
            let n = open.len();
            // 露在外面的那截可能被对方的空槽压暗，只有两三行是原色
            let shaded = |c: &&i32| **c > bar.x + bar.fill && **c < bar.x + bar.total;
            let bad = open.iter().filter(|c| !solid(c) && !shaded(c)).count();
            if 4 * bad > n || 4 * open.iter().filter(over).count() > n.max(1) {
                continue;
            }
            if !found.iter().any(|o| same(o, &new)) {
                found.push(new);
            }
        }
    }
    found
}

/// 这一段两头外面马上就没有这种颜色了。
fn clean_ends(deep: &[i32], a: i32, b: i32) -> bool {
    let at = |x: i32| deep.get(x as usize).copied().unwrap_or(0);
    at(a - 2).max(at(a - 3)) <= 1 && at(b + 1).max(at(b + 2)) <= 1
}

/// 深浅正好是 `shift`（差一行也行）的一段段，中间断一两列不要紧。
fn runs(deep: &[i32], shift: i32) -> Vec<(i32, i32)> {
    let mut all: Vec<(i32, i32, i32)> = Vec::new(); // 起点、终点、正好的有几列
    for (x, d) in deep.iter().enumerate() {
        if (d - shift).abs() > 1 {
            continue;
        }
        let (x, exact) = (x as i32, i32::from(*d == shift));
        match all.last_mut() {
            Some(r) if x <= r.1 + 2 => (r.1, r.2) = (x + 1, r.2 + exact),
            _ => all.push((x, x + 1, exact)),
        }
    }
    let straight = |r: &&(i32, i32, i32)| 10 * r.2 >= 7 * (r.1 - r.0);
    all.iter().filter(straight).map(|r| (r.0, r.1)).collect()
}

/// 这一条中间的颜色。
fn typical(image: &Image, bar: &HpBar) -> Option<[u8; 3]> {
    let trim = i32::from(bar.thick >= 5);
    let mut all: [Vec<u8>; 3] = Default::default();
    for y in bar.y + trim..bar.y + bar.thick - trim {
        for x in bar.x + 1..bar.x + bar.fill - 1 {
            let p = image.bgr(x as usize, y as usize);
            (0..3).for_each(|k| all[k].push(p[k]));
        }
    }
    let middle = |v: &mut Vec<u8>| {
        v.sort_unstable();
        v.get(v.len() / 2).copied()
    };
    let [b, g, r] = &mut all;
    Some([middle(b)?, middle(g)?, middle(r)?])
}
