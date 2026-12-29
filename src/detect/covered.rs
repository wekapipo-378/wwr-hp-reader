//! 中间被图标、数字、「PAUSE」盖住一段的条，接起来的规则全在这里：
//! 干员的血和技能条、单独的技能条、敌人都走 [`join`]；没接上又可疑的用 [`shows_again`] 标成没把握。
//!
//! 2026-12-27 把原来分开的两处合到一起，拿 635 张录像画面逐条比过。

use super::verify::{apart, brightest, Color, Strip};
use super::{HpBar, Image, Kind};

/// 整条的头量得差这么几列都算对上了
const SLACK: i32 = 3;
/// 和条的颜色差这么多以内算同一种
const ALIKE: f64 = 16.0;
/// 盖住的那一段至少这么多是亮的；暗的是空槽，后面的颜色是别的条
const BRIGHT: f64 = 0.42;

/// 返回接过、又没有别的条作证的左上角：看着再干脆也算没把握。
pub(super) fn join(image: &Image, bars: &mut Vec<HpBar>) -> Vec<(i32, i32)> {
    let mut unsure = vec![];
    let mut at = 0;
    while at < bars.len() {
        if let Some((bar, blood, hidden)) = joined(image, &bars[at], bars) {
            bars[at] = bar;
            if hidden && !bar.sure {
                unsure.push((bar.x, bar.y));
            }
            if blood && bar.kind == Kind::Operator {
                take_pieces(image, bars, at);
                at = bars.iter().position(|b| *b == bar).unwrap_or(at);
            }
        }
        at += 1;
    }
    unsure
}

/// 接好的条，血是不是也接过，中间是不是真盖着东西。没有要接的就是 `None`。
fn joined(image: &Image, b: &HpBar, bars: &[HpBar]) -> Option<(HpBar, bool, bool)> {
    let ours = b.kind == Kind::Operator;
    if b.kind == Kind::Boss || b.fill < b.thick || b.thick < if ours { 4 } else { 5 } {
        return None;
    }
    let mut new = *b;
    let strip = Strip::new(image, b.y, b.thick)?;
    let room = b.total - b.fill;
    let left = matches!(b.kind, Kind::Skill { .. })
        .then(|| head(&strip, b))
        .flatten()
        .filter(|x| !taken(b, bars, *x, b.x));
    let right = seen(
        &strip,
        &colors(&strip, b.x, b.fill, b.thick),
        (b.x + b.fill, 1),
        room,
        b.thick,
    )
    // 干员里面又起一条的，是自己被盖住的后半截，接好再去掉；一直伸到条外面的是隔壁那条
    .filter(|s| {
        let end = b.x + b.fill;
        ours && !s.over || !taken(b, bars, end, end + s.more)
    });
    let hidden = left.is_some() || right.as_ref().is_some_and(|s| s.hidden);
    let blood = left.is_some() || right.is_some();
    if let Some(x) = left {
        (new.x, new.fill) = (x, b.x + b.fill - x);
    } else if let Some(s) = right {
        new.fill += s.more;
    }
    new.sure &= !blood;
    if let Some(s) = new.skill.as_mut().filter(|s| s.fill >= 2 * b.thick) {
        let below = Strip::new(image, b.y + b.thick, b.thick);
        let more = below.and_then(|below| {
            let own = colors(&below, b.x, s.fill, b.thick);
            let end = b.x + s.fill;
            let more = seen(&below, &own, (end, 1), new.total - s.fill, b.thick)?;
            (!more.over || !taken(b, bars, end, end + more.more)).then_some(more.more)
        });
        s.fill += more.unwrap_or(0);
    }
    // 血和技能条在同一处结束，又差不多到头了，那里就是整条的头
    let both = new.skill.is_some_and(|s| (s.fill - new.fill).abs() <= 1);
    if blood && both && (new.total - new.fill).abs() <= SLACK + 1 {
        new.total = new.fill;
    }
    new.fill = new.fill.min(new.total);
    // 干员的整条多长有别的条作证，又正好在那里结束，就是看清了
    let agree = |o: &&HpBar| o.kind == Kind::Operator && (o.total - new.total).abs() <= SLACK;
    let whole = b.kind == Kind::Operator && (new.total - new.fill).abs() <= 1;
    // 技能条没到头，可能也被盖着
    let skill = new.skill.is_none_or(|s| s.fill >= new.total - SLACK);
    if blood && whole && skill && bars.iter().filter(agree).count() >= 3 {
        new.sure = true;
    }
    (new != *b).then_some((new, blood, hidden))
}

