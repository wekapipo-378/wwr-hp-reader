//! 蓝条右头的一截白：多半是护盾，也可能是刚掉的血还没褪完。暂停、选中干员时画面暗，
//! 它和蓝条差不多亮，会一起量进血里：看不出有护盾，或者少算了刚掉的。
//!
//! 数是 2026-12-28 量了两千条有把握的干员条定的：真有白段的，一到白段就白一截；
//! 没有的最多右头三四列发白，或者慢慢变白（旁边的光照的）。

use super::verify::{Color, Strip};
use super::{HpBar, Image, Kind};

/// 白了多少才算（最暗的颜色占最亮的几成，和条里面比）
const WHITER: f64 = 0.10;
/// 白段左边三列以内就要回到条的颜色
const SHARP: f64 = 0.07;
/// 白到这样的，短的也算；淡的要长一倍
const CLEAR: f64 = 0.75;

pub(super) struct Tail {
    /// 白段的第一列，也就是血的右头
    pub from: i32,
    /// 白段右边外面的第一列
    pub to: i32,
    /// 白得清清楚楚，不是淡掉一半的
    pub clear: bool,
}

fn light(c: Color) -> f64 {
    c[0].max(c[1]).max(c[2])
}

fn whiteness(c: Color) -> f64 {
    c[0].min(c[1]).min(c[2]) / light(c).max(1.0)
}

/// 量成 `x..end` 的血，右头里面或者紧挨着的外面是不是有一截白的。`line` 给出每一列的颜色，`whole` 是整条的长度。
pub(super) fn find(
    line: impl Fn(i32) -> Option<Color>,
    (x, end): (i32, i32),
    whole: i32,
) -> Option<Tail> {
    let long = end - x;
    let inside: Vec<Color> = (x + long / 3..x + 2 * long / 3).filter_map(&line).collect();
    if long < whole / 4 || inside.len() < 5 {
        return None;
    }
    let own = super::median(inside.iter().map(|c| whiteness(*c)).collect());
    let level = super::median(inside.iter().map(|c| light(*c)).collect());
    let lit = |x: i32| line(x).is_some_and(|c| light(c) >= 0.8 * level);
    let pale = |x: &i32| lit(*x) && line(*x).is_some_and(|c| whiteness(c) >= own + WHITER);
    // 只量到蓝的断开的地方：右边接着的白也算进来
    let mut end = end;
    while end < x + whole + 8 && (end..end + 3).any(|x| pale(&x)) {
        end += 1;
    }
    // 右头那一两列和外面混在一起，不看
    let to = (end - 4..=end).rev().find(|x| lit(x - 2))?;
    let from = (x..to - 1).rev().take_while(pale).last()?;
    let all = |from: i32| (from..to - 1).filter_map(&line).map(whiteness).collect();
    let clear = super::median(all(from)) >= CLEAR;
    let least = f64::from(whole) / if clear { 30.0 } else { 15.0 };
    let sharp = line(from - 3).is_some_and(|c| whiteness(c) <= own + SHARP);
    if f64::from(to - 1 - from) < least || !sharp {
        return None;
    }
    // 交界糊成斜坡，血到正中间为止
    let half = (own + super::median(all((from + to) / 2))) / 2.0;
    let from = (from..to - 1).find(|x| line(*x).is_some_and(|c| whiteness(c) >= half))?;
    Some(Tail { from, to, clear })
}

/// 白段量进了血里的，截到蓝的断开的地方。上面也一样白的是「PAUSE」的字盖着，不动。
pub(super) fn cut(image: &Image, b: &mut HpBar) {
    if b.kind != Kind::Operator || b.thick < 6 || b.y < 5 {
        return;
    }
    let (Some(line), Some(above)) = (
        Strip::new(image, b.y, b.thick),
        Strip::new(image, b.y - 5, 4),
    ) else {
        return;
    };
    let Some(tail) = find(|x| line.at(x), (b.x, b.x + b.fill), b.total) else {
        return;
    };
    let pale = |x: &i32| {
        let (Some(up), Some(own)) = (above.at(*x), line.at(*x)) else {
            return true;
        };
        whiteness(up) >= 0.7 && light(up) >= 0.7 * light(own)
    };
    let letter = (tail.from..tail.to).filter(pale).count() as i32;
    // 白段左边的上面也一样白：是灰白的屋檐、地面，不是字
    // （2026-12-28 录像：护盾上面是灰屋檐，连护盾一起算成了满血）
    let roof = {
        let over = |xs: std::ops::Range<i32>| {
            let all: Vec<Color> = xs.filter_map(|x| above.at(x)).collect();
            let of = |f: fn(Color) -> f64| super::median(all.iter().map(|c| f(*c)).collect());
            (of(whiteness), of(light))
        };
        let (left, right) = (
            over(tail.from - 16..tail.from - 4),
            over(tail.from..tail.to),
        );
        left.0 >= 0.7 && (0.75..=1.33).contains(&(left.1 / right.1.max(1.0)))
    };
    let inside = b.x + b.fill - tail.from >= 3;
    if tail.clear && inside && (roof || 2 * letter <= tail.to - tail.from) {
        b.fill = tail.from - b.x;
    }
}

