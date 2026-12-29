//! 最后的复核：标成没把握的，自己再量一遍，样样都对得上就改回有把握。
//!
//! 前面每一步只管挑毛病，拿不准就标黄；2026-12-27 看用户自己的截图，标黄的大多量对了。
//! 这里只认正面的证据：四边断得干脆、整条是这个屏幕该有的长度、右头没有字和特效压着。

use super::covered::shows_again;
use super::verify::{apart, brightest, Color, Strip};
use super::{HpBar, Image, Kind, OPERATOR_LONGER};

/// 确定的条：颜色、粗细
type Known = (Color, i32);

/// 条的哪一边看得见背景
#[derive(Clone, Copy, PartialEq)]
enum Side {
    Above,
    Below,
    Both,
}

pub(super) fn confirm(image: &Image, bars: &mut [HpBar]) {
    let starts: Vec<(i32, i32, i32)> = bars.iter().map(|b| (b.x, b.y, b.x + b.fill)).collect();
    let known: Vec<(Color, i32)> = bars
        .iter()
        .filter(|b| b.sure && b.kind == Kind::Enemy && b.fill >= 3 * b.thick)
        .filter_map(|b| Some((body(image, b, b.y, b.fill)?, b.thick)))
        .collect();
    let friends: Vec<(Color, i32)> = bars
        .iter()
        .filter(|b| b.sure && b.kind == Kind::Operator && b.fill >= 3 * b.thick)
        .filter_map(|b| Some((body(image, b, b.y, b.fill)?, b.thick)))
        .collect();
    // 确定的技能条的颜色：单独一条的拿来比
    let mut skills: Vec<(bool, Color, i32)> = Vec::new();
    for b in bars.iter().filter(|b| b.sure) {
        let (y, fill, active) = match (b.kind, b.skill) {
            (Kind::Skill { active }, _) => (b.y, b.fill, active),
            (_, Some(s)) => (b.y + b.thick, s.fill, s.active),
            _ => continue,
        };
        if fill >= 3 * b.thick {
            skills.extend(body(image, b, y, fill).map(|c| (active, c, b.thick)));
        }
    }
    for b in bars.iter_mut().filter(|b| !b.sure) {
        b.sure = is_clear(image, b, &starts, (&known, &friends), &skills);
    }
}

/// 不到一个粗细那么长、后面又看不见空槽的，多半是图标、地图上的一小点颜色，不是条。
/// 快死的敌人只剩这么一小块，方方正正的，留着。
pub(super) fn drop_specks(image: &Image, bars: &mut Vec<HpBar>) {
    bars.retain(|b| {
        let long = b.sure || b.fill >= b.thick || b.skill.is_some();
        long || slot(image, b, b.fill, 10, Side::Both) || is_block(image, b)
    });
}

/// 地上蓝色方框的拐角：下面没有技能条，一头接着一根一样蓝的竖线
/// （2026-12-27 用户截图：横的那截当成了干员）。
pub(super) fn drop_corners(image: &Image, bars: &mut Vec<HpBar>) {
    bars.retain(|b| {
        let bare = b.skill.is_none_or(|s| s.fill < b.thick);
        b.sure || b.kind != Kind::Operator || b.thick < 4 || !bare || !is_corner(image, b)
    });
}

fn is_corner(image: &Image, b: &HpBar) -> bool {
    let (w, h, tall) = (image.width as i32, image.height as i32, 4 * b.thick);
    let hsv = |x: i32, y: i32| super::to_hsv(image.bgr(x as usize, y as usize));
    let mut own: Vec<u8> = (b.x..b.x + b.fill)
        .map(|x| hsv(x, b.y + b.thick / 2)[2])
        .collect();
    own.sort_unstable();
    let Some(bright) = own.get(own.len() / 2).map(|v| i32::from(*v)) else {
        return false;
    };
    // 和条差不多亮的才算；框外面的地板也发蓝，只是暗得多
    let blue = |x: i32, y: i32| {
        let c = hsv(x, y);
        super::pairs::is_blue(c) && 10 * i32::from(c[2]) >= 6 * bright
    };
    let line = |x: i32, rows: std::ops::Range<i32>| {
        let inside = (0..w).contains(&x) && rows.start >= 0 && rows.end <= h;
        inside && 10 * rows.filter(|y| blue(x, *y)).count() as i32 >= 9 * (tall - 2)
    };
    // 细细的一根线，不是一团蓝色的火、衣服
    let thin = |x: i32, rows: std::ops::Range<i32>| {
        let wide = 2 * b.thick;
        let bare = |x: i32| {
            let seen = (0..w).contains(&x) && rows.start >= 0 && rows.end <= h;
            seen && 4 * rows.clone().filter(|y| blue(x, *y)).count() as i32 <= tall
        };
        bare(x - wide) && bare(x + wide)
    };
    let line = |x: i32, rows: std::ops::Range<i32>| line(x, rows.clone()) && thin(x, rows);
    let (up, down) = (b.y - tall..b.y - 2, b.y + b.thick + 2..b.y + b.thick + tall);
    let end = b.x + b.fill;
    // 竖线是从条里面接出去的，挨在外面的不算；条头会糊掉一列
    let mut heads = (b.x - 1..b.x + b.thick).chain(end - b.thick..=end);
    heads.any(|x| line(x, up.clone()) || line(x, down.clone()))
}