/// 同一行上 `from..to` 里还有别的条，分不清是谁的。
fn taken(b: &HpBar, bars: &[HpBar], from: i32, to: i32) -> bool {
    bars.iter().any(|o| {
        let rows = if o.skill.is_some() { 2 } else { 1 };
        let level = (0..rows).any(|n| (o.y + n * o.thick - b.y).abs() < b.thick);
        let itself = (o.x - b.x).abs() <= b.thick;
        !itself && level && o.x < to && from < o.x + o.total
    })
}

/// 条是什么颜色：断开的地方前面那一截，和整条的。一头叠着半透明的字时两个不一样。
fn colors(strip: &Strip, x: i32, fill: i32, thick: i32) -> Vec<Color> {
    let near = strip.middle(x + (fill - 3 * thick).max(1)..x + fill - 1);
    let all = strip.middle(x + 1..x + fill - 1);
    near.into_iter().chain(all).collect()
}

/// 左头被盖住、从图标右边才认出来的，往左找真的左头。
fn head(strip: &Strip, b: &HpBar) -> Option<i32> {
    let own = strip.middle(b.x + 1..b.x + b.fill.min(3 * b.thick) - 1)?;
    let found = seen(strip, &[own], (b.x - 1, -1), b.total - b.fill, b.thick)?;
    let from = (b.x - found.more).max(b.x + b.fill - b.total);
    let near = |x: &i32| strip.at(*x).is_some_and(|c| apart(c, own) <= ALIKE);
    // 比整条还长，不是这条的
    if found.over || near(&(from - 2)) {
        return None;
    }
    // 头上几列混着影子
    let x = (from..from + b.thick).find(near)?;
    // 条的真差 7 以内，旁边的地面、草差 12 以上
    let off: Vec<f64> = (x..)
        .map_while(|x| strip.at(x).map(|c| apart(c, own)))
        .take_while(|d| *d <= ALIKE)
        .collect();
    let same = off.iter().sum::<f64>() <= 9.0 * off.len() as f64;
    (same && off.len() as i32 > b.thick / 2).then_some(x)
}

/// 断开的地方后面又露出来的。
struct Seen {
    /// 一共还有几列
    more: i32,
    /// 过了整条的头还是一样的颜色
    over: bool,
    /// 中间真盖着东西；没有就只是原来量短了
    hidden: bool,
}

