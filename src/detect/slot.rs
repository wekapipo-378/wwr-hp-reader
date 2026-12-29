//! 技能条的右头：空槽底下的背景正好也是绿的、黄的时，光看颜色会一直量到底。
//!
//! 技能条和空槽都是半透明的，底下的背景一样时，两边的颜色有固定的关系：
//! 有颜色的 = 固定的颜色 + 空槽的颜色 × 一个比例。下面的数是 2026-12-27 从录像里
//! 124 条读对的条量的，都除以了上面血条的亮度，暂停不暂停一样。

use super::verify::{apart, brightest, Color, Strip};
use super::{median, HpBar, Image, Kind, Skill};

/// 技力：绿的；一般的技能时长：橙的
const CHARGE: (Color, f64) = ([0.225, 0.71, 0.60], 0.3);
const ACTIVE: (Color, f64) = ([0.027, 0.62, 0.915], 0.1);
/// 两边的颜色和上面的关系最多差这么多；读对的条 90% 在 0.05 以内
const FITS: f64 = 0.07;
/// 至少变这么多才算断开
const STEP: f64 = 0.15;
/// 弹药类技能一格的颜色，不透明，几乎不变；一般的技能时长蓝的成分不到 0.13，用掉的格子是棕色的
const ROUND: [std::ops::RangeInclusive<f64>; 3] = [0.15..=0.42, 0.68..=0.86, 0.93..=1.1];

/// 从左头到整条右头，下面那条每列的颜色，除以血条的亮度；还有血条的亮度。
fn columns(image: &Image, b: &HpBar, to: i32) -> Option<(Vec<Color>, f64)> {
    let above = Strip::new(image, b.y, b.thick)?;
    let below = Strip::new(image, b.y + b.thick, b.thick)?;
    let light = brightest(above.middle(b.x + 2..b.x + b.fill.max(6) - 2)?).max(1.0);
    let colors = (b.x..b.x + to).map_while(|x| below.at(x));
    Some((colors.map(|c| c.map(|v| v / light)).collect(), light))
}

fn skill_of(b: &HpBar) -> Option<Skill> {
    b.skill.filter(|_| b.kind == Kind::Operator && b.thick >= 4)
}

/// 技能条量长了的，改到真正断开的地方。
pub(super) fn trim(image: &Image, b: &mut HpBar) {
    let Some(skill) = skill_of(b) else {
        return;
    };
    if skill.fill <= 3 && b.thick >= 6 && is_mixed(image, b, skill.fill) {
        b.skill = None;
        return;
    }
    let Some((columns, _)) = columns(image, b, b.total.max(skill.fill)) else {
        return;
    };
    let shown = &columns[..columns.len().min(skill.fill.max(0) as usize)];
    let end = if skill.active && has_rounds(shown) {
        last_round(&columns)
    } else {
        let look = if skill.active { ACTIVE } else { CHARGE };
        let tail = || dark_tail(shown).filter(|_| !skill.active && 40 * skill.fill < 39 * b.total);
        let pale = || pale_tail(shown).filter(|_| !skill.active && is_small(image, b));
        // 整条外面的绿地不算在内（2026-12-28 录像：量到整条外面 6 列，95% 写成了满的）
        let inside = shown.len().min(b.total.max(0) as usize);
        step(&columns, inside, look).or_else(tail).or_else(pale)
    };
    if let (Some(end), Some(s)) = (end, &mut b.skill) {
        // 只差两列的不动，那是右头糊了
        if (s.fill - end as i32).abs() >= 3 {
            s.fill = end as i32;
        }
    }
}

/// 只有一两列的技能条，里面哪一列都不是绿的、橙的：血条的下边和沙地混在一起发绿，下面其实什么都没有。
///
/// 2026-12-28 录像：没有技能条的单位，写成了 1% 的技力。
fn is_mixed(image: &Image, b: &HpBar, fill: i32) -> bool {
    let y = b.y + b.thick;
    let Some(line) = Strip::new(image, y + 1, b.thick - 2) else {
        return false;
    };
    let colored = |x: i32| line.at(x).is_some_and(|c| c[0] <= 0.62 * brightest(c));
    !(b.x..b.x + fill.max(1)).any(colored)
}

