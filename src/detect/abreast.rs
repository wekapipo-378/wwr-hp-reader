//! 几名干员左右紧挨着，蓝条接成一长条：按中间的浅缝和整条长度拆开。

use super::operators::{kind_at, skill_under, stands_out};
use super::{level_against_ground, median, to_hsv, Fill, HpBar, Image, Kind, Rect, Skill};
use super::{EMPTY_LEVEL, LEVEL_CLIP, MIN_DARK};

/// 蓝条的标准颜色（蓝、绿、红），暂停时暗一半。
const BLUES: [([u8; 3], u8); 2] = [([218, 180, 101], 26), ([109, 90, 51], 13)];
/// 缝比两边至少暗这么多。录像里 5 处量到 0.82～0.96，没有缝的地方都在 0.97 以上。
const SEAM: f64 = 0.965;

/// 一段连着的蓝色，`x1` 是右头外面一格。
#[derive(Clone, Copy, Debug)]
struct Run {
    x0: i32,
    x1: i32,
    y: i32,
    h: i32,
}

/// 把比整条还长的蓝条拆成几名干员的。`length` 是整条多长，有长条要拆时才算。
pub(super) fn split_joined(
    image: &Image,
    region: (usize, usize, usize, usize),
    bars: &mut Vec<HpBar>,
    length: impl FnOnce(&[HpBar]) -> Option<usize>,
) {
    let mut runs = without_twins(
        long_runs(image, region)
            .iter()
            .filter_map(|r| thicker(image, r)),
    );
    // 颜色有点花的长条上面漏掉了，但已经认成了一条、又没看清的，也看看要不要拆
    for b in bars.iter() {
        let r = Run {
            x0: b.x,
            x1: b.x + b.fill,
            y: b.y,
            h: b.thick,
        };
        // 太细的等下不算数，不用管
        let known =
            |o: &Run| 5 * o.h >= 2 * r.h && (o.y - r.y).abs() <= r.h && o.x0 < r.x1 && r.x0 < o.x1;
        let long = b.fill > 19 * b.thick && b.total > 23 * b.thick;
        if b.kind == Kind::Operator && !b.sure && long && !runs.iter().any(known) {
            runs.push(r);
        }
    }
    if runs.is_empty() {
        return;
    }
    // 长条上的几条正是可能读错的，不拿来当参照
    let on = |b: &HpBar, r: &Run| {
        let level = (b.y - r.y).abs() <= 3.max(b.thick);
        let long = r.x1 - r.x0 > 23 * b.thick;
        b.kind != Kind::Enemy && level && long && b.x < r.x1 && r.x0 < b.x + b.fill
    };
    let others = bars.iter().filter(|b| !runs.iter().any(|r| on(b, r)));
    let others: Vec<HpBar> = others.copied().collect();
    let Some(whole) = length(&others).map(|l| l as i32) else {
        return;
    };
    // 糊的画面里只有中间几行是纯蓝的，粗细按整条长度推：约是 19.5 分之一
    let thick = (f64::from(whole) / 19.5).round() as i32;
    runs.retain(|r| 5 * r.h >= 2 * thick && r.h <= thick + 2);
    for r in &mut runs {
        let wider = (thick - r.h).max(0);
        // 贴着图的上下边，别补到图外去
        let top = (r.y - (wider + 1) / 2).max(0);
        let bottom = (top + r.h + wider).min(image.height as i32);
        (r.y, r.h) = (top, bottom - top);
    }
    let far: Vec<Run> = runs.iter().map(|r| stretched(image, r)).collect();
    for (seen, far) in runs.iter().zip(&far) {
        // 差一两列的是糊掉的边，照原来的；差得多的是中间暗了一段，没量完
        let x1 = if far.x1 - seen.x1 > 2 {
            far.x1
        } else {
            seen.x1
        };
        let r = Run { x1, ..*seen };
        // 看的是接着量之前的：本来不长的，可能是整条长度估错了
        if seen.x1 - seen.x0 <= whole + slack(whole) {
            continue;
        }
        let on = |b: &HpBar| {
            let level = (b.y - r.y).abs() <= 3.max(r.h / 2);
            b.kind == Kind::Operator && level && b.x < r.x1 && r.x0 < b.x + b.fill
        };
        let found: Vec<HpBar> = bars.iter().filter(|b| on(b)).copied().collect();
        // 原来就拆对了的不动
        let right = found.iter().map(|b| b.x + b.fill).max() == Some(r.x1);
        let good = |b: &HpBar| (b.total - whole).abs() <= slack(whole);
        if found.len() >= 2 && right && found.iter().all(good) {
            continue;
        }
        // 原来就认成一条、长度也说得过去的：可能只是别处的长度估错了，不拆
        let single = |b: &HpBar| {
            let covers = b.x <= r.x0 + 3 && b.x + b.fill >= r.x1 - 3;
            covers && b.total <= 23 * b.thick
        };
        if found.iter().any(single) {
            continue;
        }
        let half = halves(&r, whole, &found);
        let split = half.map(|x| (vec![r.x0, x], true));
        let Some((starts, seen)) = split.or_else(|| starts(image, &r, whole, &found)) else {
            continue;
        };
        // 两条一样长，就是整条的长度：别处估的可能差一点
        let whole = half.map_or(whole, |x| (x - r.x0).max(r.x1 - x));
        // 左右两格的干员最多压住一小截；露出来太短的，是左头被图标盖住了，说不准
        if starts.windows(2).any(|w| 3 * (w[1] - w[0]) < 2 * whole) {
            continue;
        }
        let mut new = read(image, &r, &starts, whole);
        new.iter_mut().for_each(|b| b.sure &= seen);
        // 最右边只剩一小截、下面又没有技能条的，是碰巧接上的蓝线
        if new.len() >= 2
            && new
                .last()
                .is_some_and(|b| b.fill < 3 * r.h && b.skill.is_none())
        {
            new.pop();
        }
        // 下面一条技能条都没有的，可能是界面上的蓝线：正好两条长、接缝看得清、上下都分明的才拆
        // （2026-12-27 用户截图：两台装置挨着）
        if new.iter().all(|b| b.skill.is_none()) {
            let two = new.len() == 2 && new[1].fill + 2 * slack(whole) >= whole;
            if !two || !seen || !stands_out(image, &fill_of(&r)) {
                continue;
            }
            new.iter_mut().for_each(|b| b.sure = false);
        }
        let under = |b: &HpBar| {
            matches!(b.kind, Kind::Skill { .. })
                && (r.x0 - 3..r.x1).contains(&b.x)
                && (1..=2 * r.h + 2).contains(&(b.y - r.y))
        };
        bars.retain(|b| !on(b) && !under(b));
        bars.extend(new);
    }
    // 接着量走进了旁边那条的，照原来的
    let far: Vec<Run> = runs
        .iter()
        .zip(far)
        .map(|(seen, far)| {
            if far.x1 - far.x0 > whole + slack(whole) {
                *seen
            } else {
                far
            }
        })
        .collect();
    // 紧挨着的那条整段都不够蓝时，照这一条的颜色去找
    let beside: Vec<Run> = far
        .iter()
        .filter(|r| (r.x1 - r.x0 - whole).abs() <= slack(whole) + 2)
        .flat_map(|r| [-1, 1].map(|side| next_to(image, r, side, whole)))
        .flatten()
        .filter(|n| {
            let same = |o: &Run| {
                let shared = o.x1.min(n.x1) - o.x0.max(n.x0);
                (o.y - n.y).abs() <= 1 && 10 * shared >= 8 * whole
            };
            !far.iter().any(same)
        })
        .collect();
    let far = without_twins(far.into_iter().chain(beside));
    add_pairs(image, &far, whole, bars);
    for r in far {
        add_next_door(image, &r, whole, bars);
    }
}

