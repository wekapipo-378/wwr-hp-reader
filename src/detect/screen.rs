//! 铺满屏幕的画面，整条多长只看界面缩放，不用一条条估。
//!
//! 2026-12-27 从录像里量的 366 张：干员的整条在 1920 宽的画面里是 125，缩放 90% 是 112.5，
//! 别的分辨率跟着宽度走；敌人的是它的 1/1.195。看得见空槽尽头的都对得上，
//! 估得不一样的都是右头外面的背景太暗、太亮，看错了。

use super::shield::shield;
use super::verify::{apart, brightest, Strip};
use super::{HpBar, Image, Kind, OPERATOR_LONGER};

const AT_1920: f64 = 125.0;
/// 录像里只有这两种
const SCALES: [f64; 2] = [0.9, 1.0];
/// 空槽到头的地方，外面平均要亮这么多（对数）；真的 0.43 以上，别的长度多半在 0.2 以下
const SLOT_ENDS: f64 = 0.4;

fn is_operator(b: &HpBar) -> bool {
    matches!(b.kind, Kind::Operator | Kind::Skill { .. })
}

/// 画面这么宽时，干员的整条可能有多长。
pub fn screen_lengths(width: usize) -> [f64; 2] {
    SCALES.map(|s| AT_1920 * width as f64 / 1920.0 * s)
}

/// 游戏画面有多宽。放录像时左右常常各留一条一样宽的纯色边，那就只算中间的
/// （2026-12-28 录像：2304 宽的画面，左右各 76 列边，整条是 126，不是 135）。
pub fn playing_width(image: &Image) -> usize {
    let w = image.width;
    if w < 900 || image.height < 500 {
        return w;
    }
    // 最外面一圈可能是窗口的边框，从里面一点看起
    let first = w / 100;
    let rows = || (0..image.height).step_by(8);
    let color = |x: usize| {
        let mut all = [vec![], vec![], vec![]];
        for y in rows() {
            let c = image.bgr(x, y);
            (0..3).for_each(|i| all[i].push(c[i]));
        }
        all.map(|mut v| {
            v.sort_unstable();
            v[v.len() / 2]
        })
    };
    let edge = color(first);
    // 边上可以有鼠标、几个字
    let plain = |x: usize| {
        let odd = |y: &usize| (0..3).any(|i| image.bgr(x, *y)[i].abs_diff(edge[i]) > 6);
        10 * rows().filter(odd).count() <= rows().count()
    };
    if !plain(first) || !plain(w - 1 - first) {
        return w;
    }
    let left = (first..w / 4).take_while(|x| plain(*x)).count() + first;
    let right = (first..w / 4).take_while(|x| plain(w - 1 - x)).count() + first;
    let even = left.abs_diff(right) <= 3 && left > w / 50 && left < w / 4;
    if even {
        w - left - right
    } else {
        w
    }
}

/// 这张画面里，干员的整条可能有多长。
pub(super) fn lengths_in(image: &Image) -> [f64; 2] {
    screen_lengths(playing_width(image))
}

/// 敌人的血后面紧接着一小截白的：刚掉的血，后面还有空槽，量成满的不能信。
fn hurt(image: &Image, b: &HpBar) -> bool {
    let full = b.kind == Kind::Enemy && b.fill >= b.total - 1;
    let Some(strip) = Strip::new(image, b.y, b.thick).filter(|_| full) else {
        return false;
    };
    let end = b.x + b.fill;
    let Some(body) = strip.middle(b.x + 2..end - 2).map(brightest) else {
        return false;
    };
    let pale = |x: &i32| {
        strip.at(*x).is_some_and(|c| {
            let least = c[0].min(c[1]).min(c[2]);
            least >= 0.8 * brightest(c) && brightest(c) >= 0.75 * body
        })
    };
    let Some(from) = (end - 1..end + 3).find(pale) else {
        return false;
    };
    let stop = from + (from..from + 40).take_while(pale).count() as i32;
    let after = strip.at(stop + 2).map(brightest);
    stop - from >= 2 && stop - from < 40 && after.is_some_and(|v| v < 0.7 * body)
}