/// 标着有把握、其实看不清的改成没把握：颜色不像血条的；中间被数字、图标盖住，
/// 后面又露出一样颜色的，读到的只是前半截；左头压在别的条的空槽底下的；一头被大字压着的。
pub(super) fn doubt(image: &Image, bars: &mut [HpBar]) {
    let sure = |b: &&mut HpBar| b.sure && b.kind == Kind::Enemy;
    for b in bars.iter_mut().filter(sure) {
        let odd = b.thick >= 5 && !is_reddish(image, b);
        let strip = Strip::new(image, b.y, b.thick);
        let more = strip
            .zip(body(image, b, b.y, b.fill))
            .is_some_and(|(strip, own)| shows_again(&strip, own, b));
        b.sure = !(odd || more || is_shaded(image, b) || goes_under_letter(image, b));
    }
    let all = bars.to_vec();
    for b in bars.iter_mut().filter(|b| b.kind != Kind::Enemy) {
        let (more, clear) = hidden_head(image, b, &all);
        if more > 0 {
            (b.x, b.fill) = (b.x - more, b.fill + more);
            b.total = b.total.max(b.fill);
            if let Some(s) = &mut b.skill {
                s.fill += more;
            }
        }
        b.sure &= clear && !shows_before(image, b, &all) && !under_pointer(image, b);
    }
    let blood = |b: &&mut HpBar| b.sure && matches!(b.kind, Kind::Enemy | Kind::Operator);
    for b in bars.iter_mut().filter(blood) {
        b.sure = !under_letter(image, b);
    }
}

/// 一小块敌人血条的橙色，上下左右都断得干脆。
fn is_block(image: &Image, b: &HpBar) -> bool {
    let (w, h) = (image.width as i32, image.height as i32);
    let (end, bottom) = (b.x + b.fill, b.y + b.thick);
    if b.kind != Kind::Enemy || b.thick < 5 || b.x < 4 || end + 4 >= w || b.y < 4 || bottom + 4 >= h
    {
        return false;
    }
    let strip = Strip::new(image, b.y, b.thick);
    let Some(own) = strip.as_ref().and_then(|s| s.middle(b.x..end)) else {
        return false;
    };
    let off = |x: i32, y: i32| {
        let c = image.bgr(x as usize, y as usize).map(f64::from);
        apart(c, own) > (0.2 * brightest(own)).max(16.0)
    };
    // 一条边上八成的点都不是这个颜色；头上糊一列、粗细差一行都算
    let row = |y: i32| 5 * (b.x..end).filter(|x| off(*x, y)).count() as i32 >= 4 * b.fill;
    let tall = b.thick - 2;
    let column = |x: i32| {
        let n = (b.y + 1..bottom - 1).filter(|y| off(x, *y)).count() as i32;
        5 * n >= 4 * tall
    };
    let inside = (b.y + 1..bottom - 1).flat_map(|y| (b.x..end).map(move |x| (x, y)));
    let same = inside.filter(|(x, y)| !off(*x, *y)).count() as i32;
    is_ratio(own)
        && 5 * same >= 4 * tall * b.fill
        && (row(b.y - 2) || row(b.y - 3))
        && (row(bottom + 1) || row(bottom + 2))
        && column(b.x - 3)
        && column(end + 2)
}

fn is_ratio([blue, green, red]: Color) -> bool {
    let near = |v: f64, ratio: f64, most: f64| (v / red.max(1.0) - ratio).abs() <= most;
    near(blue, 0.28, 0.15) && near(green, 0.46, 0.1)
}

/// 大致是敌人血条的颜色。亮着的台阶、横梁偏黄（2026-12-27 录像）。
fn is_reddish(image: &Image, b: &HpBar) -> bool {
    body(image, b, b.y, b.fill).is_none_or(is_ratio)
}

/// 有一头紧挨着「PAUSE」那样纯白的大字：字从条上一直伸到条外，底下还有没有条看不见。
fn under_letter(image: &Image, b: &HpBar) -> bool {
    let (w, h) = (image.width as i32, image.height as i32);
    let end = b.x + b.fill;
    if b.x < 5 || end + 5 >= w || b.y < 5 || b.y + b.thick + 5 >= h {
        return false;
    }
    let white = |x: i32, y: i32| image.bgr(x as usize, y as usize).iter().all(|v| *v > 235);
    let letter = |x: i32| {
        let inside = (b.y + 2..b.y + b.thick - 1).all(|y| white(x, y));
        inside && (white(x, b.y - 3) || white(x, b.y + b.thick + 3))
    };
    let after = b.fill + 3 < b.total && (end + 1..end + 5).any(letter);
    after || (b.x - 5..b.x - 1).any(letter)
}

/// 左头外面还接着一截压暗了的橙色：前面那条的半透明空槽盖住了它，真的头还在更左边
/// （2026-12-27 录像里绿的敌人查出 13 条，9 条是读少了的）。
fn is_shaded(image: &Image, b: &HpBar) -> bool {
    let (Some(strip), Some(own)) = (Strip::new(image, b.y, b.thick), body(image, b, b.y, b.fill))
    else {
        return false;
    };
    let ratio = |c: Color, k: usize| c[k] / c[2].max(1.0);
    let dim = |x: &i32| {
        strip.at(*x).is_some_and(|c| {
            let alike = (0..2).all(|k| (ratio(c, k) - ratio(own, k)).abs() < 0.12);
            alike && (0.3..0.93).contains(&(c[2] / own[2].max(1.0)))
        })
    };
    (b.x - 9..b.x - 1).rev().take_while(dim).count() >= 3
}