fn fill_of(r: &Run) -> Fill {
    Fill {
        x: r.x0 as usize,
        y: r.y as usize,
        w: (r.x1 - r.x0) as usize,
        h: r.h as usize,
        stacked: false,
        blurred: false,
    }
}

/// 两条蓝的一样高、一样粗，左头正好隔一整条长，又都没认出来的：互相作证，都是干员
/// （2026-12-27 用户截图：两台装置挨着，下面都没有技能条）。
fn add_pairs(image: &Image, runs: &[Run], whole: i32, bars: &mut Vec<HpBar>) {
    let long = |r: &Run| {
        let long = r.x1 - r.x0;
        10 * long >= 8 * whole && long <= whole + slack(whole)
    };
    let free = |r: &Run, bars: &[HpBar]| {
        let on = |b: &HpBar| (b.y - r.y).abs() <= 2 * r.h && b.x < r.x1 && r.x0 < b.x + b.fill;
        !bars.iter().any(on)
    };
    for (i, a) in runs.iter().enumerate() {
        for b in &runs[i + 1..] {
            let (a, b) = if a.x0 < b.x0 { (a, b) } else { (b, a) };
            let (a, b) = (&cut(a, b.x0, b.x1), b);
            let level = (a.y - b.y).abs() <= 1 && (a.h - b.h).abs() <= 1;
            let apart = (b.x0 - a.x0 - whole).abs() <= slack(whole) + 1;
            let ok = |r: &Run| long(r) && free(r, bars) && stands_out(image, &fill_of(r));
            if level && apart && ok(a) && ok(b) {
                let mut new = read(image, a, &[a.x0], whole);
                new.extend(read(image, b, &[b.x0], whole));
                new.iter_mut().for_each(|b| b.sure = false);
                bars.extend(new);
            }
        }
    }
}