/// 视频糊的，满血的敌人条两头各少量一列：两条以上都一样长、比标准的只短两列，就是满的。
fn full_enemies(bars: &mut [HpBar], known: &[f64; 2]) -> Option<f64> {
    let enemy = |b: &&HpBar| b.kind == Kind::Enemy && b.sure;
    let first = bars.iter().find(enemy)?.total;
    let all = bars.iter().filter(enemy);
    let alike = |b: &HpBar| b.fill >= b.total && (b.total - first).abs() <= 1;
    if all.clone().count() < 2 || !all.clone().all(alike) {
        return None;
    }
    let of = |whole: &f64| (whole / OPERATOR_LONGER).round() as i32;
    let whole = *known.iter().find(|w| of(w) - first == 2)?;
    for b in bars.iter_mut().filter(|b| b.kind == Kind::Enemy) {
        if alike(b) {
            b.x -= (of(&whole) - b.fill) / 2;
            (b.fill, b.total) = (of(&whole), of(&whole));
        }
    }
    Some(whole)
}

/// 有条能作证是哪种缩放，就把估得不一样的改过来；窗口里的、截了一块的作不了证，不动。
pub(super) fn settle(image: &Image, bars: &mut [HpBar]) {
    // 短的看不出什么
    let useful = |b: &&HpBar| b.fill >= 2 * b.thick && b.kind != Kind::Boss;
    let known = lengths_in(image);
    let votes = known.map(|whole| {
        bars.iter()
            .filter(useful)
            .filter(|b| agrees(image, b, whole))
            .count()
    });
    let ends = known.map(|whole| slot_ends(image, bars, whole.round() as i32));
    // 比小的还长的条不会是小的
    // 血正好到头的比技能条的可信：绿条、橙条的右头容易连着背景量长
    let by_blood = known.map(|whole| {
        let ends = |b: &&HpBar| near(f64::from(b.fill + shield(image, b)), whole);
        // 看清了、技能条又比它长的，血是真的没满
        let longer = |b: &HpBar| b.skill.is_some_and(|s| f64::from(s.fill) > 1.05 * whole);
        let real = |b: &&HpBar| b.kind == Kind::Operator && !(b.sure && longer(b));
        let ours = bars.iter().filter(real);
        ours.filter(useful).filter(ends).count()
    });
    let at = usize::from(votes[1] + by_blood[1] >= votes[0] + by_blood[0]);
    // 打平的，有两条以上干员的血正好到头就算赢：没满的敌人整条多长是推的（2026-12-28 录像）
    let most = rivals(image, bars, known[at]);
    let wins = votes[at] > most || votes[at] == most && by_blood[at] >= 2;
    let by_votes = wins.then_some(known[at]);
    let at = usize::from(ends[1] > ends[0]);
    let by_slots = (ends[at] >= SLOT_ENDS && ends[at] > ends[1 - at] + 0.2).then_some(known[at]);
    let by_small = small_slot_ends(image, bars, known);
    let whole = by_small.or(by_votes).or(by_slots);
    let Some(whole) = whole.or_else(|| full_enemies(bars, &known)) else {
        for b in bars.iter_mut() {
            b.sure &= !hurt(image, b);
        }
        doubt(image, bars, known);
        odd_lengths(image, bars, &known);
        return;
    };
    for b in bars.iter_mut().filter(|b| b.kind != Kind::Boss) {
        let whole = match b.kind {
            // 敌人一律按普通长度（2026-12-27 用户定的：只认标准长度）
            Kind::Enemy => whole / OPERATOR_LONGER,
            _ => whole,
        };
        let total = f64::from(b.total);
        let fits = f64::from(b.fill + shield(image, b)) <= whole + 2.0;
        if fits
            && total > 0.75 * whole
            && total < 1.6 * whole
            && (total - whole).abs() > (0.011 * whole).max(1.0)
        {
            b.total = (whole.round() as i32).max(b.fill);
            // 只剩一点血的，空槽又看错那么多，说不定不是血条
            b.sure &= b.kind != Kind::Enemy
                || b.fill >= 2 * b.thick
                || (total - whole).abs() <= 0.05 * whole;
        }
        if b.kind == Kind::Operator {
            mend_left(image, b);
        }
    }
    odd_lengths(image, bars, &[whole]);
}