/// 从 `from` 往右（`step` 是 -1 就往左）看，颜色断了以后，`room` 列以内又露出一样的颜色，
/// 中间是被图标、数字盖着的。
///
/// 盖着的一段亮、又不宽，直接接；宽的、不够亮的，露出来的要正好在整条的头结束，
/// 或者后面接着空槽，才接。
fn seen(
    strip: &Strip,
    own: &[Color],
    (from, step): (i32, i32),
    room: i32,
    thick: i32,
) -> Option<Seen> {
    let light = own.iter().copied().map(brightest).fold(f64::NAN, f64::max);
    let limit = (0.15 * light).max(ALIKE);
    let alike = |c: Color| own.iter().any(|o| apart(c, *o) <= limit);
    let at = |d: i32| strip.at(from + d * step);
    // 两种证据分开算：各自最远接到哪，那之后断了几列、里面有几列是亮的
    let (mut clear, mut dark, mut glaring) = (None, 0, 0);
    let (mut last, mut gap, mut bright) = (None, 0, 0);
    let (mut run, mut hidden) = (0, false);
    for d in 0..=room + SLACK + 1 {
        let Some(c) = at(d) else { break };
        if !alike(c) {
            (run, dark, gap) = (0, dark + 1, gap + 1);
            glaring += i32::from(brightest(c) > 0.85 * light);
            bright += i32::from(brightest(c) > 0.7 * light);
            continue;
        }
        run += 1;
        if run <= thick / 2 {
            continue;
        }
        // 盖着的图标、数字是亮的，暗的是空槽，后面的颜色是别的条；只断两三列的是图标边上糊了
        if last.is_some() && gap <= 3 || f64::from(bright) >= BRIGHT * f64::from(gap) {
            (last, gap, bright) = (Some(d + 1), 0, 0);
        }
        let plain = clear.is_some() && dark <= 3
            || dark > 0 && dark <= 6 * thick && (3 * glaring >= dark || run >= 2 * thick);
        // 过了头还有，露在头以内的又只有一点点，是隔壁那条的
        if plain && (d < room || run - (d + 1 - room) >= 2 * thick) {
            hidden |= dark > 3;
            (clear, dark, glaring) = (Some((d + 1).min(room)), 0, 0);
        }
    }
    // 没到整条的头就断了，后面得是暗下来的空槽，不然还是被盖着；过了头还是一样的颜色，是别的条、背景
    let ends = |n: &i32| {
        let after: Vec<f64> = (n + 2..n + 2 + thick)
            .filter_map(at)
            .map(brightest)
            .collect();
        let slot = after.iter().sum::<f64>() < 0.78 * light * after.len() as f64;
        (room - SLACK..=room + SLACK).contains(n) || *n < room && slot
    };
    // 往左看的，左头外面暗不暗说明不了什么
    // 最后那段颜色从条里面一直伸到条外面
    let over = run > SLACK + 1;
    let more = last.filter(|n| step > 0 && ends(n)).or(clear)?;
    (more > 2).then_some(Seen {
        more,
        over,
        hidden: hidden || clear != Some(more),
    })
}

/// 敌人的左头压在前面那条的半透明空槽底下：顺着压暗了的那截找回真的左头。接回来的也算没把握。
///
/// 拿 635 张录像画面试过（2026-12-27）：真的左头又被前面那条的血挡住的，和颜色接近的地面、门边，
/// 都不接。
pub(super) fn mend_shaded(image: &Image, bars: &mut [HpBar]) {
    for b in bars.iter_mut().filter(|b| b.kind == Kind::Enemy) {
        if let Some(x) = shaded_head(image, b) {
            (b.x, b.fill) = (x, (b.x + b.fill - x).min(b.total));
            b.sure = false;
        }
    }
}

fn shaded_head(image: &Image, b: &HpBar) -> Option<i32> {
    let (w, h) = (image.width as i32, image.height as i32);
    let (top, end) = (b.y + 1, b.y + b.thick - 1);
    if b.thick < 5 || b.fill < b.thick || b.y < 4 || end + 4 >= h || b.x + b.fill > w {
        return None;
    }
    let strip = Strip::new(image, b.y, b.thick)?;
    let own = strip.middle(b.x + 1..b.x + b.fill - 1)?;
    // 只是压暗了，三种颜色的比例不变
    let light = |c: Color| {
        let same = |k: usize| (c[k] / c[2].max(1.0) - own[k] / own[2].max(1.0)).abs() < 0.12;
        (same(0) && same(1)).then(|| c[2] / own[2].max(1.0))
    };
    let pixel = |x: i32, y: i32| light(image.bgr(x as usize, y as usize).map(f64::from));
    let dim = |x: &i32| {
        let rows = (top..end).filter(|y| pixel(*x, *y).is_some_and(|v| v > 0.3 && v < 0.9));
        5 * rows.count() as i32 >= 4 * (end - top)
    };
    let first = (b.x + b.fill - b.total - SLACK).max(5);
    let more = (first..b.x - 1).rev().take_while(dim).count() as i32;
    let x = b.x - 1 - more;
    if more < 4 || x <= first || b.x + b.fill - x > b.total + 2 {
        return None;
    }
    // 整截压得一样暗
    let mut shade: Vec<f64> = (x..b.x - 1)
        .filter_map(|x| strip.at(x).map(|c| c[2] / own[2].max(1.0)))
        .collect();
    shade.sort_by(f64::total_cmp);
    let flat = shade[(shade.len() - 1) * 9 / 10] - shade[(shade.len() - 1) / 10] < 0.12;
    // 头要断得干脆，外面不再是橙色；挨着亮的，是前面那条的血，真的头还在它底下
    let outside = strip.middle(x - 3..x - 1)?;
    let sharp = light(outside).is_none() && apart(outside, strip.at(x + 1)?) > 12.0;
    let blood = (b.y - 3..b.y + b.thick + 3)
        .any(|y| (x - 5..=x).any(|x| pixel(x, y).is_some_and(|v| v >= 0.9)));
    (flat && sharp && !blood).then_some(x)
}