/// 同样的蓝色只是暗一点的，接着往两头量（2026-12-26 用户截图：满血的条中间暗了一段，读成 41%）。
/// 空槽只有五六成亮，不会走进去。
fn stretched(image: &Image, r: &Run) -> Run {
    let rows = r.y + r.h / 3..r.y + r.h - r.h / 3;
    let color = |x: i32| {
        let of = |k: usize| {
            let all = rows.clone().map(|y| image.bgr(x as usize, y as usize)[k]);
            median(all.map(f64::from).collect())
        };
        [0, 1, 2].map(of)
    };
    let inside = median((r.x0..r.x1).map(|x| color(x)[0]).collect());
    let blue = |x: i32| {
        let c = color(x);
        c[0] >= 0.75 * inside && kind_at(to_hsv(c.map(|v| v as u8))) == Some(Kind::Operator)
    };
    let (mut x0, mut x1) = (r.x0, r.x1);
    while x0 > 0 && blue(x0 - 1) {
        x0 -= 1;
    }
    while x1 < image.width as i32 && blue(x1) {
        x1 += 1;
    }
    // 右头沾了旁边的白光、不够蓝的几列也算，后面要一下子暗下去才行（2026-12-27 用户截图：少量了 3 列）
    let light = |x: i32| color(x).iter().sum::<f64>();
    let usual = median((x0..x1).map(light).collect());
    let last = (x1 + r.h / 2 + 1).min(image.width as i32 - 1);
    let end = (x1..=last).find(|x| light(*x) < 0.75 * usual);
    if let Some(end) = end.filter(|e| light(*e) < 0.6 * usual) {
        x1 = end;
    }
    Run { x0, x1, ..*r }
}

/// 两条的头糊到一起的，把压到 `x0..x1` 上的几列去掉。
fn cut(r: &Run, x0: i32, x1: i32) -> Run {
    let mut r = *r;
    if r.x0 < x0 && (1..=r.h).contains(&(r.x1 - x0)) {
        r.x1 = x0;
    }
    if r.x1 > x1 && (1..=r.h).contains(&(x1 - r.x0)) {
        r.x0 = x1;
    }
    r
}

