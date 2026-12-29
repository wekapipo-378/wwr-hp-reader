//! 干员血后面的白色护盾有多长。
//!
//! 2026-12-26 跟踪录像里两名干员量的：有护盾时整条代表「最大血量 + 护盾」，
//! 不管血加护盾有没有超过最大血量，蓝条都跟着缩短。

use super::verify::{Color, Strip};
use super::{median, tail, HpBar, Image, Kind};

/// 没暂停时护盾的颜色（蓝、绿、红），蓝条是 (223,188,112)
const WHITE: [f64; 3] = [221.0, 219.0, 190.0];
const BLUE_GREEN: f64 = 188.0;

/// 蓝条右边的护盾有几个像素，连交界糊掉的一两列；没有就是 0。
///
/// 刚掉血的白段更白（红色高一截），白字、鼠标、白地面的颜色也都对不上。
pub fn shield(image: &Image, bar: &HpBar) -> i32 {
    let clear = by_columns(image, bar);
    let blurred = by_tail(image, bar);
    if blurred >= clear + 3 {
        blurred
    } else {
        clear
    }
}

/// 画面暗、压得糊的时候，一列一列比不准：看右头那截白的整个是什么颜色。
///
/// 2026-12-28 量了四百多条右头有白段的：掉血的白段红和绿最多差 11，护盾差 14 以上。
fn by_tail(image: &Image, bar: &HpBar) -> i32 {
    let (end, room) = (bar.x + bar.fill, bar.total - bar.fill);
    if bar.kind != Kind::Operator || bar.thick < 5 || room < 3 {
        return 0;
    }
    let Some(line) = Strip::new(image, bar.y, bar.thick) else {
        return 0;
    };
    let Some(tail) = tail::find(|x| line.at(x), (bar.x, end), bar.total) else {
        return 0;
    };
    let middle = |xs: std::ops::Range<i32>| -> Color {
        let all: Vec<Color> = xs.filter_map(|x| line.at(x)).collect();
        [0, 1, 2].map(|k| median(all.iter().map(|c| c[k]).collect()))
    };
    let blue = middle(bar.x + bar.fill / 3..bar.x + 2 * bar.fill / 3);
    let white = middle((tail.from + tail.to) / 2..tail.to - 1);
    let bright = BLUE_GREEN / blue[1].max(1.0);
    let (less_red, more_blue) = (white[1] - white[2], white[0] - white[1]);
    let tinted = (14.0..=68.0).contains(&(less_red * bright))
        && (-15.0..=22.0).contains(&(more_blue * bright));
    let level = (190.0..=245.0).contains(&(white[1] * bright));
    if (tail.from - end).abs() <= 3 && tinted && level {
        (tail.to - end).min(room)
    } else {
        0
    }
}

fn by_columns(image: &Image, bar: &HpBar) -> i32 {
    let near = |v: i32| usize::try_from(v).ok();
    let (Some(x), Some(y)) = (near(bar.x), near(bar.y)) else {
        return 0;
    };
    let (thick, fill) = (bar.thick.max(1) as usize, bar.fill.max(1) as usize);
    let end = x + fill;
    if bar.kind != Kind::Operator || thick < 3 || y < 3 || y + thick >= image.height {
        return 0;
    }
    let edge = if thick >= 6 { 2 } else { 1 };
    let rows = y + edge..y + thick - edge;
    let mean = |x: usize, rows: std::ops::Range<usize>| {
        let (n, mut sum) = (rows.len() as f64, [0.0; 3]);
        for y in rows {
            let c = image.bgr(x, y);
            (0..3).for_each(|k| sum[k] += f64::from(c[k]) / n);
        }
        sum
    };
    let middle = |columns: Vec<[f64; 3]>| {
        [0, 1, 2].map(|k| {
            let mut v: Vec<f64> = columns.iter().map(|c| c[k]).collect();
            v.sort_by(f64::total_cmp);
            v[v.len() / 2]
        })
    };
    if end + 3 >= image.width {
        return 0;
    }
    let skip = usize::from(fill > 4);
    let columns = x + skip..end - skip;
    let blue = middle(columns.map(|x| mean(x, rows.clone())).collect());
    // 暂停的画面暗一半，都换算到没暂停时的亮度再比；蓝条的蓝和红抖得厉害，只看绿
    let bright = BLUE_GREEN / blue[1].max(1.0);
    let off = |c: [f64; 3]| {
        let far = |k: usize| (c[k] * bright - WHITE[k]).abs();
        far(0).max(far(1)).max(far(2))
    };
    let same = |x: &usize| off(mean(*x, rows.clone())) <= 30.0;
    let last = image.width.min(end + 25 * thick);
    let Some(start) = (end..last.min(end + 4)).find(same) else {
        return 0;
    };
    let long = (start..last).take_while(same).count();
    if long < 3.max(thick * 2 / 3) {
        return 0;
    }
    let inside = start..start + long;
    let color = middle(inside.clone().map(|x| mean(x, rows.clone())).collect());
    // 刚掉血的白段红和绿一样高，护盾的红低一截
    let tinted = |c: [f64; 3]| {
        let (less_red, more_blue) = ((c[1] - c[2]) * bright, (c[0] - c[1]) * bright);
        (18.0..=46.0).contains(&less_red) && (-15.0..=22.0).contains(&more_blue)
    };
    // 上面也是这个颜色的，是一大片浅色背景
    let above = inside.filter(|x| {
        let c = mean(*x, y - 3..y - 1);
        off(c) <= 26.0 && tinted(c)
    });
    if off(color) > 20.0 || !tinted(color) || 2 * above.count() > long {
        return 0;
    }
    (start + long - end) as i32
}