/// 干员的左头正好接在旁边那条的尾巴上，外面还有一截同样颜色、暗一些的：
/// 压在那条的半透明空槽底下了（2026-12-28 录像）。返回真的头还要往左几列、
/// 头看不看得清（一直暗到那条的血跟前的看不清）。
fn hidden_head(image: &Image, b: &HpBar, all: &[HpBar]) -> (i32, bool) {
    let next_to = |o: &HpBar| {
        let level = (o.y - b.y).abs() <= 2 && o.x < b.x;
        level && o.kind == b.kind && (o.x + o.total - b.x).abs() <= 2 && o.fill + 4 <= o.total
    };
    let Some(o) = all.iter().find(|o| next_to(o)) else {
        return (0, true);
    };
    let (Some(strip), Some(own)) = (Strip::new(image, b.y, b.thick), body(image, b, b.y, b.fill))
    else {
        return (0, true);
    };
    let most = |c: Color| brightest(c).max(1.0);
    let dim = |x: &i32| {
        strip.at(*x).is_some_and(|c| {
            let tint = (0..3).all(|k| (c[k] / most(c) - own[k] / most(own)).abs() <= 0.12);
            tint && (0.4..0.93).contains(&(most(c) / most(own)))
        })
    };
    let ends = (o.x + o.fill..b.x).rev();
    let n = ends.take_while(dim).count() as i32;
    if n >= 3 {
        (n, o.x + o.fill + n < b.x - 1)
    } else {
        (0, true)
    }
}

/// 敌人血条的左头外面是半透明的白字，盖着血条的那几行透出红来，条外面的几行没有：左头在字底下。
///
/// 2026-12-28 录像：「PAUSE」的「S」盖着前半截，后半截读成了 42%。
fn goes_under_letter(image: &Image, b: &HpBar) -> bool {
    let (w, h) = (image.width as i32, image.height as i32);
    let below = b.y + b.thick + 1;
    if b.thick < 5 || b.fill < 12 || b.x < 9 || b.y < 0 || below + 2 > h || b.x + b.fill > w {
        return false;
    }
    let half = b.x + b.fill / 2..b.x + b.fill - 2;
    let (Some(line), Some(under)) = (Strip::new(image, b.y, b.thick), Strip::new(image, below, 2))
    else {
        return false;
    };
    let level = line.middle(half).map_or(255.0, brightest);
    let pale = |c: &Color| {
        let least = c.iter().copied().fold(f64::MAX, f64::min);
        least >= 0.6 * brightest(*c) && brightest(*c) >= 1.15 * level
    };
    let pink = |c: Color| (c[2] - c[0].max(c[1])) / brightest(c).max(1.0);
    let hides = |x: &i32| {
        let (Some(own), Some(out)) = (line.at(*x), under.at(*x)) else {
            return false;
        };
        pale(&own) && pale(&out) && pink(own) >= 0.1 && pink(out) <= 0.04
    };
    (b.x - 9..b.x - 1).filter(hides).count() >= 3
}

/// 干员的左头被鼠标盖着：每一行开始的地方不齐，边上又是纯白的（2026-12-28 录像）。
/// 满的一条不用管。
pub(super) fn under_pointer(image: &Image, b: &HpBar) -> bool {
    let (w, h) = (image.width as i32, image.height as i32);
    let covered = |y: i32, fill: i32| {
        if fill < 14 || fill + 2 >= b.total || b.x < 16 || b.x + 12 >= w || y + b.thick > h {
            return false;
        }
        let Some(own) = Strip::new(image, y, b.thick).and_then(|s| s.middle(b.x + 6..b.x + 12))
        else {
            return false;
        };
        let at = |x: i32, y: i32| image.bgr(x as usize, y as usize);
        let limit = (0.2 * brightest(own)).max(16.0);
        let white = |x: i32, y: i32| at(x, y).iter().all(|v| *v >= 225);
        let start = |y: i32| {
            let ours = |x: &i32| apart(at(*x, y).map(f64::from), own) <= limit;
            b.x + 9 - (b.x - 12..b.x + 9).rev().take_while(ours).count() as i32
        };
        let rows: Vec<(i32, bool)> = (y + 1..y + b.thick - 1)
            .map(|y| (start(y), y))
            .map(|(x, y)| (x, (x - 4..x).any(|x| white(x, y))))
            .collect();
        let (Some(from), Some(to)) = (
            rows.iter().map(|r| r.0).min(),
            rows.iter().map(|r| r.0).max(),
        ) else {
            return false;
        };
        to - from >= 3 && 2 * rows.iter().filter(|r| r.1).count() >= rows.len()
    };
    let skill = b.skill.map_or(0, |s| s.fill);
    let full = b.fill.max(skill) + 2 >= b.total;
    !full && (covered(b.y, b.fill) || covered(b.y + b.thick, skill))
}

/// 左头外面不远又露出一段一样的颜色，又不是别的条：前半截被数字、图标盖住了，
/// 读到的只是后半截（2026-12-28 录像：费用字盖住技能条）。
fn shows_before(image: &Image, b: &HpBar, all: &[HpBar]) -> bool {
    let row = |y: i32, fill: i32| {
        let (Some(strip), Some(own)) = (Strip::new(image, y, b.thick), body(image, b, y, fill))
        else {
            return false;
        };
        let limit = (0.15 * brightest(own)).max(12.0);
        let others = |x: i32| {
            all.iter().any(|o| {
                let tall = if o.skill.is_some() { 2 } else { 1 } * o.thick;
                let level = o.y < y + b.thick && y < o.y + tall;
                level && o.x < b.x && (o.x - 2..o.x + o.total + 2).contains(&x)
            })
        };
        let mut run = 0;
        (b.x - 4 * b.thick..b.x - 2).any(|x| {
            let alike = !others(x) && strip.at(x).is_some_and(|c| apart(c, own) <= limit);
            run = if alike { run + 1 } else { 0 };
            run > b.thick / 2
        })
    };
    // 满的一条左头就是整条的头。有技能条的看技能条：血的蓝色容易碰上旁边的蓝光
    let full = |fill: i32| fill + 2 >= b.total;
    match b.skill {
        Some(s) if s.fill >= 4 => !full(b.fill.max(s.fill)) && row(b.y + b.thick, s.fill),
        _ => b.fill >= 4 && !full(b.fill) && row(b.y, b.fill),
    }
}

