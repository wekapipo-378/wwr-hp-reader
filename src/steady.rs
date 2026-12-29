//! 从一张图读出所有的条：认出来、定好整条多长、再核对一遍。
//!
//! 核对是把图稍微柔化一点从头再读一次，两次对一对（2026-12-29 起）。画面稍微亮一点、压缩一下，
//! 同一条的读数就可能差一截：考卷原图错 0 条，换亮、暗、压缩、锐化、杂点五种样子考，有把握却错的
//! 有 24 条、假的却有把握的 14 条；两次对不上的标黄，就剩 12 条和 7 条，对的少 27 条（一共约 2800）。
//! 只改有没有把握，不加、不减、不改读数：把第二遍多认到的补进来，捡回 5 条要多出 11 条假的。

use crate::detect::{find_here_and_all, playing_width, HpBar, Image, Rect};
use crate::view::Adjust;

/// 一张图里读出来的。
pub struct Reading {
    /// 框里的、整张的，刚认出来的样子
    pub bars: Vec<HpBar>,
    pub screen: Vec<HpBar>,
    /// 定好整条多长以后的
    pub adjust: Adjust,
}

/// 读 `region` 里的条，核对过。
pub fn read(image: &Image, region: Rect) -> Reading {
    let (mut found, again) = std::thread::scope(|s| {
        let again = s.spawn(|| {
            let data = soften(image);
            read_once(&Image::new(&data, image.width, image.height, 3), region)
        });
        (read_once(image, region), again.join())
    });
    let again = again.expect("核对的那遍出错了");
    let near = (image.width as i32 * 3 / 1920).max(3);
    settle(&mut found.adjust.bars, &again.adjust.bars, near);
    found
}

/// 只读一遍，不核对。
pub fn read_once(image: &Image, region: Rect) -> Reading {
    let (bars, screen) = find_here_and_all(image, region);
    let size = (image.width as i32, image.height as i32);
    let wide = playing_width(image) as i32;
    let mut adjust = Adjust::playing(&bars, &screen, None, size, wide);
    adjust.find_shields(image);
    adjust.fill_up(image);
    adjust.confirm(image);
    adjust.complete(image, region);
    Reading {
        bars,
        screen,
        adjust,
    }
}

/// 每个像素掺一点四周的颜色（高斯模糊，半径 0.5）。
fn soften(image: &Image) -> Vec<u8> {
    const SIDE: f32 = 0.1065;
    const MIDDLE: f32 = 1.0 - 2.0 * SIDE;
    let (w, h) = (image.width, image.height);
    let mut data = Vec::with_capacity(w * h * 3);
    for y in 0..h {
        let rows = [y.saturating_sub(1), y, (y + 1).min(h - 1)];
        // 先上下掺好一列，再左右掺
        let column = |x: usize| {
            let [a, b, c] = rows.map(|y| image.bgr(x, y).map(f32::from));
            [0, 1, 2].map(|k| SIDE * (a[k] + c[k]) + MIDDLE * b[k])
        };
        let mut left = column(0);
        let mut here = left;
        for x in 0..w {
            let right = column((x + 1).min(w - 1));
            let soft = [0, 1, 2].map(|k| SIDE * (left[k] + right[k]) + MIDDLE * here[k]);
            data.extend(soft.map(|v| (v + 0.5) as u8));
            (left, here) = (here, right);
        }
    }
    data
}

/// 拿另一遍的结果核对 `bars`：没有这条，或者差过 `near` 个像素，就是没把握。
fn settle(bars: &mut [HpBar], again: &[HpBar], near: i32) {
    let far = |a: i32, b: i32| (a - b).abs() > near;
    let end = |b: &HpBar| b.x + b.fill;
    let same = |a: &HpBar, b: &HpBar| {
        a.kind == b.kind && (a.y - b.y).abs() <= 4 && a.x < end(b) + 3 && b.x < end(a) + 3
    };
    for b in bars.iter_mut().filter(|b| b.sure) {
        let off = |o: &&HpBar| (o.x - b.x).abs() + (end(o) - end(b)).abs();
        let other = again.iter().filter(|o| same(o, b)).min_by_key(off);
        b.sure =
            other.is_some_and(|o| !far(o.x, b.x) && !far(end(o), end(b)) && !far(o.total, b.total));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::detect::Kind;

    #[test]
    fn bars_that_change_between_looks_are_doubtful() {
        let bar = |x, fill| HpBar {
            x,
            y: 100,
            thick: 6,
            fill,
            total: 105,
            sure: true,
            kind: Kind::Enemy,
            skill: None,
            shield: 0,
        };
        let mut bars = [bar(100, 60), bar(300, 60), bar(500, 60), bar(700, 60)];
        // 差 2 像素算一样；差 6 像素、没认到、种类不同的都没把握
        let other = HpBar {
            kind: Kind::Operator,
            ..bar(700, 60)
        };
        settle(&mut bars, &[bar(101, 61), bar(300, 66), other], 3);
        assert_eq!(bars.map(|b| b.sure), [true, false, false, false]);
        assert_eq!(bars.map(|b| b.fill), [60; 4]);
    }

    #[test]
    fn softening_keeps_flat_color() {
        let data = [40, 90, 200].repeat(12);
        assert_eq!(soften(&Image::new(&data, 4, 3, 3)), data);
    }
}