/// 整条多长和哪种规格都对不上、画面里也没有别的条和它一样长：标成没把握。
///
/// 对不上的多半是地图上的红边、界面上的橙色图标，
/// 或者右头看错了（2026-12-27 录像里标着有把握的 14 条）。截下来的一小块不知道原来多宽，不管。
fn odd_lengths(image: &Image, bars: &mut [HpBar], known: &[f64]) {
    let (w, h) = (image.width as f64, image.height as f64);
    let shaped = [16.0 / 9.0, 16.0 / 10.0].map(|r| (w / h - r).abs() < 0.02);
    if image.width < 900 || !shaped.contains(&true) {
        return;
    }
    // 都换成干员的长度来比
    let as_ours = |b: &HpBar| {
        let longer = if b.kind == Kind::Enemy {
            OPERATOR_LONGER
        } else {
            1.0
        };
        f64::from(b.total) * longer
    };
    let plain = |b: &HpBar| b.kind != Kind::Boss;
    let clear = |b: &&HpBar| plain(b) && b.sure && b.fill >= 2 * b.thick;
    let lengths: Vec<f64> = bars.iter().filter(clear).map(as_ours).collect();
    for b in bars.iter_mut().filter(|b| plain(b)) {
        let own = as_ours(b);
        let slack = if b.kind == Kind::Enemy { 0.025 } else { 0.018 };
        let like = |v: f64| (own - v).abs() <= (slack * v).max(2.0);
        let standard = known.iter().any(|w| like(*w));
        let alike = lengths.iter().filter(|l| (*l - own).abs() <= 0.015 * own);
        b.sure &= standard || alike.count() >= 3;
        // 只剩几列颜色的，看得见后面的空槽才算看清
        if b.kind == Kind::Enemy && b.fill < b.thick {
            b.sure &= super::missed::has_slot(image, (b.x, b.y, b.thick), b.fill, b.total);
        }
    }
}

/// 快满的干员条，左头糊了两三列没算进去：颜色还一样的补回来
/// （2026-12-27 录像：1080p 满血的 113 量成 110）。
fn mend_left(image: &Image, b: &mut HpBar) {
    let short = b.total - b.fill;
    if !(1..=4).contains(&short) {
        return;
    }
    let Some(strip) = Strip::new(image, b.y, b.thick) else {
        return;
    };
    let Some(body) = strip.middle(b.x + 2..b.x + 3 * b.thick) else {
        return;
    };
    let alike = |d: &i32| {
        let color = Some(b.x - d).filter(|x| *x >= 0).and_then(|x| strip.at(x));
        color.is_some_and(|c| apart(c, body) <= 0.13 * brightest(body))
    };
    let mut more = (1..=short).take_while(alike).count() as i32;
    if more == 0 && skill_starts(image, b, short) {
        more = short;
    }
    b.x -= more;
    b.fill += more;
    if let Some(s) = &mut b.skill {
        s.fill += more;
    }
}