fn is_clear(
    image: &Image,
    b: &HpBar,
    others: &[(i32, i32, i32)],
    (known, friends): (&[Known], &[Known]),
    skills: &[(bool, Color, i32)],
) -> bool {
    if b.thick < 5 || b.shield > 0 || !is_standard(image, b) {
        return false;
    }
    // 旁边、上下有别的条压着的，看着干脆也可能是别的条的头
    let rows = if b.skill.is_some() { 2 } else { 1 } * b.thick;
    let touches = |(x, y, end): &(i32, i32, i32)| {
        // 干员自己的血、技能到哪都看清了，隔壁那条才从整条的尾巴开始，碍不着
        let full = b.fill + 2 >= b.total;
        let past = b.x + b.total - if full { 2 } else { 2 * b.thick };
        let next = b.kind == Kind::Operator && *x >= past && (full || *x >= b.x + b.fill + 2);
        !next
            && (*x, *y) != (b.x, b.y)
            && *y < b.y + rows + 3
            && b.y < y + b.thick + 3
            && *x < b.x + b.total + 4
            && b.x < end + 4
    };
    if others.iter().any(touches) {
        return false;
    }
    let alike = |known: &[(Color, i32)]| {
        let own = body(image, b, b.y, b.fill);
        let like = |(c, thick): &(Color, i32)| {
            own.is_some_and(|o| apart(o, *c) <= 12.0) && (b.thick - thick).abs() <= 1
        };
        known.iter().any(like)
    };
    match (b.kind, b.skill) {
        // 血和技能条左头对齐、都断得干脆，不会是别的，不用再看空槽
        (Kind::Operator, Some(s)) => {
            part(image, b, b.y, b.fill, Side::Above)
                && part(image, b, b.y + b.thick, s.fill, Side::Below)
        }
        (Kind::Operator, None) => {
            let full = b.fill + 2 >= b.total && alike(friends);
            part(image, b, b.y, b.fill, Side::Both)
                && (full || slot(image, b, b.fill, 17, Side::Both))
        }
        (Kind::Enemy, None) if part(image, b, b.y, b.fill, Side::Both) => {
            if b.fill + 12 <= b.total {
                // 后面太暗、太花看不出空槽的，要够长，和同一画面里确定的敌人一个样
                // （2026-12-27 抽看 28 条，除了特殊单位都读对了）
                let long = b.fill >= 2 * b.thick;
                return slot(image, b, b.fill, 12, Side::Both) || long && alike(known);
            }
            // 快满的看不见空槽：要和同一画面里确定的敌人一个样；没有别的敌人，
            // 就得正好是敌人血条的橙色，粗细和干员的一样
            let thick = |(_, thick): &(Color, i32)| (b.thick - thick).abs() <= 1;
            alike(known) || is_orange(image, b) && friends.iter().any(thick)
        }
        // 只有技能条、没有血条的装置
        (Kind::Skill { active }, _) if part(image, b, b.y, b.fill, Side::Both) => {
            if b.fill + 12 <= b.total {
                return slot(image, b, b.fill, 17, Side::Both);
            }
            let own = body(image, b, b.y, b.fill);
            let like = |(lit, c, thick): &(bool, Color, i32)| {
                *lit == active
                    && own.is_some_and(|o| apart(o, *c) <= 12.0)
                    && (b.thick - thick).abs() <= 1
            };
            skills.iter().any(like)
        }
        _ => false,
    }
}

/// 整条是这个屏幕该有的长度。
fn is_standard(image: &Image, b: &HpBar) -> bool {
    let (w, h) = (image.width as f64, image.height as f64);
    if ![16.0 / 9.0, 1.6].iter().any(|r| (w / h - r).abs() < 0.02) {
        return false;
    }
    let longer = if b.kind == Kind::Enemy {
        OPERATOR_LONGER
    } else {
        1.0
    };
    let like = |v: &f64| (f64::from(b.total) - v / longer).abs() <= 1.6;
    super::screen::lengths_in(image).iter().any(like)
}

/// 敌人血条的橙色，暂停时整个暗一半，几种颜色的比例不变。
fn is_orange(image: &Image, b: &HpBar) -> bool {
    body(image, b, b.y, b.fill).is_some_and(|[blue, green, red]| {
        let near = |v: f64, ratio: f64| (v / red.max(1.0) - ratio).abs() <= 0.05;
        near(blue, 0.28) && near(green, 0.45)
    })
}

fn body(image: &Image, b: &HpBar, y: i32, fill: i32) -> Option<Color> {
    Strip::new(image, y, b.thick)?.middle(b.x + 1..b.x + fill - 1)
}