/// 和认出来的干员并排、一样高一样粗的一条蓝，也是干员：下面没有技能条的，单看它自己拿不准
/// （2026-12-26 用户截图：两个装置挨着，只认出左边那个）。
fn add_next_door(image: &Image, r: &Run, whole: i32, bars: &mut Vec<HpBar>) {
    let same_row = |b: &&HpBar| b.kind == Kind::Operator && (b.y - r.y).abs() <= 1;
    let known = bars.iter().filter(same_row);
    let r = &known.fold(*r, |r, b| cut(&r, b.x, b.x + b.fill));
    let long = r.x1 - r.x0;
    if 2 * long < whole || long > whole + slack(whole) {
        return;
    }
    let on = |b: &HpBar| (b.y - r.y).abs() <= 2 * r.h && b.x < r.x1 && r.x0 < b.x + b.fill;
    let beside = |b: &HpBar| {
        let level = (b.y - r.y).abs() <= 1 && (b.thick - r.h).abs() <= 1;
        let apart = (b.x - r.x0).abs();
        b.kind == Kind::Operator && level && 5 * apart >= 4 * whole && 4 * apart <= 5 * whole
    };
    let fill = fill_of(r);
    if !bars.iter().any(on) && bars.iter().any(beside) && stands_out(image, &fill) {
        bars.extend(read(image, r, &[r.x0], whole));
    }
}

/// 蓝色一直到旁边那条的左头、中间没有空槽的：右头是被旁边那条盖住了，当成满的，标没把握
/// （2026-12-27 用户截图：满血的读成 91.1%）。
///
/// 压着的地方只有一列浅影，量过是八成多亮；露出空槽的暗到五六成。
pub(super) fn fill_hidden(image: &Image, bars: &mut [HpBar]) {
    let all = bars.to_vec();
    for b in bars.iter_mut().filter(|b| b.kind == Kind::Operator) {
        let end = b.x + b.fill;
        let next = all.iter().find(|o| {
            o.kind == Kind::Operator
                && (o.y - b.y).abs() <= 2
                && (o.thick - b.thick).abs() <= 2
                && o.x > b.x + b.thick
                && (o.x - end).abs() <= 3
        });
        // 只盖住两三像素的照量到的写，差不了多少
        let hidden = b.total - b.fill;
        if b.shield > 0 || hidden <= slack(b.total) {
            continue;
        }
        if next.is_some_and(|o| b.x + b.total > o.x && darkest(image, b, o.x) >= SLOT) {
            b.fill = b.total;
            b.sure = false;
        }
    }
}

/// 两名干员的蓝条连成一片，右边那条的左头定偏了的：下面技能条的左头和它自己的对齐，
/// 从那里到右头又正好一整条长，就照技能条的来（2026-12-27 用户截图：满血的读成 95%）。
pub(super) fn align_heads(image: &Image, bars: &mut [HpBar]) {
    for i in 0..bars.len() {
        let b = bars[i];
        let start = b.x + b.fill - b.total;
        if b.kind != Kind::Operator || b.shield > 0 || b.fill + 2 > b.total {
            continue;
        }
        let beside = |o: &HpBar| {
            let level = (o.y - b.y).abs() <= 3 && (o.thick - b.thick).abs() <= 2;
            let joined = (start - 3..=start + 8).contains(&(o.x + o.fill).min(start + 8));
            o.kind == Kind::Operator && level && o.x + 3 * b.thick < start && joined
        };
        let Some(left) = bars.iter().position(beside) else {
            continue;
        };
        if !(start - 2..=start + 2).any(|x| skill_starts(image, &b, x))
            || !is_blue_between(image, &b, start + 2..b.x + 2)
        {
            continue;
        }
        let new = &mut bars[i];
        (new.x, new.fill, new.sure) = (start, b.total, false);
        let at = Rect {
            x: start,
            y: b.y,
            w: b.total,
            h: b.thick,
        };
        new.skill = skill_under(image, at).or(b.skill.map(|s| Skill {
            fill: s.fill + b.x - start,
            ..s
        }));
        // 左边那条的右头压在它下面，看不见，当成满的
        let o = &mut bars[left];
        if o.x + o.total > start {
            (o.fill, o.sure) = (o.total, false);
        }
    }
}

