//! 标黄的条再核对一遍，两头都是真的断口、没被东西挡着的算有把握。
//!
//! 真的断口：只有条在这一列断了，上下的背景没有断。
//! 上面的血有把握的，左头就是血的左头，只看右头；只有技能条的单位，两头都要看。
//! 数是 2026-12-28 拿录像里九百张画面试出来的，标黄转过来的都放大看过。

use super::bullet::is_over;
use super::enemy::{bright, middle, red, tint, Color, Line, Test};
use super::screen::lengths_in;
use super::{HpBar, Image, Kind, Skill, OPERATOR_LONGER};
use std::ops::Range;

/// 两头里外至少差这么多（亮度的对数）；看不出空槽尽头的要更干脆。
const CLEAR: f64 = 0.3;
const SHARP: f64 = 0.45;
/// 横在条中间的字、数字，一笔最多这么宽。
const WORD: i32 = 30;

/// 技能条的黄绿、橙。
fn warm([b, g, r]: Color) -> bool {
    let most = g.max(r);
    most >= 40.0 && b <= 0.7 * most && g.min(r) >= 0.5 * most
}

/// 干员血条的蓝。
fn blue([b, g, r]: Color) -> bool {
    b >= 36.0 && b > g && g > r && (0.3 * b..=0.86 * b).contains(&r) && g - r >= 0.3 * (b - r)
}

/// 从里面走到了 `x`，头糊了的会早停几列：往外找颜色正好变到一半的那一列。
fn halfway(line: &Line, x: i32, side: i32) -> i32 {
    let of = |from: i32| {
        let all: Vec<Color> = (from..from + 3)
            .filter_map(|i| line.at(x + side * i))
            .collect();
        (all.len() == 3).then(|| middle(&all))
    };
    let (Some(inside), Some(outside)) = (of(-5), of(5)) else {
        return x;
    };
    let far = |c: Color, to: Color| (0..3).map(|i| (c[i] - to[i]).powi(2)).sum::<f64>();
    let still = |i: &i32| {
        let c = line.at(x + side * i);
        c.is_some_and(|c| far(c, inside) < far(c, outside))
    };
    x + side * (1..5).take_while(still).count() as i32
}

