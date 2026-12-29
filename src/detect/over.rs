//! 最后看一遍有把握的：右头被鼠标、费用标志斜着盖住的，两个敌人叠着连成一条的，改成没把握。
//!
//! 2026-12-28 抽查录像：这几种原来都标着有把握，读少了或者读成了两条合起来的长度。

use super::verify::{apart, brightest, Color};
use super::{HpBar, Image, Kind};

pub fn doubt_covered(image: &Image, bars: &mut [HpBar]) {
    for b in bars.iter_mut().filter(|b| b.sure) {
        b.sure = match b.kind {
            Kind::Enemy => {
                !(is_cut_aslant(image, b)
                    || fades_aslant(image, b)
                    || is_two(image, b)
                    || is_tile(image, b)
                    || is_tucked_under(image, b)
                    || is_behind_box(image, b))
            }
            Kind::Skill { .. } => !is_cut_aslant(image, b),
            Kind::Operator | Kind::Boss => true,
        };
    }
    doubt_operators(image, bars);
}

/// 干员的蓝条。补全的时候只比标准长度，会把盖住的又认回来，补全以后还要再看一遍。
pub fn doubt_operators(image: &Image, bars: &mut [HpBar]) {
    let ours = |b: &&mut HpBar| b.sure && b.kind == Kind::Operator;
    for b in bars.iter_mut().filter(ours) {
        // 差几列就满的，盖着也差不了多少；后面接着护盾的，护盾的头已经核对过
        let near = b.fill + 6 >= b.total || b.shield > 0;
        let cut = !near && is_cut_aslant(image, b);
        b.sure = !(cut || starts_with_a_gap(image, b));
    }
    let hidden: Vec<bool> = bars
        .iter()
        .map(|b| is_under_panel(image, b, bars))
        .collect();
    for (b, hidden) in bars.iter_mut().zip(hidden) {
        let skill = matches!(b.kind, Kind::Skill { .. });
        b.sure &= !(hidden || skill && is_ground(image, b));
    }
}

/// 干员的血条、技能条停在同一列，那一列上下的背景也一下子暗下来：右半边在一块深色面板底下。
///
/// 2026-12-28 录像：半透明的黑面板盖着右边，两条都读成了 61%。
fn is_under_panel(image: &Image, b: &HpBar, bars: &[HpBar]) -> bool {
    let skill = |b: &HpBar| matches!(b.kind, Kind::Skill { .. });
    let stops = |b: &HpBar| b.sure && b.fill >= 12 && b.fill + 4 < b.total;
    if b.kind == Kind::Enemy || b.kind == Kind::Boss || !stops(b) {
        return false;
    }
    let Some(other) = bars.iter().find(|o| {
        let below = if skill(b) { b.y - o.y } else { o.y - b.y };
        let both = skill(o) != skill(b) && o.kind != Kind::Enemy && o.kind != Kind::Boss;
        both && (5..=12).contains(&below) && (o.x - b.x).abs() <= 3
    }) else {
        return false;
    };
    let end = b.x + b.fill;
    let level = (end - other.x - other.fill).abs() <= 2;
    let (top, low) = (b.y.min(other.y), b.y.max(other.y));
    let thick = rows(b).end + 1 - b.y;
    let around = [top - 6..top - 3, low + thick + 4..low + thick + 7];
    let (w, h) = (image.width as i32, image.height as i32);
    if !level || top < 6 || around[1].end > h || end < 8 || end + 8 > w {
        return false;
    }
    around.into_iter().all(|ys| {
        let light = |xs: std::ops::Range<i32>| {
            let of = |y: i32| brightest(middle(image, xs.clone(), y));
            median(ys.clone().map(of).collect()) + 4.0
        };
        light(end + 2..end + 7) < 0.4 * light(end - 7..end - 2)
    })
}

