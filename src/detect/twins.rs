//! 收尾，专管一条写成两条、两条写成一样的：
//! 同一条写了两遍的去掉一条；上下错开叠着却写得一模一样的，各看自己露出来的几行重新量。

use super::verify::{apart, Color, Strip};
use super::{HpBar, Image, Kind};

/// 和条的颜色差这么多以内算同一种
const ALIKE: f64 = 16.0;

pub(super) fn settle(image: &Image, bars: &mut Vec<HpBar>) {
    part_staggered(image, bars);
    drop_copies(bars);
}

/// 这条占的几行：血自己的，和干员下面的技能条。
fn rows(b: &HpBar) -> [Option<(Kind, i32)>; 2] {
    let below = b
        .skill
        .map(|s| (Kind::Skill { active: s.active }, b.y + b.thick));
    [Some((b.kind, b.y)), below]
}

fn is_skill(kind: Kind) -> bool {
    matches!(kind, Kind::Skill { .. })
}

/// 是不是同一条写了两遍。敌人会上下错开叠着，差半条粗以内才算。
fn is_copy(a: &HpBar, b: &HpBar) -> bool {
    let thick = a.thick.max(b.thick);
    let near = (a.x - b.x).abs() <= thick;
    let same = |(p, q): ((Kind, i32), (Kind, i32))| {
        let kind = p.0 == q.0 || is_skill(p.0) && is_skill(q.0);
        let most = if p.0 == Kind::Enemy {
            thick / 2
        } else {
            2 * thick / 3
        };
        kind && (p.1 - q.1).abs() <= most
    };
    let of = |p: &(Kind, i32)| rows(b).into_iter().flatten().any(|q| same((*p, q)));
    near && rows(a).iter().flatten().any(of)
}

fn drop_copies(bars: &mut Vec<HpBar>) {
    let mut thick: Vec<i32> = bars.iter().map(|b| b.thick).collect();
    thick.sort_unstable();
    let Some(usual) = thick.get(thick.len() / 2).copied() else {
        return;
    };
    // 连着技能条的、有把握的、粗细和别的一样的、长的，先留
    let worth = |b: &HpBar| {
        let odd = (b.thick - usual).abs();
        (b.skill.is_some(), b.sure, -odd, b.fill)
    };
    let mut i = 0;
    while i < bars.len() {
        let twin = (i + 1..bars.len()).find(|j| is_copy(&bars[i], &bars[*j]));
        let Some(j) = twin else {
            i += 1;
            continue;
        };
        let (keep, drop) = if worth(&bars[i]) >= worth(&bars[j]) {
            (i, j)
        } else {
            (j, i)
        };
        let (a, b) = (bars[keep], bars[drop]);
        let ends = (a.x + a.fill - b.x - b.fill).abs();
        // 两遍量得不一样，又都是单独的，不知道信哪个
        bars[keep].sure &= a.skill.is_some() || ends <= a.thick;
        bars.remove(drop);
        i = 0;
    }
}

/// 两条敌人上下错开几行叠着，量出来却一模一样：上面那条看最上面几行，下面那条看最下面几行。
fn part_staggered(image: &Image, bars: &mut [HpBar]) {
    for i in 0..bars.len() {
        for j in 0..bars.len() {
            let (up, low) = (bars[i], bars[j]);
            let down = low.y - up.y;
            let enemies = up.kind == Kind::Enemy && low.kind == Kind::Enemy;
            let alike = (up.x - low.x).abs() <= 2 && (up.fill - low.fill).abs() <= 2;
            if !enemies || !alike || !(3..=up.thick).contains(&down) {
                continue;
            }
            // 两条颜色一样，下面那条看得最全
            let own = Strip::new(image, low.y, low.thick)
                .and_then(|s| s.middle(low.x + 1..low.x + low.fill - 1));
            let Some(own) = own else { continue };
            let bottom = low.y + low.thick;
            for (k, y, h) in [(i, up.y, down), (j, bottom - down, down)] {
                if let Some((x, end)) = run(image, &bars[k], own, y, h) {
                    (bars[k].x, bars[k].fill) = (x, (end - x).min(bars[k].total));
                }
                bars[k].sure = false;
            }
        }
    }
}

/// 只看从 `y` 起的 `h` 行，颜色是 `own` 的最长一段从哪到哪。
fn run(image: &Image, b: &HpBar, own: Color, y: i32, h: i32) -> Option<(i32, i32)> {
    let strip = Strip::new(image, y, h)?;
    let mut best = (0, 0);
    let mut start = None;
    for x in b.x - b.total..=b.x + b.fill + b.total {
        if strip.at(x).is_some_and(|c| apart(c, own) <= ALIKE) {
            let from = *start.get_or_insert(x);
            if x + 1 - from > best.1 - best.0 {
                best = (from, x + 1);
            }
        } else {
            start = None;
        }
    }
    let long = best.1 - best.0;
    (long >= 2 * b.thick && long <= b.total + 2).then_some(best)
}

#[cfg(test)]
mod tests {
    use super::super::Skill;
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
        settle(&Image::new(&data, w, h, 3), &mut bars);
        bars
    }

    #[test]
    fn staggered_bars_written_alike_are_measured_by_their_own_rows() {
        let wrong = vec![bar(80, 20, 100, Kind::Enemy), bar(80, 26, 100, Kind::Enemy)];
        let bars = settled(&[(60, 20, 76), (80, 26, 100)], wrong);
        let ends: Vec<_> = bars.iter().map(|b| (b.x, b.y, b.fill, b.sure)).collect();
        assert_eq!(ends, [(60, 20, 76, false), (80, 26, 100, false)]);
    }

    #[test]
    fn a_skill_bar_that_is_already_under_an_operator_is_dropped() {
        let skill = Kind::Skill { active: false };
        let mut operator = bar(80, 20, 114, Kind::Operator);
        operator.skill = Some(Skill {
            fill: 100,
            active: false,
        });
        let far = bar(80, 45, 100, skill);
        let bars = settled(&[], vec![bar(74, 28, 100, skill), operator, far]);
        assert_eq!(bars.len(), 2);
        assert!(bars[0].skill.is_some() && bars[1].y == 45);
    }
}