/// 蓝条下面那一行，技力、技能的颜色从 `x` 开始。
fn skill_starts(image: &Image, b: &HpBar, x: i32) -> bool {
    let rows = b.y + b.thick + 1..b.y + 2 * b.thick - 1;
    let (w, h) = (image.width as i32, image.height as i32);
    if x < 4 || x + 5 >= w || rows.end > h || rows.is_empty() {
        return false;
    }
    let of = |x: i32, is: fn([u8; 3]) -> bool| {
        let same = |y: &i32| is(to_hsv(image.bgr(x as usize, *y as usize)));
        2 * rows.clone().filter(same).count() > rows.len()
    };
    let kinds: [fn([u8; 3]) -> bool; 2] = [super::pairs::is_green, super::pairs::is_gold];
    kinds
        .iter()
        .any(|is| (1..5).all(|k| of(x + k, *is)) && (2..4).all(|k| !of(x - k, *is)))
}

/// 这几列都是蓝条的颜色。
fn is_blue_between(image: &Image, b: &HpBar, xs: std::ops::Range<i32>) -> bool {
    let y = b.y + b.thick / 2;
    xs.into_iter()
        .all(|x| super::pairs::is_blue(to_hsv(image.bgr(x as usize, y as usize))))
}

/// 接缝比两边的蓝色暗到这么多，就是露出了空槽。
const SLOT: f64 = 0.72;

/// `at` 附近几列里最暗的，是条里的几成亮。
fn darkest(image: &Image, b: &HpBar, at: i32) -> f64 {
    let rows = b.y + b.thick / 3..b.y + b.thick - b.thick / 3;
    let light = |x: i32| {
        let of = |y: i32| image.bgr(x as usize, y as usize).map(f64::from);
        median(rows.clone().map(|y| of(y).iter().sum()).collect())
    };
    let inside = median((at - 3 * b.thick..at - 4).map(light).collect());
    let last = (image.width as i32 - 1).min(at + 3);
    (at - 4..=last).map(light).fold(f64::MAX, f64::min) / inside.max(1.0)
}

fn slack(whole: i32) -> i32 {
    2.max(whole / 40)
}

/// 每条从哪开始，从左到右；第二个是缝都看清了没有。
fn starts(image: &Image, r: &Run, whole: i32, found: &[HpBar]) -> Option<(Vec<i32>, bool)> {
    let mut seams = seams(image, r);
    // 已经单独看清了的那条，它的开头最可靠
    let clear = found.iter().filter(|b| b.sure && b.x > r.x0 + 3 * r.h);
    seams.extend(clear.map(|b| (b.x, 0.0)));
    let most = whole + slack(whole);
    let mut starts = vec![r.x0];
    let mut seen = true;
    // 哪一段还比整条长，就在那段里最明显的缝上断开
    loop {
        let end = |i: usize| starts.get(i + 1).copied().unwrap_or(r.x1);
        // 断开以后，每段多出一两像素不要紧
        let limit = if starts.len() == 1 {
            most
        } else {
            most + slack(whole)
        };
        let Some(i) = (0..starts.len()).find(|i| end(*i) - starts[*i] > limit) else {
            return Some((starts, seen));
        };
        let (a, b) = (starts[i], end(i));
        // 两条就能盖住的，缝只会在中间这一截
        let (from, to) = if b - a <= 2 * most {
            (b - most - slack(whole), a + most + slack(whole))
        } else {
            (a + 3 * r.h, b - 3 * r.h)
        };
        // 每次都要断在里面，不然会一直断下去
        let (from, to) = (from.max(a + r.h), to.min(b - r.h));
        let near = seams.iter().filter(|s| (from..=to).contains(&s.0));
        let seam = near.min_by(|p, q| p.1.total_cmp(&q.1)).map(|s| s.0);
        let new = seam.or_else(|| {
            seen = false;
            // 原来当成一条认出来的，可能是条特别长的干员，不拆
            let single = found
                .iter()
                .any(|f| f.x <= r.x0 + 3 && f.x + f.fill >= r.x1 - 3);
            let empty = empty_after(image, r, whole);
            let two = starts.len() == 1 && b - a <= 2 * most && (!single || empty > 0);
            // 看不出缝：从右边那条的右头往左量一整条；没满的，右头在灰色空槽那边
            two.then(|| b + empty - whole)
                .filter(|x| (a + r.h..=a + most).contains(x))
        })?;
        starts.insert(i + 1, new);
    }
}