/// 技能条里没几列是技能条的颜色：地上的花纹、空槽底下透出来的地面。
///
/// 2026-12-28 录像：绿底橙条纹的地面读成了 79% 的技力，空槽下面的地面读成了 84%。
fn is_ground(image: &Image, b: &HpBar) -> bool {
    let (w, h) = (image.width as i32, image.height as i32);
    let short = b.total < 100 || b.fill < 24 || b.fill + 4 >= b.total;
    if short || b.x < 0 || b.y < 0 || b.x + b.fill > w || rows(b).end > h {
        return false;
    }
    let own = |x: &i32| {
        let c = [0, 1, 2].map(|k| median(rows(b).map(|y| of(image, *x, y)[k]).collect()));
        super::fit::is_like(b.kind, c)
    };
    let inner = b.x + 1..b.x + b.fill - 1;
    inner.clone().filter(own).count() * 10 < inner.len() * 3
}

/// 条身的几行。`thick` 会差一两行，按整条多长算；最下面一行和技能条、背景混在一起，不看。
fn rows(b: &HpBar) -> std::ops::Range<i32> {
    let thick = (f64::from(b.total) / 17.5).round() as i32;
    b.y + 1..b.y + thick.max(6) - 1
}

fn of(image: &Image, x: i32, y: i32) -> Color {
    image.bgr(x as usize, y as usize).map(f64::from)
}

fn median(mut all: Vec<f64>) -> f64 {
    all.sort_by(f64::total_cmp);
    all.get(all.len() / 2).copied().unwrap_or(0.0)
}

fn middle(image: &Image, xs: std::ops::Range<i32>, y: i32) -> Color {
    [0, 1, 2].map(|k| median(xs.clone().map(|x| of(image, x, y)[k]).collect()))
}

/// 条自己的颜色每一行到哪一列为止：正常是竖直的一刀，斜着盖过来的一行比一行多（或者少）。
/// 外面还得有和条差不多亮的东西；暗的是空槽后面的背景。
fn is_cut_aslant(image: &Image, b: &HpBar) -> bool {
    let (w, h, end) = (image.width as i32, image.height as i32, b.x + b.fill);
    let short = b.fill < 24 || b.total < 105 || b.fill + 3 > b.total;
    if short || b.x < 0 || end + 24 >= w || b.y < 0 || rows(b).end > h {
        return false;
    }
    let (mut ends, mut shown) = (Vec::new(), true);
    for y in rows(b) {
        let own = middle(image, end - 22..end - 6, y);
        let level = brightest(own);
        let limit = (0.2 * level).max(16.0);
        let other = |x: &i32| apart(of(image, *x, y), own) > limit;
        let Some(stop) = (end - 12..end + 11).find(other) else {
            return false;
        };
        let lit = |x: i32| other(&x) && brightest(of(image, x, y)) >= 0.72 * level;
        shown &= (stop + 1..stop + 13).any(lit);
        ends.push(stop);
    }
    shown && slanted(&ends, 3, 2)
}

/// 半透明的深色圆环盖着右头：亮度是慢慢变的，看每一行红到哪一列。
///
/// 2026-12-28 录像：70/126 的读成了 61。
fn fades_aslant(image: &Image, b: &HpBar) -> bool {
    let (w, h, end) = (image.width as i32, image.height as i32, b.x + b.fill);
    let short = b.fill < 24 || b.total < 105 || b.fill + 3 > b.total;
    if short || b.x < 0 || end + 24 >= w || b.y < 0 || rows(b).end > h {
        return false;
    }
    let dull = |x: i32, y: i32| {
        let c = of(image, x, y);
        c[2] < 1.6 * c[0].max(c[1])
    };
    let stop = |y: i32| (end - 12..end + 11).find(|x| dull(*x, y) && dull(*x + 1, y));
    let ends: Option<Vec<i32>> = rows(b).map(stop).collect();
    ends.is_some_and(|ends| slanted(&ends, 4, 3))
}