/// 血的头几列染了别的颜色，下面技能条的头却看得清，正好在 `short` 列以外（2026-12-28 录像）。
fn skill_starts(image: &Image, b: &HpBar, short: i32) -> bool {
    let Some(skill) = b.skill.filter(|s| short >= 2 && s.fill >= 2 * b.thick) else {
        return false;
    };
    let Some(strip) = Strip::new(image, b.y + b.thick, b.thick) else {
        return false;
    };
    let Some(body) = strip.middle(b.x + 2..b.x + skill.fill.min(3 * b.thick)) else {
        return false;
    };
    let off = |x: i32| {
        strip
            .at(x)
            .map(|c| apart(c, body) / brightest(body).max(1.0))
    };
    let ours = (1..=short).all(|d| off(b.x - d).is_some_and(|v| v <= 0.13));
    // 头糊一两列
    ours && (2..=3).any(|d| off(b.x - short - d).is_some_and(|v| v >= 0.3))
}

fn near(v: f64, whole: f64) -> bool {
    (v - whole).abs() <= (0.014 * whole).max(1.0)
}

/// 颜色、护盾或技能条正好到 `whole` 为止，或者敌人的空槽到那里。
fn agrees(image: &Image, b: &HpBar, whole: f64) -> bool {
    let blood = f64::from(b.fill + shield(image, b));
    if b.kind == Kind::Enemy {
        if hurt(image, b) {
            return false;
        }
        let lengths = [blood, f64::from(b.total)].map(|l| near(l * OPERATOR_LONGER, whole));
        return b.sure && lengths.contains(&true);
    }
    // 技能条右头容易糊长一两列
    let skill = b.skill.map_or(0.0, |s| f64::from(s.fill));
    near(blood, whole) || (skill - whole).abs() <= (0.018 * whole).max(1.0)
}

/// 有几条看清了、一样长、又不是 `whole` 的：多了就不是铺满屏幕的。
fn rivals(image: &Image, bars: &[HpBar], whole: f64) -> usize {
    let long = |b: &&HpBar| b.sure && b.fill >= 2 * b.thick && !hurt(image, b);
    // 整条多长，和是不是满的
    let clear: Vec<(f64, bool)> = bars
        .iter()
        .filter(long)
        .filter_map(|b| {
            let blood = f64::from(b.fill + shield(image, b));
            let full = near(blood, f64::from(b.total));
            match b.kind {
                Kind::Enemy => Some((f64::from(b.total) * OPERATOR_LONGER, full)),
                // 没满的干员，整条是推的，不算
                Kind::Operator if full => Some((blood, true)),
                _ => None,
            }
        })
        .collect();
    let others = clear.iter().filter(|t| (t.0 - whole).abs() > 0.03 * whole);
    let same = |t: &(f64, bool)| {
        let alike = clear.iter().filter(|o| (o.0 - t.0).abs() <= 0.015 * t.0);
        // 只有一条敌人，还没满：空槽的头常看错，不算数
        Some(alike.count()).filter(|n| *n > 1 || t.1)
    };
    others.filter_map(same).max().unwrap_or(0)
}

/// 所有干员的空槽合起来看：是不是都在 `whole` 那里到头，外面一下子亮了。
fn slot_ends(image: &Image, bars: &[HpBar], whole: i32) -> f64 {
    let mut steps = vec![];
    for b in bars.iter().filter(|b| is_operator(b) && b.thick >= 5) {
        let below = b.skill.map(|s| (b.y + b.thick, s.fill));
        for (y, fill) in [Some((b.y, b.fill)), below].into_iter().flatten() {
            let Some(strip) = Strip::new(image, y, b.thick).filter(|_| fill + 5 < whole) else {
                continue;
            };
            let bright = |from: i32| {
                let of = |d: i32| strip.at(b.x + whole + from + d).map(brightest);
                (0..3).map(of).sum::<Option<f64>>().map(|v| v / 3.0 + 10.0)
            };
            // 头糊一两列，差一列也算
            let step = |shift: i32| Some((bright(shift + 1)? / bright(shift - 3)?).ln());
            steps.push([-1, 0, 1].map(|d| step(d).unwrap_or(0.0).clamp(-0.6, 0.6)));
        }
    }
    if steps.len() < 3 {
        return 0.0;
    }
    let mean = |d: usize| steps.iter().map(|s| s[d]).sum::<f64>() / (steps.len() as f64).sqrt();
    (0..3).map(mean).fold(0.0, f64::max)
}