/// 蓝色右头后面还有多长的空槽，没有就是 0。
fn empty_after(image: &Image, r: &Run, whole: i32) -> i32 {
    let end = (r.x1 + whole).min(image.width as i32 - 1);
    let fill = fill_of(r);
    // 下面紧挨着技能条，越过它才是地面
    let level = level_against_ground(image, &fill, end as usize, fill.h);
    let level = &level[(fill.w + 1).min(level.len())..];
    // 空槽那么暗的到哪为止，后面和地面一样亮
    let far = |v: &f64, target: f64| (v - target).abs().min(LEVEL_CLIP);
    let mut cost: f64 = level.iter().map(|v| far(v, 0.0)).sum();
    let (mut best, mut empty) = (cost, 0);
    for (i, v) in level.iter().enumerate() {
        cost += far(v, EMPTY_LEVEL) - far(v, 0.0);
        if cost < best {
            (best, empty) = (cost, i + 1);
        }
    }
    let long = empty as i32 + 1 > slack(whole).max(r.h);
    if long && median(level[..empty].to_vec()) <= MIN_DARK {
        empty as i32 + 1
    } else {
        0
    }
}

fn read(image: &Image, r: &Run, starts: &[i32], whole: i32) -> Vec<HpBar> {
    let one = |(i, x): (usize, &i32)| {
        let end = starts.get(i + 1).copied().unwrap_or(r.x1);
        let fill = (end - x).min(whole);
        let at = Rect {
            x: *x,
            y: r.y,
            w: fill,
            h: r.h,
        };
        // 技能条也接在一起，只算到下一条开始的地方
        let skill = skill_under(image, at).map(|s| Skill {
            fill: s.fill.min(fill),
            ..s
        });
        HpBar {
            x: *x,
            y: r.y,
            thick: r.h,
            fill,
            total: whole,
            sure: whole - fill <= slack(whole),
            kind: Kind::Operator,
            skill,
            shield: 0,
        }
    };
    starts.iter().enumerate().map(one).collect()
}

/// 比两边都暗一点的竖线，返回（缝右边那条的开头，暗到几成）。
fn seams(image: &Image, r: &Run) -> Vec<(i32, f64)> {
    let trim = i32::from(r.h >= 5);
    let rows: Vec<i32> = (r.y + trim..r.y + r.h - trim).collect();
    let dark = |x: i32| {
        let mut all: Vec<f64> = rows
            .iter()
            .map(|y| {
                let light = |x: i32| {
                    let p = image.bgr(x as usize, *y as usize);
                    p.iter().map(|v| f64::from(*v)).sum::<f64>() + 3.0
                };
                light(x) / light(x - 3).min(light(x + 3))
            })
            .collect();
        all.sort_unstable_by(f64::total_cmp);
        all[all.len() / 2]
    };
    let depth: Vec<(i32, f64)> = (r.x0 + 4..r.x1 - 4).map(|x| (x, dark(x))).collect();
    let lowest = |i: usize| {
        let near = &depth[i.saturating_sub(2)..(i + 3).min(depth.len())];
        near.iter().all(|d| d.1 >= depth[i].1)
    };
    let mut found: Vec<(i32, f64)> = Vec::new();
    for (i, (x, d)) in depth.iter().enumerate() {
        if *d <= SEAM && lowest(i) && found.last().is_none_or(|f| x + 1 - f.0 > 2) {
            found.push((x + 1, *d));
        }
    }
    found
}