/// 从上到下每一行一直朝一边斜：一共斜了至少 `least` 列，分了至少 `moves` 步。
fn slanted(ends: &[i32], least: i32, moves: usize) -> bool {
    let mut ends = ends.to_vec();
    if ends.first() > ends.last() {
        ends.reverse();
    }
    let steps: Vec<i32> = ends.windows(2).map(|p| p[1] - p[0]).collect();
    let all: i32 = steps.iter().sum();
    let even = steps.iter().all(|s| *s >= 0 && 3 * s <= 2 * all);
    all >= least && even && steps.iter().filter(|s| **s > 0).count() >= moves
}

/// 很短的一截，紧挨着的上面或者下面几行还是一样的颜色：是界面上的一个小方块，不是条。
fn is_tile(image: &Image, b: &HpBar) -> bool {
    let (w, h, rows) = (image.width as i32, image.height as i32, rows(b));
    if b.fill > 24 || b.fill < 6 || b.x < 0 || b.x + b.fill > w || b.y < 6 || rows.end + 6 > h {
        return false;
    }
    let xs = b.x + 2..b.x + b.fill - 2;
    let own = middle(image, xs.clone(), (rows.start + rows.end) / 2);
    let same = |y: i32| apart(middle(image, xs.clone(), y), own) <= 0.15 * brightest(own);
    (b.y - 4..b.y - 1).all(same) || (rows.end + 2..rows.end + 5).all(same)
}

/// 左头外面是干员的蓝条，蓝条下边又露出几行红的：左头压在那条底下了。
fn is_tucked_under(image: &Image, b: &HpBar) -> bool {
    let (w, h, rows) = (image.width as i32, image.height as i32, rows(b));
    if b.fill < 6 || b.x < 14 || b.x + b.fill > w || b.y < 6 || rows.end + 7 > h {
        return false;
    }
    let own = middle(image, b.x + 1..b.x + 6, (rows.start + rows.end) / 2);
    let red = |y: &i32| {
        let c = middle(image, b.x - 11..b.x - 2, *y);
        c[2] >= 1.8 * c[0].max(c[1]) && c[2] >= 0.45 * own[2]
    };
    let count = |ys: std::ops::Range<i32>| ys.filter(red).count();
    let blue = |y: &i32| {
        let c = middle(image, b.x - 11..b.x - 2, *y);
        c[0] >= 1.25 * c[2]
    };
    let covered = (rows.start - 1..rows.end - 1).filter(blue).count() >= 3;
    let low = count(rows.end - 2..rows.end + 2) >= 2 && count(rows.end + 4..rows.end + 7) == 0;
    covered && low
}

/// 左头紧挨着界面上纯蓝的数字框：框盖着，前面还有多少看不见。
///
/// 2026-12-28 录像：框只露出一角，后半截读成了 42%。血条的蓝没有这么纯，敌人压在干员条上不算。
fn is_behind_box(image: &Image, b: &HpBar) -> bool {
    let mut rows = rows(b);
    if b.x < 12 || b.y < 0 || rows.end > image.height as i32 {
        return false;
    }
    let pure = |y: i32| {
        let c = middle(image, b.x - 10..b.x - 3, y);
        c[0] >= 150.0 && c[2] <= 0.2 * c[0] && c[1] <= 0.8 * c[0]
    };
    rows.all(pure)
}

/// 干员的蓝条开头几列和后面之间有一道暗的缝：把左边别的蓝东西也算进来了。
///
/// 2026-12-28 录像：左边一根蓝柱子，79% 的写成了 90%。
fn starts_with_a_gap(image: &Image, b: &HpBar) -> bool {
    let (w, h) = (image.width as i32, image.height as i32);
    if b.fill < 40 || b.total < 105 || b.x < 0 || b.x + b.fill > w || b.y < 0 || rows(b).end > h {
        return false;
    }
    let column = |x: i32| -> Color {
        [0, 1, 2].map(|k| median(rows(b).map(|y| of(image, x, y)[k]).collect()))
    };
    let all: Vec<Color> = (b.x..b.x + 34).map(column).collect();
    let level = median(all[24..].iter().map(|c| brightest(*c)).collect());
    let dull = |c: &Color| brightest(*c) < 0.85 * level && c[0] < 1.35 * c[2];
    let Some(gap) = (4..20).find(|i| dull(&all[*i]) && dull(&all[i + 1])) else {
        return false;
    };
    let bright = |c: &Color| brightest(*c) >= 0.85 * level && c[0] >= 1.35 * c[2];
    let next = (gap..gap + 6).find(|i| all[*i..i + 6].iter().all(bright));
    next.is_some() && all[2..gap - 1].iter().all(bright)
}