/// 刚掉血留下的白边只有两三列、比护盾窄得多，也不是血。
///
/// 2026-12-28 录像：126 读成了 128。糊的画面里右头会和亮的背景混在一起，外面是暗的才算。
pub(super) fn cut_rim(image: &Image, b: &mut HpBar) {
    if b.kind != Kind::Operator || b.thick < 6 || b.fill < 24 || b.fill + 2 >= b.total {
        return;
    }
    let Some(line) = Strip::new(image, b.y, b.thick) else {
        return;
    };
    let end = b.x + b.fill;
    let inside: Vec<Color> = (end - 20..end - 6).filter_map(|x| line.at(x)).collect();
    let own = super::median(inside.iter().map(|c| whiteness(*c)).collect());
    let level = super::median(inside.iter().map(|c| light(*c)).collect());
    let white = |x: &i32| {
        line.at(*x)
            .is_some_and(|c| whiteness(c) >= own + 0.3 && light(c) >= 0.85 * level)
    };
    let rim = (end - 5..end).rev().take_while(white).count() as i32;
    let blue = line
        .at(end - rim - 3)
        .is_some_and(|c| whiteness(c) <= own + SHARP);
    let dark = (end..end + 2).all(|x| line.at(x).is_some_and(|c| light(c) < 0.75 * level));
    if (2..=4).contains(&rim) && blue && dark {
        b.fill -= rim;
    }
}