/// 找又长又直的蓝色：上下几行两头都对得齐，中间断两三列不要紧。
/// 画面糊了，够蓝的只剩中间一两行：按这一段自己的颜色往上下补全
/// （2026-12-27 用户截图：两台装置那条只剩两行，被当成太细的丢了）。
/// 绿和蓝一样多的是青色的地砖缝，不是条。
fn thicker(image: &Image, r: &Run) -> Option<Run> {
    const SAME: f64 = 30.0;
    const MOST: i32 = 14;
    let color = |y: i32, x: i32| image.bgr(x as usize, y as usize).map(f64::from);
    let xs: Vec<i32> = (r.x0..r.x1).step_by(2).collect();
    let middle = r.y + r.h / 2;
    let own = [0, 1, 2].map(|k| median(xs.iter().map(|x| color(middle, *x)[k]).collect()));
    if own[0] < 1.05 * own[1] {
        return None;
    }
    let alike = |y: i32| {
        let one = |x: &&i32| {
            let c = color(y, **x);
            (0..3).all(|k| (c[k] - own[k]).abs() <= SAME)
        };
        10 * xs.iter().filter(one).count() >= 8 * xs.len()
    };
    let (mut top, mut bottom) = (r.y, r.y + r.h);
    while top > 0 && bottom - top < MOST && alike(top - 1) {
        top -= 1;
    }
    while bottom < image.height as i32 && bottom - top < MOST && alike(bottom) {
        bottom += 1;
    }
    Some(Run {
        y: top,
        h: bottom - top,
        ..*r
    })
}

/// 其中一条已经单独认出来，从它的头断开，两段又一样长：返回断开的地方
/// （2026-12-27 用户截图：两台装置只认出一台）。
fn halves(r: &Run, whole: i32, found: &[HpBar]) -> Option<i32> {
    let [b] = found else {
        return None;
    };
    let at = if b.x <= r.x0 + 3 {
        b.x + b.fill
    } else if b.x + b.fill >= r.x1 - 3 {
        b.x
    } else {
        return None;
    };
    let (left, right) = (at - r.x0, r.x1 - at);
    let like = |long: i32| 10 * (long - whole).abs() <= whole;
    let same = (left - right).abs() <= 2 * slack(whole);
    (same && like(left) && like(right)).then_some(at)
}

/// 紧挨着 `r` 的左边或右边有没有一条颜色一样、差不多满的。
fn next_to(image: &Image, r: &Run, side: i32, whole: i32) -> Option<Run> {
    const SAME: f64 = 30.0;
    const GAP: i32 = 4; // 中间断这么几列不算断
    let start = r.x0 + side * whole;
    if start < 0 || start + whole >= image.width as i32 {
        return None;
    }
    let rows = r.y + r.h / 3..(r.y + r.h - r.h / 3).max(r.y + r.h / 3 + 1);
    let color = |x: i32| {
        let of = |k: usize| {
            let all = rows.clone();
            median(
                all.map(|y| f64::from(image.bgr(x as usize, y as usize)[k]))
                    .collect(),
            )
        };
        [0, 1, 2].map(of)
    };
    let own = {
        let all: Vec<[f64; 3]> = (r.x0..r.x1).map(color).collect();
        [0, 1, 2].map(|k| median(all.iter().map(|c| c[k]).collect()))
    };
    let alike = |x: i32| {
        // 贴着图的左右边，别看到图外去
        if !(0..image.width as i32).contains(&x) {
            return false;
        }
        let c = color(x);
        (0..3).all(|k| (c[k] - own[k]).abs() <= SAME)
    };
    let x0 = (start - 2..start + 2 * GAP).find(|x| alike(*x) && alike(x + 1))?;
    let mut end = x0 + 1;
    let mut x = end;
    while x - end < GAP && x <= start + whole + 1 {
        if alike(x) {
            end = x + 1;
        }
        x += 1;
    }
    (10 * (end - x0) >= 8 * whole).then_some(Run { x0, x1: end, ..*r })
}