/// 条里面有一行，一头是红的、另一头暗得多：上下错开一两行的两条接在一起了。
fn is_two(image: &Image, b: &HpBar) -> bool {
    let (w, h) = (image.width as i32, image.height as i32);
    let inside = b.x >= 0 && b.x + b.fill <= w && b.y >= 0 && rows(b).end <= h;
    if !inside || b.fill < 30 || b.total < 105 {
        return false;
    }
    let rows = rows(b);
    let whole = |y: i32| middle(image, b.x..b.x + b.fill, y)[2];
    let own = median(rows.clone().map(whole).collect());
    // 护甲的紫格子和条差不多亮，可是不红；比条亮得多的是半透明的白字，底下还是条
    let red = |xs: std::ops::Range<i32>, y: i32| {
        let c = middle(image, xs, y);
        if c[2] >= 1.3 * c[0].max(c[1]) || c[2] >= 1.25 * own {
            c[2]
        } else {
            0.0
        }
    };
    let ends = [b.x + 2..b.x + 10, b.x + b.fill - 10..b.x + b.fill - 2];
    let split = rows.clone().any(|y| {
        let [left, right] = ends.clone().map(|xs| red(xs, y));
        left.max(right) >= 0.88 * own && left.min(right) <= 0.68 * own
    });
    split
        || rows.end + 7 <= h && {
            // 最下面一两行：一头还是条的颜色，另一头已经到底了，再往下两头都不是
            // （2026-12-28 录像：两个残血的敌人错开两行接在一起，27% 读成了 36%）
            let color = |xs: std::ops::Range<i32>| {
                let all: Vec<Color> = rows.clone().map(|y| middle(image, xs.clone(), y)).collect();
                [0, 1, 2].map(|k| median(all.iter().map(|c| c[k]).collect()))
            };
            let own = ends.clone().map(color);
            let off = |i: usize, y: i32| {
                apart(middle(image, ends[i].clone(), y), own[i]) / brightest(own[i]).max(1.0)
            };
            let stops = (rows.end + 4..rows.end + 7).all(|y| off(0, y) > 0.3 && off(1, y) > 0.3);
            let uneven = |y: i32| {
                // 白字盖着下沿的更亮，暗下去的还是红的，都不算到底
                let done = |i: usize| off(i, y) >= 0.3 && red(ends[i].clone(), y) == 0.0;
                off(0, y) <= 0.12 && done(1) || off(1, y) <= 0.12 && done(0)
            };
            stops && (rows.end..rows.end + 3).filter(|y| uneven(*y)).count() >= 2
        }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn load(name: &str) -> (Vec<u8>, usize, usize) {
        let folder = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/images");
        let file = std::fs::File::open(format!("{folder}/{name}.png")).unwrap();
        let mut reader = png::Decoder::new(std::io::BufReader::new(file))
            .read_info()
            .unwrap();
        let mut data = vec![0; reader.output_buffer_size().unwrap()];
        let info = reader.next_frame(&mut data).unwrap();
        data.chunks_mut(3).for_each(|p| p.swap(0, 2));
        (data, info.width as usize, info.height as usize)
    }

    /// 裁块里条的左上角都在 (20, 12)
    fn stays(name: &str, kind: Kind, thick: i32, (fill, total): (i32, i32)) -> bool {
        let (data, w, h) = load(name);
        let mut bars = [HpBar {
            x: 20,
            y: 12,
            thick,
            fill,
            total,
            sure: true,
            kind,
            skill: None,
            shield: 0,
        }];
        doubt_covered(&Image::new(&data, w, h, 3), &mut bars);
        bars[0].sure
    }

    #[test]
    fn an_end_cut_aslant_is_doubtful() {
        let skill = Kind::Skill { active: true };
        assert!(!stays("end_under_cost_icon", Kind::Enemy, 8, (50, 126)));
        assert!(!stays("end_under_mouse", skill, 8, (90, 135)));
        // 右头是齐的，只是后面的背景有一道斜线
        assert!(stays("enemy_end_on_a_slope", Kind::Enemy, 8, (102, 113)));
    }

    #[test]
    fn an_end_under_a_dark_ring_is_doubtful() {
        assert!(!stays("end_under_ring", Kind::Enemy, 9, (61, 126)));
        assert!(stays("enemy_end_on_dark_red", Kind::Enemy, 8, (106, 113)));
    }

    #[test]
    fn a_head_under_an_operator_is_doubtful() {
        assert!(!stays("head_under_operator", Kind::Enemy, 9, (46, 126)));
        assert!(stays("enemy_by_a_pink_frame", Kind::Enemy, 8, (99, 113)));
    }

    #[test]
    fn an_operator_joined_to_something_blue_is_doubtful() {
        assert!(!stays(
            "head_joined_to_pillar",
            Kind::Operator,
            6,
            (102, 113)
        ));
        assert!(!stays("end_under_glow", Kind::Operator, 7, (90, 135)));
    }

    #[test]
    fn ground_seen_as_a_skill_bar_is_doubtful() {
        let ready = Kind::Skill { active: false };
        let active = Kind::Skill { active: true };
        assert!(!stays("camouflage_stripes", ready, 6, (106, 135)));
        assert!(!stays("ground_under_empty_slot", ready, 7, (114, 135)));
        // 底下很亮，透得发白的，还是技能条
        assert!(stays("skill_on_pale_ground", active, 8, (120, 135)));
    }

    #[test]
    fn two_ends_at_the_edge_of_a_dark_panel_are_doubtful() {
        let (data, w, h) = load("ends_under_dark_panel");
        let bar = |y: i32, kind: Kind| HpBar {
            x: 20,
            y,
            thick: 8,
            fill: 92,
            total: 150,
            sure: true,
            kind,
            skill: None,
            shield: 0,
        };
        let skill = bar(20, Kind::Skill { active: false });
        let mut bars = [bar(12, Kind::Operator), skill];
        doubt_covered(&Image::new(&data, w, h, 3), &mut bars);
        assert_eq!(bars.map(|b| b.sure), [false, false]);
        // 只有一条停在那里的，是它自己的血量
        let mut bars = [bar(12, Kind::Operator), HpBar { fill: 60, ..skill }];
        doubt_covered(&Image::new(&data, w, h, 3), &mut bars);
        assert!(bars[0].sure);
    }

    #[test]
    fn a_head_behind_a_blue_box_is_doubtful() {
        assert!(!stays("head_under_blue_box", Kind::Enemy, 8, (47, 113)));
    }

    #[test]
    fn a_tile_of_the_range_picture_is_doubtful() {
        assert!(!stays("range_tile", Kind::Enemy, 10, (15, 113)));
    }

    #[test]
    fn two_enemies_joined_by_a_step_are_doubtful() {
        assert!(!stays("two_joined_by_a_step", Kind::Enemy, 8, (100, 113)));
        assert!(!stays("two_low_enemies_joined", Kind::Enemy, 7, (41, 113)));
        assert!(!stays("two_joined_over_cells", Kind::Enemy, 6, (101, 106)));
        assert!(stays("head_under_pale_letter", Kind::Enemy, 8, (111, 113)));
        assert!(stays("full_enemy_over_letters", Kind::Enemy, 8, (113, 113)));
    }
}