/// 血或者技能这一条：颜色匀，左右两头、朝外的一边都断得干脆，右头没有亮的东西压着。
fn part(image: &Image, b: &HpBar, y: i32, fill: i32, side: Side) -> bool {
    let (left, end) = (b.x, b.x + fill);
    if fill < 4 || fill > b.total + 1 || y < 5 || y + b.thick + 5 >= image.height as i32 {
        return false;
    }
    let Some(strip) = Strip::new(image, y, b.thick) else {
        return false;
    };
    let Some(body) = body(image, b, y, fill) else {
        return false;
    };
    let limit = (0.2 * brightest(body)).max(16.0);
    let off = |x: i32| strip.at(x).is_none_or(|c: Color| apart(c, body) > limit);
    let uneven = (left + 1..end - 1).filter(|x| off(*x)).count() as i32;
    // 头上混了一列背景的算同一列
    let ours = b.kind == Kind::Operator;
    // 干员的血和技能条左头对齐，一条看清了就行；没满血的还得看得到后面的空槽、护盾，
    // 不然头可能正好被图标盖着
    let twin = ours
        && b.skill.is_some_and(|s| {
            let (y, fill) = if y == b.y {
                (b.y + b.thick, s.fill)
            } else {
                (b.y, b.fill)
            };
            let ends = b.fill + 2 >= b.total
                || slot(image, b, b.fill, 14, Side::Above)
                || Strip::new(image, b.y, b.thick).is_some_and(|s| followed_by_white(image, b, &s));
            ends && fill >= b.thick && neat_left(image, b, y, fill)
        });
    let starts = !off(left + 1) && (off(left - 2) && off(left - 3) || twin);
    // 干员的整条多长是知道的，正好到头的不用再看外面
    let whole = ours && fill + 2 >= b.total;
    let stops = !off(end - 2) && (off(end + 1) && off(end + 2) || whole);
    let edge = |y: i32| {
        let of = |x: i32| apart(image.bgr(x as usize, y as usize).map(f64::from), body);
        let far = (left + 1..end - 1).filter(|x| of(*x) > limit).count() as i32;
        10 * far >= 8 * (fill - 2)
    };
    // 粗细会少量一行，再往外看一行
    let above = side == Side::Below || edge(y - 2) || edge(y - 3);
    let below = side == Side::Above || edge(y + b.thick + 1) || edge(y + b.thick + 2);
    // 干员的条中间盖着亮的字、图标，两头却都看得清，读数不受影响
    let bright = |x: &i32| strip.at(*x).is_some_and(|c| brightest(c) > brightest(body));
    let hidden = (left + 1..end - 1).filter(|x| off(*x) && bright(x)).count() as i32;
    let ends = left + 1..left + 1 + b.thick;
    let clean = ends.chain(end - 1 - b.thick..end - 1).all(|x| !off(x));
    // 敌人的条中间有一道缝的，说不定是两个敌人一前一后
    let split = |x: i32| (x..x + 2).all(|x| off(x) && !bright(&x));
    if b.kind == Kind::Enemy && (left + 1..end - 3).any(split) {
        return false;
    }
    let crossed = ours && clean && 2 * uneven < fill;
    let uneven = if crossed { uneven - hidden } else { uneven };
    if 20 * uneven > fill || !starts || !stops || !above || !below {
        return false;
    }
    // 空槽只会比外面暗；更亮的是字、特效，后面还有没有血看不出来
    let glaring = |c: f64| c > 200.0 || c > 1.3 * brightest(body) + 3.0;
    let covered = |x: i32| {
        // 一大块白的盖着时上下外面也是白的，比不出来；空槽变暗过，不会这么亮
        let c = inside(image, x, y, b.thick);
        if glaring(c) {
            return true;
        }
        c > 1.05 * outside(image, x, y, b.thick, side) && c > 90.0
    };
    // 血后面接着白色护盾，正好填满整条的，不是被盖住
    let shielded = y == b.y && ours && {
        let white = super::shield(image, b);
        white > 0 && (fill + white - b.total).abs() <= 2 || followed_by_white(image, b, &strip)
    };
    // 紧挨着的几列可能只是盖着的东西的暗边，再往外看一截
    let far = (end + 4 + b.thick).min(b.x + b.total);
    shielded
        || fill + 6 > b.total
        || ((end + 2..end + 6).all(|x| !covered(x))
            && !(end + 6..far).any(|x| glaring(inside(image, x, y, b.thick))))
}

/// 左头断得干脆。
fn neat_left(image: &Image, b: &HpBar, y: i32, fill: i32) -> bool {
    let (Some(strip), Some(own)) = (Strip::new(image, y, b.thick), body(image, b, y, fill)) else {
        return false;
    };
    let limit = (0.2 * brightest(own)).max(16.0);
    let off = |x: i32| strip.at(x).is_none_or(|c: Color| apart(c, own) > limit);
    !off(b.x + 1) && off(b.x - 2) && off(b.x - 3)
}

/// 血的右头紧接着一段匀匀的白条，和血一样高，后面是空槽或者正好到头：是护盾、刚掉的血，
/// 不是白字、特效盖着，血到哪看得清（2026-12-27 录像）。
fn followed_by_white(image: &Image, b: &HpBar, strip: &Strip) -> bool {
    let (end, whole) = (b.x + b.fill, b.x + b.total);
    let Some(own) = strip.middle(b.x + 1..end - 1) else {
        return false;
    };
    let Some(first) = strip.at(end + 2) else {
        return false;
    };
    let gray = first[0].min(first[1]).min(first[2]) > 0.75 * brightest(first);
    if !gray || brightest(first) < 0.85 * brightest(own) || apart(first, own) < 30.0 {
        return false;
    }
    let same = |c: Color| apart(c, first) <= 0.1 * brightest(first);
    let long = (end + 2..whole + 4)
        .take_while(|x| strip.at(*x).is_some_and(same))
        .count() as i32;
    let stop = end + 2 + long;
    // 里面每一行都一样；上面不是这个颜色
    let at = |x: i32, y: i32| image.bgr(x as usize, y as usize).map(f64::from);
    let flat = (end + 2..stop).all(|x| (b.y + 2..b.y + b.thick - 1).all(|y| same(at(x, y))));
    let above = (end + 2..stop).filter(|x| !same(at(*x, b.y - 3))).count() as i32;
    let clear = (stop + 1..(stop + 5).min(whole)).all(|x| {
        let c = inside(image, x, b.y, b.thick);
        c < 0.8 * brightest(first)
    });
    long >= 2 && stop <= whole + 2 && flat && 5 * above >= 4 * long && clear
}

fn light(image: &Image, x: i32, rows: std::ops::Range<i32>) -> f64 {
    let n = f64::from(rows.end - rows.start);
    let of = |y: i32| f64::from(*image.bgr(x as usize, y as usize).iter().max().unwrap_or(&0));
    rows.map(of).sum::<f64>() / n + 3.0
}

fn inside(image: &Image, x: i32, y: i32, thick: i32) -> f64 {
    light(image, x, y + 2..y + thick - 1)
}