/// 同一条补全以后会重复：留最长的。
fn without_twins(runs: impl Iterator<Item = Run>) -> Vec<Run> {
    let mut all: Vec<Run> = runs.collect();
    all.sort_by_key(|r| r.x0 - r.x1);
    let mut kept: Vec<Run> = Vec::new();
    for r in all {
        let twin = |o: &Run| {
            let rows = (o.y + o.h).min(r.y + r.h) - o.y.max(r.y);
            2 * rows >= r.h.min(o.h) && o.x0 - 3 <= r.x0 && r.x1 <= o.x1 + 3
        };
        if !kept.iter().any(twin) {
            kept.push(r);
        }
    }
    kept.sort_by_key(|r| (r.y, r.x0));
    kept
}

fn long_runs(image: &Image, region: (usize, usize, usize, usize)) -> Vec<Run> {
    let mut all: Vec<Run> = Vec::new();
    for (color, most) in BLUES {
        let alike = |x: usize, y: usize| {
            let p = image.bgr(x, y);
            (0..3).all(|k| p[k].abs_diff(color[k]) <= most)
        };
        let mut open: Vec<Run> = Vec::new();
        for y in region.1..region.3 {
            let mut row: Vec<(i32, i32)> = Vec::new();
            for x in region.0..region.2 {
                if !alike(x, y) {
                    continue;
                }
                let x = x as i32;
                match row.last_mut() {
                    Some(l) if x - l.1 <= 3 => l.1 = x + 1,
                    _ => row.push((x, x + 1)),
                }
            }
            row.retain(|l| l.1 - l.0 >= 50);
            let y = y as i32;
            for (a, b) in row {
                let same =
                    |r: &&mut Run| r.y + r.h == y && (r.x0 - a).abs() <= 2 && (r.x1 - b).abs() <= 4;
                match open.iter_mut().find(same) {
                    Some(r) => {
                        r.h += 1;
                        // 上下边那几行糊得短，按中间最长的算
                        if b - r.x1 > 2 {
                            r.x1 = b;
                        }
                    }
                    None => open.push(Run {
                        x0: a,
                        x1: b,
                        y,
                        h: 1,
                    }),
                }
            }
        }
        all.extend(open);
    }
    // 贴着框边的，没截全，不知道有多长
    let edge = |r: &Run| r.x0 <= region.0 as i32 + 1 || r.x1 >= region.2 as i32 - 1;
    all.retain(|r| r.x1 - r.x0 >= 15 * r.h && !edge(r));
    all
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_right_one_of_two_joined_operators_starts_at_its_skill_bar() {
        // 2026-12-27 用户截图：接缝看偏了 7 列，两条满血的都读成 95%
        let (w, h) = (400, 60);
        let read = |skill: usize| {
            let mut data = [90u8; 3].repeat(w * h);
            let mut paint = |x: usize, y: usize, long: usize, color: [u8; 3]| {
                for row in y..y + 7 {
                    data[3 * (row * w + x)..][..3 * long].copy_from_slice(&color.repeat(long));
                }
            };
            paint(40, 20, 238, [207, 173, 100]);
            paint(skill, 27, 26, [60, 170, 145]);
            let bar = |x, fill| HpBar {
                x,
                y: 20,
                thick: 7,
                fill,
                total: 125,
                sure: false,
                kind: Kind::Operator,
                skill: None,
                shield: 0,
            };
            let mut bars = [bar(40, 119), bar(160, 118)];
            align_heads(&Image::new(&data, w, h, 3), &mut bars);
            bars.map(|b| (b.x, b.fill, b.skill.map(|s| s.fill)))
        };
        assert_eq!(read(153), [(40, 125, None), (153, 125, Some(26))]);
        // 技能条不在该在的地方，不动
        assert_eq!(read(170), [(40, 119, None), (160, 118, None)]);
    }
}