/// 重新量 `b`：左头在哪一列、剩多少。`head` 是上面有把握的血的左头，`under`：上面有没有血条。
fn measure(image: &Image, b: &HpBar, head: Option<i32>, under: bool) -> Option<(i32, i32)> {
    let blood = b.kind == Kind::Operator;
    let enemy = b.kind == Kind::Enemy;
    let (y, whole) = (b.y, b.total);
    // 颜色对不对、和干员的整条比短多少
    let (warm, short): (Test, f64) = match b.kind {
        Kind::Operator => (blue, 1.0),
        Kind::Enemy => (red, OPERATOR_LONGER),
        _ => (warm, 1.0),
    };
    let thick = ((f64::from(whole) * short / 18.0).round() as i32).max(4);
    let (width, height) = (image.width as i32, image.height as i32);
    if y < 10 || y + thick + 6 >= height || b.fill < 1 {
        return None;
    }
    let columns = (b.x - whole - 20).max(0)..(b.x + 2 * whole + 30).min(width);
    let line = Line::new(image, &columns, y + 2..y + thick - 1);
    let inside: Vec<i32> = (b.x..b.x + b.fill)
        .filter(|x| line.at(*x).is_some_and(warm))
        .collect();
    if inside.len() < 3 {
        return None;
    }
    let start = inside[inside.len() / 2];
    let own: Vec<Color> = inside.iter().filter_map(|x| line.at(*x)).collect();
    let left = match head {
        Some(x) => x,
        None => halfway(&line, line.walk(start, (-1, whole + 30), WORD, warm)?, -1),
    };
    let right = halfway(&line, line.walk(start, (1, whole + 30), WORD, warm)?, 1) + 1;
    // 跨过了什么：左头挪了的不许跨；只有技能条的，跨过的得有字的一笔那么宽，不是地上的缝
    let usual = bright(middle(&own));
    let ours = |c: Color| warm(c) && bright(c) >= 0.7 * usual;
    let other = |x: &i32| !line.at(*x).is_some_and(ours);
    let gaps: Vec<i32> = (left..right).filter(other).collect();
    let wide = |x: &i32| (x - 9..=x + 9).filter(other).count() >= 10;
    let crossed = gaps.len() > 4;
    let alone_skill = !blood && !enemy && !under && head.is_none();
    if crossed && (enemy || (left - b.x).abs() > 2 || alone_skill && !gaps.iter().all(wide)) {
        return None;
    }
    let near = (right - 20).max(left)..right;
    let own: Vec<Color> = near
        .filter_map(|x| line.at(x))
        .filter(|c| warm(*c))
        .collect();
    if own.len() < 2 {
        return None;
    }
    let own = middle(&own);
    let level = bright(own);
    // 走到的头差一列，断口就看着没那么干脆
    let near = |x: i32, side: i32| {
        (x - 1..=x + 1)
            .map(|x| line.edge(x, side))
            .fold(0.0, f64::max)
    };
    let ends = (
        head.map_or_else(|| near(left, -1), |_| 1.0),
        near(right - 1, 1),
    );
    if ends.0 < CLEAR || ends.1 < CLEAR {
        return None;
    }
    // 左头外面还接着暗一些的同一种颜色：不是头
    let least = if enemy { 0.35 } else { 0.45 };
    let more = |r: Range<i32>| {
        let same = |c: Color| warm(c) && tint(c, own, 0.12) && bright(c) >= least * level;
        r.filter(|x| line.at(*x).is_some_and(same)).count()
    };
    if head.is_none() && more(left - 6..left - 1) >= 3 {
        return None;
    }
    let settle = |old: i32, new: i32| match new - old {
        d @ -2..=2 => old + d / 2,
        _ => new,
    };
    let (x, stop) = (settle(b.x, left), settle(b.x + b.fill, right));
    // 和原来读的要对得上：弹药条走到第一格就停、牌子盖住一截的，两回读得不一样
    // 右头一样、只是左头不同的，下面要求断口更清楚
    // 左头只差几列的不算有把握：考卷上这样挪过的两条都挪错了
    let moved = (left - b.x).abs();
    if (3..=20).contains(&moved) || (right - b.x - b.fill).abs() > 2 {
        return None;
    }
    let end = x + whole;
    if right > end + 2 || end + 10 >= width || x < 6 {
        return None;
    }
    // 条的紧下方有一道黑影，隔开几行再比
    let from = y + if blood { 2 * thick } else { thick } + 4;
    if from + 2 > height {
        return None;
    }
    // 后面又冒出一样亮的条：中间是被东西挡住的，右头不在这里
    let again = |x: i32| {
        line.at(x)
            .is_some_and(|c| warm(c) && tint(c, own, 0.12) && bright(c) >= 0.8 * level)
    };
    if (right + 2..end - 3).any(|x| (x..x + 4).all(again)) {
        return None;
    }
    // 血后面还有压暗了的蓝：被快空的敌人血条压着，血没到头
    let dim = |x: &i32| line.at(*x).is_some_and(|c| blue(c) && tint(c, own, 0.08));
    if blood && (right + 2..end - 1).filter(dim).count() >= 16 {
        return None;
    }
    if enemy {
        // 后面接着暗红的，是几条叠着
        let dim = |x: &i32| line.at(*x).is_some_and(|c| red(c) && tint(c, own, 0.12));
        let piled = (right + 2..(right + 26).min(end + 9)).filter(dim).count() >= 4;
        // 箱子、地面的框线没有血条粗，也比血条红
        let row = |y: i32| {
            let of = |x: i32| image.bgr(x as usize, y as usize).map(f64::from);
            middle(&(left..right).map(of).collect::<Vec<_>>())
        };
        let rows = (y - 1..=y + thick).map(row);
        let rows: Vec<Color> = rows
            .filter(|c| red(*c) && bright(*c) >= 0.8 * level)
            .collect();
        let deep = rows.iter().filter(|c| c[1] < 0.4 * bright(**c)).count();
        let thin = rows.len() + 2 < thick as usize || 2 * deep > rows.len();
        if moved > 2 || piled || thin || right - left < 12 {
            return None;
        }
    }
    let down = Line::new(image, &columns, from..(from + 4).min(height));
    let up = Line::new(image, &columns, y - 9..y - 5);
    let found = Some((x, (stop - x).min(whole)));
    if (end - right).abs() <= 2 {
        return (head.is_some() || (right - left - whole).abs() <= 1).then_some(found)?;
    }
    let around = |x: i32| {
        let d = bright(down.at(x)?);
        Some(if under { d } else { d.min(bright(up.at(x)?)) } + 3.0)
    };
    let shade = |part: f64| {
        let line = &line;
        move |x: &i32| {
            let (Some(c), Some(back)) = (line.at(*x), around(*x)) else {
                return false;
            };
            let dim = warm(c) && tint(c, own, 0.15) && bright(c) <= 0.72 * level;
            dim || bright(c) + 3.0 < part * back
        }
    };
    let next: Vec<i32> = (right + 1..(right + 25).min(end - 1)).collect();
    let dark = next.iter().filter(|x| shade(0.88)(x)).count() * 10 >= next.len() * 8;
    // 过了尽头还暗着：同一行叠着两条
    let beyond = (end + 2..end + 9).filter(|x| shade(0.85)(x)).count() > 3;
    let sharp = head.is_some() || ends.0 >= SHARP && ends.1 >= SHARP;
    // 这一列只有条断了，上下的背景没有断：真是条的头，不是盖着字、图标
    let alone = |x: i32, side: i32| {
        let one = |x: i32| {
            let own = line.change(x, side)?;
            let i = (0..3).max_by(|a, b| own[*a].abs().total_cmp(&own[*b].abs()))?;
            let behind = |l: &Line| {
                let all = (x - 1..=x + 1).filter_map(|x| l.change(x, side));
                all.map(|c| c[i] * own[i].signum()).fold(0.0, f64::max)
            };
            let above = if under { 0.0 } else { behind(&up) };
            Some(own[i].abs() - above.max(behind(&down)))
        };
        (x - 1..=x + 1).filter_map(one).fold(0.0, f64::max)
    };
    let white = |c: Color| c[0].min(c[1]).min(c[2]) >= 0.7 * bright(c) && bright(c) >= 0.95 * level;
    // 护盾、掉血的白段只在血条自己那几行，字和箭头会伸到条的上面
    let rim = Line::new(image, &columns, y - 4..y - 1);
    let sticks = |r: Range<i32>| r.filter(|x| rim.at(*x).is_some_and(white)).count() >= 3;
    let covered = |r: Range<i32>| {
        let own = r.clone().filter(|x| line.at(*x).is_some_and(white)).count() >= 3;
        own && (!blood || sticks(r))
    };
    // 空槽只会比背景暗：比条还亮、又不是护盾的，是回血的数字之类
    let digit = |x: &i32| {
        line.at(*x).is_some_and(|c| {
            bright(c) >= 0.95 * level && !white(c) && !(warm(c) && tint(c, own, 0.12))
        })
    };
    // 灰白的东西从条的上面一直盖下来，也是挡住了
    let veil = |x: &i32| match (line.at(*x), rim.at(*x)) {
        (Some(c), Some(up)) => {
            let pale = c[0].min(c[1]).min(c[2]) >= 0.7 * bright(c);
            let same = (0..3).all(|i| (c[i] - up[i]).abs() <= 25.0);
            pale && same && bright(c) >= 0.75 * level
        }
        _ => false,
    };
    // 接着的不比血暗、又是斜着盖过来的：花、特效，不是护盾
    let next: Vec<Color> = (right + 2..right + 5).filter_map(|x| line.at(x)).collect();
    if blood && next.len() == 3 {
        let next = middle(&next);
        let lit = bright(next) >= 0.8 * level;
        if lit && super::recheck::slanted(image, (y, thick), right, (own, next)) {
            return None;
        }
    }
    let hidden = covered(right + 1..right + 7) || head.is_none() && covered(left - 7..left - 1);
    if crossed && hidden
        || (blood || enemy) && (right + 1..right + 7).filter(digit).count() >= 2
        || blood && (right + 1..right + 7).filter(veil).count() >= 3
    {
        return None;
    }
    // 白字、鼠标箭头几乎是纯白
    let pure = |x: &i32| {
        line.at(*x)
            .is_some_and(|c| c[0].min(c[1]).min(c[2]) >= 235.0)
    };
    let arrow = !blood || sticks(right - 10..right + 23);
    if arrow && (right + 1..right + 13).filter(pure).count() >= 2 {
        return None;
    }
    let real = !hidden && alone(right - 1, 1) >= CLEAR;
    let real = real && (head.is_some() || alone(left, -1) >= CLEAR);
    if enemy {
        return (real && !beyond).then_some(found)?;
    }
    (real || moved <= 2 && sharp && dark && !(beyond && head.is_none())).then_some(found)?
}