/// 很短的一截，左头外面、正下方都接着一样的颜色：是地上的一块颜色，从血条底下露出来。
///
/// 2026-12-28 录像：没有技能条的单位站在橙色图案旁边，写成了 7% 的技能时长。
pub(super) fn drop_patch(image: &Image, b: &mut HpBar) {
    let short = |s: &Skill| s.fill <= 2 * b.thick;
    if skill_of(b)
        .filter(short)
        .is_some_and(|s| is_ground(image, b, s.fill))
    {
        b.skill = None;
    }
}

fn is_ground(image: &Image, b: &HpBar, fill: i32) -> bool {
    let y = b.y + b.thick;
    let (Some(line), Some(under)) = (
        Strip::new(image, y, b.thick),
        Strip::new(image, y + b.thick + 1, 4),
    ) else {
        return false;
    };
    if fill < 4 || b.x < 8 {
        return false;
    }
    let own = b.x + 1..b.x + fill - 1;
    let (Some(own_color), Some(left), Some(low)) = (
        line.middle(own.clone()),
        line.middle(b.x - 7..b.x - 1),
        under.middle(own),
    ) else {
        return false;
    };
    let limit = 0.15 * brightest(own_color);
    apart(left, own_color) <= limit && apart(low, own_color) <= limit
}

/// 没满的技能条，右头接着的比血条还亮：空槽不会这么亮，是数字、鼠标盖着，后面还有没有看不出来
/// （2026-12-27 录像：接近一半的被绿色的「2104」盖住，写成了 9%）。
/// 「PAUSE」是半透明的灰字，前面已经看过底下了，不算。
pub(super) fn covered(image: &Image, b: &HpBar) -> bool {
    let Some(skill) = skill_of(b).filter(|s| 40 * s.fill < 39 * b.total) else {
        return false;
    };
    let stop = (skill.fill + 1 + b.thick).min(b.total - 1);
    let Some((columns, light)) = columns(image, b, stop) else {
        return false;
    };
    let over = |c: &&Color| {
        let (most, least) = (brightest(**c), c.iter().copied().fold(f64::MAX, f64::min));
        most > 0.92 && (least < 0.7 * most || least * light > 235.0)
    };
    let from = columns.len().min(skill.fill.max(0) as usize + 1);
    columns[from..].iter().filter(over).count() >= 2
}

/// 画面糊、条细的时候，断开的地方颜色混在一起，对不上固定的关系。
/// 末尾有三列以上比底下全黑还暗，那几列就不是条
/// （2026-12-27 录像里读对的 500 多条，最多只有两列这样）。
fn dark_tail(shown: &[Color]) -> Option<usize> {
    let (full, clear) = CHARGE;
    // 绿、红两样底下的背景有多亮；全黑是 0
    let ground = |c: &Color| (1..3).map(|k| (c[k] - full[k]) / clear).sum::<f64>() / 2.0;
    let grounds: Vec<f64> = shown.iter().map(ground).collect();
    let dark = grounds.iter().rev().take_while(|g| **g < 0.1).count();
    let end = grounds.len() - dark;
    if !(3..=13).contains(&dark) || end < 8 {
        return None;
    }
    let before = median(grounds[end - 6..end - 1].to_vec());
    let after = median(grounds[end..].to_vec());
    (after < -0.1 && before - after > 0.5).then_some(end)
}

/// 低清画面：宽 1280 以内，条也细。只有这种才用下面专门的办法，全屏游戏、2K、4K 一律不走。
pub(super) fn is_small(image: &Image, b: &HpBar) -> bool {
    image.width <= 1280 && b.thick <= 5
}