/// 没接上，可是整条的头以内又有一段一样的颜色：读到的可能只是前半截。
pub(super) fn shows_again(strip: &Strip, own: Color, b: &HpBar) -> bool {
    let limit = (0.15 * brightest(own)).max(ALIKE);
    let mut run = 0;
    (b.x + b.fill + 3..b.x + b.total).any(|x| {
        let alike = strip.at(x).is_some_and(|c| apart(c, own) <= limit);
        run = if alike { run + 1 } else { 0 };
        run > b.thick / 2
    })
}

/// 接起来以后，原来把后半截当成单独一条的去掉；连着隔壁那条一起认的，只留隔壁的。
fn take_pieces(image: &Image, bars: &mut Vec<HpBar>, at: usize) {
    let whole = bars[at];
    let end = whole.x + whole.total;
    let strip = Strip::new(image, whole.y, whole.thick);
    bars.retain_mut(|o| {
        let level = (o.y - whole.y).abs() <= whole.thick / 2;
        let inside = o.x > whole.x + whole.thick && o.x < end - SLACK;
        if o.kind != whole.kind || !level || !inside {
            return true;
        }
        if o.x + o.fill <= end + SLACK + 1 {
            return false;
        }
        let Some((strip, own)) = strip.as_ref().and_then(|s| {
            let own = s.middle(end + 2 * whole.thick..end + 5 * whole.thick)?;
            Some((s, own))
        }) else {
            return true;
        };
        let limit = (0.15 * brightest(own)).max(16.0);
        let alike = |x: i32| strip.at(x).is_some_and(|c| apart(c, own) <= limit);
        let gap = (end - SLACK..end + 2 * whole.thick).find(|x| !alike(*x));
        let next = gap.and_then(|g| (g..end + 2 * whole.thick).find(|x| alike(*x) && alike(x + 1)));
        if let Some(x) = next {
            let moved = x - o.x;
            (o.x, o.fill) = (x, (o.fill - moved).max(1));
            o.total = whole.total.max(o.fill);
            if let Some(s) = &mut o.skill {
                s.fill = (s.fill - moved).max(0);
            }
        }
        true
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    const ORANGE: [u8; 3] = [53, 89, 207];

    fn bar(x: i32, y: i32, fill: i32, kind: Kind) -> HpBar {
        HpBar {
            x,
            y,
            thick: 8,
            fill,
            total: 114,
            sure: true,
            kind,
            skill: None,
            shield: 0,
        }
    }

    /// 灰地面上画几条橙的：左头、上边、长。
    fn settled(paint: &[(usize, usize, usize)], mut bars: Vec<HpBar>) -> Vec<HpBar> {
        let (w, h) = (300, 60);
        let mut data = [120u8; 3].repeat(w * h);
        for (x, y, fill) in paint {
            for row in *y..y + 8 {
                let at = 3 * (row * w + x);
                data[at..at + 3 * fill].copy_from_slice(&ORANGE.repeat(*fill));
            }
        }
        join(&Image::new(&data, w, h, 3), &mut bars);
        bars
    }

    #[test]
    fn a_skill_bar_with_its_head_behind_an_icon_starts_at_the_head() {
        // 2026-12-27 用户截图：图标盖住中间，从图标右边算起，满的读成 36%
        let after = |from: usize, kind| {
            let bars = settled(
                &[(from, 20, 100 - from), (130, 20, 44)],
                vec![bar(130, 20, 44, kind)],
            );
            (bars[0].x, bars[0].fill, bars[0].sure)
        };
        let skill = Kind::Skill { active: false };
        assert_eq!(after(60, skill), (60, 114, false));
        // 左边那截比整条还长，就不是这条的
        assert_eq!(after(20, skill), (130, 44, true));
        // 旁边的地面只是颜色接近
        let mut data = [120u8; 3].repeat(300 * 60);
        for (x, color) in (60..100)
            .map(|x| (x, [66, 89, 207]))
            .chain((130..174).map(|x| (x, ORANGE)))
        {
            for y in 20..28 {
                data[3 * (y * 300 + x)..][..3].copy_from_slice(&color);
            }
        }
        let mut bars = vec![bar(130, 20, 44, skill)];
        join(&Image::new(&data, 300, 60, 3), &mut bars);
        assert_eq!((bars[0].x, bars[0].fill), (130, 44));
        // 敌人的不管
        assert_eq!(after(60, Kind::Enemy), (130, 44, true));
    }

    #[test]
    fn a_head_under_another_slot_is_found_again() {
        // 2026-12-27 录像：左头被前面那条的空槽盖着，从亮的地方算起，30% 读成 11%
        let dim = ORANGE.map(|v| (f64::from(v) * 0.6) as u8);
        let after = |paint: &[(usize, usize, [u8; 3])]| {
            let mut data = [120u8; 3].repeat(300 * 60);
            for (x, w, color) in paint {
                for y in 20..28 {
                    data[3 * (y * 300 + x)..][..3 * w].copy_from_slice(&color.repeat(*w));
                }
            }
            let mut bars = vec![bar(130, 20, 40, Kind::Enemy)];
            mend_shaded(&Image::new(&data, 300, 60, 3), &mut bars);
            (bars[0].x, bars[0].fill, bars[0].sure)
        };
        let red = (130, 40, ORANGE);
        assert_eq!(after(&[red]), (130, 40, true));
        assert_eq!(after(&[(110, 20, dim), red]), (110, 60, false));
        // 再往左是前面那条的血，真的头在它底下，不猜
        let front = (60, 50, ORANGE);
        assert_eq!(after(&[front, (110, 20, dim), red]), (130, 40, true));
        // 比整条还长的不是条
        assert_eq!(after(&[(40, 90, dim), red]), (130, 40, true));
    }

    #[test]
    fn a_bit_of_the_bar_next_door_is_not_the_rest_of_this_one() {
        // 隔壁那条从整条的头前面一点点开始：露在头以内的太短，不接（2026-12-27 录像）
        let next = |from: usize| {
            settled(
                &[(20, 20, 60), (from, 20, 100)],
                vec![bar(20, 20, 60, Kind::Enemy)],
            )[0]
            .fill
        };
        assert_eq!(next(126), 60);
        // 盖住的后面真的接着这条
        assert_eq!(
            settled(
                &[(20, 20, 60), (100, 20, 34)],
                vec![bar(20, 20, 60, Kind::Enemy)]
            )[0]
            .fill,
            114
        );
    }

    #[test]
    fn the_tail_of_an_operator_is_not_joined_to_the_next_one() {
        // 左头被图标盖住，只露出右边一截，隔着一道缝就是隔壁那名（2026-12-27 录像，接成了满的）
        let both = vec![
            bar(20, 20, 43, Kind::Operator),
            bar(67, 20, 114, Kind::Operator),
        ];
        let bars = settled(&[(20, 20, 43), (67, 20, 114)], both);
        assert_eq!((bars.len(), bars[0].fill), (2, 43));
    }

    #[test]
    fn a_joined_bar_is_reported_as_a_guess() {
        let mut data = [120u8; 3].repeat(300 * 60);
        for x in (20..80).chain(100..134) {
            for y in 20..28 {
                data[3 * (y * 300 + x)..][..3].copy_from_slice(&ORANGE);
            }
        }
        let mut bars = vec![bar(20, 20, 60, Kind::Enemy)];
        let guessed = join(&Image::new(&data, 300, 60, 3), &mut bars);
        assert_eq!((bars[0].fill, bars[0].sure), (114, false));
        assert_eq!(guessed, [(20, 20)]);
    }
}