/// 敌人左头外面是橙色的地：头几列偏橙，再往里一下子变红，那才是左头。
/// 挪进来，也不再算有把握。
///
/// 2026-12-28 录像：左头多量了 5 列，78% 读成了 82%。
pub(super) fn cut_ground(image: &Image, b: &mut HpBar) {
    if b.kind != Kind::Enemy || b.thick < 6 || b.fill < 24 {
        return;
    }
    let Some(line) = Strip::new(image, b.y, b.thick) else {
        return;
    };
    let shade = |c: Color| (c[0] / light(c).max(1.0), c[1] / light(c).max(1.0));
    let inside: Vec<Color> = (b.x + 10..b.x + 22).filter_map(|x| line.at(x)).collect();
    if inside.len() < 12 {
        return;
    }
    let blue = super::median(inside.iter().map(|c| shade(*c).0).collect());
    let green = super::median(inside.iter().map(|c| shade(*c).1).collect());
    let level = super::median(inside.iter().map(|c| light(*c)).collect());
    let orange = |x: &i32| {
        line.at(*x).is_some_and(|c| {
            let (b, g) = shade(c);
            g >= green + 0.07 && b <= blue - 0.03 && light(c) <= level
        })
    };
    // 最外面那列和背景混在一起，不看
    let n = (b.x + 1..b.x + 10).take_while(orange).count() as i32;
    let own = |x: i32| {
        line.at(x)
            .is_some_and(|c| (shade(c).1 - green).abs() <= 0.04)
    };
    if (3..=8).contains(&n) && own(b.x + n + 2) && own(b.x + n + 3) {
        b.x += n + 1;
        b.fill -= n + 1;
        b.sure = false;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const BLUE: Color = [104.0, 88.0, 55.0];
    const WHITE: Color = [105.0, 104.0, 88.0];
    const DARK: Color = [29.0, 28.0, 12.0];

    /// 从 0 起先 `blue` 列蓝的，再 `white` 列白的，后面是暗的空槽外面。
    fn tail_of(blue: i32, white: i32, pale: Color) -> Option<(i32, i32, bool)> {
        let line = |x: i32| {
            Some(match x {
                x if x < blue => BLUE,
                x if x < blue + white => pale,
                _ => DARK,
            })
        };
        find(line, (0, blue + white), 135).map(|t| (t.from, t.to, t.clear))
    }

    #[test]
    fn orange_ground_is_not_the_head_of_an_enemy() {
        // 2026-12-28 录像：左头多量了 5 列
        let folder = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/images");
        let file = std::fs::File::open(format!("{folder}/enemy_on_orange.png")).unwrap();
        let file = std::io::BufReader::new(file);
        let mut reader = png::Decoder::new(file).read_info().unwrap();
        let mut data = vec![0; reader.output_buffer_size().unwrap()];
        let info = reader.next_frame(&mut data).unwrap();
        data.chunks_mut(3).for_each(|p| p.swap(0, 2));
        let mut b = HpBar {
            x: 20,
            y: 12,
            thick: 6,
            fill: 93,
            total: 113,
            sure: true,
            kind: Kind::Enemy,
            skill: None,
            shield: 0,
        };
        let image = Image::new(&data, info.width as usize, info.height as usize, 3);
        cut_ground(&image, &mut b);
        assert_eq!((b.x, b.fill, b.sure), (25, 88, false));
    }

    #[test]
    fn a_white_tail_ends_the_blue() {
        // 2026-12-28 录像：暗下来的画面里，109 的血加 26 的护盾读成了 135 的血
        let (from, to, clear) = tail_of(109, 26, WHITE).unwrap();
        assert_eq!((from, clear), (109, true));
        assert!((to - 135).abs() <= 1, "{to}");
        // 满血的右头也会有三四列发白
        assert_eq!(tail_of(131, 4, WHITE), None);
        // 淡掉一半的，要长一点才算
        let half = [104.0, 96.0, 71.0];
        assert_eq!(tail_of(128, 7, half), None);
        assert!(!tail_of(120, 15, half).unwrap().2);
    }

    #[test]
    fn slow_glow_is_not_a_white_tail() {
        // 旁边的光照的，一列比一列白，没有明显的交界
        let line = |x: i32| {
            let part = f64::from((x - 60).clamp(0, 75)) / 75.0;
            (x < 135).then(|| [0, 1, 2].map(|i| BLUE[i] + part * (WHITE[i] - BLUE[i])))
        };
        assert!(find(line, (0, 135), 135).is_none());
    }

    #[test]
    fn a_letter_over_the_bar_is_not_a_white_tail() {
        let of = |over: bool| {
            let (w, h) = (200, 40);
            let mut data = vec![60u8; w * h * 3];
            for (y, x) in (0..h).flat_map(|y| (20..170).map(move |x| (y, x))) {
                let bar = (15..22).contains(&y) && x < 155;
                let white = (129..155).contains(&x) && (bar || over);
                let c = if white { WHITE } else { BLUE };
                if bar || white {
                    data[(y * w + x) * 3..][..3].copy_from_slice(&c.map(|v| v as u8));
                }
            }
            let mut b = HpBar {
                x: 20,
                y: 15,
                thick: 7,
                fill: 135,
                total: 135,
                sure: true,
                kind: Kind::Operator,
                skill: None,
                shield: 0,
            };
            cut(&Image::new(&data, w, h, 3), &mut b);
            b.fill
        };
        assert_eq!((of(false), of(true)), (109, 135));
    }

    fn load(name: &str) -> (Vec<u8>, usize, usize) {
        let path = format!("{}/tests/images/{name}.png", env!("CARGO_MANIFEST_DIR"));
        let file = std::io::BufReader::new(std::fs::File::open(path).unwrap());
        let mut reader = png::Decoder::new(file).read_info().unwrap();
        let mut data = vec![0; reader.output_buffer_size().unwrap()];
        let info = reader.next_frame(&mut data).unwrap();
        data.chunks_mut(3).for_each(|p| p.swap(0, 2));
        (data, info.width as usize, info.height as usize)
    }

    fn own(y: i32, thick: i32, fill: i32) -> HpBar {
        HpBar {
            x: 40,
            y,
            thick,
            fill,
            total: 135,
            sure: true,
            kind: Kind::Operator,
            skill: None,
            shield: 0,
        }
    }

    #[test]
    fn a_shield_under_a_gray_roof_is_not_blood() {
        // 2026-12-28 录像：上面是灰屋檐，当成了「PAUSE」的字，连护盾一起算成满血
        let (data, w, h) = load("shield_gray_roof");
        let mut b = own(20, 7, 135);
        cut(&Image::new(&data, w, h, 3), &mut b);
        assert_eq!(b.fill, 87);
    }

    #[test]
    fn a_narrow_white_rim_is_not_blood() {
        // 2026-12-28 录像：刚掉血留下两列白边
        let (data, w, h) = load("white_rim");
        let mut b = own(20, 6, 128);
        cut_rim(&Image::new(&data, w, h, 3), &mut b);
        assert_eq!(b.fill, 126);
    }
}