/// 低清画面条少、又糊，靠长度投票不准：所有没满的条（敌人也算）一起看空槽在哪里到头。
/// 只管宽 1280 以内的；两种差不多像就不选。
fn small_slot_ends(image: &Image, bars: &[HpBar], known: [f64; 2]) -> Option<f64> {
    if image.width > 1280 {
        return None;
    }
    let score = |whole: f64| {
        let (mut steps, mut full) = (vec![], 0);
        for b in bars.iter().filter(|b| b.kind != Kind::Boss) {
            let long = if b.kind == Kind::Enemy {
                OPERATOR_LONGER
            } else {
                1.0
            };
            let to_end = |v: i32| (f64::from(v) - whole / long).abs() <= 1.0;
            let skill = b.skill.map_or(0, |s| s.fill);
            full += u32::from(to_end(b.fill + shield(image, b)) || to_end(skill));
            let end = (whole / long).round() as i32;
            let below = b.skill.map(|s| (b.y + b.thick, s.fill));
            for (y, fill) in [Some((b.y, b.fill)), below].into_iter().flatten() {
                let Some(strip) = Strip::new(image, y, b.thick).filter(|_| fill + 6 < end) else {
                    continue;
                };
                let bright = |from: i32| {
                    let of = |d: i32| strip.at(b.x + end + from + d).map(brightest);
                    Some((of(0)? + of(1)?) / 2.0 + 10.0)
                };
                let step = |shift: i32| Some((bright(shift + 1)? / bright(shift - 3)?).ln());
                let best = [-1, 0, 1].into_iter().filter_map(step).fold(-0.6, f64::max);
                steps.push(best.clamp(-0.6, 0.6));
            }
        }
        // 正好到头的条和空槽的头都算数
        0.6 * f64::from(full) + steps.iter().sum::<f64>() / (steps.len().max(1) as f64).sqrt()
    };
    let [a, b] = known.map(score);
    let (at, most, least) = if b > a { (1, b, a) } else { (0, a, b) };
    (most >= 0.6 && most > least + 0.4).then_some(known[at])
}