fn outside(image: &Image, x: i32, y: i32, thick: i32, side: Side) -> f64 {
    let above = light(image, x, y - 4..y - 2);
    let below = light(image, x, y + thick + 2..y + thick + 4);
    match side {
        Side::Above => above,
        Side::Below => below,
        Side::Both => above.min(below),
    }
}

/// 颜色后面到整条的头，二十列里有 `least` 列比上下外面都暗，紧挨着的几列一定要暗。
fn slot(image: &Image, b: &HpBar, fill: i32, least: usize, side: Side) -> bool {
    let whole = b.x + b.total;
    let low = b.y + b.thick + 4 > image.height as i32;
    if fill + 12 > b.total || whole + 6 >= image.width as i32 || b.y < 4 || low {
        return false;
    }
    let dark = |x: &i32| {
        let out = outside(image, *x, b.y, b.thick, side);
        inside(image, *x, b.y, b.thick) < 0.9 * out
    };
    let end = b.x + fill;
    let columns = end + 2..whole - 2;
    let n = columns.clone().filter(dark).count();
    (end + 2..end + 5).all(|x| dark(&x)) && 20 * n >= least * columns.len()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::detect::Skill;

    const W: usize = 1920;
    const RED: [u8; 3] = [33, 49, 110];
    const BLUE: [u8; 3] = [130, 110, 60];
    const GREEN: [u8; 3] = [30, 120, 100];
    const SLOT: [u8; 3] = [60, 60, 60];
    const BRIGHT: [u8; 3] = [250, 250, 250];

    /// 灰底的 1920×1080，按「左、上、宽、高、颜色」一块块画上去。
    fn draw(parts: &[(usize, usize, usize, usize, [u8; 3])]) -> Vec<u8> {
        let mut data = vec![110; W * 1080 * 3];
        for (left, top, w, h, color) in parts {
            for y in *top..top + h {
                for x in *left..left + w {
                    data[3 * (y * W + x)..][..3].copy_from_slice(color);
                }
            }
        }
        data
    }

    fn bar(kind: Kind, fill: i32, total: i32, skill: Option<i32>) -> HpBar {
        HpBar {
            x: 500,
            y: 400,
            thick: 6,
            fill,
            total,
            sure: false,
            kind,
            skill: skill.map(|fill| Skill {
                fill,
                active: false,
            }),
            shield: 0,
        }
    }

    fn sure(data: &[u8], bar: HpBar) -> bool {
        let mut bars = [bar];
        confirm(&Image::new(data, W, 1080, 3), &mut bars);
        bars[0].sure
    }

    #[test]
    fn an_enemy_with_its_whole_slot_in_view_is_sure() {
        let (blood, slot) = ((500, 400, 66, 6, RED), (566, 400, 39, 6, SLOT));
        let enemy = bar(Kind::Enemy, 66, 105, None);
        assert!(sure(&draw(&[blood, slot]), enemy));
        // 右头压着白字、看不见空槽、整条不是这个屏幕该有的长度，都不算
        let letter = (566, 390, 12, 30, BRIGHT);
        assert!(!sure(&draw(&[blood, slot, letter]), enemy));
        assert!(!sure(&draw(&[blood]), enemy));
        assert!(!sure(&draw(&[blood, slot]), bar(Kind::Enemy, 66, 99, None)));
        // 白的一大块连上下一起盖住
        let sheet = (566, 380, 90, 60, BRIGHT);
        assert!(!sure(&draw(&[blood, slot, sheet]), enemy));
        // 一大片红里的一截不是血条
        let wall = (500, 380, 66, 60, RED);
        assert!(!sure(&draw(&[wall, slot]), enemy));
    }

    #[test]
    fn a_skill_bar_on_its_own_is_sure_when_its_slot_shows() {
        let (skill, slot) = ((500, 400, 60, 6, GREEN), (560, 400, 65, 6, SLOT));
        let alone = bar(Kind::Skill { active: false }, 60, 125, None);
        assert!(sure(&draw(&[skill, slot]), alone));
        // 看不见空槽的绿条可能是地上的东西
        assert!(!sure(&draw(&[skill]), alone));
    }

    #[test]
    fn an_enemy_whose_head_is_under_another_slot_is_not_sure() {
        let after = |things: &[_]| {
            let data = draw(things);
            let mut bars = [HpBar {
                sure: true,
                ..bar(Kind::Enemy, 60, 105, None)
            }];
            doubt(&Image::new(&data, W, 1080, 3), &mut bars);
            bars[0].sure
        };
        let (red, slot) = ((500, 400, 60, 6, RED), (560, 400, 45, 6, SLOT));
        assert!(after(&[red, slot]));
        // 前面还有一截压暗了的（2026-12-27 录像：少读了一截还标成有把握）
        let shaded = (480, 400, 20, 6, RED.map(|v| (f64::from(v) * 0.6) as u8));
        assert!(!after(&[shaded, red, slot]));
    }

    #[test]
    fn an_enemy_like_the_others_is_sure_even_without_a_visible_slot() {
        // 后面是黑的，看不出空槽（2026-12-27 用户点头的）
        let black = |w| (620, 380, w, 60, [12, 12, 12]);
        let red = (560, 400, 60, 6, RED);
        let other = [(200, 400, 60, 6, RED), (260, 400, 45, 6, SLOT)];
        let sure_with = |known: bool| {
            let mut things = other.to_vec();
            things.extend([black(80), red]);
            let data = draw(&things);
            let at = |x, sure| HpBar {
                x,
                sure,
                ..bar(Kind::Enemy, 60, 105, None)
            };
            let mut bars = [at(200, known), at(560, false)];
            if !known {
                bars[0].kind = Kind::Boss;
            }
            confirm(&Image::new(&data, W, 1080, 3), &mut bars);
            bars[1].sure
        };
        assert!(sure_with(true));
        assert!(!sure_with(false));
    }

    #[test]
    fn an_enemy_is_doubted_only_when_half_read() {
        let (red, slot) = ((500, 400, 60, 6, RED), (560, 400, 45, 6, SLOT));
        let enemy = HpBar {
            sure: true,
            ..bar(Kind::Enemy, 60, 105, None)
        };
        let after = |things: &[_]| {
            let data = draw(things);
            let mut bars = [enemy];
            doubt(&Image::new(&data, W, 1080, 3), &mut bars);
            bars[0].sure
        };
        assert!(after(&[red, slot]));
        // 下面有没有技能条都不管（2026-12-27 用户定的：血条和技能条不要关联）
        assert!(after(&[red, slot, (500, 406, 100, 6, [25, 92, 77])]));
        // 中间盖着数字，后面还是红的
        let more = (580, 400, 20, 6, RED);
        assert!(!after(&[red, slot, more]));
    }

    #[test]
    fn an_operator_with_a_matching_skill_bar_is_sure() {
        let blood = (500, 400, 125, 6, BLUE);
        let skill = (500, 406, 60, 6, GREEN);
        let slot = (560, 406, 65, 6, SLOT);
        let ours = bar(Kind::Operator, 125, 125, Some(60));
        assert!(sure(&draw(&[blood, skill, slot]), ours));
        // 技能条的右头被数字盖住了，多少说不准
        let number = (560, 402, 14, 20, BRIGHT);
        assert!(!sure(&draw(&[blood, skill, slot, number]), ours));
        // 血的右头、连同上面都被一大块白的盖住
        let (part, sheet) = ((500, 400, 53, 6, BLUE), (553, 380, 90, 60, BRIGHT));
        let cut = bar(Kind::Operator, 53, 125, Some(10));
        let skill = (500, 406, 10, 6, GREEN);
        assert!(!sure(&draw(&[part, skill, sheet]), cut));
    }

    #[test]
    fn an_operator_followed_by_a_white_strip_is_sure() {
        // 护盾、刚掉的血：紧接着蓝条、一样高（2026-12-27 录像）
        let (blood, skill) = ((500, 400, 50, 6, BLUE), (500, 406, 125, 6, GREEN));
        let slot = (550, 400, 75, 6, SLOT);
        let ours = bar(Kind::Operator, 50, 125, Some(125));
        let white = |top, h| (550, top, 40, h, [180, 180, 170]);
        assert!(sure(&draw(&[blood, skill, slot, white(400, 6)]), ours));
        // 伸到条上面去的是字、特效
        assert!(!sure(&draw(&[blood, skill, slot, white(385, 21)]), ours));
    }

    #[test]
    fn an_operator_next_door_does_not_matter_past_the_end() {
        let things = |next: usize| {
            [
                (500, 400, 110, 6, BLUE),
                (500, 406, 60, 6, GREEN),
                (610, 400, 15, 6, SLOT),
                (560, 406, 65, 6, SLOT),
                (next, 400, 80, 6, BLUE),
                (next, 406, 80, 6, GREEN),
            ]
        };
        let sure_with = |next: usize| {
            let data = draw(&things(next));
            let ours = bar(Kind::Operator, 110, 125, Some(60));
            let other = HpBar {
                x: next as i32,
                ..bar(Kind::Operator, 80, 125, Some(80))
            };
            let mut bars = [ours, other];
            confirm(&Image::new(&data, W, 1080, 3), &mut bars);
            bars[0].sure
        };
        // 隔壁那条从整条的尾巴才开始；紧贴着血的头的，血可能还在它底下
        assert!(sure_with(626));
        assert!(!sure_with(613));
    }

    #[test]
    fn the_corner_of_a_blue_frame_is_not_an_operator() {
        // 2026-12-27 用户截图：地上蓝框的拐角当成了干员
        const LINE: [u8; 3] = [220, 180, 110];
        let left = |things: &[_], skill| {
            let data = draw(things);
            let mut bars = vec![bar(Kind::Operator, 80, 125, skill)];
            drop_corners(&Image::new(&data, W, 1080, 3), &mut bars);
            bars.len()
        };
        let (flat, up) = ((500, 400, 80, 6, LINE), (574, 340, 6, 60, LINE));
        assert_eq!(left(&[flat], None), 1);
        assert_eq!(left(&[flat, up], None), 0);
        // 地板也发蓝，但暗得多（v0.2.70 又漏了一次）
        let floor = (450, 330, 200, 120, [92, 85, 65]);
        assert_eq!(left(&[floor, flat, up], None), 0);
        // 下面有技能条的是真的；旁边一大团蓝色、竖线挨在外面的都不算
        assert_eq!(left(&[flat, up], Some(60)), 1);
        assert_eq!(left(&[flat, (540, 340, 90, 60, LINE)], None), 1);
        assert_eq!(left(&[flat, (490, 340, 8, 60, LINE)], None), 1);
    }

    #[test]
    fn a_full_operator_crossed_by_a_letter_is_sure() {
        // 中间盖着白字，两头都看得清
        let blood = (500, 400, 125, 6, BLUE);
        let skill = (500, 406, 125, 6, GREEN);
        let letter = (550, 380, 14, 60, BRIGHT);
        let ours = bar(Kind::Operator, 125, 125, Some(125));
        assert!(sure(&draw(&[blood, skill, letter]), ours));
        // 字正好盖着右头，不知道到哪
        let end = (618, 380, 14, 60, BRIGHT);
        assert!(!sure(&draw(&[blood, skill, end]), ours));
    }

    #[test]
    fn something_bright_just_past_a_dark_rim_still_hides_the_end() {
        let blood = (500, 400, 125, 6, BLUE);
        let (skill, slot) = ((500, 406, 60, 6, GREEN), (560, 406, 65, 6, SLOT));
        let ours = bar(Kind::Operator, 125, 125, Some(60));
        let shard = (567, 402, 20, 20, [190, 190, 190]);
        assert!(!sure(&draw(&[blood, skill, slot, shard]), ours));
    }

    #[test]
    fn an_enemy_with_a_dark_seam_may_be_two() {
        let (blood, slot) = ((500, 400, 66, 6, RED), (566, 400, 39, 6, SLOT));
        let seam = (540, 400, 2, 6, [10, 10, 10]);
        let enemy = bar(Kind::Enemy, 66, 105, None);
        assert!(!sure(&draw(&[blood, slot, seam]), enemy));
    }

    #[test]
    fn only_a_neat_orange_speck_is_kept() {
        let (speck, slot) = ((500, 400, 3, 6, RED), (503, 400, 102, 6, SLOT));
        let left = |things: &[_]| {
            let data = draw(things);
            let mut bars = vec![bar(Kind::Enemy, 3, 105, None)];
            drop_specks(&Image::new(&data, W, 1080, 3), &mut bars);
            bars.len()
        };
        // 快死的敌人只剩方方正正一小块，看不见空槽也留着；竖着的线、发黄的点不是
        assert_eq!((left(&[speck]), left(&[speck, slot])), (1, 1));
        assert_eq!(left(&[(500, 380, 3, 60, RED)]), 0);
        assert_eq!(left(&[(500, 400, 3, 6, [60, 120, 160])]), 0);
    }

    #[test]
    fn a_yellowish_beam_or_a_bar_under_a_letter_is_doubted() {
        let slot = (560, 400, 45, 6, SLOT);
        let enemy = HpBar {
            sure: true,
            ..bar(Kind::Enemy, 60, 105, None)
        };
        let after = |things: &[_]| {
            let data = draw(things);
            let mut bars = [enemy];
            doubt(&Image::new(&data, W, 1080, 3), &mut bars);
            bars[0].sure
        };
        let red = (500, 400, 60, 6, RED);
        assert!(after(&[red, slot]));
        assert!(!after(&[(500, 400, 60, 6, [95, 145, 240]), slot]));
        // 掉血的白段和条一样高，不是字
        assert!(after(&[red, slot, (560, 400, 10, 6, BRIGHT)]));
        assert!(!after(&[red, slot, (560, 380, 14, 60, BRIGHT)]));
        assert!(!after(&[red, slot, (486, 380, 14, 60, BRIGHT)]));
    }
}