/// 有多绿：绿比蓝多出几成。
fn greenness(c: &Color) -> f64 {
    (c[1] - c[0]) / c[1].max(0.01)
}

/// 低清画面里条细，绿的和底下的灰混在一起，右头看不出断开；末尾一下子不绿了的就不是条
/// （2026-12-27 540p 录像：41 写成了 48）。
fn pale_tail(shown: &[Color]) -> Option<usize> {
    let green: Vec<f64> = shown.iter().map(greenness).collect();
    let all = green.len();
    if all < 16 {
        return None;
    }
    let cut = |end: &usize| {
        let before = median(green[end - 6..end - 1].to_vec());
        before >= 0.15 && green[*end..].iter().all(|g| *g < 0.5 * before)
    };
    (all - all / 3..all - 2).find(cut)
}

/// 低清画面里单独一条绿的，下面好几行还是一样的绿：是界面上的「自动回复」标签，不是技能条。
pub(super) fn drop_labels(image: &Image, bars: &mut Vec<HpBar>) {
    bars.retain(|b| {
        if b.kind != (Kind::Skill { active: false }) || !is_small(image, b) {
            return true;
        }
        let row = |y: i32| -> Vec<Color> {
            if !(0..image.height as i32).contains(&y) {
                return vec![];
            }
            let xs = b.x.max(0)..(b.x + b.fill).min(image.width as i32);
            xs.map(|x| image.bgr(x as usize, y as usize).map(f64::from))
                .collect()
        };
        let own = row(b.y + b.thick / 2);
        if own.is_empty() {
            return true;
        }
        let body = middle(&own);
        let alike = |c: &&Color| {
            greenness(c) >= 0.6 * greenness(&body) && brightest(**c) >= 0.7 * brightest(body)
        };
        let green = |y: i32| 10 * row(y).iter().filter(alike).count() >= 6 * own.len();
        !(2..=5).all(|d| green(b.y + b.thick + d))
    });
}

/// 不是技能条，是地面、花边、木头：真条的蓝最多是绿的 0.58
/// （2026-12-27 录像里 890 条；认错的 14 条里 11 条在 0.62 以上）。
pub(super) fn drop_ground(image: &Image, bars: &mut Vec<HpBar>) {
    bars.retain_mut(|b| {
        let Some(skill) = skill_of(b) else {
            return true;
        };
        let Some((columns, _)) = columns(image, b, skill.fill) else {
            return true;
        };
        // 发白的是数字、「PAUSE」盖着，看不出来
        let colored =
            |c: &&Color| c.iter().copied().fold(f64::MAX, f64::min) <= 0.7 * brightest(**c);
        let body: Vec<Color> = columns.iter().skip(1).filter(colored).copied().collect();
        if body.len() < 3 {
            return true;
        }
        let [blue, green, red] = middle(&body);
        let off = blue > 0.6 * green;
        let off_too = !skill.active && blue > 0.49 * green && red < 0.735 * green;
        // 低清里颜色混了上下的，不够准，不能凭这个去掉整条
        let small = is_small(image, b);
        if off && !small {
            b.skill = None;
        }
        // 上面的蓝也偏灰，那整条都是花边
        small || !(b.fill < b.total && (off || off_too) && grayish(image, b))
    });
}

/// 血条的蓝比真的偏灰：真条红的不到蓝的 0.57，绿的不到 0.9。
fn grayish(image: &Image, b: &HpBar) -> bool {
    let above = Strip::new(image, b.y, b.thick);
    let body = above.and_then(|s| s.middle(b.x + 1..b.x + b.fill.max(4) - 1));
    body.is_some_and(|[blue, green, red]| red > 0.57 * blue && green > 0.905 * blue)
}

fn middle(columns: &[Color]) -> Color {
    [0, 1, 2].map(|k| median(columns.iter().map(|c| c[k]).collect()))
}