/// 干员的整条是从仅有的一条敌人推出来的，和哪种缩放都对不上，也没有别的作证：标成没把握。
fn doubt(image: &Image, bars: &mut [HpBar], known: [f64; 2]) {
    let (mut enemies, mut ours): (Vec<f64>, Vec<f64>) = (vec![], vec![]);
    for b in bars.iter() {
        let total = f64::from(b.total);
        if b.kind == Kind::Enemy && b.sure {
            enemies.push(total * OPERATOR_LONGER);
        } else if is_operator(b) && agrees(image, b, total) {
            ours.push(total);
        }
    }
    for b in bars.iter_mut().filter(|b| b.kind == Kind::Operator) {
        let total = f64::from(b.total);
        let like = |p: &&f64| (**p - total).abs() <= 0.02 * total;
        let alone = enemies.iter().filter(like).count() == 1 && !ours.iter().any(|p| like(&p));
        b.sure &= !alone || known.iter().any(|k| near(total, *k));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const W: usize = 2304;
    const RED: [u8; 3] = [56, 96, 206];

    fn enemy(x: i32, y: i32, fill: i32, total: i32) -> HpBar {
        HpBar {
            x,
            y,
            thick: 8,
            fill,
            total,
            sure: true,
            kind: Kind::Enemy,
            skill: None,
            shield: 0,
        }
    }

    fn paint(data: &mut [u8], (x, y, w, h): (usize, usize, usize, usize), color: [u8; 3]) {
        for row in y..y + h {
            for p in data[(row * W + x) * 3..(row * W + x + w) * 3].chunks_mut(3) {
                p.copy_from_slice(&color);
            }
        }
    }

    #[test]
    fn a_white_piece_after_the_blood_is_not_a_full_bar() {
        // 2026-12-28 录像：整条 126，血 114，后面 4 列刚掉的，被当成满血 114
        let mut data = vec![130u8; W * 1440 * 3];
        paint(&mut data, (1088, 626, 126, 8), [60, 55, 75]);
        paint(&mut data, (1088, 626, 114, 8), RED);
        paint(&mut data, (1202, 626, 4, 8), [184, 176, 184]);
        let b = enemy(1088, 626, 114, 114);
        assert!(hurt(&Image::new(&data, W, 1440, 3), &b));
        // 真的满血：后面直接是背景，不管亮不亮
        paint(&mut data, (1202, 626, 30, 8), [200, 200, 200]);
        paint(&mut data, (1232, 626, 30, 8), [190, 190, 190]);
        paint(&mut data, (1202, 626, 2, 8), [40, 40, 60]);
        assert!(!hurt(&Image::new(&data, W, 1440, 3), &b));
    }

    #[test]
    fn blurred_full_enemies_are_two_columns_longer() {
        // 2026-12-28 录像：几条满血的都量成 92，标准的是 94
        let mut bars = [enemy(382, 453, 92, 92), enemy(1022, 503, 92, 92)];
        assert_eq!(full_enemies(&mut bars, &[112.5, 125.0]), Some(112.5));
        assert_eq!(
            bars.map(|b| (b.x, b.fill, b.total)),
            [(381, 94, 94), (1021, 94, 94)]
        );
        // 有一条没满、只有一条的，不敢说
        let mut bars = [enemy(382, 453, 92, 92), enemy(1022, 503, 60, 92)];
        assert_eq!(full_enemies(&mut bars, &[112.5, 125.0]), None);
        assert_eq!(full_enemies(&mut bars[..1], &[112.5, 125.0]), None);
    }

    #[test]
    fn a_red_patch_at_the_very_top_does_not_crash() {
        // 2026-12-28：别的游戏的画面，最上边几行里有橙色块
        let mut data = vec![130u8; W * 1440 * 3];
        paint(&mut data, (400, 0, 60, 8), RED);
        let image = Image::new(&data, W, 1440, 3);
        for y in 0..5 {
            for fill in [6, 30, 60] {
                let mut bars = [
                    enemy(400, y, fill, 126),
                    enemy(400, 1431 + y.min(1), fill, 126),
                ];
                settle(&image, &mut bars);
                super::super::confirm::confirm(&image, &mut bars);
                let mut specks = bars.map(|b| HpBar { sure: false, ..b }).to_vec();
                super::super::confirm::drop_specks(&image, &mut specks);
            }
        }
    }

    #[test]
    fn a_tinted_head_follows_the_skill_bar() {
        // 2026-12-28 录像：血的头几列被黄光染绿了，满血少读了 3 列
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/images/head_tinted.png");
        let file = std::io::BufReader::new(std::fs::File::open(path).unwrap());
        let mut reader = png::Decoder::new(file).read_info().unwrap();
        let mut data = vec![0; reader.output_buffer_size().unwrap()];
        let info = reader.next_frame(&mut data).unwrap();
        data.chunks_mut(3).for_each(|p| p.swap(0, 2));
        let image = Image::new(&data, info.width as usize, info.height as usize, 3);
        let mut b = HpBar {
            kind: Kind::Operator,
            skill: Some(super::super::Skill {
                fill: 58,
                active: true,
            }),
            ..enemy(40, 18, 132, 134)
        };
        mend_left(&image, &mut b);
        assert_eq!((b.x, b.fill, b.skill.unwrap().fill), (38, 134, 60));
    }
}