#[cfg(test)]
mod head_tests {
    use super::super::Skill;
    use super::*;

    /// 读考题裁块，BGR。
    fn load(name: &str) -> (Vec<u8>, usize, usize) {
        let path = format!("{}/tests/images/{name}.png", env!("CARGO_MANIFEST_DIR"));
        let file = std::io::BufReader::new(std::fs::File::open(path).unwrap());
        let mut reader = png::Decoder::new(file).read_info().unwrap();
        let mut data = vec![0; reader.output_buffer_size().unwrap()];
        let info = reader.next_frame(&mut data).unwrap();
        data.chunks_mut(3).for_each(|p| p.swap(0, 2));
        (data, info.width as usize, info.height as usize)
    }

    fn bar((x, y): (i32, i32), thick: i32, (fill, total): (i32, i32), skill: Option<i32>) -> HpBar {
        HpBar {
            x,
            y,
            thick,
            fill,
            total,
            sure: true,
            kind: Kind::Operator,
            skill: skill.map(|fill| Skill {
                fill,
                active: false,
            }),
            shield: 0,
        }
    }

    #[test]
    fn a_head_under_the_next_slot_is_put_back() {
        // 2026-12-28 录像：左头 10 列压在左边那条的空槽下面，暗一截
        let (data, w, h) = load("head_under_slot");
        let image = Image::new(&data, w, h, 3);
        let mut bars = [
            bar((32, 18), 6, (54, 112), Some(61)),
            bar((144, 18), 6, (48, 112), Some(56)),
        ];
        doubt(&image, &mut bars);
        assert_eq!((bars[0].x, bars[0].fill), (32, 54));
        let b = bars[1];
        assert!(b.sure && (134..=135).contains(&b.x), "{b:?}");
        assert_eq!(b.x + b.fill, 192);
        assert_eq!(b.x + b.skill.unwrap().fill, 200);
    }