/// 标黄的再核对一遍，对得上的照量到的摆，算有把握。有把握的不动。
pub fn confirm_ends(image: &Image, bars: &mut [HpBar]) {
    // 血转成有把握的，左头能帮下面的技能条，反过来也是
    for _ in 0..2 {
        confirm_once(image, bars);
    }
}

fn confirm_once(image: &Image, bars: &mut [HpBar]) {
    let all = bars.to_vec();
    let standard = lengths_in(image);
    for (i, b) in all.iter().enumerate() {
        let enemy = |o: &HpBar| o.kind == Kind::Enemy;
        let same = |o: &HpBar| enemy(o) == enemy(b) && o.sure && o.total == b.total;
        let short = if enemy(b) { OPERATOR_LONGER } else { 1.0 };
        let standard = standard.map(|l| (l / short).round() as i32);
        let usual = standard.contains(&b.total) || all.iter().any(same);
        if b.kind == Kind::Boss || b.sure || !usual || f64::from(b.total) * short < 105.0 {
            continue;
        }
        let above = |o: &&HpBar| {
            let next = (b.y - o.y - o.thick).abs() <= 2 && (o.x - b.x).abs() <= 3;
            next && !matches!(o.kind, Kind::Skill { .. })
        };
        // 血看下面有把握的技能条，技能条看上面有把握的血：左头是同一列
        let below = |o: &&HpBar| {
            let next = (o.y - b.y - b.thick).abs() <= 2 && (o.x - b.x).abs() <= 3;
            next && matches!(o.kind, Kind::Skill { .. }) && b.kind == Kind::Operator
        };
        let blood = all
            .iter()
            .find(above)
            .filter(|_| matches!(b.kind, Kind::Skill { .. }));
        let ours = blood
            .filter(|o| o.kind == Kind::Operator)
            .or_else(|| all.iter().find(below));
        // 血和技能条合起来看左头是不是被鼠标盖着
        let (upper, lower) = match b.kind {
            Kind::Skill { .. } => (ours.unwrap_or(b), ours.map(|_| b)),
            _ => (b, ours),
        };
        let skill = lower.map(|o| Skill {
            fill: o.fill,
            active: false,
        });
        if !enemy(b) && super::confirm::under_pointer(image, &HpBar { skill, ..*upper }) {
            continue;
        }
        let head = ours.filter(|o| o.sure).map(|o| o.x);
        let Some((x, fill)) = measure(image, b, head, blood.is_some()) else {
            continue;
        };
        if ours.is_some_and(|o| (o.x - x).abs() > 1) {
            continue;
        }
        let x = ours.map_or(x, |o| o.x);
        let after = x + fill..x + b.total;
        let taken = |o: &HpBar| {
            let own = ours.is_some_and(|p| (p.x, p.y) == (o.x, o.y));
            let twin = o.sure && (o.y - b.y).abs() <= 2 && (o.x - x).abs() <= 2 && *o != *b;
            !own && (is_over(o, b, &after) || twin)
        };
        if all.iter().any(taken) {
            continue;
        }
        (bars[i].x, bars[i].fill, bars[i].sure) = (x, fill, true);
    }
}