/// 左边是有颜色的、右边是空槽的那一处；没有就是 `None`。
fn step(columns: &[Color], fill: usize, (full, clear): (Color, f64)) -> Option<usize> {
    let colored = |slot: Color| [0, 1, 2].map(|k| full[k] + clear * slot[k]);
    // 底下的背景再黑、再亮，有颜色的也出不了这个范围
    let possible = |c: &Color| {
        let ground = [0, 1, 2].map(|k| (c[k] - full[k]) / clear);
        ground.iter().all(|g| (-0.14..1.35).contains(g))
    };
    let share = |part: &[Color]| {
        part.iter().filter(|c| possible(c)).count() as f64 / part.len().max(1) as f64
    };
    let mut best: Option<(f64, usize)> = None;
    for at in 6..fill.saturating_sub(2).min(columns.len().saturating_sub(4)) {
        let left = middle(&columns[at - 5..at - 1]);
        let right = middle(&columns[at + 1..(at + 5).min(columns.len())]);
        let off = apart(left, colored(right));
        if off > FITS || apart(left, right) < STEP || best.is_some_and(|(least, _)| least <= off) {
            continue;
        }
        let nearer = |c: &Color| apart(*c, right) < apart(*c, left);
        let from = at - 3;
        let Some(end) = (from..at + 3).find(|x| columns[*x..*x + 2].iter().all(nearer)) else {
            continue;
        };
        let after = &columns[end + 1..(end + 4).max(fill).min(columns.len())];
        if after.len() >= 3 && share(&columns[2..end - 1]) >= 0.85 && share(after) <= 0.35 {
            best = Some((off, end));
        }
    }
    best.map(|(_, end)| end)
}

fn is_round(c: &Color) -> bool {
    (0..3).all(|k| ROUND[k].contains(&c[k]))
}

/// 是一格一格的弹药条：五分之一以上是那种颜色（视频压糊了只剩这么多）。
fn has_rounds(columns: &[Color]) -> bool {
    let rounds = columns.iter().filter(|c| is_round(c)).count();
    rounds >= 4 && 5 * rounds >= columns.len()
}