    #[test]
    fn the_rest_of_a_bar_behind_digits_is_doubtful() {
        // 2026-12-28 录像：「C 20」盖着一条满的技能条，只读到数字右边那截；
        // 数字里的蓝色还当成了干员的血
        let (data, w, h) = load("head_under_digits");
        let image = Image::new(&data, w, h, 3);
        let mut bars = [bar((116, 21), 7, (13, 150), Some(53))];
        doubt(&image, &mut bars);
        assert!(!bars[0].sure);
    }

    #[test]
    fn a_head_under_the_pointer_is_doubtful() {
        // 2026-12-28 录像：鼠标盖着左头十来列，满血读成了 88%
        let (data, w, h) = load("head_under_pointer");
        let image = Image::new(&data, w, h, 3);
        let b = bar((40, 18), 6, (100, 113), Some(74));
        assert!(under_pointer(&image, &b));
        // 满的一条，左头就是整条的头
        assert!(!under_pointer(
            &image,
            &bar((27, 18), 6, (113, 113), Some(87))
        ));
    }

    #[test]
    fn an_enemy_that_goes_on_under_a_letter_is_doubtful() {
        let (data, w, h) = load("head_under_letter");
        let image = Image::new(&data, w, h, 3);
        let mut b = bar((40, 20), 6, (48, 113), None);
        b.kind = Kind::Enemy;
        assert!(goes_under_letter(&image, &b));
        // 字没盖着的那截自己当一条，左边没有字
        (b.x, b.fill) = (56, 32);
        assert!(!goes_under_letter(&image, &b));
    }
}