/// 最后一格弹药到哪。
fn last_round(columns: &[Color]) -> Option<usize> {
    let last = (2..=columns.len()).rev();
    // 视频压糊了的最后一格会暗一点；用掉的格子红到 0.84、绿到 0.62
    let lit = |c: &Color| c[0] <= 0.42 && c[1] >= 0.66 && c[2] >= 0.9;
    let mut ends = last.filter(|end| columns[end - 2..*end].iter().all(lit));
    let end = ends.next()?;
    // 后面得是用掉的格子的棕色，不是盖着别的东西
    let spent = |c: &&Color| c[2] < 0.93 && c[2] > 1.2 * c[0].max(c[1]);
    let after = &columns[(end + 1).min(columns.len())..];
    (10 * after.iter().filter(spent).count() >= 8 * after.len()).then_some(end)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 540p 录像里量到的一行：前 41 列是技能条，后面是底下的灰。
    const FADES: [[u8; 3]; 48] = [
        [53, 91, 83],
        [55, 93, 85],
        [51, 99, 90],
        [53, 101, 92],
        [34, 86, 75],
        [31, 83, 72],
        [31, 83, 74],
        [34, 86, 77],
        [31, 83, 74],
        [31, 83, 74],
        [31, 83, 74],
        [31, 83, 74],
        [29, 83, 74],
        [29, 83, 74],
        [29, 83, 74],
        [29, 83, 74],
        [29, 83, 74],
        [31, 85, 76],
        [36, 90, 79],
        [38, 92, 81],
        [39, 93, 82],
        [42, 96, 85],
        [44, 97, 83],
        [44, 97, 83],
        [46, 97, 82],
        [46, 97, 82],
        [48, 97, 82],
        [48, 97, 82],
        [48, 97, 82],
        [48, 97, 82],
        [48, 97, 82],
        [48, 97, 82],
        [48, 97, 82],
        [48, 97, 82],
        [48, 97, 82],
        [48, 97, 82],
        [55, 96, 82],
        [55, 96, 82],
        [44, 97, 82],
        [44, 97, 82],
        [58, 95, 81],
        [30, 67, 53],
        [77, 84, 74],
        [70, 77, 67],
        [75, 73, 69],
        [76, 74, 70],
        [73, 73, 71],
        [59, 59, 57],
    ];

    fn one_bar(thick: i32) -> HpBar {
        HpBar {
            x: 20,
            y: 20,
            thick,
            fill: 48,
            total: 56,
            sure: true,
            kind: Kind::Skill { active: false },
            skill: None,
            shield: 0,
        }
    }

    fn picture(width: usize, rows: std::ops::Range<usize>) -> Vec<u8> {
        let mut data = vec![40; width * 60 * 3];
        for y in rows {
            for x in 20..68 {
                data[(y * width + x) * 3..][..3].copy_from_slice(&[40, 81, 76]);
            }
        }
        data
    }

    #[test]
    fn small_picture_skill_ends_where_green_ends() {
        let shown: Vec<Color> = FADES.iter().map(|c| c.map(f64::from)).collect();
        let end = pale_tail(&shown);
        assert!(end.is_some_and(|e| e.abs_diff(41) <= 1), "{end:?}");
        assert_eq!(pale_tail(&shown[..41]), None);
        assert_eq!(pale_tail(&shown[..3]), None);
    }

    #[test]
    fn green_label_is_dropped_only_in_small_pictures() {
        // 标签有十几行高，技能条只有几行
        for (width, rows, left) in [(960, 20..34, 0), (960, 20..24, 1), (2304, 20..34, 1)] {
            let data = picture(width, rows.clone());
            let mut bars = vec![one_bar(4)];
            drop_labels(&Image::new(&data, width, 60, 3), &mut bars);
            assert_eq!(bars.len(), left, "{width} {rows:?}");
        }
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

    #[test]
    fn grass_past_the_end_does_not_hide_the_slot() {
        // 2026-12-28 录像：右边是亮绿的地，技能条量到了整条外面，95% 写成了满的
        let (data, w, h) = load("skill_on_grass");
        let mut b = HpBar {
            x: 36,
            y: 21,
            thick: 7,
            fill: 148,
            total: 150,
            sure: true,
            kind: Kind::Operator,
            skill: Some(Skill {
                fill: 156,
                active: false,
            }),
            shield: 0,
        };
        trim(&Image::new(&data, w, h, 3), &mut b);
        assert_eq!(b.skill.unwrap().fill, 142);
    }

    #[test]
    fn a_blend_with_the_sand_is_not_a_skill_bar() {
        // 2026-12-28 录像：没有技能条的单位，血条的下边和沙地混出一点绿，写成了 1% 的技力
        let (data, w, h) = load("no_skill_on_sand");
        let mut b = HpBar {
            x: 40,
            y: 20,
            thick: 9,
            fill: 135,
            total: 135,
            sure: true,
            kind: Kind::Operator,
            skill: Some(Skill {
                fill: 2,
                active: false,
            }),
            shield: 0,
        };
        trim(&Image::new(&data, w, h, 3), &mut b);
        assert_eq!(b.skill, None);
    }

    #[test]
    fn a_patch_of_the_ground_is_not_a_skill_bar() {
        let (data, w, h) = load("orange_ground");
        let mut b = HpBar {
            x: 40,
            y: 20,
            thick: 9,
            fill: 150,
            total: 150,
            sure: true,
            kind: Kind::Operator,
            skill: Some(Skill {
                fill: 10,
                active: true,
            }),
            shield: 0,
        };
        drop_patch(&Image::new(&data, w, h, 3), &mut b);
        assert_eq!(b.skill, None);
    }
}
