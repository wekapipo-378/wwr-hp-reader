//! 从单张截图读敌人血量：真实录像裁的小块 + 画出来的血条。

use hp_reader::detect::{
    confirm, confirm_ends, confirm_enemies, fades_out, fill_at, fill_from_drag, find_here_and_all,
    find_hp_bars, find_long, half_columns, in_bullet_time, is_pattern, kind_of, long_total,
    playing_width, pull_bar, HpBar, Image, Kind, Rect, Skill,
};
use hp_reader::keys::Hotkey;
use hp_reader::recolor::{correct, Kept};
use hp_reader::steady::read_once;
use hp_reader::view::{
    box_from_drag, chosen_by, filled_by, length_at_scale, margin, parse_fulls, parse_scale,
    place_labels, place_texts, search, selected_text, split, summary, view_box, zoom_to_fit,
    Adjust, Camera, Full, Group, Lean, Part,
};

const ORANGE: [u8; 3] = [54, 104, 221];
const ALL: Rect = Rect {
    x: 0,
    y: 0,
    w: 9999,
    h: 9999,
};

struct Pic {
    data: Vec<u8>,
    w: usize,
    h: usize,
}

impl Pic {
    fn plain(w: usize, h: usize, color: [u8; 3]) -> Self {
        Self {
            data: color.repeat(w * h),
            w,
            h,
        }
    }

    /// 灰地面上画一条血条，左上角在 (40, 30)，粗 6。
    fn bar(fill: usize, total: usize) -> Self {
        let mut p = Self::plain(260, 80, [120; 3]);
        p.paint(40, 30, total, 6, [79; 3]);
        p.paint(40, 30, fill, 6, ORANGE);
        p
    }

    /// 真实录像裁的小块，和 Python 版共用。
    fn load(name: &str) -> Self {
        let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/images");
        let file = std::fs::File::open(format!("{dir}/{name}.png")).unwrap();
        let mut reader = png::Decoder::new(std::io::BufReader::new(file))
            .read_info()
            .unwrap();
        let mut data = vec![0; reader.output_buffer_size().unwrap()];
        let info = reader.next_frame(&mut data).unwrap();
        assert_eq!(info.color_type, png::ColorType::Rgb);
        data.as_chunks_mut::<3>()
            .0
            .iter_mut()
            .for_each(|p| p.swap(0, 2));
        Self {
            data,
            w: info.width as usize,
            h: info.height as usize,
        }
    }

    fn paint(&mut self, x: usize, y: usize, w: usize, h: usize, color: [u8; 3]) {
        for row in y..y + h {
            for col in x..x + w {
                let i = (row * self.w + col) * 3;
                self.data[i..i + 3].copy_from_slice(&color);
            }
        }
    }

    fn resized(&self, scale: usize, dim: f64) -> Self {
        let (w, h) = (self.w * scale, self.h * scale);
        let mut data = Vec::new();
        for y in 0..h {
            for x in 0..w {
                let i = (y / scale * self.w + x / scale) * 3;
                data.extend(
                    self.data[i..i + 3]
                        .iter()
                        .map(|v| (f64::from(*v) * dim) as u8),
                );
            }
        }
        Self { data, w, h }
    }

    fn above(mut self, other: &Self) -> Self {
        assert_eq!(self.w, other.w);
        self.data.extend(&other.data);
        self.h += other.h;
        self
    }

    fn read(&self, region: Rect) -> Vec<HpBar> {
        find_hp_bars(&Image::new(&self.data, self.w, self.h, 3), region)
    }

    fn one(&self) -> HpBar {
        let bars = self.read(ALL);
        assert_eq!(bars.len(), 1, "{bars:?}");
        bars[0]
    }
}

fn rect(x: i32, y: i32, w: i32, h: i32) -> Rect {
    Rect { x, y, w, h }
}

fn percents(bars: &[HpBar]) -> Vec<i32> {
    bars.iter().map(HpBar::percent).collect()
}

#[test]
fn real_bars() {
    // 半绿半暗的地面（总长 104）；暂停、画面暗一半；快没血
    for (name, percent) in [("grass", 62), ("paused", 18), ("low", 10)] {
        // 有的边上还露着干员的条
        let mut bars = Pic::load(name).read(ALL);
        bars.retain(|b| b.kind == Kind::Enemy);
        assert_eq!(bars.len(), 1, "{name}: {bars:?}");
        let got = bars[0].percent();
        assert!((got - percent).abs() <= 4, "{name}: {got}");
    }
}

#[test]
fn unclear_right_end_is_not_called_sure() {
    // 很暗的格子上空槽和地面混在一起，真实总长 113：可以量不准，不能说有把握
    let bar = Pic::load("dark_tile").one();
    assert!((bar.fill - 60).abs() <= 2);
    assert!(!bar.sure);
}

#[test]
fn no_bar_in_picture() {
    // 里面有条干员的，不能当成敌人
    let bars = Pic::load("no_bar").read(ALL);
    assert!(bars.iter().all(|b| b.kind == Kind::Operator), "{bars:?}");
    assert!(Pic::plain(200, 60, [120; 3]).read(ALL).is_empty());
    let mut ground = Pic::plain(260, 80, [120; 3]);
    ground.paint(40, 20, 100, 40, ORANGE); // 橙色地面
    assert!(ground.read(ALL).is_empty());
}

#[test]
fn total_is_measured_per_bar() {
    for total in [94, 104, 113] {
        for fill in [6, 40, 80] {
            let bar = Pic::bar(fill, total).one();
            assert_eq!((bar.x, bar.y, bar.fill), (40, 30, fill as i32));
            assert!((bar.total - total as i32).abs() <= 1 && bar.sure, "{bar:?}");
        }
    }
}

#[test]
fn just_lost_white_part_is_not_counted() {
    let mut pic = Pic::bar(30, 100);
    pic.paint(70, 30, 20, 6, [190; 3]);
    let bar = pic.one();
    assert_eq!((bar.fill, bar.total), (30, 100));
}

#[test]
fn any_size_and_paused() {
    for scale in [1, 2, 3] {
        for dim in [1.0, 0.5] {
            assert_eq!(Pic::bar(50, 100).resized(scale, dim).one().percent(), 50);
        }
    }
}

#[test]
fn screen_shot_with_four_bytes_per_pixel() {
    let pic = Pic::bar(50, 100);
    let data: Vec<u8> = pic
        .data
        .chunks(3)
        .flat_map(|p| [p[0], p[1], p[2], 0])
        .collect();
    let bars = find_hp_bars(&Image::new(&data, pic.w, pic.h, 4), ALL);
    assert_eq!(bars, pic.read(ALL));
}

#[test]
fn region_only_picks_bars_that_start_inside() {
    let pic = Pic::bar(30, 100).above(&Pic::bar(70, 100));
    assert_eq!(percents(&pic.read(ALL)), [30, 70]);
    // 框得比血条窄，照样量得出总长
    assert_eq!(percents(&pic.read(rect(30, 20, 50, 30))), [30]);
    // 框的右边线压在橙红段中间，也不能把它切短
    assert_eq!(percents(&pic.read(rect(30, 100, 40, 30))), [70]);
    assert!(pic.read(rect(150, 0, 60, 60)).is_empty());
    assert!(pic.read(rect(-50, -50, 20, 20)).is_empty());
}

#[test]
fn bars_touching_the_picture_edge_do_not_crash() {
    for (x, y) in [(0, 0), (200, 0), (257, 74), (0, 74), (254, 30)] {
        let mut pic = Pic::plain(260, 80, [120; 3]);
        pic.paint(x, y, 40.min(260 - x), 6, ORANGE);
        pic.read(ALL);
    }
}

#[test]
fn bar_hidden_by_next_bar_is_unsure() {
    let mut pic = Pic::bar(30, 100);
    pic.paint(100, 30, 40, 6, ORANGE); // 另一条压在它的空槽上
    let first = pic.read(ALL)[0];
    assert_eq!(first.fill, 30);
    assert!(!first.sure);
}

#[test]
fn stacked_bars_are_told_apart() {
    // 2026-12-25 用户截图：两条叠在一起、颜色连成一块，以前两条都漏
    let bars = Pic::load("stacked").read(ALL);
    let left: Vec<i32> = bars.iter().map(|b| b.x).collect();
    assert_eq!(bars.len(), 2, "{bars:?}");
    assert!(
        (left[0] - 15).abs() <= 2 && (left[1] - 41).abs() <= 2,
        "{bars:?}"
    );
    assert!(bars.iter().all(|b| !b.sure), "挤在一起的不能说有把握");

    let mut pic = Pic::bar(30, 100);
    pic.paint(64, 35, 100, 6, [79; 3]);
    pic.paint(64, 35, 50, 6, ORANGE);
    let bars = pic.read(ALL);
    let fills: Vec<_> = bars.iter().map(|b| (b.x, b.fill, b.sure)).collect();
    assert_eq!(fills, [(40, 30, false), (64, 50, false)]);
}

#[test]
fn bars_drawn_5_and_7_pixels_thick_in_one_picture() {
    // 视频缩放后同一画面里粗细会差 2 像素，以前粗的那条会漏
    let mut pic = Pic::plain(260, 160, [120; 3]);
    for (y, thick, fill) in [(20, 5, 80), (60, 5, 60), (100, 7, 70)] {
        pic.paint(40, y, 90, thick, [79; 3]);
        pic.paint(40, y, fill, thick, ORANGE);
    }
    let bars = pic.read(ALL);
    assert_eq!(
        bars.iter().map(|b| b.fill).collect::<Vec<_>>(),
        [80, 60, 70]
    );
}

#[test]
fn uneven_right_end_is_still_one_bar() {
    // 2026-12-25 用户日志：上下几行的右端差 3 像素，同一条被读成 61% 和 64% 两条
    let mut pic = Pic::plain(260, 80, [120; 3]);
    pic.paint(40, 24, 100, 6, [79; 3]);
    pic.paint(40, 24, 34, 6, ORANGE);
    pic.paint(66, 30, 100, 6, [79; 3]);
    pic.paint(66, 30, 62, 3, ORANGE);
    pic.paint(66, 33, 65, 3, ORANGE);
    let bars = pic.read(ALL);
    let ends: Vec<_> = bars.iter().map(|b| (b.x, b.fill)).collect();
    assert_eq!(ends, [(40, 34), (66, 65)], "{bars:?}");

    // 特效盖住右边一块、只露出上面几行：也是一条，按长的算
    pic.paint(119, 33, 5, 3, [150, 190, 240]);
    let bars = pic.read(ALL);
    let ends: Vec<_> = bars.iter().map(|b| (b.x, b.fill)).collect();
    assert_eq!(ends, [(40, 34), (66, 62)], "{bars:?}");
}

fn hp(fill: i32, total: i32, sure: bool) -> HpBar {
    HpBar {
        x: 40,
        y: 30,
        thick: 6,
        fill,
        total,
        sure,
        kind: Kind::Enemy,
        skill: None,
        shield: 0,
    }
}

#[test]
fn percent_never_rounds_to_zero_or_over_100() {
    assert_eq!(hp(1, 300, true).percent(), 1);
    assert_eq!(hp(95, 94, true).percent(), 100);
}

#[test]
fn dragging_the_right_end_changes_percent() {
    let mut one = adjust(vec![hp(50, 100, false)]);
    assert_eq!(labels(&one), ["50%?"]);
    one.drag(0, Part::Right, 165.2);
    assert_eq!(labels(&one), ["40%"]);
    one.drag(0, Part::Right, 0.0); // 不会比剩下的血还短
    assert_eq!(labels(&one), ["100%"]);
}

/// 故意不是 16:9、16:10：下面的长度是随手写的，别被换成标准长度。
const SCREEN: (i32, i32) = (1920, 1000);

fn full(name: &str, most: u64) -> Full {
    Full {
        name: name.into(),
        most,
    }
}

fn near(bars: Vec<HpBar>, screen: &[HpBar]) -> Adjust {
    Adjust::new(&bars, screen, None, SCREEN)
}

/// 框外没有别的血条
fn adjust(bars: Vec<HpBar>) -> Adjust {
    near(bars, &[])
}

fn labels(a: &Adjust) -> Vec<String> {
    // 误差另外测
    // 带误差的只比到整数，小数和误差另有测试
    let one = |i: usize| match a.label(i) {
        text if text.contains('±') => {
            // 没看清的只用颜色表示，这里写成「?」好认
            let mark = if a.bars[i].sure { "" } else { "?" };
            format!("{}%{mark}", a.bars[i].percent())
        }
        text => text,
    };
    (0..a.bars.len()).map(one).collect()
}

#[test]
fn unclear_bars_use_the_length_of_clear_ones() {
    // 用户 2026-12-25 的截图：两条绿的 88，其他各量各的有 65、78、96
    let mut a = adjust(vec![
        hp(51, 78, false),
        hp(64, 65, false),
        hp(80, 96, false),
        hp(74, 88, true),
        hp(70, 88, true),
    ]);
    assert_eq!(labels(&a), ["58%?", "73%?", "91%?", "84%", "80%"]);
    // 知道多长了，拖右头长度不变，左头跟着走（2026-12-27 用户要求：和左头一样能左右拖）
    a.drag(0, Part::Right, 40.0 + 88.0 + 10.0);
    assert_eq!((a.bars[0].x, a.bars[0].fill, a.bars[0].total), (50, 41, 88));
    a.drag(0, Part::Right, 40.0 + 88.0);
    assert_eq!(labels(&a)[0], "58%?");
}

#[test]
fn common_length_ignores_the_odd_big_enemy() {
    let length = |sure: &[i32]| {
        let mut bars: Vec<HpBar> = sure.iter().map(|t| hp(20, *t, true)).collect();
        bars.push(hp(10, 60, false));
        adjust(bars).bars.pop().unwrap().total
    };
    assert_eq!(length(&[113, 94, 95, 95]), 95);
    assert_eq!(length(&[113, 95]), 95); // 分不出谁多时当普通敌人
    assert_eq!(length(&[113, 112, 95]), 112);
    // 橙红只有一小点的可能是碎块，不当标准
    let speck = adjust(vec![hp(2, 92, true), hp(52, 104, false)]);
    assert_eq!(labels(&speck), ["2%", "50%?"]);
    // 橙红段比统一长度还长：肯定是大敌人，用自己量的
    let big = adjust(vec![hp(50, 94, true), hp(105, 113, false)]);
    assert_eq!(labels(&big), ["53%", "93%?"]);
}

#[test]
fn small_box_uses_clear_bars_outside_it() {
    // 用户 2026-12-25 的截图：框里都没看清，左边那条自己猜成 116，框外两条看清的是 180、178
    let boxed = || vec![hp(74, 116, false), hp(112, 173, false)];
    let screen = [hp(108, 180, true), hp(93, 178, true)];
    let mut a = near(boxed(), &screen);
    assert_eq!(labels(&a), ["42%?", "63%?"]);
    a.drag(0, Part::Right, 40.0 + 185.0); // 框外看清了的也算知道多长：不会变长
    assert_eq!(a.bars[0].total, 178);

    // 别的视频里的血条粗细差很多，不能拿来参照
    let other = HpBar {
        thick: 14,
        ..hp(200, 300, true)
    };
    assert_eq!(labels(&near(boxed(), &[other])), ["64%?", "65%?"]);
}

#[test]
fn clear_bar_much_longer_than_the_rest_is_doubted() {
    // 同一张截图：压在干员血条上的那条量成了 229
    let screen = [hp(54, 229, true), hp(108, 180, true), hp(93, 178, true)];
    assert_eq!(
        labels(&near(screen.to_vec(), &screen)),
        ["30%?", "61%", "52%"] // 180 那条也按 178 算，同一种的都一样长
    );
    assert_eq!(labels(&near(screen[..1].to_vec(), &screen)), ["30%?"]);
    // 只有两条也一样，长的那条不信
    let two = near(screen[..2].to_vec(), &screen[..2]);
    assert_eq!(labels(&two), ["30%?", "60%"]);
    // 长两成的也按普通长度，标成没把握（2026-12-27 用户定的）
    let big = [hp(50, 113, true), hp(50, 95, true), hp(20, 95, true)];
    assert_eq!(labels(&near(big.to_vec(), &big)), ["53%?", "53%", "21%"]);
}

#[test]
fn bar_that_looks_thicker_is_still_found() {
    // 同一张截图：别的约 9 像素粗，压在干员血条上的那条 12
    let mut pic = Pic::plain(400, 200, [120; 3]);
    for (y, thick, fill) in [(30, 9, 140), (80, 9, 120), (130, 12, 54)] {
        pic.paint(40, y, 160, thick, [79; 3]);
        pic.paint(40, y, fill, thick, ORANGE);
    }
    let fills: Vec<i32> = pic.read(ALL).iter().map(|b| b.fill).collect();
    assert_eq!(fills, [140, 120, 54]);
}

#[test]
fn only_the_first_dragged_bar_sets_an_unknown_length() {
    let mut a = adjust(vec![
        hp(47, 60, false),
        hp(20, 70, false),
        hp(30, 80, false),
    ]);
    assert_eq!(labels(&a), ["78%?", "29%?", "38%?"]);
    a.drag(0, Part::Right, 40.0 + 90.0);
    a.drag(0, Part::Right, 40.0 + 94.0); // 同一条接着微调，其他还是跟着
    assert_eq!(labels(&a), ["50%", "21%?", "32%?"]);
    a.drag(1, Part::Right, 40.0 + 98.0); // 知道多长了，别的只能挪，不会变长
    assert_eq!((a.bars[1].x, a.bars[1].fill, a.bars[1].total), (44, 16, 94));
    a.drag(1, Part::Right, 40.0 + 94.0);
    a.drag(0, Part::Right, 40.0 + 100.0); // 带头的那条还能接着调
    assert_eq!(labels(&a), ["47%", "20%?", "30%?"]);
}

#[test]
fn selection_box() {
    assert_eq!(
        box_from_drag((100, 80), (20, 30)),
        Some(rect(20, 30, 80, 50))
    );
    assert_eq!(box_from_drag((10, 10), (12, 60)), None);
}

#[test]
fn view_keeps_right_end_visible_and_stays_on_screen() {
    let v = view_box(rect(30, 20, 50, 30), &[hp(30, 100, true)], 260, 80);
    assert!(v.x + v.w >= 140 && v.y + v.h <= 80);
    assert_eq!(
        view_box(rect(0, 0, 260, 80), &[], 260, 80),
        rect(0, 0, 260, 80)
    );
    assert_eq!(zoom_to_fit(rect(0, 0, 10, 10), (1100, 640)), 8.0);
    assert_eq!(zoom_to_fit(rect(0, 0, 2200, 640), (1100, 640)), 0.5);
}

#[test]
fn only_speaks_when_nothing_was_found() {
    assert_eq!(summary(&[]), "没找到血条");
    assert_eq!(summary(&[hp(1, 2, false), hp(1, 2, true)]), "");
}

#[test]
fn margin_grows_as_the_bar_gets_shorter() {
    // 就是 1 个像素占百分之几，和剩多少血无关
    assert_eq!(margin(&hp(39, 100, true)), 1.0);
    assert_eq!(margin(&hp(75, 100, true)), 1.0);
    assert_eq!(margin(&hp(20, 50, true)), 2.0);
    assert_eq!(margin(&hp(100, 400, true)), 0.25);
    let a = adjust(vec![hp(39, 94, true), hp(39, 94, false)]);
    assert_eq!(
        (a.label(0), a.label(1)),
        ("41.5%±1.1".into(), "41.5%±1.1".into())
    );
}

#[test]
fn bars_at_the_screen_edge_are_marked() {
    let at = |x: i32, y: i32| HpBar {
        x,
        y,
        ..hp(39, 94, true)
    };
    let bars = vec![
        at(0, 500),
        at(1850, 500),
        at(500, 1074),
        at(500, 0),
        at(500, 500),
    ];
    let mut a = near(bars, &[]);
    for i in 0..4 {
        assert_eq!((a.label(i).as_str(), a.remark(i)), ("41.5%", Some("贴边")));
    }
    assert_eq!(a.label(4), "41.5%±1.1");
    a.drag(0, Part::Right, 78.0);
    assert_eq!((a.label(0).as_str(), a.remark(0)), ("41.5%", Some("贴边"))); // 拖过也还是可能不准
                                                                             // 套上别人的长度后才伸出屏幕的，也要标
    let short = HpBar {
        total: 90,
        sure: false,
        ..at(1820, 500)
    };
    let a = near(vec![short, hp(39, 120, true)], &[]);
    assert_eq!((a.label(0).as_str(), a.remark(0)), ("32.5%", Some("贴边")));
}

#[test]
fn reads_typed_monsters() {
    let monster = |name: &str, most| Full {
        name: name.into(),
        most,
    };
    let (found, bad) =
        parse_fulls("大盾 10000\r\n\r\n机甲2：12,000\r\n源石虫\r\n550\r\n怪　1.5\r\n空 0\r\n");
    let want = [
        monster("大盾", 10000),
        monster("机甲2", 12000),
        monster("", 550),
    ];
    assert_eq!(found, want);
    assert_eq!(bad, [4, 6, 7]);
}

#[test]
fn clicking_orange_finds_both_ends() {
    let mut p = Pic::bar(40, 94);
    let image = |p: &Pic, x, y| fill_at(&Image::new(&p.data, p.w, p.h, 3), x, y, Some(6));
    let bar = Rect {
        x: 40,
        y: 30,
        w: 40,
        h: 6,
    };
    assert_eq!(image(&p, 60, 33), Some(bar));
    assert_eq!(image(&p, 41, 29), Some(bar)); // 点偏一点也认
    assert_eq!(image(&p, 110, 33), None); // 空槽
                                          // 点在发暗的边上，也要量出整条
    let mut soft = Pic::bar(40, 94);
    soft.paint(43, 36, 20, 1, [50, 70, 130]);
    let edge = image(&soft, 50, 36).unwrap();
    assert_eq!((edge.x, edge.w), (40, 40));
    // 另一条压在下面、错开：点哪条露出来的地方就是哪条
    p.paint(60, 34, 60, 6, ORANGE);
    let upper = image(&p, 45, 32).unwrap();
    assert_eq!((upper.x, upper.w, upper.h), (40, 40, 6));
    let lower = image(&p, 110, 37).unwrap();
    assert_eq!((lower.x, lower.w, lower.h), (60, 60, 6));
    // 一大片橙色的地面不是血条
    let ground = Pic::plain(260, 80, ORANGE);
    assert_eq!(image(&ground, 60, 33), None);
}

#[test]
fn dragged_box_stays_on_its_row() {
    let mut p = Pic::bar(60, 94);
    // 下面还有一条，鼠标歪下去也不能跳过去
    p.paint(40, 44, 94, 6, [79; 3]);
    p.paint(40, 44, 60, 6, ORANGE);
    let image = Image::new(&p.data, p.w, p.h, 3);
    // 按在橙色上、按在左边一点的空地上，都定在第一条
    for from in [41.0, 33.0] {
        for to in [60.0, 80.0, 100.0] {
            let got = fill_from_drag(&image, (from, 33.0), to, Some(6), 6);
            assert_eq!((got.y, got.h), (30, 6), "{from} {to}");
            assert_eq!((got.x, got.w), (from as i32, (to - from) as i32));
        }
    }
    // 从右往左拖也一样；全在空地上就以按下的那一行为中
    assert_eq!(fill_from_drag(&image, (99.0, 47.0), 40.0, Some(6), 6).y, 44);
    assert_eq!(fill_from_drag(&image, (150.0, 70.0), 200.0, None, 6).y, 67);
}

#[test]
fn added_bar_uses_the_common_length() {
    let fill = |x, w| Rect { x, y: 90, w, h: 6 };
    let mut a = Adjust::new(&[hp(38, 95, true)], &[], None, SCREEN);
    assert_eq!(
        (a.length(), a.add(fill(10, 19), (Kind::Enemy, None))),
        (Some(95), 1)
    );
    assert_eq!((a.bars[1].total, a.label(1).as_str()), (95, "20.0%±1.1"));
    // 改两头只动剩下的血，整条长度不变
    a.drag(1, Part::Fill, 10.0 + 57.0);
    assert_eq!((a.bars[1].fill, a.bars[1].total), (57, 95));
    a.drag(1, Part::Left, 29.0);
    assert_eq!((a.bars[1].x, a.bars[1].fill, a.bars[1].total), (29, 38, 95));
    a.drag(1, Part::Left, 500.0); // 不会拖过橙红段右端
    assert_eq!((a.bars[1].x, a.bars[1].fill), (66, 1));
    // 满血的往左拖：整条长度不变，左头拖不过去（2026-12-26 用户截图 14）
    let mut c = Adjust::new(&[hp(94, 95, true)], &[], None, SCREEN);
    let (x, end) = (c.bars[0].x, c.bars[0].x + 94);
    c.drag(0, Part::Left, f64::from(x) - 12.0);
    assert_eq!(
        (c.bars[0].x, c.bars[0].fill, c.bars[0].total),
        (end - 95, 95, 95)
    );
    // 橙红段拖过头，只到整条的头，不会撑长
    a.drag(1, Part::Fill, 66.0 + 130.0);
    assert_eq!(a.bars[1].fill, 95);
    a.drag(1, Part::Fill, 66.0 + 19.0);
    assert_eq!(a.bars[1].total, 95);
    // 一条都没有时先按粗细估，拖右端定下长度，后面补的跟着用
    let mut b = Adjust::new(&[], &[], None, SCREEN);
    b.add(fill(10, 30), (Kind::Enemy, None));
    assert_eq!((b.length(), b.bars[0].total), (None, 90));
    b.drag(0, Part::Right, 110.0);
    b.add(fill(200, 50), (Kind::Enemy, None));
    assert_eq!((b.length(), b.bars[1].total), (Some(100), 100));
}

#[test]
fn a_typed_length_moves_every_bar_of_that_kind() {
    let bars = vec![
        hp(38, 95, true),
        hp(38, 80, false),
        hp(38, 113, true),
        hp(38, 80, false),
    ];
    let mut a = Adjust::new(&bars, &[], None, SCREEN);
    a.drag(3, Part::Right, 40.0 + 95.0); // 知道多长，不会变长
    let totals = |a: &Adjust| a.bars.iter().map(|b| b.total).collect::<Vec<_>>();
    assert_eq!(totals(&a), [95, 95, 95, 95]);
    // 右键一条填整条长度，同一种的一起变；填错了再填一次就回来
    for typed in [90, 100] {
        a.set_kind_length(0, typed);
        assert_eq!(totals(&a), [typed; 4]);
    }
}

#[test]
fn last_length_is_used_only_when_nothing_is_clear() {
    let new = |bar| Adjust::new(&[bar], &[], Some(120), SCREEN);
    let a = new(hp(38, 80, false));
    assert_eq!((a.length(), a.label(0).as_str()), (Some(120), "31.7%±0.8"));
    assert_eq!(new(hp(38, 95, true)).length(), Some(95));
}

/// 盖一笔「PAUSE」那样半透明的白，两边各糊一列。
fn letter(p: &mut Pic, from: usize, to: usize) {
    for y in 5..70 {
        for x in from..to {
            let alpha = if x == from || x + 1 == to { 0.5 } else { 1.0 };
            for v in &mut p.data[(y * p.w + x) * 3..][..3] {
                let old = f64::from(*v);
                *v = (old + alpha * (old * 0.48 + 137.0 - old)) as u8;
            }
        }
    }
}

#[test]
fn bar_under_pause_letters_stays_one_bar() {
    // 2-5 的截图：血条被 P 盖住，原来断成 43 和 6 两截
    let bar = Pic::load("under_pause").one();
    assert!((66..=68).contains(&bar.fill), "{bar:?}");
    let a = Adjust::new(&[bar], &[], Some(104), SCREEN);
    assert!(
        ["64%?", "65%?"].contains(&labels(&a)[0].as_str()),
        "{bar:?}"
    );

    let paused = |fill| Pic::bar(fill, 94).resized(1, 0.5);
    // 盖在中间、盖住左端、盖住橙红段的右端、盖两笔
    for strokes in [
        &[(60, 76)][..],
        &[(32, 48)],
        &[(92, 108)],
        &[(50, 66), (80, 96)],
    ] {
        let mut p = paused(60);
        strokes.iter().for_each(|(a, b)| letter(&mut p, *a, *b));
        let bar = p.one();
        assert!((bar.x - 40).abs() <= 2, "{strokes:?} {bar:?}");
        assert!((bar.fill - 60).abs() <= 3, "{strokes:?} {bar:?}");
    }
}

#[test]
fn letters_do_not_join_two_bars() {
    // 字底下是空槽，右边是另一条
    let mut p = Pic::plain(360, 80, [120; 3]);
    for x in [40, 150] {
        p.paint(x, 30, 94, 6, [79; 3]);
        p.paint(x, 30, 40, 6, ORANGE);
    }
    let mut p = p.resized(1, 0.5);
    letter(&mut p, 76, 152);
    let fills: Vec<_> = p.read(ALL).iter().map(|b| (b.x, b.fill)).collect();
    assert_eq!(fills.len(), 2, "{fills:?}");
    assert!(
        (fills[0].1 - 40).abs() <= 3 && (fills[1].0 - 150).abs() <= 2,
        "{fills:?}"
    );
}

#[test]
fn two_bars_joined_into_one_line_are_split() {
    // 2026-12-26 用户截图：两条几乎同一行，连成 131 像素，比整条 94 还长
    let joined = |dx: usize, dy: usize| {
        let mut p = Pic::plain(360, 100, [120; 3]);
        for (x, y, fill) in [(40, 30, 84), (40 + dx, 30 + dy, 82), (240, 70, 50)] {
            p.paint(x, y, 94, 6, [79; 3]);
            p.paint(x, y, fill, 6, ORANGE);
        }
        p
    };
    for dim in [1.0, 0.5] {
        for (dx, dy) in [(48, 1), (48, 2), (20, 4), (12, 3)] {
            let bars = joined(dx, dy).resized(1, dim).read(ALL);
            let got: Vec<_> = bars.iter().map(|b| (b.x, b.fill)).collect();
            assert_eq!(got.len(), 3, "{dx} {dy} {dim} {got:?}");
            let near = |x: i32, fill: i32| {
                got.iter()
                    .any(|g| (g.0 - x).abs() <= 1 && (g.1 - fill).abs() <= 1)
            };
            assert!(
                near(40, 84) && near(40 + dx as i32, 82),
                "{dx} {dy} {dim} {got:?}"
            );
        }
    }
}

#[test]
fn single_bar_with_blurred_corners_stays_one() {
    // 录像压缩会把一条血条的角磨糊，颜色还是差不多，不能当成两条
    let mut p = Pic::bar(60, 94);
    p.paint(40, 35, 6, 1, [90, 118, 205]);
    p.paint(92, 30, 8, 1, [90, 118, 205]);
    let bars = p.read(ALL);
    assert_eq!(bars.len(), 1, "{:?}", percents(&bars));
}

#[test]
fn game_length_comes_from_ui_scale() {
    // 量过的：100% 是 104～105，90% 是 94～95
    assert_eq!(length_at_scale(100, (1920, 1080)), 105);
    assert_eq!(length_at_scale(90, (1920, 1080)), 94);
    assert_eq!(length_at_scale(100, (1920, 1200)), 105);
    assert_eq!(length_at_scale(100, (2560, 1440)), 139);
    assert_eq!(parse_scale(" 90 "), Some(90));
    for bad in ["", "9", "900", "九十"] {
        assert_eq!(parse_scale(bad), None);
    }

    let totals = |a: &Adjust| a.bars.iter().map(|b| b.total).collect::<Vec<_>>();
    let new = || {
        let bars = vec![hp(38, 80, false), hp(20, 60, false)];
        Adjust::new(&bars, &[], Some(104), SCREEN)
    };
    let mut a = new();
    assert_eq!(totals(&a), [104, 104]);
    // 按缩放算好了，右端拖不动
    let end = f64::from(a.bars[0].x + 125);
    a.drag(0, Part::Right, end);
    assert_eq!((totals(&a), a.length()), (vec![104, 104], Some(104)));

    // 只看清了一条长的：都按缩放算；窗口小、缩放填错时仍以量到的为准
    let with_clear = |clear| {
        let bars = vec![hp(38, clear, true), hp(20, 60, false)];
        totals(&Adjust::new(&bars, &[], Some(104), SCREEN))
    };
    assert_eq!(with_clear(125), [104, 104]);
    assert_eq!(with_clear(94), [94, 94]);
    assert_eq!(with_clear(114), [114, 114]);
    // 量的差几个像素：普通敌人直接用按缩放算的
    assert_eq!(with_clear(101), [104, 104]);
    assert_eq!(with_clear(107), [104, 104]);
}

#[test]
fn labels_never_cover_each_other() {
    let hit = |a: (i32, i32, i32, i32), b: (i32, i32, i32, i32)| {
        a.0 < b.2 && b.0 < a.2 && a.1 < b.3 && b.1 < a.3
    };
    // 只有一条：写在左边；贴着左边就写在右边
    let one = |x| place_labels(&[(x, 100, x + 200, 114)], &[(20, 18)], (900, 300))[0];
    assert_eq!((one(50).area, one(50).moved), ((27, 98, 47, 116), false));
    assert_eq!((one(5).area, one(5).moved), ((209, 98, 229, 116), false));
    // 十条挤在一起
    let bars: Vec<_> = (0..10)
        .map(|i| (300 + 5 * i, 100 + 6 * i, 510 + 5 * i, 114 + 6 * i))
        .collect();
    let labels = place_labels(&bars, &[(24, 18); 10], (900, 300));
    for (i, l) in labels.iter().enumerate() {
        assert!(l.area.0 >= 0 && l.area.1 >= 0 && l.area.2 <= 900 && l.area.3 <= 300);
        assert!(
            labels[..i].iter().all(|o| !hit(o.area, l.area)),
            "{labels:?}"
        );
        assert!(bars.iter().all(|b| !hit(*b, l.area)), "{labels:?}");
    }
    assert!(labels.iter().any(|l| l.moved));
}

#[test]
fn zooming_keeps_the_point_under_the_mouse() {
    let whole = Rect {
        x: 100,
        y: 200,
        w: 400,
        h: 100,
    };
    let mut c = Camera::new(whole, (800, 300));
    assert!((c.zoom() - 2.0).abs() < 1e-9);
    // 上下多出来的地方平分
    assert_eq!(
        (c.to_window(100, 200), c.to_window(500, 300)),
        ((0, 50), (800, 250))
    );
    let before = c.to_shot((600, 150));
    c.zoom_at((600, 150), 4.0);
    let after = c.to_shot((600, 150));
    assert!((before.0 - after.0).abs() < 1e-6 && (before.1 - after.1).abs() < 1e-6);
    // 挪不出画面，也放不过头、缩不过头
    c.pan(-99999, 0);
    assert_eq!(c.to_window(500, 250).0, 800);
    c.pan(99999, 0);
    assert_eq!(c.to_window(100, 250).0, 0);
    c.zoom_at((0, 0), 99.0);
    assert!((c.zoom() - 16.0).abs() < 1e-9);
    let v = c.visible();
    assert!(v.w <= 51 && v.h <= 20 && v.x >= 100 && v.y >= 200);
    c.zoom_at((0, 0), -99.0);
    assert!((c.zoom() - 2.0).abs() < 1e-9 && c.visible() == whole);
    // 窗口拉大：看全的还是看全，放大过的倍数不变
    c.resize((1600, 600));
    assert!((c.zoom() - 4.0).abs() < 1e-9);
    c.zoom_at((800, 300), 2.0);
    let zoom = c.zoom();
    c.resize((1200, 600));
    assert!((c.zoom() - zoom).abs() < 1e-9);
}

#[test]
fn hotkeys_are_written_and_read_back() {
    let key = |ctrl, alt, shift, vk| Hotkey {
        ctrl,
        alt,
        shift,
        vk,
    };
    assert_eq!(Hotkey::default().to_string(), "F9");
    let all = [
        (key(false, false, false, 0x7b), "F12"),
        (key(true, false, true, 0x41), "Ctrl+Shift+A"),
        (key(false, true, false, 0x61), "Alt+小键盘1"),
        (key(false, false, true, 0x2d), "Shift+Insert"),
    ];
    for (k, text) in all {
        assert_eq!((k.to_string().as_str(), k.check()), (text, Ok(())));
        assert_eq!(Hotkey::parse(&format!(" {text}\r\n")), Some(k));
    }
    // 单个字母会让人打不了字；Alt+F4 是关窗口；鼠标键、空的都不行
    for bad in ["A", "Shift+A", "Alt+F4", "", "Ctrl", "F9+A", "F25", "乱写"] {
        assert_eq!(Hotkey::parse(bad), None, "{bad}");
    }
    assert!(key(true, false, false, 0x01).check().is_err());
}

#[test]
fn numbers_can_be_changed_by_hand() {
    let fill = Rect {
        x: 10,
        y: 90,
        w: 19,
        h: 6,
    };
    let mut a = adjust(vec![hp(10, 80, false); 3]);
    let numbers = |a: &Adjust| (0..a.bars.len()).map(|i| a.number(i)).collect::<Vec<_>>();
    // 没改过的，删掉一条后面的往前补
    a.add(fill, (Kind::Enemy, None));
    a.remove(1);
    assert_eq!((numbers(&a), a.order()), (vec![1, 2, 3], vec![0, 1, 2]));
    // 有人用的就互换，列表按序号排
    a.renumber(0, 3);
    assert_eq!((numbers(&a), a.order()), (vec![3, 2, 1], vec![2, 1, 0]));
    a.renumber(1, 2); // 和自己换，不变
    a.renumber(1, 8);
    assert_eq!((numbers(&a), a.order()), (vec![3, 8, 1], vec![2, 0, 1]));
    // 改过以后，删掉的号空着，新补的接在最大的后面
    a.remove(0);
    a.add(fill, (Kind::Enemy, None));
    assert_eq!(numbers(&a), [8, 1, 9]);
}

#[test]
fn removing_a_wrong_bar_keeps_the_others() {
    let bars = vec![hp(10, 80, false), hp(38, 80, false), hp(19, 80, false)];
    let mut a = Adjust::new(&bars, &[], None, SCREEN);
    a.pick(2, Some(full("大盾", 10000)));
    a.drag(1, Part::Right, 40.0 + 95.0); // 第二条带着其他一起变
    assert_eq!(a.remove(0).fill, 10);
    assert_eq!((a.bars.len(), a.length()), (2, Some(95)));
    assert_eq!((a.picked(0), a.label(1).as_str()), (None, "2000±105"));
    a.drag(0, Part::Right, 40.0 + 100.0); // 接着拖它，其他还是跟着
    assert_eq!((a.bars[1].total, a.length()), (100, Some(100)));
    a.remove(0); // 带头的删了，长度留着
    assert_eq!((a.bars[0].total, a.length()), (100, Some(100)));
    a.drag(0, Part::Right, 40.0 + 90.0);
    assert_eq!(a.length(), Some(100));
    a.remove(0);
    assert!(a.bars.is_empty());
}

#[test]
fn boss_bar_is_dark_red_and_longer() {
    // 用户 2026-12-26 的截图：Boss 剩 109/117，条下面还有个红色尖角
    let pic = Pic::load("boss");
    // 容易认错，不自动认，全靠手动标
    assert!(pic.read(ALL).is_empty());
    let image = Image::new(&pic.data, pic.w, pic.h, 3);
    // 点左半、右半都一样；两头的过渡色也算进去是 110
    for x in [40, 60, 120] {
        let fill = fill_at(&image, x, 22, Some(5)).unwrap();
        assert!((109..=111).contains(&fill.w), "{x} {fill:?}");
        assert_eq!(kind_of(&image, fill), (Kind::Boss, None));
    }
    // 手动画的看颜色分是哪种
    let fill = fill_from_drag(&image, (33.0, 22.0), 142.0, Some(6), 6);
    assert_eq!(kind_of(&image, fill), (Kind::Boss, None));
    let mut b = Adjust::new(&[], &[], Some(94), (1920, 1080));
    b.add(fill, (Kind::Boss, None));
    assert_eq!((b.bars[0].fill, b.bars[0].total), (109, 112)); // 不按敌人的长度猜
    let small = Pic::load("paused");
    let bars = small.read(ALL);
    let bar = bars.iter().find(|b| b.kind == Kind::Enemy).unwrap();
    let image = Image::new(&small.data, small.w, small.h, 3);
    assert_eq!(
        kind_of(&image, rect(bar.x, bar.y, bar.fill, bar.thick)),
        (Kind::Enemy, None)
    );
}

#[test]
fn operator_hp_and_skill_bars() {
    // 名字、剩的血、技能条、技能是不是正在放；都是真实的暂停画面，缩放 90%，满条 112.5
    let all = [
        ("operator_skill", 112, 72, true),
        ("operator_hurt", 103, 67, true), // 刚掉的血是灰白的，不算
        ("operator_ammo", 104, 64, true), // 弹药一格一格的
        ("no_bar", 112, 89, false),
    ];
    for (name, fill, skill, active) in all {
        let pic = Pic::load(name);
        let bar = pic.one();
        assert_eq!(bar.kind, Kind::Operator, "{name}");
        let got = bar.skill.unwrap();
        assert!((bar.fill - fill).abs() <= 1, "{name} {bar:?}");
        assert!((got.fill - skill).abs() <= 1, "{name} {bar:?}");
        assert_eq!(got.active, active, "{name}");
        // 整条按缩放算，和小怪的倍数是定死的
        let a = Adjust::new(&[bar], &[], Some(94), (pic.w as i32, pic.h as i32));
        assert!((112..=113).contains(&a.bars[0].total), "{name}");
    }
}

#[test]
fn operator_marked_by_hand_reads_the_skill_too() {
    let pic = Pic::load("operator_skill");
    let image = Image::new(&pic.data, pic.w, pic.h, 3);
    let bar = pic.one();
    let y = bar.y + bar.thick / 2;
    let fill = fill_at(&image, bar.x + 20, y, Some(6)).unwrap();
    assert!((fill.w - 112).abs() <= 1, "{fill:?}");
    assert_eq!(kind_of(&image, fill), (Kind::Operator, bar.skill));
    let below = fill_at(&image, bar.x + 20, y + bar.thick, Some(6)).unwrap();
    assert_eq!(kind_of(&image, below).0, Kind::Skill { active: true });
}

#[test]
fn red_gate_is_not_a_boss() {
    // 红门的横线颜色、粗细都像 Boss 血条
    let bars = Pic::load("red_gate").read(ALL);
    assert!(bars.is_empty(), "{bars:?}");
}

#[test]
fn low_boss_is_marked_by_a_click() {
    // 把血涂短成空槽，点剩下的红色
    for left in [30, 12] {
        let mut pic = Pic::load("boss");
        for x in 33 + left..143 {
            if !(76..107).contains(&x) {
                pic.paint(x, 18, 1, 8, [45, 38, 36]);
            }
        }
        let image = Image::new(&pic.data, pic.w, pic.h, 3);
        let fill = fill_at(&image, 38, 22, Some(5)).unwrap();
        assert!((fill.w - left as i32).abs() <= 1, "{left} {fill:?}");
        assert_eq!(kind_of(&image, fill), (Kind::Boss, None));
    }
}

#[test]
fn close_up_skill_bar_is_read_to_its_end() {
    // 用户 2026-12-26 的截图：画面放得很大，橙条是满的，却读成 76.7%
    let pic = Pic::load("operator_close");
    let image = Image::new(&pic.data, pic.w, pic.h, 3);
    // 点在蓝条里哪一行都一样
    for (y, thick) in [(12, None), (14, Some(10)), (16, Some(12)), (17, None)] {
        let fill = fill_at(&image, 60, y, thick).unwrap();
        let (kind, skill) = kind_of(&image, fill);
        assert_eq!(kind, Kind::Operator);
        let skill = skill.unwrap_or_else(|| panic!("{y} {fill:?}"));
        assert!(skill.active && skill.fill > 300, "{y} {fill:?} {skill:?}");
    }
    let fill = fill_at(&image, 60, 16, None).unwrap();
    let (kind, skill) = kind_of(&image, fill);
    let mut a = Adjust::new(&[], &[], Some(94), (1920, 1080));
    a.add(fill, (kind, skill));
    assert!((300..=312).contains(&a.bars[0].total), "{:?}", a.bars[0]); // 比按缩放算的 112 长，看技能条
    a.drag(0, Part::Right, f64::from(fill.x + 309));
    assert!((54..=58).contains(&a.bars[0].percent()), "{:?}", a.bars[0]);
    // 橙条单独点一下，自己是一条
    let below = fill_at(&image, 60, fill.y + fill.h + 8, None).unwrap();
    let i = a.add(below, kind_of(&image, below));
    a.drag(i, Part::Right, f64::from(fill.x + 309));
    assert_eq!(a.group(i), Group::Active);
    assert!(a.bars[i].percent() >= 98, "{:?}", a.bars[i]);
}

#[test]
fn cut_bars_are_pointed_out() {
    let whole = hp(60, 94, true); // 左上角 (40, 30)，粗 6
    let make = |bars: Vec<HpBar>| Adjust::new(&bars, &[], Some(94), (1920, 1080));
    // 切掉左边：读短了
    let short = HpBar {
        x: 50,
        fill: 50,
        ..whole
    };
    let mut a = make(vec![short]);
    assert_eq!(a.mark_cut(rect(50, 0, 200, 100), &[whole]), 1);
    assert!(a.is_cut(0) && !a.bars[0].sure);
    assert_eq!(a.label(0), "53.2%");
    a.drag(0, Part::Left, 40.0); // 人自己拖准了
    assert!(!a.is_cut(0));
    // 切掉上边，没认出来的也要说
    assert_eq!(make(vec![]).mark_cut(rect(0, 33, 300, 100), &[whole]), 1);
    // 贴着边、只切右边、切到了但读得对、在框外，都不用说
    let mut a = make(vec![whole]);
    for region in [
        rect(40, 30, 94, 6),
        rect(0, 0, 80, 100),
        rect(41, 0, 200, 100),
        rect(0, 200, 300, 100),
    ] {
        assert_eq!(a.mark_cut(region, &[whole]), 0, "{region:?}");
    }
    assert!(!a.is_cut(0));
}

#[test]
fn any_bar_can_be_pulled_by_hand() {
    let size = (1920, 1080);
    let new = || Adjust::new(&[hp(47, 94, true)], &[], Some(94), size);
    let pull = |pic: &Pic, from: (f64, f64), to: f64| {
        let image = Image::new(&pic.data, pic.w, pic.h, 3);
        let (fill, total, found) = pull_bar(&image, from, to, Some(6), 6, 4);
        let mut a = new();
        let i = a.add_pulled(fill, kind_of(&image, fill), total, found);
        assert_eq!(a.bars[0].total, 94, "别的不跟着变");
        (a, i)
    };
    // 真实截图里的深红条；手抖差几像素，左端还是用真的。往左拉也一样
    let boss = Pic::load("boss");
    for (from, to) in [((31.0, 22.0), 150.0), ((150.0, 22.0), 35.0)] {
        let (a, i) = pull(&boss, from, to);
        assert!((32..=33).contains(&a.bars[i].x), "{:?}", a.bars[i]);
        let end = a.bars[i].x + a.bars[i].total; // 槽的右边糊了一个像素
        assert!((150..=151).contains(&end), "{:?}", a.bars[i]);
        assert!((109..=111).contains(&a.bars[i].fill), "{:?}", a.bars[i]);
        assert!(a.bars[i].sure);
    }
    // 比一般的血条长得多也行
    let mut long = Pic::plain(700, 60, [40, 35, 34]);
    long.paint(50, 20, 300, 6, [21, 19, 99]);
    let (mut a, i) = pull(&long, (50.0, 22.0), 650.0);
    assert_eq!((a.bars[i].fill, a.bars[i].total), (300, 600));
    assert!(a.label(i).starts_with("50.00%±"), "{}", a.label(i));
    a.drag(i, Part::Left, 40.0); // 右端是人拉的，留在原地
    assert_eq!(
        (a.bars[i].x, a.bars[i].fill, a.bars[i].total),
        (40, 310, 610)
    );
    a.drag(i, Part::Fill, 345.0);
    assert_eq!((a.bars[i].fill, a.bars[i].total), (305, 610));
    a.set_kind_length(0, 120); // 改整条长度也不动它
    assert_eq!((a.bars[0].total, a.bars[i].total), (120, 610));
    // 不认识的颜色先当成满的、标黄，由人拖中间那根
    let mut white = Pic::plain(300, 60, [40, 35, 34]);
    white.paint(50, 20, 80, 6, [230, 230, 230]);
    let (mut a, i) = pull(&white, (50.0, 22.0), 210.0);
    assert_eq!(
        (a.bars[i].fill, a.bars[i].total, a.bars[i].sure),
        (160, 160, false)
    );
    a.drag(i, Part::Fill, 130.0);
    assert_eq!((a.bars[i].fill, a.bars[i].total), (80, 160));
}

#[test]
fn list_text_can_be_selected() {
    let lines: Vec<String> = ["1　92.3%±0.9　大盾 9230±90", "2　18.1%±1.1", "3　50.0%±0.9"]
        .map(String::from)
        .into();
    let pick = |a, b| selected_text(&lines, (a, b));
    assert_eq!(pick((0, 2), (0, 7)), "92.3%");
    assert_eq!(pick((0, 7), (0, 2)), "92.3%"); // 倒着拖也一样
    assert_eq!(pick((0, 12), (1, 7)), "大盾 9230±90\r\n2　18.1%");
    assert_eq!(pick((0, 0), (2, 99)), lines.join("\r\n"));
    assert_eq!(pick((1, 3), (1, 3)), "");
}

#[test]
fn hp_and_skill_are_separate_rows() {
    let operator = HpBar {
        y: 10,
        kind: Kind::Operator,
        skill: Some(Skill {
            fill: 56,
            active: false,
        }),
        ..hp(112, 112, true)
    };
    let device = HpBar {
        y: 60,
        kind: Kind::Skill { active: true },
        ..hp(28, 112, true)
    };
    let bars = [operator, device, hp(47, 94, true)];
    let two = split(&bars[..1]);
    assert_eq!((two.len(), two[1].y, two[1].fill), (2, 16, 56));
    // 一样颜色的排在一起
    let mut a = Adjust::new(&bars, &bars, Some(94), SCREEN);
    let groups: Vec<_> = (0..4).map(|i| a.group(i)).collect();
    let want = [Group::Enemy, Group::Operator, Group::Charge, Group::Active];
    assert_eq!(groups, want);
    let shown = |a: &Adjust| (0..4).map(|i| a.label(i)).collect::<Vec<_>>();
    let want = ["50.0%±1.1", "100.0%±0.9", "50.0%±0.9", "25.0%±0.9"];
    assert_eq!(shown(&a), want);
    // 填了最大值就写还剩多少，技力、技能也一样
    a.pick(0, Some(full("大盾", 10000)));
    a.pick(2, Some(full("", 40)));
    assert_eq!(
        shown(&a),
        ["5000±106", "100.0%±0.9", "20.00±0.36", "25.0%±0.9"]
    );
    assert_eq!(a.full_label(0).unwrap(), "/ 10000 大盾");
    assert_eq!(
        (a.full_label(2).unwrap().as_str(), a.full_label(1)),
        ("/ 40", None)
    );
    // 画面上的不带误差；不显示误差时列表也不带
    assert_eq!((a.short(0), a.short(3)), ("5000".into(), "25.0%".into()));
    a.show_errors(false);
    assert_eq!(shown(&a), ["5000", "100.0%", "20.00", "25.0%"]);
    a.pick(0, None); // 不填了又写百分比
    assert_eq!(a.label(0), "50.0%");
    // 拖一条不动另一条
    a.drag(1, Part::Left, 42.0);
    assert_eq!((a.bars[1].fill, a.bars[2].fill), (110, 56));
}

#[test]
fn filling_one_bar_leaves_the_others_alone() {
    let edge = HpBar {
        x: 0,
        ..hp(47, 94, true)
    };
    let bars = [hp(47, 94, true), edge];
    let mut a = Adjust::new(&bars, &[], Some(94), SCREEN);
    a.pick(1, Some(full("大盾", 10000)));
    assert_eq!((a.label(1).as_str(), a.remark(1)), ("5000", Some("贴边")));
    assert_eq!(a.picked(0), None);
}

#[test]
fn texts_in_bars_never_cover_each_other() {
    // 够粗就写在正中间；字比条高就写到条外面，血在上、技能在下，不挡住条
    let one = place_texts(&[((100, 50, 300, 70), Lean::Up)], &[(40, 16)]);
    assert_eq!(one, [Some((180, 52, 220, 68))]);
    let bars = [
        ((100, 50, 300, 56), Lean::Up),
        ((100, 56, 300, 62), Lean::Down),
    ];
    let two = place_texts(&bars, &[(40, 14); 2]);
    assert_eq!(two, [Some((180, 30, 220, 44)), Some((180, 68, 220, 82))]);
    // 几条压在一起：往两头挪，实在没地方就不写
    let bars = [((100, 50, 300, 56), Lean::Middle); 4];
    let all = place_texts(&bars, &[(40, 14); 4]);
    assert_eq!(
        (all[1].unwrap().0, all[2].unwrap().0, all[3]),
        (104, 256, None)
    );
}

#[test]
fn pulling_snaps_to_the_real_ends() {
    let pic = Pic::bar(40, 94); // 左端 40，第 30～35 行
    let image = Image::new(&pic.data, pic.w, pic.h, 3);
    let pull = |from, to| pull_bar(&image, from, to, Some(6), 6, 4);
    // 手偏几个像素，上下、两头都吸到真的边上
    for (from, to) in [
        ((37.0, 33.0), 131.0),
        ((43.0, 27.0), 137.0),
        ((41.0, 38.0), 134.0),
    ] {
        let (fill, total, found) = pull(from, to);
        assert_eq!((fill, total, found), (rect(40, 30, 40, 6), 94, true));
    }
    // 离得远就照人拉的
    assert_eq!(pull((40.0, 33.0), 150.0).1, 110);
    // 满血的吸到颜色的头
    let full = Pic::bar(94, 94);
    let image = Image::new(&full.data, full.w, full.h, 3);
    let (fill, total, _) = pull_bar(&image, (39.0, 33.0), 136.0, Some(6), 6, 4);
    assert_eq!((fill.w, total), (94, 94));
}

#[test]
fn pulling_over_a_bar_corrects_it() {
    let bars = [
        hp(47, 94, true),
        HpBar {
            y: 60,
            ..hp(30, 94, true)
        },
    ];
    let mut a = Adjust::new(&bars, &[], Some(94), SCREEN);
    a.pick(0, Some(full("大盾", 10000)));
    // 在标过的条上重拉：改它，不多出一条，序号和填的数都留着
    let i = a.add_pulled(rect(40, 31, 60, 6), (Kind::Enemy, None), 120, true);
    assert_eq!((i, a.bars.len(), a.number(0)), (0, 2, 1));
    assert_eq!((a.bars[0].fill, a.bars[0].total), (60, 94)); // 敌人拉多长都是 94
    assert_eq!(a.short(0), "6383");
    // 换成了别的颜色，原来填的数就不对了
    a.add_pulled(rect(40, 31, 60, 6), (Kind::Operator, None), 120, true);
    assert_eq!((a.bars.len(), a.picked(0)), (2, None));
    // 旁边的另算一条
    assert_eq!(
        a.add_pulled(rect(40, 66, 60, 6), (Kind::Enemy, None), 120, true),
        2
    );
}

#[test]
fn camera_jumps_to_a_bar_outside_the_view() {
    let mut c = Camera::new(rect(0, 0, 400, 200), (800, 400));
    let bar = rect(300, 150, 60, 6);
    assert!(!c.show(bar)); // 看全的时候本来就在
    c.zoom_at((0, 0), 5.0);
    assert!(c.to_window(300, 150).0 > 800);
    assert!(c.show(bar));
    let ((x0, y0), (x1, y1)) = (c.to_window(300, 150), c.to_window(360, 156));
    assert!(x0 > 0 && y0 > 0 && x1 < 800 && y1 < 400);
    assert!(!c.show(bar)); // 已经看得见就不动
}

#[test]
fn searching_filled_values() {
    let list = [full("大盾", 10000), full("机甲2", 500), full("小盾", 800)];
    let recent = [full("", 3000), full("大盾", 10000)];
    let texts = |q: &str| -> Vec<String> {
        let found = search(q, &list, &recent);
        found.iter().map(Full::text).collect()
    };
    // 没打字：用过的在前面，重复的只列一次
    assert_eq!(texts(""), ["3000", "大盾 10000", "机甲2 500", "小盾 800"]);
    assert_eq!(texts("盾"), ["大盾 10000", "小盾 800"]);
    assert_eq!(texts("00"), ["3000", "大盾 10000", "机甲2 500", "小盾 800"]);
    assert_eq!(texts("小"), ["小盾 800"]);
    assert_eq!(texts("没有"), Vec::<String>::new());
    // 边打边填：打了数、名字对上了就填，清空是不填，名字打到一半先不动
    let live = |q: &str| filled_by(q, &list, &recent).map(|f| f.map(|f| f.text()));
    let some = |s: &str| Some(s.to_string());
    assert_eq!(live("机甲2"), Some(some("机甲2 500"))); // 是名字，不是血量 2
    assert_eq!(live("10000"), Some(some("10000")));
    assert_eq!(live("大盾 700"), Some(some("大盾 700")));
    assert_eq!(
        (live(" "), live("盾"), live("源石虫9")),
        (Some(None), None, None)
    );
    // 没说清楚就按回车
    let pick = |q: &str| chosen_by(q, &list, &recent).map(|f| f.text());
    assert_eq!(pick("小"), some("小盾 800"));
    assert_eq!(pick("源石虫900"), some("源石虫 900"));
    assert_eq!(pick("没有"), None);
}

#[test]
fn editing_the_list_changes_bars_that_use_it() {
    let bars = [hp(47, 94, true), hp(47, 94, true), hp(47, 94, true)];
    let mut a = Adjust::new(&bars, &[], Some(94), SCREEN);
    let (old, new) = ([full("大盾", 10000)], [full("大盾", 12000)]);
    a.pick(0, Some(old[0].clone()));
    a.pick(1, Some(full("大盾", 700))); // 自己打的，和框里的不一样
    a.follow(Group::Operator, &old, &new);
    assert_eq!(a.short(0), "5000");
    a.follow(Group::Enemy, &old, &new);
    assert_eq!((a.short(0), a.short(1)), ("6000".into(), "350".into()));
    a.follow(Group::Enemy, &new, &[]); // 整行删了，填好的留着
    assert_eq!(a.short(0), "6000");
}

#[test]
fn a_length_far_beyond_any_enemy_is_not_trusted() {
    // 用户的视频截图：右边背景太黑，94 的量成 148；长两成的也不信
    let bars = [hp(61, 148, true), hp(70, 118, true)];
    let a = Adjust::new(&bars, &bars, Some(94), SCREEN);
    let got = |i: usize| (a.bars[i].total, a.bars[i].sure);
    assert_eq!((got(0), got(1)), ((94, false), (94, false)));
}

#[test]
fn operators_at_full_hp_tell_the_real_scale() {
    let operator = |fill: i32, total: i32| HpBar {
        kind: Kind::Operator,
        ..hp(fill, total, false)
    };
    let length = |bars: &[HpBar]| {
        let a = Adjust::new(bars, bars, Some(94), SCREEN);
        a.length()
    };
    let enemy = hp(40, 90, false);
    // 视频是 100% 缩放录的，填的却是 90%
    assert_eq!(
        length(&[enemy, operator(124, 125), operator(125, 125)]),
        Some(104)
    );
    // 差一两个像素是量的误差，还用填的
    assert_eq!(
        length(&[enemy, operator(111, 111), operator(111, 112)]),
        Some(94)
    );
    // 只有一条满的，要看清的敌人也对得上
    let short = [hp(40, 84, true), operator(100, 100)];
    assert_eq!(length(&short), Some(84));
    assert_eq!(length(&[enemy, operator(100, 100)]), Some(94));
    // 血比整条还长，缩放一定不对
    let long = HpBar {
        sure: true,
        ..operator(124, 154)
    };
    assert_eq!(length(&[enemy, long]), Some(104));
    // 没看清的一条，或都掉过血，说明不了
    assert_eq!(
        length(&[enemy, operator(125, 125), operator(60, 112)]),
        Some(94)
    );
    assert_eq!(
        length(&[enemy, operator(60, 112), operator(60, 112)]),
        Some(94)
    );
}

#[test]
fn operators_are_found_while_the_game_is_running() {
    // 用户的视频截图，没暂停：亮度是暂停时的两倍。三个干员，血在上、技能条在下
    let image = Pic::load("operator_running");
    let bars = image.read(ALL);
    let got: Vec<(i32, i32, bool)> = bars
        .iter()
        .filter(|b| b.kind == Kind::Operator)
        .map(|b| (b.fill, b.skill.unwrap().fill, b.skill.unwrap().active))
        .collect();
    assert_eq!(got, [(97, 112, false), (110, 84, false), (112, 89, true)]);
}

#[test]
fn damage_digits_over_a_bar_are_skipped() {
    // 用户的视频截图：红色的「13014」盖在满血的干员条上
    let bars = Pic::load("operator_digits").read(ALL);
    let one: Vec<&HpBar> = bars.iter().filter(|b| b.kind == Kind::Operator).collect();
    assert_eq!(one.len(), 1, "{bars:?}");
    assert!(
        (20..=23).contains(&one[0].x) && one[0].fill >= 104,
        "{bars:?}"
    );
    assert!(bars.iter().all(|b| b.kind != Kind::Enemy), "{bars:?}");
}

#[test]
fn a_stroke_of_a_digit_is_not_a_nearly_dead_enemy() {
    let left = |pic: &Pic| pic.read(ALL).iter().map(|b| b.fill).collect::<Vec<_>>();
    // 只剩 3 像素的血照样要读
    let mut nearly_dead = Pic::bar(3, 94);
    assert_eq!(left(&nearly_dead), [3]);
    nearly_dead.paint(40, 18, 3, 30, ORANGE); // 一竖穿过去
    assert_eq!(left(&nearly_dead), [0; 0]);
}

#[test]
fn an_operator_one_or_two_pixels_short_is_full() {
    let read = |fill: usize| {
        let pic = Pic::bar(fill, 112); // 空槽比地面暗
        let mut a = Adjust::new(
            &[HpBar {
                x: 40,
                y: 30,
                thick: 6,
                kind: Kind::Operator,
                ..hp(fill as i32, 112, true)
            }],
            &[],
            Some(94),
            SCREEN,
        );
        a.fill_up(&Image::new(&pic.data, pic.w, pic.h, 3));
        a.bars[0].fill
    };
    // 后面真有两列空槽就不算满
    assert_eq!((read(110), read(112)), (110, 112));
    let pic = Pic::bar(110, 110); // 两头糊了，少数两列，后面就是地面
    let bar = HpBar {
        x: 40,
        y: 30,
        thick: 6,
        kind: Kind::Operator,
        ..hp(110, 112, true)
    };
    let mut a = Adjust::new(&[bar], &[], Some(94), SCREEN);
    a.fill_up(&Image::new(&pic.data, pic.w, pic.h, 3));
    assert_eq!((a.bars[0].fill, a.short(0).as_str()), (112, "100.0%"));
}

#[test]
fn small_values_show_decimals() {
    let bars = [hp(89, 112, true)];
    let mut a = Adjust::new(&bars, &[], None, SCREEN);
    let mut show = |most: u64| {
        a.pick(0, Some(full("", most)));
        a.show_errors(true);
        (a.short(0), a.label(0))
    };
    // 技力 7：差一像素就是 0.06，只写「6」看不出来
    assert_eq!(show(7), ("5.56".into(), "5.56±0.06".into()));
    assert_eq!(show(50), ("39.7".into(), "39.7±0.4".into()));
    assert_eq!(show(2000), ("1589".into(), "1589±18".into()));
}

#[test]
fn a_long_skill_bar_with_an_unclear_end_is_kept() {
    // 用户截图：装置只有技力条，右边的地面和空槽一样黑，上面还盖着「暂停中」
    let bars = Pic::load("charge_dark_end").read(ALL);
    let [bar] = bars[..] else { panic!("{bars:?}") };
    assert_eq!(bar.kind, Kind::Skill { active: false });
    assert_eq!((bar.x, bar.fill, bar.sure), (37, 100, false));
}

#[test]
fn decimals_follow_the_size_of_one_pixel() {
    let show = |total: i32, most: Option<u64>| {
        let bars = [hp(total / 3, total, true)];
        let mut a = Adjust::new(&bars, &[], None, SCREEN);
        a.pick(0, most.map(|m| full("", m)));
        a.show_errors(true);
        a.label(0)
    };
    // 一样填 300，条越长、一像素越小，小数越多
    assert_eq!(show(100, Some(300)), "99.0±3.0");
    assert_eq!(show(1000, Some(300)), "99.90±0.30");
    assert_eq!(show(100, None), "33.0%±1.0");
    assert_eq!(show(1000, None), "33.30%±0.10");
}

#[test]
fn bars_with_the_left_end_under_pause_are_found() {
    // 用户录像：四条满的技能条，两条的左头被「PAUSE」的 P 盖住
    let bars = Pic::load("left_end_under_pause").read(ALL);
    let found: Vec<(i32, i32)> = bars.iter().map(|b| (b.x, b.fill)).collect();
    assert_eq!(
        found,
        [(28, 134), (24, 134), (18, 136), (14, 134)],
        "{bars:?}"
    );
}

#[test]
fn a_bar_with_no_empty_slot_uses_the_length_of_the_others() {
    // 用户录像：蓝色后面接着刚掉的血，发白，看不见空槽；别的干员条都是 135
    let image = Pic::load("lost_hp_to_the_end");
    let only = Rect {
        x: 300,
        y: 5,
        w: 200,
        h: 40,
    };
    for region in [ALL, only] {
        let bars = image.read(region);
        let bar = bars.iter().find(|b| (b.x, b.y) == (323, 22));
        let bar = bar.unwrap_or_else(|| panic!("{bars:?}"));
        assert_eq!((bar.fill, bar.sure), (96, false));
        assert!((134..=137).contains(&bar.total), "{bar:?}");
    }
}

#[test]
fn the_enemy_icon_is_not_a_bar() {
    // 用户录像：顶上「ENEMY」准星图标的横线，以前当成两条快没血的敌人
    let icon = Pic::load("enemy_icon");
    let mut screen = Pic::plain(2304, 200, [50; 3]);
    for y in 0..icon.h {
        for x in 0..icon.w {
            let i = (y * icon.w + x) * 3;
            let color = [icon.data[i], icon.data[i + 1], icon.data[i + 2]];
            screen.paint(888 + x, 8 + y, 1, 1, color);
        }
    }
    assert_eq!(screen.read(ALL), []);
}

#[test]
fn a_line_half_as_thick_as_the_bars_is_dropped() {
    // 用户录像：场地的蓝边只有 3 像素粗，下面的干员血条是 6；右下草丛的血条是 7
    let bars = Pic::load("thin_field_edge").read(ALL);
    let found: Vec<(i32, i32)> = bars.iter().map(|b| (b.x, b.thick)).collect();
    // 收尾对过边：放大看，第二条蓝的有 9 行
    assert_eq!(found, [(17, 6), (158, 9)], "{bars:?}");
}

#[test]
fn a_bar_a_little_thinner_than_the_others_is_kept() {
    // 1920×1080 里真血条也有 4 和 6 像素两种
    let mut image = Pic::plain(400, 160, [120; 3]);
    for (y, thick) in [(30, 6), (70, 6), (110, 4)] {
        image.paint(40, y, 90, thick, [79; 3]);
        image.paint(40, y, 60, thick, ORANGE);
    }
    let thick: Vec<i32> = image.read(ALL).iter().map(|b| b.thick).collect();
    assert_eq!(thick, [6, 6, 4]);
}

#[test]
fn bars_with_only_two_clean_rows_are_found_in_small_pictures() {
    // 1280×800 的录像：右上那条满血的干员、左边快没血的敌人，上下两行都和背景混了，只剩两行颜色
    let bars = Pic::load("low_res_two_rows").read(ALL);
    let found: Vec<(Kind, i32, i32, i32)> =
        bars.iter().map(|b| (b.kind, b.x, b.y, b.fill)).collect();
    // 满血的那两条按整张画面推出来的整条长度算，比直接量的 75 多 1
    assert_eq!(
        found,
        [
            (Kind::Operator, 85, 12, 76),
            (Kind::Enemy, 12, 49, 16),
            (Kind::Operator, 110, 83, 76),
            (Kind::Enemy, 12, 89, 14),
        ],
        "{bars:?}"
    );
}

#[test]
fn pulling_stays_on_the_pressed_bar() {
    // 蓝的血和绿的技力上下紧挨着，按下的是哪条就是哪条
    let mut pic = Pic::plain(300, 80, [40, 35, 34]);
    pic.paint(40, 30, 60, 6, [110, 95, 59]);
    pic.paint(40, 36, 30, 6, [60, 110, 80]);
    let pull = |pic: &Pic, y: f64, reach: i32| {
        let image = Image::new(&pic.data, pic.w, pic.h, 3);
        let (fill, _, found) = pull_bar(&image, (40.0, y), 152.0, Some(6), 6, reach);
        (fill.y, fill.h, fill.w, found)
    };
    for y in 30..=35 {
        assert_eq!(pull(&pic, f64::from(y), 8), (30, 6, 60, true), "{y}");
        assert_eq!(pull(&pic, f64::from(y + 6), 8), (36, 6, 30, true), "{y}");
    }
    // 没按在条上：近处的碎点不算，跳过它去找真的条
    let mut pic = Pic::plain(300, 80, [40, 35, 34]);
    pic.paint(40, 30, 60, 6, [44, 105, 244]);
    pic.paint(42, 39, 2, 2, [44, 105, 244]);
    assert_eq!(pull(&pic, 38.0, 4), (30, 6, 60, true));
    // 附近没有条：留在按下的那一行，不跟着后面别的条跑
    let mut pic = Pic::plain(300, 80, [40, 35, 34]);
    pic.paint(110, 41, 30, 6, [44, 105, 244]);
    assert_eq!(pull(&pic, 40.0, 4), (37, 6, 112, false));
}

#[test]
fn pulling_from_a_blurred_edge_reads_the_same() {
    // 从左头外面一点、边上那一行开始拉，不能拿糊掉的颜色当标准（79% 读成过 39%）
    let pic = Pic::load("pull_blurred_edge");
    let image = Image::new(&pic.data, pic.w, pic.h, 3);
    for y in 13..=24 {
        for x in 16..=23 {
            for reach in [2, 4, 8] {
                let from = (f64::from(x), f64::from(y));
                let (fill, total, found) = pull_bar(&image, from, 152.0, Some(6), 6, reach);
                assert!(found, "{x} {y} {reach}");
                assert!((103..=107).contains(&(fill.w)), "{x} {y} {reach}：{fill:?}");
                assert!((130..=134).contains(&total), "{x} {y} {reach}：{total}");
            }
        }
    }
}

#[test]
fn choosing_a_kind_fixes_the_length() {
    let new = || Adjust::new(&[hp(47, 94, true)], &[], Some(94), SCREEN);
    let skill = Kind::Skill { active: true };
    // 被染红的技能条：没找到颜色，先当满的「其他」。选了技能条，长度就和干员的一样
    let mut a = new();
    let i = a.add_pulled(rect(40, 60, 120, 6), (Kind::Enemy, None), 120, false);
    a.pick(i, Some(full("大盾", 10000)));
    a.set_kind(i, skill);
    let shown = |a: &Adjust| (a.bars[i].kind, a.bars[i].fill, a.bars[i].total);
    assert_eq!(shown(&a), (skill, 112, 112));
    assert_eq!((a.group(i), a.picked(i)), (Group::Active, None)); // 原来填的数不对了
    assert_eq!((a.bars[0].fill, a.bars[0].total), (47, 94));
    // 拖中间那根、拖左头，整条都还是这么长
    a.drag(i, Part::Fill, 96.0);
    assert_eq!(shown(&a), (skill, 56, 112));
    a.drag(i, Part::Left, 44.0);
    assert_eq!(shown(&a), (skill, 52, 112));
    // 重新拉：种类和长度都留着；选了种类，拖右头长度不变，左头跟着走（2026-12-27 用户要求）
    assert_eq!(
        a.add_pulled(rect(40, 60, 30, 6), (Kind::Enemy, None), 130, true),
        i
    );
    assert_eq!(shown(&a), (skill, 30, 112));
    a.drag(i, Part::Right, 160.0);
    assert_eq!((a.bars[i].x, shown(&a)), (48, (skill, 22, 112)));
    // 血拖过头也不会把整条撑长
    a.drag(i, Part::Fill, 400.0);
    assert_eq!(shown(&a), (skill, 112, 112));
    a.drag(i, Part::Left, 0.0);
    assert_eq!(shown(&a), (skill, 112, 112));
    // 找到颜色的，血不变，整条就按这种颜色的，不照拉的
    let mut a = new();
    let i = a.add_pulled(rect(40, 60, 47, 6), (Kind::Enemy, None), 99, true);
    assert_eq!(a.bars[i].total, 94);
    a.set_kind(i, Kind::Enemy);
    assert_eq!((a.bars[i].fill, a.bars[i].total), (47, 94));
    // 量长了的，敌人一律按普通长度
    let mut a = Adjust::new(&[hp(47, 113, true)], &[], Some(94), SCREEN);
    a.set_kind(0, Kind::Enemy);
    assert_eq!(a.bars[0].total, 94);
    // 本来就认成这种的，选了也一样锁住
    assert!(a.is_locked(0));
    a.drag(0, Part::Right, 300.0);
    assert_eq!(a.bars[0].total, 94);
    // 血拖过头也不会把整条撑长
    let mut a = new();
    a.drag(0, Part::Fill, 200.0);
    assert_eq!(a.bars[0].total, 94);
    a.set_kind(0, Kind::Enemy);
    assert_eq!((a.bars[0].fill, a.bars[0].total), (94, 94));
    // 没选种类的也一样拖不动
    let mut a = new();
    a.drag(0, Part::Right, 200.0);
    let other = a.add_pulled(rect(40, 60, 47, 6), (Kind::Enemy, None), 99, true);
    a.drag(other, Part::Right, 240.0);
    assert_eq!(a.bars[other].total, 94);
    a.set_kind(0, Kind::Enemy);
    assert_eq!((a.bars[0].total, a.is_locked(0)), (94, true));
}

#[test]
fn the_first_chosen_bar_sets_the_length_when_nothing_is_known() {
    let mut a = Adjust::new(&[], &[], None, SCREEN);
    let first = a.add_pulled(rect(40, 30, 50, 6), (Kind::Enemy, None), 100, true);
    a.set_kind(first, Kind::Enemy);
    assert_eq!((a.length(), a.bars[first].total), (Some(100), 100));
    let second = a.add_pulled(rect(40, 60, 50, 6), (Kind::Enemy, None), 106, true);
    a.set_kind(second, Kind::Enemy);
    assert_eq!((a.bars[first].total, a.bars[second].total), (100, 100));
}

#[test]
fn red_gates_are_not_enemies() {
    // 用户截图：红门盖在浅色地面上变成粉橙色，一条横线认成了三条敌人（颜色调浓了一点才重现）
    assert_eq!(Pic::load("red_gate_on_light_ground").read(ALL), []);
    // 真血条的橙色不受影响，亮的、暂停时暗的都是
    for color in [[48, 95, 214], [35, 63, 120]] {
        let mut pic = Pic::plain(300, 80, color.map(|c| c / 3));
        pic.paint(40, 30, 94, 6, color.map(|c| c / 5));
        pic.paint(40, 30, 60, 6, color);
        let bars = pic.read(ALL);
        assert_eq!((bars.len(), bars[0].fill), (1, 60), "{bars:?}");
    }
}

#[test]
fn changing_the_settings_keeps_what_was_done_by_hand() {
    // 五条都看不清右端，长度全靠设置
    let bars: Vec<HpBar> = (0..5)
        .map(|i| HpBar {
            y: 30 + 40 * i,
            ..hp(47, 94, false)
        })
        .collect();
    let new = |known| Adjust::new(&bars, &[], known, SCREEN);
    let game = |known| new(Some(known));
    let shown = |a: &Adjust| -> Vec<_> {
        let one = |b: &HpBar| (b.y, b.fill, b.total);
        a.bars.iter().map(one).collect()
    };
    // 什么都没动过，就和重新框一次一样
    let same = game(104).keep(&game(94));
    assert_eq!(shown(&same), shown(&game(104)));
    assert_eq!(same.bars[0].total, 104);

    let mut a = game(94);
    a.pick(0, Some(full("大盾", 10000)));
    a.renumber(0, 9);
    a.drag(1, Part::Fill, 70.0); // 只拖了血：长度还跟着设置
    a.drag(2, Part::Right, 134.0); // 拖了右头，长度还跟着设置
    a.set_kind(3, Kind::Operator);
    a.remove(4);
    let pulled = a.add_pulled(rect(40, 300, 60, 6), (Kind::Enemy, None), 131, true);
    let clicked = a.add(rect(40, 400, 50, 6), (Kind::Enemy, None));
    let b = game(104).keep(&a);
    assert_eq!((pulled, clicked, b.bars.len()), (4, 5, 6)); // 删掉的没回来
    let want = [
        (30, 47, 104),
        (70, 30, 104),
        (110, 47, 104),
        (150, 47, 124),
        (300, 60, 104),
        (400, 50, 104),
    ];
    assert_eq!(shown(&b), want);
    assert_eq!(b.bars[3].kind, Kind::Operator);
    assert_eq!((b.number(0), b.short(0).as_str()), (9, "4519"));
    // 再换回来也一样
    assert_eq!(shown(&game(94).keep(&b)), shown(&a));
}

#[test]
fn operators_side_by_side_are_two_bars() {
    // 用户截图：两名干员左右紧挨着，蓝条只隔 2 像素，接成一条太长，两条都丢了
    let bars = Pic::load("operators_side_by_side").read(ALL);
    let of = |b: &HpBar| (b.x, b.fill, b.sure, b.kind, b.skill);
    let skill = |fill| {
        Some(Skill {
            fill,
            active: false,
        })
    };
    let want = [
        (56, 110, false, Kind::Operator, skill(114)), // 右头被压着，不敢说看清了
        (170, 125, true, Kind::Operator, skill(29)),
    ];
    assert_eq!(bars.iter().map(of).collect::<Vec<_>>(), want);
}

#[test]
fn a_speck_of_blue_needs_an_empty_slot_behind_it() {
    // 录像：木板上 2 像素的蓝色，下面碰巧有绿色
    assert_eq!(Pic::load("plank_edge").read(ALL), []);
    // 真的只剩一丝血，后面看得到空槽的还认
    let (blue, green) = ([111, 91, 62], [35, 96, 82]);
    let mut pic = Pic::plain(300, 160, [120; 3]);
    for (y, fill) in [(30, 80), (100, 4)] {
        pic.paint(40, y, 124, 12, [70; 3]);
        pic.paint(40, y, fill, 6, blue);
        pic.paint(40, y + 6, 40, 6, green);
    }
    let bars = pic.read(ALL);
    assert_eq!(bars.len(), 2, "{bars:?}");
    assert_eq!((bars[1].y, bars[1].fill, bars[1].total), (100, 4, 124));
    // 后面没有空槽就不是条
    pic.paint(44, 100, 120, 6, [120; 3]);
    pic.paint(80, 106, 84, 6, [120; 3]);
    let bars = pic.read(ALL);
    assert!(bars.iter().all(|b| b.y != 100), "{bars:?}");
}

/// 小块里每条的 (左头, 有色段, 整条)，差两像素以内算对。
fn assert_bars(name: &str, wanted: &[(i32, i32, i32)]) {
    let bars = Pic::load(name).read(ALL);
    let found: Vec<_> = bars.iter().map(|b| (b.x, b.fill, b.total)).collect();
    assert_eq!(found.len(), wanted.len(), "{found:?}");
    for w in wanted {
        let same = |f: &&(i32, i32, i32)| {
            (f.0 - w.0).abs() <= 2 && (f.1 - w.1).abs() <= 2 && (f.2 - w.2).abs() <= 3
        };
        assert!(found.iter().any(|f| same(&f)), "{w:?} {found:?}");
    }
}

#[test]
fn enemies_on_busy_ground_are_all_found() {
    // 用户录像 2026-12-26：花地砖、炮管上的，旧版五条只认出最下面一条
    let bars = Pic::load("enemies_on_tiles").read(ALL);
    let left: Vec<i32> = bars.iter().map(|b| b.x).collect();
    for x in [82, 160, 244, 288, 686] {
        assert!(left.iter().any(|l| (l - x).abs() <= 2), "{x} {bars:?}");
    }
    assert_eq!(bars.len(), 5, "{bars:?}");
}

#[test]
fn piled_up_enemies_are_told_apart() {
    // 一堆敌人的条叠着，旧版只认出三条
    let bars = Pic::load("enemies_piled_up").read(ALL);
    let left: Vec<i32> = bars.iter().map(|b| b.x).collect();
    for x in [129, 164, 198, 476, 588] {
        assert!(left.iter().any(|l| (l - x).abs() <= 2), "{x} {bars:?}");
    }
    assert!(bars.iter().all(|b| b.kind == Kind::Enemy), "{bars:?}");
}

#[test]
fn turrets_have_only_a_skill_bar() {
    let bars = Pic::load("turret_charge").read(ALL);
    let skill = |b: &HpBar| matches!(b.kind, Kind::Skill { active: false });
    assert!(bars.len() == 2 && bars.iter().all(skill), "{bars:?}");
    assert!((bars[0].fill - 69).abs() <= 2, "{bars:?}");
}

#[test]
fn white_shield_counts_in_the_length_but_not_in_the_hp() {
    // 血 90 像素，后面 44 像素是白色护盾，正好到头：血是满的
    assert_bars("white_shield", &[(27, 90, 134)]);
    let p = Pic::load("white_shield");
    let bars = p.read(ALL);
    let mut a = Adjust::new(&bars, &bars, None, SCREEN);
    a.find_shields(&Image::new(&p.data, p.w, p.h, 3));
    assert_eq!((a.bars[0].percent(), a.bars[0].white()), (100, 44));
}

#[test]
fn planks_are_not_enemies() {
    // 木板桥：旧版认出十来条只剩一两像素血的敌人；真的是两名干员、两个敌人
    let bars = Pic::load("planks").read(ALL);
    let count = |k: Kind| bars.iter().filter(|b| b.kind == k).count();
    assert_eq!(
        (count(Kind::Operator), count(Kind::Enemy)),
        (2, 2),
        "{bars:?}"
    );
}

#[test]
fn one_big_enemy_does_not_stretch_the_others() {
    // 用户录像：只看清一个大敌人 113，两名满血干员都是 112，普通敌人是 112 / 1.195 = 94
    let operator = |y: i32| HpBar {
        y,
        kind: Kind::Operator,
        ..hp(112, 112, true)
    };
    let small = HpBar {
        y: 200,
        ..hp(33, 80, false)
    };
    let bars = vec![hp(111, 113, true), operator(100), operator(150), small];
    let a = near(bars.clone(), &bars);
    let total: Vec<i32> = a.bars.iter().map(|b| b.total).collect();
    let near = |x: i32| total.iter().any(|t| (t - x).abs() <= 1);
    assert!(near(94) && near(112) && !near(135), "{total:?}");
}

const SHIELD: [u8; 3] = [221, 219, 190];

/// 整条 135 的干员条：蓝的 `hp`，接着 `white` 是护盾，后面空槽。
fn shielded(hp: usize, white: usize, dim: f64) -> Pic {
    let mut p = Pic::plain(300, 80, [120; 3]);
    p.paint(40, 30, 135, 8, [60; 3]);
    p.paint(40, 30, hp, 8, [223, 188, 112]);
    p.paint(40 + hp, 30, white, 8, SHIELD);
    p.resized(1, dim)
}

fn operator_of(p: &Pic, fill: i32) -> Adjust {
    let bar = HpBar {
        thick: 8,
        kind: Kind::Operator,
        ..hp(fill, 135, true)
    };
    let mut a = Adjust::new(&[bar], &[bar], Some(113), SCREEN);
    a.find_shields(&Image::new(&p.data, p.w, p.h, 3));
    a
}

#[test]
fn shield_squeezes_the_hp_part() {
    // 用户录像里跟踪的一名干员：血一直是 47%，护盾慢慢掉完，蓝条从 22 涨到 69（整条 148）
    let real = [(22, 101), (30, 84), (45, 52), (57, 28), (65, 11), (69, 0)];
    for (fill, white) in real {
        let bar = HpBar {
            kind: Kind::Operator,
            shield: white,
            ..hp(fill, 148, true)
        };
        assert!(
            (46..=48).contains(&bar.percent()),
            "{fill} {white} {}",
            bar.percent()
        );
    }
}

#[test]
fn hp_and_shield_are_written_together_then_apart() {
    for dim in [1.0, 0.5] {
        // 蓝 45、白 52，最大血量占 83：血 54%，护盾 63%
        let mut a = operator_of(&shielded(45, 52, dim), 45);
        assert_eq!(a.bars[0].white(), 52, "{dim}");
        a.show_errors(false);
        assert_eq!(a.whole_label(0), "116.9%（54.2%+62.7%）");
        a.pick(0, Some(full("", 3000)));
        assert_eq!(a.whole_label(0), "3507（1627+1880）");
        assert_eq!(a.short(0), "3507"); // 括号里的加起来正好对得上
        a.show_errors(true);
        assert_eq!(a.whole_label(0), "3507±36（1627+1880）");
    }
}

#[test]
fn hp_is_full_when_the_shield_reaches_the_end() {
    let mut a = operator_of(&shielded(90, 45, 1.0), 90);
    a.show_errors(false);
    assert_eq!(a.whole_label(0), "150.0%（100.0%+50.0%）");
    // 把蓝条右头往回拖 9：护盾的右头不动
    a.drag(0, Part::Fill, 40.0 + 81.0);
    assert_eq!((a.bars[0].fill, a.bars[0].white()), (81, 54));
}

#[test]
fn white_things_behind_the_bar_are_not_shields() {
    // 没有护盾、比护盾更白的（刚掉的血、白字、鼠标）、灰墙、比整条还长的浅色地面
    let cases = [
        ([60; 3], 30),
        ([215, 208, 207], 30),
        ([255; 3], 30),
        ([166, 157, 150], 30),
        (SHIELD, 90),
    ];
    for (color, long) in cases {
        let mut p = shielded(80, 0, 1.0);
        p.paint(120, 30, long, 8, color);
        let mut a = operator_of(&p, 80);
        a.show_errors(false);
        assert_eq!((a.bars[0].white(), a.parts(0)), (0, None), "{color:?}");
        assert_eq!(a.whole_label(0), "59.3%", "{color:?}");
    }
    // 真录像里刚掉血的那一截
    let p = Pic::load("just_lost_hp_white");
    let bars = p.read(ALL);
    let mut a = Adjust::new(&bars, &bars, None, SCREEN);
    a.find_shields(&Image::new(&p.data, p.w, p.h, 3));
    let hp: Vec<&HpBar> = a.bars.iter().filter(|b| b.kind == Kind::Operator).collect();
    assert!(hp.len() == 1 && hp[0].white() == 0, "{hp:?}");
}

#[test]
fn enemies_and_skill_bars_have_no_shield() {
    let p = shielded(45, 52, 1.0);
    for kind in [Kind::Enemy, Kind::Skill { active: true }] {
        let mut a = operator_of(&p, 45);
        a.set_kind(0, kind);
        a.find_shield(&Image::new(&p.data, p.w, p.h, 3), 0);
        assert_eq!(a.parts(0), None);
    }
}

#[test]
fn bars_in_a_blurry_video_are_read() {
    // 1080p 视频放大过，暂停时又暗又糊：以前左边的血条漏掉，右边整条短了 6 像素
    let bars = Pic::load("video_1080p_blurry").read(ALL);
    let found: Vec<(Kind, i32, i32)> = bars.iter().map(|b| (b.kind, b.x, b.fill)).collect();
    assert_eq!(
        found,
        [(Kind::Operator, 285, 112), (Kind::Operator, 150, 112)],
        "{bars:?}"
    );
    let under: Vec<i32> = bars.iter().map(|b| b.skill.unwrap().fill).collect();
    // 绿条的头是糊的，亮到一半的地方在 80 左右
    assert!(
        under[0] == 112 && (79..=80).contains(&under[1]),
        "{under:?}"
    );
}

#[test]
fn a_bar_half_under_another_is_found_too() {
    // 上下错开半条、叠着一截，两条都要有（2026-12-26 用户问的）
    let mut pic = Pic::plain(500, 200, [60; 3]);
    for (x, y, fill) in [(100, 60, 70), (150, 64, 60)] {
        pic.paint(x, y, 125, 8, [35; 3]);
        pic.paint(x, y, fill, 8, ORANGE);
    }
    let bars = pic.read(ALL);
    let mut found: Vec<(i32, i32)> = bars.iter().map(|b| (b.x, b.fill)).collect();
    found.sort_unstable();
    assert_eq!(found, [(100, 70), (150, 60)], "{bars:?}");
}

/// 三名干员血条整条 125，后两名挨着，`seam` 是两条之间那道缝，`right` 是右边那名还剩多长。
fn abreast(seam: Option<[u8; 3]>, right: usize) -> Vec<(i32, i32, i32, bool, Option<i32>)> {
    let (blue, green) = ([218, 180, 101], [66, 178, 173]);
    let mut pic = Pic::plain(700, 260, [120; 3]);
    let bars = [(60, 40, 125, 50), (400, 40, 90, 60), (60, 200, 125, 30)];
    for (x, y, hp, sp) in bars
        .into_iter()
        .chain([(300, 120, 125, 115), (415, 120, right, 28)])
    {
        pic.paint(x, y, 125, 12, [60; 3]);
        pic.paint(x, y, hp, 6, blue);
        pic.paint(x, y + 6, sp, 6, green);
    }
    if let Some(color) = seam {
        pic.paint(414, 120, 1, 6, color);
    }
    let bars = pic.read(ALL);
    let row = bars.iter().filter(|b| (b.y - 120).abs() <= 1);
    row.map(|b| (b.x, b.fill, b.total, b.sure, b.skill.map(|s| s.fill)))
        .collect()
}

#[test]
fn operators_pressed_together_are_split_without_a_clear_gap() {
    // 用户截图 2026-12-26（13.webp）：后一条压着前一条，中间只暗一点点，左边那名整条不见了。
    // 左边那名一直蓝到被压住的地方，按满血算、标黄（2026-12-27 用户要求）
    let want = [
        (300, 125, 125, false, Some(115)),
        (415, 125, 125, true, Some(28)),
    ];
    assert_eq!(abreast(Some([203, 168, 94]), 125), want);
    // 一点缝都没有的也拆，标成没把握
    let unsure = [want[0], (415, 125, 125, false, Some(28))];
    assert_eq!(abreast(None, 125), unsure);
    // 右边那名掉了血，看它的空槽到哪
    let hurt = [want[0], (415, 70, 125, false, Some(28))];
    assert_eq!(abreast(None, 70), hurt);
}

#[test]
fn four_operators_in_a_row_are_four_bars() {
    // 录像：四名干员一排紧挨着，缝只比两边暗 4%～18%，原来读成 141/155
    let bars = Pic::load("operators_four_in_a_row").read(ALL);
    let row: Vec<HpBar> = bars.into_iter().filter(|b| (b.y - 40).abs() <= 2).collect();
    let x: Vec<i32> = row.iter().map(|b| b.x).collect();
    assert_eq!(x, [148, 259, 370, 480], "{row:?}");
    assert!(
        row.iter().all(|b| b.fill >= 110 && b.total <= 114),
        "{row:?}"
    );
    let skills: Vec<i32> = row.iter().map(|b| b.skill.unwrap().fill).collect();
    // 第三条橙的到 73 就没了，后面是地上的橙光
    assert_eq!(skills, [42, 111, 73, 46]);
}

#[test]
fn a_clear_video_is_not_misread_with_confidence() {
    // 2026-12-26 用户截图 14：技力 75% 读成 1% 还没标黄；满血的干员中途颜色变了一点，只读了前 94 格
    let bars = Pic::load("video_1080p_many_operators").read(ALL);
    let at = |x: i32, y: i32| {
        let near = |b: &&HpBar| (b.x - x).abs() <= 5 && (b.y - y).abs() <= 2;
        *bars.iter().find(near).unwrap_or_else(|| panic!("{bars:?}"))
    };
    let full = at(15, 114);
    assert!(full.sure && full.fill == full.total, "{full:?}");
    let charge = full.skill.unwrap();
    assert!(
        !charge.active && (92..=94).contains(&charge.fill),
        "{full:?}"
    );
    let charge = at(379, 17).skill.unwrap();
    assert!(
        !charge.active && (25..=27).contains(&charge.fill),
        "{charge:?}"
    );
    let right = at(492, 114);
    assert!(
        right.fill >= 123 && right.total - right.fill <= 1,
        "{right:?}"
    );
    let left = right.skill.unwrap();
    // 橙色到 596 为止；左头差两列，长度直接搬过来，右头就画偏了 3 像素
    let end = right.x + left.fill;
    assert!(left.active && (595..=597).contains(&end), "{right:?}");
    // 两名干员接成一长条，右边那名是满的，中间颜色暗了一段，不是到头了
    let joined = at(379, 17);
    assert!(joined.sure && joined.fill == joined.total, "{joined:?}");
    // 两个装置挨着，都没有技能条；右边那个差 4 像素满
    let next = at(361, 224);
    assert!((119..=121).contains(&next.fill), "{next:?}");
}

#[test]
fn a_full_charge_on_sand_is_not_one_pixel_of_orange() {
    // 录像：沙地上绿条最左边那列混成了橙色，满格的技力读成 1
    let bars = Pic::load("operator_charge_on_sand").read(ALL);
    let skill = bars[0].skill.unwrap();
    assert!(!skill.active && skill.fill >= 148, "{bars:?}");
}

#[test]
fn deploy_boxes_and_card_lines_are_not_bars() {
    // 手牌顶上的职业色条，后面三张是暗的；手牌贴着屏幕底边的黄线
    assert_eq!(Pic::load("card_lines").read(ALL), []);
    assert_eq!(Pic::load("card_bottom_line").read(ALL), []);
    // 一整块蓝灰色的台面
    assert_eq!(Pic::load("blue_table_top").read(ALL), []);
    // 右边蓝色部署框的底边不算；左边两名满血干员还在
    let bars = Pic::load("deploy_box").read(ALL);
    assert!(bars.iter().all(|b| b.x < 150), "{bars:?}");
    assert!(bars.iter().any(|b| b.kind == Kind::Operator), "{bars:?}");
}

#[test]
fn full_bars_on_a_small_screen_are_full() {
    // 960 宽、界面缩放 90%：满的干员血条长 56，右边背景暗一块，整条被量成了 67
    let mut pic = Pic::plain(960, 540, [120; 3]);
    let part = Pic::load("full_on_small_screen");
    for y in 0..part.h {
        let (to, from) = (3 * ((165 + y) * 960 + 590), 3 * y * part.w);
        pic.data[to..to + 3 * part.w].copy_from_slice(&part.data[from..from + 3 * part.w]);
    }
    let bars = pic.read(ALL);
    let seen: Vec<_> = bars.iter().map(|b| (b.fill, b.total)).collect();
    assert_eq!(seen, [(56, 56)]);
    // 真掉了血的不受影响
    pic.paint(640, 190, 28, 4, [60, 65, 70]);
    assert!(pic.read(ALL).iter().all(|b| b.fill < 32 && b.total > 50));
}

#[test]
fn a_low_bar_inside_a_deploy_box_is_kept() {
    // 残血的蓝条，下面隔两行就是部署框的亮边
    let bars = Pic::load("low_bar_in_deploy_box").read(ALL);
    let on = |b: &HpBar| b.kind == Kind::Operator && b.x.abs_diff(34) <= 2 && b.fill < 28;
    assert!(bars.iter().any(on), "{bars:?}");
}

/// 小裁块贴到纯灰的整张画面上，`at` 是左上角。
fn on_screen(name: &str, size: (usize, usize), at: (usize, usize)) -> Vec<HpBar> {
    pasted(name, size, at).read(ALL)
}

fn pasted(name: &str, (w, h): (usize, usize), at: (usize, usize)) -> Pic {
    let mut pic = Pic::plain(w, h, [120; 3]);
    let part = Pic::load(name);
    for y in 0..part.h {
        let (to, from) = (3 * ((at.1 + y) * w + at.0), 3 * y * part.w);
        pic.data[to..to + 3 * part.w].copy_from_slice(&part.data[from..from + 3 * part.w]);
    }
    pic
}

/// 左上角在 (x, y) 附近的那条。
fn bar_at(bars: &[HpBar], x: i32, y: i32) -> HpBar {
    let there = |b: &&HpBar| b.x.abs_diff(x) <= 2 && b.y.abs_diff(y) <= 3;
    *bars
        .iter()
        .find(there)
        .unwrap_or_else(|| panic!("{bars:?}"))
}

#[test]
fn an_operator_just_hit_is_found() {
    // 蓝的后面接着一截刚掉的白血，白的不算
    let bar = bar_at(
        &on_screen("operator_just_hit", (1280, 800), (790, 370)),
        857,
        467,
    );
    assert_eq!(bar.kind, Kind::Operator);
    assert!(bar.fill.abs_diff(28) <= 1 && bar.total.abs_diff(75) <= 1);
}

#[test]
fn a_full_enemy_among_staggered_ones_is_found() {
    let bars = on_screen("enemies_staggered", (960, 540), (270, 122));
    let bar = bar_at(&bars, 450, 212);
    assert_eq!((bar.kind, bar.fill == bar.total), (Kind::Enemy, true));
}

#[test]
fn two_joined_operators_misread_as_one_are_split() {
    // 原来认成一条 165/180 的
    let bars = on_screen("operators_joined", (2304, 1440), (1470, 360));
    let pic = pasted("operators_joined", (2304, 1440), (1470, 360));
    let mut a = Adjust::new(&bars, &bars, None, (2304, 1440));
    a.fill_up(&Image::new(&pic.data, pic.w, pic.h, 3));
    let skills = bars;
    let bars = a.bars;
    let (left, right) = (bar_at(&bars, 1488, 583), bar_at(&bars, 1624, 583));
    assert!(left.fill == left.total && left.total.abs_diff(134) <= 2);
    assert!(right.fill.abs_diff(119) <= 2 && right.total == left.total);
    let (left, right) = (bar_at(&skills, 1488, 583), bar_at(&skills, 1624, 583));
    assert!(matches!(left.skill, Some(Skill { active: false, .. })));
    assert!(matches!(right.skill, Some(Skill { active: true, .. })));
}

#[test]
fn a_lone_orange_bar_on_bright_ground_is_found() {
    let bars = on_screen("only_orange", (2304, 1440), (448, 400));
    let bar = bar_at(&bars, 473, 420);
    assert_eq!(bar.kind, Kind::Skill { active: true });
    // 两头糊掉一两列，显示前才补满
    let pic = pasted("only_orange", (2304, 1440), (448, 400));
    let mut a = Adjust::new(&bars, &bars, None, (2304, 1440));
    a.fill_up(&Image::new(&pic.data, pic.w, pic.h, 3));
    let bar = bar_at(&a.bars, 473, 420);
    assert!(bar.fill == bar.total && (134..=135).contains(&bar.total));
}

#[test]
fn a_right_end_under_the_next_bar_counts_as_full() {
    // 2026-12-27 用户截图：3 号满血，右头被 4 号盖住，读成 91.1%
    let bars = on_screen("devices_and_covered", (1920, 1080), (300, 425));
    let pic = pasted("devices_and_covered", (1920, 1080), (300, 425));
    let mut a = Adjust::new(&bars, &bars, None, SCREEN);
    a.fill_up(&Image::new(&pic.data, pic.w, pic.h, 3));
    let bar = bar_at(&a.bars, 558, 442);
    assert_eq!((bar.fill == bar.total, bar.sure), (true, false), "{bar:?}");
    assert!(bar_at(&bars, 669, 442).sure);
}

#[test]
fn two_devices_side_by_side_are_two_bars() {
    let mut pic = pasted("devices_and_covered", (1920, 1080), (300, 425));
    let mut bars = pic.read(ALL);
    for x in [528, 651] {
        let bar = bar_at(&bars, x, 649);
        assert_eq!(bar.kind, Kind::Operator);
        assert!((120..=121).contains(&bar.fill), "{bar:?}");
        assert_eq!(bar.total, 125, "{bar:?}");
    }
    // 显示前「差一两像素就算满」不能把左边那台补满
    bars.sort_by_key(|b| (b.y, b.x));
    let mut a = Adjust::new(&bars, &[], None, SCREEN);
    a.fill_up(&Image::new(&pic.data, pic.w, pic.h, 3));
    let left = bar_at(&a.bars, 528, 649);
    assert!(left.fill < left.total);

    // 视频把接缝压糊了，下面又都没有技能条：原来一台都认不出。两头糊了，只要求认出两条、标黄
    for y in 647..656 {
        let color = |x: usize| -> [u8; 3] {
            let at = 3 * (y * pic.w + x);
            pic.data[at..at + 3].try_into().unwrap()
        };
        let (from, to) = (color(645), color(651));
        for x in 646..651 {
            let t = (x - 645) as f64 / 6.0;
            let dim = if x >= 649 { 0.7 } else { 1.0 };
            let mix = |c| (f64::from(from[c]) * (1.0 - t) + f64::from(to[c]) * t) * dim;
            pic.paint(x, y, 1, 1, [0, 1, 2].map(|c| mix(c) as u8));
        }
    }
    let bars = pic.read(ALL);
    for x in [528, 651] {
        let bar = bar_at(&bars, x, 649);
        assert_eq!((bar.kind, bar.sure), (Kind::Operator, false));
        assert!(100 * bar.fill >= 95 * bar.total, "{bar:?}");
    }
}

#[test]
fn a_blue_end_washed_out_by_video_still_counts() {
    // 2026-12-27 用户截图：右头三列发白的蓝没算，51% 读成 49%；真的掉血白段照旧不算
    let mut pic = Pic::plain(1920, 1080, [91, 91, 79]);
    let mut bar = |x, y, fill: usize, after: &[[u8; 3]]| {
        pic.paint(x, y, 125, 7, [50, 50, 45]);
        pic.paint(x, y, fill, 7, [190, 163, 95]);
        for (i, color) in after.iter().enumerate() {
            pic.paint(x + fill + i, y, 1, 7, *color);
        }
    };
    (0..3).for_each(|i| bar(300 + 300 * i, 200, 125, &[]));
    bar(
        441,
        445,
        61,
        &[[181, 158, 119], [176, 160, 122], [170, 155, 121]],
    );
    bar(841, 445, 61, &[[212, 216, 213]; 9]);
    let bars = pic.read(ALL);
    assert_eq!(bar_at(&bars, 441, 445).fill, 64);
    assert_eq!(bar_at(&bars, 841, 445).fill, 61);
}

#[test]
fn a_bar_put_by_kind_is_as_long_as_its_kind() {
    // 2026-12-27 用户定的拉法：先选种类，点一下放下，整条长度不用管
    let mut a = Adjust::new(&[], &[], Some(100), SCREEN);
    let full = a.full_of(Kind::Operator, 6);
    let (i, new) = a.put(rect(300, 200, 40, 6), true, Kind::Operator);
    assert!(new);
    assert_eq!(
        (a.bars[i].x, a.bars[i].fill, a.bars[i].total),
        (300, 40, full)
    );
    // 长度锁住，血只能在整条里拖
    a.drag(i, Part::Right, f64::from(300 + full));
    assert_eq!((a.bars[i].x, a.bars[i].total), (300, full));
    a.drag(i, Part::Fill, 900.0);
    assert_eq!((a.bars[i].fill, a.bars[i].total), (full, full));
    a.drag(i, Part::Fill, 350.0);
    // 同一处再点不多出一条，也不冲掉拖好的
    assert_eq!(
        a.put(rect(302, 201, 90, 6), true, Kind::Operator),
        (i, false)
    );
    assert_eq!((a.bars.len(), a.bars[i].fill), (1, 50));
    // 紧挨着的、下面的技力条都是另一条；没找到颜色的先当满的
    let (j, new) = a.put(rect(300 + full, 200, 1, 6), false, Kind::Operator);
    assert!(new && a.bars[j].fill == full && !a.bars[j].sure);
    let charge = Kind::Skill { active: false };
    assert!(a.put(rect(300, 206, 20, 6), true, charge).1);
    assert_eq!(a.bars.len(), 3);
}

#[test]
fn a_bar_put_before_any_length_is_known_can_still_be_stretched() {
    let mut a = Adjust::new(&[], &[], None, SCREEN);
    let (i, _) = a.put(rect(300, 200, 40, 6), true, Kind::Enemy);
    a.drag(i, Part::Right, 420.0);
    assert_eq!(a.bars[i].total, 120);
}

#[test]
fn one_misread_enemy_does_not_change_every_length() {
    // 2026-12-27 用户日志：(898,516) 的 104 读成 80 还说看清了，干员全按 96 算
    let bar = |x, y, fill, total, sure, kind| HpBar {
        x,
        y,
        thick: 6,
        fill,
        total,
        sure,
        kind,
        skill: None,
        shield: 0,
    };
    let bars = [
        bar(961, 430, 73, 104, false, Kind::Enemy),
        bar(898, 516, 58, 80, true, Kind::Enemy),
        bar(669, 443, 125, 125, true, Kind::Operator),
        bar(440, 446, 66, 125, false, Kind::Operator),
        bar(410, 514, 125, 125, true, Kind::Operator),
        bar(305, 540, 124, 124, false, Kind::Operator),
        bar(780, 540, 124, 124, true, Kind::Operator),
    ];
    let a = Adjust::new(&bars, &bars, Some(94), SCREEN);
    // 满血的干员是 125，敌人是它的 1/1.195：104.6
    assert_eq!(a.length(), Some(105));
    assert_eq!(bar_at(&a.bars, 440, 446).total, 125);
    assert_eq!(bar_at(&a.bars, 961, 430).total, 105);
    let wrong = bar_at(&a.bars, 898, 516);
    assert_eq!((wrong.fill, wrong.total, wrong.sure), (58, 105, false));
    assert!((124..=125).contains(&a.full_of(Kind::Operator, 6)));
}

#[test]
fn a_click_anywhere_on_a_bar_gives_the_same_ends() {
    // 2026-12-27 用户截图：左头那一列发暗，点中间是 104，点左边是 105
    let pic = Pic::load("boss_soft_left");
    let image = Image::new(&pic.data, pic.w, pic.h, 3);
    for x in 32..131 {
        for y in 23..=25 {
            let fill = fill_at(&image, x, y, Some(6)).unwrap();
            assert_eq!((fill.x, fill.w), (29, 105), "{x} {y}");
        }
    }
}

#[test]
fn a_boss_bar_is_measured_not_guessed() {
    // 2026-12-27 用户要求：Boss 的条有长有短，不能按普通敌人的倍数猜
    let pic = Pic::load("boss_soft_left");
    let image = Image::new(&pic.data, pic.w, pic.h, 3);
    let fill = fill_at(&image, 80, 24, Some(6)).unwrap();
    assert_eq!(kind_of(&image, fill).0, Kind::Boss);
    assert_eq!(long_total(&image, fill), Some(133));

    // 横贯半个屏幕的：不满、满的都量得到
    let mut pic = Pic::plain(1920, 1080, [110; 3]);
    pic.paint(300, 200, 900, 8, [60; 3]);
    pic.paint(300, 200, 640, 8, [44, 44, 168]);
    pic.paint(300, 400, 900, 8, [44, 44, 168]);
    let image = Image::new(&pic.data, pic.w, pic.h, 3);
    for (y, left) in [(204, 640), (404, 900)] {
        let fill = fill_at(&image, 500, y, Some(6)).unwrap();
        assert_eq!((fill.x, fill.w), (300, left));
        assert_eq!(long_total(&image, fill), Some(900));
    }
    // 地面是黑的，看不出槽到哪，就不说
    let mut pic = Pic::plain(1920, 1080, [8; 3]);
    pic.paint(300, 200, 640, 8, [44, 44, 168]);
    let image = Image::new(&pic.data, pic.w, pic.h, 3);
    let fill = fill_at(&image, 500, 204, Some(6)).unwrap();
    assert_eq!(long_total(&image, fill), None);
}

#[test]
fn a_boss_without_a_right_end_waits_for_a_drag() {
    let mut a = Adjust::new(&[], &[], Some(100), SCREEN);
    let i = a.add_boss(rect(300, 200, 105, 8), None);
    assert!(a.is_endless(i));
    assert_eq!(a.label(i), "--%");
    a.drag(i, Part::Right, 510.0);
    assert_eq!(
        (a.bars[i].fill, a.bars[i].total, a.is_endless(i)),
        (105, 210, false)
    );
    assert!(a.label(i).starts_with("50.0"), "{}", a.label(i));
    // 量到了的不受敌人的整条长度影响，拖左头也不动右头
    a.remove(i);
    assert_eq!(a.other(), None);
    let j = a.add_boss(rect(300, 300, 105, 8), Some(133));
    a.drag(j, Part::Left, 298.0);
    assert_eq!(
        (a.bars[j].x, a.bars[j].fill, a.bars[j].total),
        (298, 107, 135)
    );
}

#[test]
fn a_blurred_bar_beside_another_is_not_lost() {
    // 2026-12-27 用户截图：两台装置挨着，画面糊一点就漏掉右边的，或者两条都漏
    for name in ["devices_blurred", "devices_half_read"] {
        let pic = Pic::load(name);
        let image = Image::new(&pic.data, pic.w, pic.h, 3);
        let all = find_hp_bars(&image, rect(0, 0, pic.w as i32, pic.h as i32));
        let row = |b: &&HpBar| (145..=151).contains(&b.y) && b.kind == Kind::Operator;
        let mut found: Vec<&HpBar> = all.iter().filter(row).collect();
        found.sort_by_key(|b| b.x);
        assert_eq!(found.len(), 2, "{name} {all:?}");
        for (b, x) in found.iter().zip([28, 151]) {
            assert!((b.x - x).abs() <= 2 && b.fill >= 120, "{name} {b:?}");
        }
    }
}

#[test]
fn teal_gaps_between_tiles_are_not_bars() {
    // 真截图里的地砖缝：一样长、一样粗、两段挨着，只是绿和蓝一样多
    let mut pic = Pic::plain(700, 200, [112, 95, 87]);
    let rows = [
        [219, 222, 131],
        [216, 219, 128],
        [206, 205, 126],
        [202, 201, 122],
    ];
    for x in [100, 163] {
        for (y, color) in (100..).zip(rows) {
            pic.paint(x, y, 61, 1, color);
        }
    }
    for x in [300, 400] {
        pic.paint(x, 50, 63, 4, [218, 180, 101]);
    }
    let bars = pic.read(ALL);
    assert!(bars.iter().all(|b| b.y < 90), "{bars:?}");
}

#[test]
fn a_full_bar_across_the_top_needs_no_drag() {
    // 2026-12-27 用户截图：满血的大 Boss 条右头外面一样黑，看不出头；它在屏幕正中，两头离边一样远
    let mut pic = Pic::plain(1920, 300, [25; 3]);
    pic.paint(563, 129, 795, 9, [36, 33, 170]);
    pic.paint(563, 200, 700, 9, [36, 33, 170]);
    let image = Image::new(&pic.data, pic.w, pic.h, 3);
    let at = |y: i32| fill_at(&image, 900, y, Some(6)).unwrap();
    assert_eq!(long_total(&image, at(133)), Some(795));
    // 不满的不能靠这个猜
    assert_eq!(long_total(&image, at(204)), None);
}

#[test]
fn a_whole_bar_moves_without_changing_length() {
    let mut a = Adjust::new(&[hp(47, 94, true)], &[], Some(94), SCREEN);
    a.move_to(0, (300, 200));
    let b = a.bars[0];
    assert_eq!(
        (b.x, b.y, b.fill, b.total, b.sure),
        (300, 200, 47, 94, false)
    );
}

#[test]
fn three_empty_pixels_are_not_full() {
    // 2026-12-27 用户日志：整条是 125，按敌人的 104 换算成 124，122 的就补成了满的
    let op = |x: i32, y: i32, fill: i32, total: i32| HpBar {
        x,
        y,
        thick: 6,
        kind: Kind::Operator,
        ..hp(fill, total, true)
    };
    let mut bars = vec![
        hp(73, 104, true),
        op(669, 442, 125, 125),
        op(410, 514, 125, 125),
        op(780, 540, 124, 124),
        op(305, 540, 124, 124),
        op(366, 738, 125, 125),
        op(650, 648, 122, 122),
    ];
    bars[5].skill = Some(Skill {
        fill: 122,
        active: true,
    });
    let pic = Pic::plain(1920, 1080, [30; 3]); // 地面黑，看不出空槽
    let mut a = Adjust::new(&bars, &bars, Some(94), (1920, 1080));
    a.fill_up(&Image::new(&pic.data, pic.w, pic.h, 3));
    let at = |x: i32, y: i32| {
        let bar = a.bars.iter().find(|b| (b.x, b.y) == (x, y)).unwrap();
        (bar.fill, bar.total)
    };
    assert_eq!(at(650, 648), (122, 125));
    assert_eq!(at(366, 744), (122, 125));
    // 真满的还是满的
    assert_eq!(at(780, 540), (125, 125));
    assert_eq!(at(366, 738), (125, 125));
}

#[test]
fn a_skill_bar_ends_where_its_colour_ends() {
    // 2026-12-27 用户截图：橙色比上面的血短 3 像素，写成了 100%
    let bars = on_screen("skill_almost_full", (1920, 1080), (300, 490));
    let mut a = Adjust::new(&bars, &bars, None, (1920, 1080));
    let pic = pasted("skill_almost_full", (1920, 1080), (300, 490));
    a.fill_up(&Image::new(&pic.data, pic.w, pic.h, 3));
    let find = |kind: Kind| {
        let row = |b: &&HpBar| b.kind == kind && (b.x - 366).abs() <= 2 && b.y > 700;
        *a.bars.iter().find(row).unwrap()
    };
    let (blood, skill) = (find(Kind::Operator), find(Kind::Skill { active: true }));
    assert_eq!(blood.fill, blood.total);
    assert!((2..=4).contains(&(skill.total - skill.fill)), "{skill:?}");
}

#[test]
fn everyone_has_the_same_whole_length() {
    // 2026-12-27 录像：满的 150，整条估成 158，写成 95% 还标着有把握
    let bars = on_screen("one_length_for_all", (2560, 1440), (790, 690));
    let full = bars
        .iter()
        .find(|b| (b.x - 808).abs() <= 2 && (b.y - 854).abs() <= 2)
        .unwrap();
    assert_eq!((full.fill, full.total, full.sure), (150, 150, true));
}

#[test]
fn a_longer_skill_bar_shows_where_the_whole_ends() {
    // 2026-12-27 录像：血 140、技能条 150，后面没看出空槽，血写成了 100%
    let bars = on_screen("longer_skill", (2560, 1440), (1560, 560));
    let hurt = bars.iter().find(|b| (b.y - 700).abs() <= 2).unwrap();
    assert!((139..=141).contains(&hurt.fill), "{hurt:?}");
    assert!((149..=151).contains(&hurt.total), "{hurt:?}");
}

#[test]
fn cube_and_tile_edges_are_not_blood() {
    // 2026-12-27 录像：出口方块的亮边、地砖的蓝边，写成了 100% 还标着有把握
    let bars = on_screen("cube_and_tile_edges", (2560, 1440), (560, 840));
    assert_eq!(bars, []);
}

#[test]
fn blood_starts_where_its_colour_starts() {
    // 左边的背景也发青、和血差不多：头不能算到背景上去
    let mut pic = Pic::plain(700, 200, [60, 70, 80]);
    pic.paint(295, 90, 5, 40, [86, 92, 51]);
    pic.paint(300, 100, 132, 7, [24, 30, 33]);
    pic.paint(300, 100, 125, 7, [110, 96, 57]);
    pic.paint(300, 107, 60, 7, [7, 72, 105]);
    let bars = pic.read(ALL);
    let b = bars.iter().find(|b| b.kind == Kind::Operator).unwrap();
    assert_eq!((b.x, b.fill), (300, 125), "{b:?}");
}

#[test]
fn blood_goes_on_behind_an_icon() {
    // 同一批：爆炸图标盖在满血、满技力的干员条中间，写成了 32%；右边紧挨着另一条
    let bars = on_screen("icon_over_blood", (2560, 1440), (1120, 590));
    let ours: Vec<&HpBar> = bars.iter().filter(|b| b.kind == Kind::Operator).collect();
    assert_eq!(ours.len(), 2, "{bars:?}");
    for b in ours {
        assert!((148..=152).contains(&b.fill), "{b:?}");
        assert!(b.skill.is_some_and(|s| s.fill >= 148), "{b:?}");
    }
}

#[test]
fn grass_and_lamps_are_not_bars() {
    // 同一批：血条底下的草写成 14% 的技力；箱子上的蓝灯写成干员的血
    let bars = on_screen("grass_under_blood", (2560, 1440), (960, 730));
    assert_eq!(bars.len(), 1, "{bars:?}");
    assert!(bars[0].skill.is_none(), "{bars:?}");
    let bars = on_screen("crate_lamps", (2560, 1440), (590, 1050));
    assert_eq!(bars, []);
}

#[test]
fn an_operator_without_a_skill_bar_is_not_missed() {
    // 2026-12-27 录像：技能条几乎是空的干员没标出来；照同一画面里别的条的颜色、粗细补上。
    // 左头被法杖挡着几像素，真的约 123，所以要标成没把握
    let bars = on_screen("no_skill_bar", (2560, 1440), (1480, 380));
    let b = bar_at(&bars, 1655, 410);
    assert!((113..=125).contains(&b.fill) && !b.sure, "{b:?}");
    assert_eq!((b.kind, b.skill), (Kind::Operator, None), "{b:?}");
}

#[test]
fn empty_slot_over_the_same_color_is_not_skill() {
    // 2026-12-27 录像：空槽底下的地砖也是绿的，81%、32% 写成了 94%、71%；
    // 弹药类技能底下是黄地板，三分之二写成了满的
    let cases = [
        ("green_floor_in_slot", (540, 1000), (580, 1046), 122, false),
        ("green_rail_in_slot", (540, 1000), (580, 1046), 49, false),
        ("sand_in_ammo_slot", (1000, 1120), (1032, 1154), 98, true),
    ];
    for (name, at, (x, y), fill, active) in cases {
        let bars = on_screen(name, (2304, 1440), at);
        let skill = bar_at(&bars, x, y).skill;
        let skill = skill.unwrap_or_else(|| panic!("{name} {bars:?}"));
        assert!(skill.fill.abs_diff(fill) <= 1, "{name} {bars:?}");
        assert_eq!(skill.active, active, "{name}");
    }
}

#[test]
fn skill_behind_a_number_is_not_sure() {
    // 2026-12-27 录像：接近一半的技能时长被绿色的「2104」盖住，写成 9% 还标着有把握
    let bars = on_screen("number_over_skill", (2304, 1440), (440, 660));
    assert!(!bar_at(&bars, 486, 690).sure, "{bars:?}");
}

#[test]
fn whole_length_comes_from_where_slots_end() {
    // 2026-12-27 录像：好几条血都停在 131，互相作证成了整条 131、满血；空槽其实到 135
    let bars = on_screen("empty_slots_same_end", (2304, 1440), (1330, 390));
    for (x, y) in [(1454, 410), (1476, 476), (1354, 582), (1479, 613)] {
        let b = bar_at(&bars, x, y);
        assert!(b.total.abs_diff(135) <= 1, "{bars:?}");
    }
    assert!(bar_at(&bars, 1354, 582).fill < 135, "{bars:?}");
}

#[test]
fn red_with_a_skill_bar_below_is_as_long_as_any_enemy() {
    // 2026-12-27 用户定的：下面有技能条也按普通敌人的长度，那条多半是被压着的干员的；分不清，标黄
    let bars = on_screen("device_orange_below", (2304, 1440), (1630, 360));
    let b = bar_at(&bars, 1742, 614);
    assert_eq!(b.kind, Kind::Enemy, "{bars:?}");
    assert!(
        b.fill.abs_diff(28) <= 1 && b.total.abs_diff(113) <= 1 && !b.sure,
        "{bars:?}"
    );
}

#[test]
fn floor_and_trim_are_not_skill_bars() {
    // 2026-12-27 录像：浅色的地面当成了技能条，花边整个当成了干员
    let bars = on_screen("pale_floor_no_skill", (2304, 1440), (1040, 770));
    let b = bar_at(&bars, 1077, 796);
    assert!(b.skill.is_none() && b.fill.abs_diff(81) <= 1, "{bars:?}");
    let bars = on_screen("green_trim_no_bar", (2304, 1440), (790, 420));
    assert!(bars.is_empty(), "{bars:?}");
}

#[test]
fn blurry_skill_stops_where_it_gets_too_dark() {
    // 2026-12-27 录像：画面糊，86 写成了 92
    let bars = on_screen("blurry_skill_end", (2304, 1440), (1320, 360));
    let skill = bar_at(&bars, 1348, 385).skill;
    assert!(skill.is_some_and(|s| s.fill.abs_diff(86) <= 1), "{bars:?}");
}

#[test]
fn a_blue_end_faded_by_video_is_still_full() {
    // 2026-12-27 录像：满的 135 只量到 132，后面两列淡了；真的空槽要暗得多
    let faded = |name: &str, at: (usize, usize), (x, y): (i32, i32)| {
        let pic = pasted(name, (2304, 1440), at);
        let bar = bar_at(&pic.read(ALL), x, y);
        assert!((131..=135).contains(&bar.fill), "{bar:?}");
        // 收尾对边以后多半已经量全了；这里单考只量到 132 时补不补
        let short = HpBar { fill: 132, ..bar };
        fades_out(&Image::new(&pic.data, pic.w, pic.h, 3), &short)
    };
    assert!(faded("blurry_full_blue", (1535, 1075), (1552, 1093)));
    assert!(!faded("empty_slots_same_end", (1330, 390), (1354, 582)));
}

#[test]
fn a_sliver_with_its_slot_showing_is_found() {
    // 2026-12-27 录像：只剩一小截的敌人漏了，后面的空槽看得见
    let bars = on_screen("sliver_on_slot", (2304, 1440), (290, 980));
    let b = bar_at(&bars, 308, 996);
    assert!(b.fill.abs_diff(12) <= 1, "{bars:?}");
}

#[test]
fn icon_with_an_impossible_length_is_not_sure() {
    // 2026-12-27 录像：界面上的橙色敌人图标，整条长度和哪种都对不上
    let bars = on_screen("odd_length_icon", (2304, 1440), (1025, 105));
    assert!(bars.iter().all(|b| !b.sure), "{bars:?}");
}

#[test]
fn a_green_tile_edge_is_not_a_sure_skill_bar() {
    // 2026-12-27 录像：绿地砖的边当成了技能条，整条只有 61，哪种都对不上
    let bars = on_screen("tile_not_skill", (2304, 1440), (465, 1100));
    assert!(bars.iter().all(|b| !b.sure), "{bars:?}");
}

#[test]
fn small_video_pairs_are_found_but_not_sure() {
    // 2026-12-27：480p 里条只有两三行，原来一条都认不出
    let bars = on_screen("small480_pairs", (854, 534), (430, 225));
    for (x, y) in [(481, 236), (483, 282), (487, 333)] {
        let b = bar_at(&bars, x, y);
        assert!(
            b.kind == Kind::Operator && b.skill.is_some() && !b.sure,
            "{bars:?}"
        );
        assert!(b.total.abs_diff(56) <= 1, "{b:?}");
    }
}

#[test]
fn small_video_bars_take_one_of_the_two_lengths() {
    // 960 宽只有 56 和 62 两种，原来推成了 65
    let bars = on_screen("small540_pairs", (960, 600), (270, 240));
    assert!(bars.len() >= 7, "{bars:?}");
    assert!(bars.iter().all(|b| b.total.abs_diff(62) <= 1), "{bars:?}");
    let b = bar_at(&bars, 552, 434);
    assert!(b.fill.abs_diff(49) <= 1, "{b:?}");
}

#[test]
fn a_small_video_window_on_a_big_desktop_reads_the_same() {
    let small = pasted("small540_pairs", (960, 600), (270, 240));
    let alone = small.read(ALL);
    let (left, top) = (700, 400);
    let mut desk = Pic::plain(2560, 1440, [50; 3]);
    for y in 0..small.h {
        let (to, from) = (3 * ((top + y) * desk.w + left), 3 * y * small.w);
        desk.data[to..to + 3 * small.w].copy_from_slice(&small.data[from..from + 3 * small.w]);
    }
    // 手框的差几个像素
    let bars = desk.read(Rect {
        x: left as i32 - 2,
        y: top as i32 + 1,
        w: 963,
        h: 598,
    });
    assert!(bars.len() + 1 >= alone.len(), "{alone:?} {bars:?}");
    let same = bars.iter().filter(|b| {
        alone.iter().any(|a| {
            a.x.abs_diff(b.x - left as i32) <= 1
                && a.y.abs_diff(b.y - top as i32) <= 1
                && a.fill.abs_diff(b.fill) <= 1
                && a.total.abs_diff(b.total) <= 1
        })
    });
    assert!(same.count() + 1 >= alone.len(), "{alone:?} {bars:?}");
}

#[test]
fn an_enemy_over_an_operator_keeps_its_own_length() {
    // 2026-12-27 用户问的：普通敌人（整条 105）压在带技能条的干员（125）身上，
    // 干员的技能条不能算成敌人的，整条不能跟着变长
    let mut found = 0;
    for skill in [40, 90, 125] {
        for (dx, dy) in [(-4, -3), (0, 0), (4, 3), (0, 7), (30, 0)] {
            let mut pic = Pic::plain(1920, 1080, [96, 104, 110]);
            for y in [300, 500, 700] {
                let ours = [[300, y], [1200, y]];
                for [x, y] in ours {
                    pic.paint(x, y, 125, 14, [45, 50, 54]);
                    pic.paint(x, y, 125, 7, [196, 160, 92]);
                    pic.paint(x, y + 7, skill, 7, [66, 150, 130]);
                }
            }
            let (x, y) = ((1200 + dx) as usize, (500 + dy) as usize);
            pic.paint(x, y, 105, 7, [40, 44, 48]);
            pic.paint(x, y, 60, 7, [48, 92, 190]);
            let bars = pic.read(ALL);
            for b in bars.iter().filter(|b| b.kind == Kind::Enemy) {
                assert!(b.total.abs_diff(105) <= 2, "{skill} {dx} {dy} {b:?}");
                found += 1;
            }
        }
    }
    assert!(found >= 12, "{found}");
}

#[test]
fn a_pinned_bar_is_read_at_the_same_place_next_time() {
    // 2026-12-27 用户要求：固定以后再截同一个画面，位置、长度、种类不变，只重新看剩多少
    let picture = |fill: usize, x: usize| {
        let mut pic = Pic::plain(1280, 720, [96, 104, 110]);
        pic.paint(x, 300, 112, 6, [40, 44, 48]);
        pic.paint(x, 300, fill, 6, [48, 92, 190]);
        pic
    };
    let new = |pic: &Pic| {
        let bars = pic.read(ALL);
        Adjust::new(&bars, &bars, None, (1280, 720))
    };
    let (first, second) = (picture(90, 400), picture(30, 400));
    let mut a = new(&first);
    let i = a.add_pulled(rect(400, 300, 90, 6), (Kind::Enemy, None), 112, true);
    a.toggle_pin(&Image::new(&first.data, 1280, 720, 3), i);
    assert!(a.is_pinned(i));
    let pins = a.pins();
    assert_eq!(pins.len(), 1);

    let mut b = new(&second);
    let i = b.place_pin(&Image::new(&second.data, 1280, 720, 3), &pins[0]);
    let bar = b.bars[i];
    assert_eq!((bar.x, bar.y, bar.fill, bar.total), (400, 300, 30, 112));
    assert_eq!(
        b.bars.len(),
        1,
        "自动认出来的那条要换掉，不能重复：{:?}",
        b.bars
    );
    assert!(b.is_pinned(i) && bar.sure);
    // 下次接着用；换了设置重算也还在
    assert_eq!(b.pins()[0].bar.total, 112);
    let again = new(&second).keep(&b);
    assert_eq!((again.bars.len(), again.is_pinned(0)), (1, true));
    assert_eq!(again.bars[0].total, 112);

    // 那里没有条了：不硬给数字，人拖一下就写
    let empty = Pic::plain(1280, 720, [96, 104, 110]);
    let mut c = new(&empty);
    let i = c.place_pin(&Image::new(&empty.data, 1280, 720, 3), &pins[0]);
    assert_eq!((c.label(i).as_str(), c.bars[i].sure), ("--%", false));
    c.drag(i, Part::Fill, 456.0);
    c.show_errors(false);
    assert_eq!((c.label(i).as_str(), c.bars[i].total), ("50.0%", 112));

    // 窗口挪了，跟着挪
    let moved = picture(60, 500);
    let mut d = new(&moved);
    let i = d.place_pin(
        &Image::new(&moved.data, 1280, 720, 3),
        &pins[0].moved(100, 0),
    );
    assert_eq!((d.bars[i].x, d.bars[i].fill), (500, 60));

    // 取消固定、删掉的下次就没有了
    b.toggle_pin(&Image::new(&second.data, 1280, 720, 3), 0);
    assert!(b.pins().is_empty());
    d.remove(i);
    assert!(d.pins().is_empty());
}

#[test]
fn other_bars_of_one_length_change_together() {
    // 2026-12-27 用户要求：加「其他」这一种，包括 Boss；拉一条，一样长的一起变，也能填像素；
    // 长短不同的各按自己的（同一天的截图：105 的那条被套上 796，成了 13%）
    let mut a = Adjust::new(&[hp(47, 94, true)], &[], Some(94), SCREEN);
    assert!(!a.has_other());
    let i = a.add_boss(rect(300, 200, 100, 8), Some(400));
    let j = a.add_boss(rect(300, 300, 50, 8), Some(133));
    let totals = |a: &Adjust| a.bars.iter().map(|b| b.total).collect::<Vec<_>>();
    assert_eq!((totals(&a), a.other()), (vec![94, 400, 133], Some(133)));
    a.drag(j, Part::Right, 500.0);
    assert_eq!(totals(&a), [94, 400, 200]);
    a.drag(j, Part::Right, 700.0); // 拉成一样长，以后就一起变
    a.drag(i, Part::Right, 700.0);
    // 拉一条的右头，全部一起变；敌人不变
    a.drag(j, Part::Right, 500.0);
    assert_eq!((totals(&a), a.other()), (vec![94, 200, 200], Some(200)));
    // 填像素也一样；打到一半比血还短的，打完变回来
    a.set_kind_length(j, 60);
    assert_eq!(totals(&a), [94, 100, 60]);
    a.set_kind_length(j, 250);
    assert_eq!(totals(&a), [94, 250, 250]);
    a.show_errors(false);
    assert_eq!((a.short(i), a.short(j)), ("40.0%".into(), "20.0%".into()));
    // 只拖血，整条不变，也不会撑长
    a.drag(j, Part::Fill, 900.0);
    assert_eq!(totals(&a), [94, 250, 250]);
    // 满了，两根线叠着：往外拖改的是整条；没满的、敌人的照旧
    assert_eq!(a.outward(j, Part::Fill), Part::Right);
    assert_eq!(a.outward(i, Part::Fill), Part::Fill);
    assert_eq!(a.outward(0, Part::Fill), Part::Fill);
    // 敌人改成「其他」照原来的长度，能拉；改回来又是 94
    a.set_kind(0, Kind::Boss);
    assert_eq!((totals(&a), a.is_locked(0)), (vec![94, 250, 250], false));
    a.drag(0, Part::Right, 240.0);
    assert_eq!(totals(&a), [200, 250, 250]);
    a.set_kind_length(j, 300);
    assert_eq!(totals(&a), [200, 300, 300]);
    a.set_kind(0, Kind::Enemy);
    assert_eq!((totals(&a), a.is_locked(0)), (vec![94, 300, 300], true));
    // 换了设置重算，长度还在
    let fresh = Adjust::new(&[hp(47, 94, true)], &[], Some(104), SCREEN);
    assert_eq!(fresh.keep(&a).other(), Some(300));
    // 拉着放的，没找到颜色也算「其他」
    let k = a.add_pulled(rect(300, 400, 180, 8), (Kind::Enemy, None), 180, false);
    assert_eq!((a.bars[k].kind, a.other()), (Kind::Boss, Some(180)));
    // 都没有了，长度也不留
    for i in [k, j, i] {
        a.remove(i);
    }
    assert_eq!((a.has_other(), a.other()), (false, None));
}

#[test]
fn a_pinned_other_bar_keeps_its_length() {
    // 固定住的 Boss 条，下次只看里面剩多少（2026-12-27 用户问的）
    let picture = |fill: usize| {
        let mut pic = Pic::plain(1280, 720, [96, 104, 110]);
        pic.paint(400, 60, 500, 8, [40, 44, 48]);
        pic.paint(400, 60, fill, 8, [44, 44, 168]);
        pic
    };
    let (first, second, empty) = (picture(400), picture(125), picture(0));
    let image = |p: &'_ Pic| p.data.clone();
    let (one, two, three) = (image(&first), image(&second), image(&empty));
    let view = |d| Image::new(d, 1280, 720, 3);
    let new = || Adjust::new(&[], &[], Some(94), (1280, 720));
    let mut a = new();
    let i = a.add_boss(rect(400, 60, 400, 8), None);
    // 还不知道整条多长就固定：下次也不乱写
    a.toggle_pin(&view(&one), i);
    let mut b = new();
    let j = b.place_pin(&view(&two), &a.pins()[0]);
    assert_eq!(b.label(j), "--%");
    // 拉好长度，下次直接量出来
    a.drag(i, Part::Right, 900.0);
    let mut b = new();
    let j = b.place_pin(&view(&two), &a.pins()[0]);
    b.show_errors(false);
    assert_eq!((b.bars[j].fill, b.bars[j].total), (125, 500));
    assert_eq!((b.other(), b.bars[j].sure), (Some(500), true));
    // 空了：不写剩多少，调长度也不会冒出数字来
    let mut c = new();
    let k = c.place_pin(&view(&three), &a.pins()[0]);
    c.set_kind_length(k, 480);
    assert_eq!((c.label(k).as_str(), c.bars[k].total), ("--%", 480));
}

#[test]
fn operators_are_all_as_long_as_each_other() {
    // 2026-12-27 用户截图：右头接上旁边蓝色的特效，125 量成 135，整条也跟着变长
    let ours = |y, fill, sure| HpBar {
        y,
        kind: Kind::Operator,
        ..hp(fill, fill, sure)
    };
    let bars = [
        ours(30, 125, true),
        ours(60, 125, true),
        ours(90, 135, false),
    ];
    let a = Adjust::new(&bars, &bars, Some(104), SCREEN);
    let shown: Vec<_> = a.bars.iter().map(|b| (b.fill, b.total, b.sure)).collect();
    assert_eq!(
        shown,
        [(125, 125, true), (125, 125, true), (125, 125, false)]
    );
}

#[test]
fn bars_of_one_kind_have_exactly_one_length() {
    // 2026-12-27 用户截图：边上糊了一列，干员有 125 的也有 126 的；敌人也一样
    let ours = |y, fill, sure| HpBar {
        y,
        kind: Kind::Operator,
        ..hp(fill, fill, sure)
    };
    let bars = [
        ours(30, 125, true),
        ours(60, 125, true),
        ours(90, 126, false),
        hp(50, 104, true),
        hp(60, 104, true),
        hp(70, 105, true),
        hp(105, 105, true),
    ];
    let a = Adjust::new(&bars, &bars, None, SCREEN);
    let of = |kind| a.bars.iter().filter(move |b| b.kind == kind);
    let own = a.full_of(Kind::Operator, 6);
    assert!(of(Kind::Operator).all(|b| (b.fill, b.total) == (own, own)));
    let usual = a.length().unwrap();
    assert!((104..=105).contains(&usual));
    assert!(of(Kind::Enemy).all(|b| b.total == usual));
}

#[test]
fn the_length_of_a_kind_can_be_typed() {
    // 2026-12-27 用户要求：每一种的整条多长都能看、能改
    let operator = HpBar {
        kind: Kind::Operator,
        ..hp(100, 125, true)
    };
    let bars = [hp(47, 104, true), hp(20, 104, true), operator];
    let mut a = Adjust::new(&bars, &[], Some(104), SCREEN);
    let totals = |a: &Adjust| a.bars.iter().map(|b| b.total).collect::<Vec<_>>();
    let before = a.bars[2].total;
    a.set_kind_length(0, 110);
    assert_eq!(totals(&a), [110, 110, before]);
    a.set_kind_length(2, 130);
    assert_eq!(totals(&a), [110, 110, 130]);
}

#[test]
fn dragging_the_locked_end_of_a_full_bar_moves_it_whole() {
    let mut a = Adjust::new(&[hp(94, 94, true)], &[], Some(94), SCREEN);
    assert_eq!(a.outward(0, Part::Fill), Part::Right);
    a.drag(0, Part::Right, 40.0 + 94.0 + 12.0);
    let b = a.bars[0];
    assert_eq!((b.x, b.fill, b.total), (52, 94, 94));
}

/// 1920×1080 的空画面，`crops` 贴回原来的地方；`panel`：左栏那条蓝色「生命」条在不在。
fn bullet_screen(crops: &[(&str, usize, usize)], panel: bool) -> Pic {
    let mut p = Pic::plain(1920, 1080, [70, 75, 80]);
    if panel {
        p.paint(0, 492, 500, 10, [252, 156, 0]);
    }
    for (name, x, y) in crops {
        let crop = Pic::load(name);
        for row in 0..crop.h {
            let (to, from) = (((y + row) * 1920 + x) * 3, row * crop.w * 3);
            p.data[to..to + crop.w * 3].copy_from_slice(&crop.data[from..from + crop.w * 3]);
        }
    }
    p
}

fn bullet_time(crops: &[(&str, usize, usize)]) -> Vec<HpBar> {
    let p = bullet_screen(crops, true);
    find_here_and_all(&Image::new(&p.data, p.w, p.h, 3), ALL).0
}

/// 界面缩放 90% 时，「生命」条低一点、细一点。
fn bullet_screen_90(crops: &[(&str, usize, usize)]) -> Pic {
    let mut p = bullet_screen(crops, false);
    p.paint(0, 498, 450, 8, [252, 156, 0]);
    p
}

fn bullet_time_90(crops: &[(&str, usize, usize)]) -> Vec<HpBar> {
    let p = bullet_screen_90(crops);
    find_here_and_all(&Image::new(&p.data, p.w, p.h, 3), ALL).0
}

fn operators(bars: &[HpBar]) -> Vec<HpBar> {
    let ours = bars.iter().filter(|b| b.kind == Kind::Operator);
    ours.copied().collect()
}

/// 满的干员条：左头在 `x`，右头和整条差不过两列。
fn is_full(b: &HpBar, x: i32) -> bool {
    let whole = |v: i32| (v - 125).abs() <= 2;
    (b.x - x).abs() <= 1 && whole(b.fill) && whole(b.total) && b.sure
}

#[test]
fn bars_in_the_shade_of_the_operator_panel() {
    // 2026-12-28 录像：选中干员时左栏的影子把旁边的条压暗了，原来整个漏掉
    let crops = [("bullet_shade", 370, 245), ("bullet_shade_half", 370, 372)];
    let bars = bullet_time(&crops);
    let ours: Vec<_> = bars.iter().filter(|b| b.kind == Kind::Operator).collect();
    assert_eq!(ours.len(), 2, "{bars:?}");
    assert!(is_full(ours[0], 400) && is_full(ours[1], 396), "{bars:?}");
}

#[test]
fn portrait_shade_does_not_cut_a_bar_short() {
    // 立绘的影子更深，满的条原来从中间量起，成了 99
    let bars = bullet_time(&[("bullet_portrait", 690, 806)]);
    let b = bars.iter().find(|b| b.kind == Kind::Operator).unwrap();
    assert!(is_full(b, 718), "{b:?}");
}

#[test]
fn a_head_under_the_portrait_is_not_called_sure() {
    // 左头被立绘冲淡了，剩下 97：不知道前面还有没有
    for b in bullet_time(&[("bullet_head_washed", 620, 452)]) {
        assert!(b.kind != Kind::Operator || !b.sure, "{b:?}");
    }
}

#[test]
fn the_range_grid_in_the_panel_is_no_enemy() {
    let bars = bullet_time(&[("bullet_range_grid", 190, 385)]);
    assert!(bars.iter().all(|b| b.kind != Kind::Enemy), "{bars:?}");
}

#[test]
fn only_the_panel_means_bullet_time() {
    let of = |p: Pic| in_bullet_time(&Image::new(&p.data, p.w, p.h, 3), ALL);
    let crops = [("bullet_shade", 370, 245)];
    assert!(of(bullet_screen(&crops, true)));
    assert!(!of(bullet_screen(&crops, false)));
    // 选中的干员残血，蓝条短；左栏在淡入，透出后面的颜色
    let mut hurt = bullet_screen(&crops, false);
    hurt.paint(0, 492, 120, 10, [252, 156, 0]);
    assert!(of(hurt));
    // 界面缩放 90%：低一点、细一点；一大片蓝的是地图
    let mut small = bullet_screen(&crops, false);
    small.paint(0, 498, 450, 8, [252, 156, 0]);
    assert!(of(small));
    let mut sea = bullet_screen(&crops, false);
    sea.paint(0, 470, 700, 60, [252, 156, 0]);
    assert!(!of(sea));
    let mut fading = bullet_screen(&crops, false);
    fading.paint(0, 492, 500, 10, [130, 100, 45]);
    assert!(!of(fading));
}

#[test]
fn both_ends_are_measured_again_in_bullet_time() {
    // 2026-12-28 录像：左头那几列颜色淡，原来量成 360，少了四列
    let bars = bullet_time(&[("bullet_left_head", 325, 450)]);
    let ours = operators(&bars);
    assert_eq!(ours.len(), 1, "{bars:?}");
    assert!(is_full(&ours[0], 356), "{bars:?}");
}

/// 认出来、护盾也看过的干员条。
fn with_shields(p: &Pic) -> Vec<HpBar> {
    let image = Image::new(&p.data, p.w, p.h, 3);
    let (bars, screen) = find_here_and_all(&image, ALL);
    let mut a = Adjust::new(&bars, &screen, None, SCREEN);
    a.find_shields(&image);
    operators(&a.bars)
}

/// 左头在 `x`、血有 `fill`，右边剩下的全是护盾：满血。
fn is_shielded(b: &HpBar, x: i32, fill: i32) -> bool {
    let near = (b.x - x).abs() <= 1 && (b.fill - fill).abs() <= 2;
    near && b.white() == b.total - b.fill && b.percent() == 100
}

#[test]
fn pieces_of_one_bar_become_one() {
    // 2026-12-28 录像：同一条原来认成 10、6 两小截；右头是淡掉一半的护盾
    let ours = with_shields(&bullet_screen_90(&[("bullet_two_pieces", 1130, 555)]));
    assert_eq!(ours.len(), 1, "{ours:?}");
    let b = &ours[0];
    assert!(
        is_shielded(b, 1157, 101) && b.total == 113 && b.sure,
        "{b:?}"
    );
}

#[test]
fn a_shield_is_told_from_hp_when_the_screen_is_dim() {
    // 2026-12-28 录像：画面暗，护盾和蓝条差不多亮，原来一起算成了血
    let b = with_shields(&bullet_screen_90(&[("bullet_shield", 860, 522)]))[0];
    assert!(is_shielded(&b, 895, 103), "{b:?}");
    // 没选中干员的也一样：原来量成 135 的血、没有护盾
    let crops = [
        ("shield_running", 1455, 590),
        ("shield_running_other", 540, 595),
    ];
    let ours = with_shields(&bullet_screen(&crops, false));
    let b = ours.iter().find(|b| b.x > 1400).unwrap();
    assert!(is_shielded(b, 1479, 129), "{b:?}");
}

#[test]
fn a_shield_under_white_hair_is_still_a_shield() {
    // 2026-12-28 录像：上面是白头发，当成了一大片浅色的背景，没认出护盾
    // 另外两条是看整条多长用的
    let crops = [
        ("shield_white_hair", 781, 557),
        ("shield_running", 1455, 590),
        ("shield_running_other", 540, 595),
    ];
    let ours = with_shields(&bullet_screen(&crops, false));
    let b = ours.iter().find(|b| (800..900).contains(&b.x)).unwrap();
    assert!(is_shielded(b, 816, 62), "{b:?}");
}

#[test]
fn a_bar_half_dark_after_the_white_line_is_not_misread() {
    // 开技能的白线扫过，线右边还是暗的：右头不在线那里
    for b in operators(&bullet_time_90(&[("bullet_half_dark", 1120, 555)])) {
        assert!(!b.sure || b.fill >= 110, "{b:?}");
    }
}

#[test]
fn a_pressed_bar_is_read_from_the_row_that_peeks_out() {
    let of = |name| {
        let ours = operators(&bullet_time(&[(name, 640, 525)]));
        let b = ours.iter().find(|b| (b.x - 668).abs() <= 1);
        *b.unwrap_or_else(|| panic!("{ours:?}"))
    };
    // 2026-12-28 用户截图：右边被别人的技能条压着，露出来的最下面一行一直蓝到头，是满的
    let full = of("bullet_pressed");
    assert!(full.sure && full.fill == full.total, "{full:?}");
    // 同一张图改成血只到 113、后面是浅色背景上的空槽：不许读成满的
    let empty = of("bullet_peek_empty");
    assert!(empty.fill <= 115, "{empty:?}");
}

#[test]
fn a_bar_pressed_by_another_is_not_sure() {
    // 2026-12-28 用户截图（露出来的那一行涂成了灰的）：右边被另一条压着，那条又没认出来，
    // 就当成了空槽，标成有把握的 84%
    let ours = operators(&bullet_time(&[("bullet_pressed_gray", 640, 525)]));
    let b = ours.iter().find(|b| (b.x - 668).abs() <= 2);
    assert!(b.is_some_and(|b| !b.sure && b.fill < b.total), "{ours:?}");
}

#[test]
fn a_floor_edge_in_bullet_time_is_no_enemy() {
    let enemies = |bars: Vec<HpBar>| -> Vec<(i32, i32)> {
        let all = bars.iter().filter(|b| b.kind == Kind::Enemy);
        all.map(|b| (b.x, b.fill)).collect()
    };
    let floor = bullet_time(&[("bullet_floor_edge", 1600, 440)]);
    assert_eq!(enemies(floor), []);
    // 真的敌人还在
    let enemy = bullet_time_90(&[("bullet_true_enemy", 1000, 570)]);
    assert_eq!(enemies(enemy), [(1034, 73)]);
}

/// 干员条或者它的技能条，左上角在 (`x`, `y`)。
fn own_bar((x, y): (i32, i32), thick: i32, (fill, total): (i32, i32), kind: Kind) -> HpBar {
    HpBar {
        x,
        y,
        thick,
        fill,
        total,
        sure: false,
        kind,
        skill: None,
        shield: 0,
    }
}

/// 标黄的干员条再量一遍：血、技能条各是（左头，多长，有没有把握）。
/// 裁块里条的左上角都在 (30, 12)；另放一条同样长、有把握的作参照。
fn confirmed(
    name: &str,
    thick: i32,
    (fill, skill, total): (i32, i32, i32),
) -> [(i32, i32, bool); 2] {
    let p = Pic::load(name);
    let below = Kind::Skill { active: false };
    let mut bars = [
        own_bar((30, 12), thick, (fill, total), Kind::Operator),
        own_bar((30, 12 + thick), thick, (skill, total), below),
        HpBar {
            sure: true,
            ..own_bar((3000, 12), thick, (total, total), Kind::Operator)
        },
    ];
    confirm(&Image::new(&p.data, p.w, p.h, 3), &mut bars);
    [0, 1].map(|i| (bars[i].x, bars[i].fill, bars[i].sure))
}

#[test]
fn a_doubtful_operator_with_both_ends_in_view_becomes_sure() {
    // 2026-12-28 录像：血的右头、空槽、整条的两头都看得清
    let of = |fill, skill| confirmed("confirm_clear", 8, (fill, skill, 150));
    assert_eq!(of(111, 150), [(30, 111, true), (30, 150, true)]);
    // 技能条对不上的，各看各的
    assert!(of(111, 100)[0].2);
}

#[test]
fn a_bar_put_on_the_wrong_left_head_is_moved() {
    // 2026-12-28 录像：左边紧挨着蓝色的背景，左头摆偏了 3 列
    let moved = confirmed("recheck_moved", 8, (150, 150, 150));
    assert_eq!(moved[0], (33, 150, true));
    assert_eq!(moved[1].1, 150, "满的还是满的");
}

#[test]
fn a_cover_or_background_is_not_taken_for_the_head() {
    // 左头被字母的边盖住，看着像断在那里：技能条的左头不在同一列
    let letter = confirmed("recheck_letter", 7, (135, 85, 135));
    assert_eq!(letter[0], (30, 135, false));
    // 血后面的背景也是蓝的，颜色和血不一样
    let background = confirmed("recheck_background", 8, (15, 1, 150));
    assert_eq!(background[0], (30, 15, false));
    // 整条估短了：技能条过了右头还亮着
    let longer = confirmed("recheck_longer", 8, (120, 135, 135));
    assert_eq!(longer[0], (30, 120, false));
}

#[test]
fn an_ammo_bar_is_not_cut_to_its_first_cell() {
    let ammo = confirmed("recheck_ammo", 8, (150, 48, 150));
    assert_eq!(ammo[1].1, 48);
}

#[test]
fn a_bar_broken_by_a_sign_becomes_one() {
    // 2026-12-28 录像：标牌和治疗数字盖在中间，断成了两截；右边还有另一个干员的
    let p = Pic::load("recheck_broken");
    let below = Kind::Skill { active: false };
    let bars = [
        own_bar((30, 12), 9, (31, 150), Kind::Operator),
        own_bar((135, 12), 9, (45, 150), Kind::Operator),
        own_bar((30, 22), 9, (106, 150), below),
        own_bar((135, 22), 9, (45, 150), below),
        HpBar {
            sure: true,
            ..own_bar((188, 13), 9, (150, 150), Kind::Operator)
        },
    ];
    let size = (p.w as i32, p.h as i32);
    let mut a = Adjust::new(&bars, &[], None, size);
    a.confirm(&Image::new(&p.data, p.w, p.h, 3));
    let of = |kind| -> Vec<_> {
        let same = a.bars.iter().filter(|b| b.kind == kind);
        same.map(|b| (b.x, b.fill + 1 >= b.total, b.sure)).collect()
    };
    assert_eq!(of(Kind::Operator), [(30, true, true), (188, true, true)]);
    assert_eq!(of(below), [(30, true, false)]);
    assert_eq!(a.number(a.bars.len() - 1), a.bars.len(), "序号接着连");
}

#[test]
fn a_bar_placed_a_few_columns_off_stays_doubtful() {
    // 左头糊，看得见的血只有 98 列
    let shifted = confirmed("confirm_shifted", 7, (100, 132, 135));
    assert_eq!(shifted.map(|b| b.2), [false, false]);
    // 整条的长度就短了 3 列：技能条其实没满
    let longer = confirmed("confirm_longer", 6, (122, 122, 122));
    assert_eq!(longer.map(|b| b.2), [false, false]);
}

/// 自动推算的整条长度：两条敌人的空槽都量成 `slot`，没填缩放。
fn enemy_length(slot: i32, size: (i32, i32)) -> i32 {
    let bars = [300, 600].map(|x| HpBar {
        x,
        fill: 40,
        total: slot,
        sure: true,
        kind: Kind::Enemy,
        ..own_bar((x, 300), 6, (40, slot), Kind::Enemy)
    });
    let a = Adjust::new(&bars, &bars, None, size);
    assert!(a
        .bars
        .iter()
        .all(|b| b.total == a.bars[0].total && b.fill == 40));
    a.bars[0].total
}

#[test]
fn the_dark_rim_of_the_empty_slot_is_not_counted() {
    // 2026-12-28 录像量满血的红条：2304 宽是 125.5 和 113，1920 宽是 104.6 和 94.1
    let big = (2304, 1440);
    assert_eq!([112, 113, 114].map(|l| enemy_length(l, big)), [113; 3]);
    assert_eq!([125, 126, 127].map(|l| enemy_length(l, big)), [126; 3]);
    let usual = (1920, 1080);
    assert_eq!([94, 95].map(|l| enemy_length(l, usual)), [94; 2]);
    assert_eq!([104, 105].map(|l| enemy_length(l, usual)), [105; 2]);
    // 别的长度、截下来的一小块：不知道标准是多长，照量的
    assert_eq!(enemy_length(119, big), 119);
    assert_eq!(enemy_length(95, (1500, 700)), 95);
}

#[test]
fn a_full_bar_between_two_columns_is_full() {
    // 2026-12-28 录像：满血的 125，左头外面还有大半列是淡的，数整列只有 124
    let pic = Pic::load("full_half_column");
    let image = Image::new(&pic.data, pic.w, pic.h, 3);
    let read = |fill: i32| {
        let bar = HpBar {
            sure: true,
            ..own_bar((30, 12), 7, (fill, 125), Kind::Operator)
        };
        let mut a = Adjust::new(&[bar], &[], Some(105), (1920, 1080));
        a.fill_up(&image);
        (a.bars[0].fill, a.bars[0].total)
    };
    assert_eq!(read(124), (125, 125));
    // 真的短一截的不补
    assert_eq!(read(120), (120, 125));
    let at = |fill| own_bar((30, 12), 7, (fill, 125), Kind::Operator);
    assert!(half_columns(&image, &at(124)) >= 0.6);
}

/// 标黄的敌人条在小图的 (60, 20)，旁边另有一条有把握的，整条一样长。返回核对完的。
fn enemy_confirmed(name: &str, fill: i32, total: i32) -> (i32, i32, bool) {
    let pic = Pic::load(name);
    let image = Image::new(&pic.data, pic.w, pic.h, 3);
    let thick = 8;
    let doubtful = HpBar {
        sure: false,
        ..own_bar((60, 20), thick, (fill, total), Kind::Enemy)
    };
    let known = HpBar {
        sure: true,
        ..own_bar((60, 400), thick, (total, total), Kind::Enemy)
    };
    let mut bars = [doubtful, known];
    confirm_enemies(&image, &mut bars);
    assert_eq!(bars[1], known);
    (bars[0].x - 60, bars[0].fill, bars[0].sure)
}

#[test]
fn an_enemy_bar_with_both_ends_clear_is_sure() {
    // 2026-12-28 录像：两头干脆，空槽正好到整条的尽头
    assert_eq!(enemy_confirmed("enemy_slot", 102, 126), (0, 102, true));
    // 左头定错了 8 列
    let (x, fill, sure) = enemy_confirmed("enemy_moved", 56, 113);
    assert!(x == -8 && (62..=64).contains(&fill) && sure, "{x} {fill}");
    // 看不出空槽到哪，可是血后面紧跟着掉血的白段
    assert_eq!(enemy_confirmed("enemy_white", 100, 126), (0, 100, true));
}

#[test]
fn an_unclear_enemy_bar_stays_doubtful() {
    // 下面带技能条的红血，整条不是普通敌人那么长
    assert!(!enemy_confirmed("enemy_skill", 66, 113).2);
    // 左头外面还接着暗红：被别的条的空槽压暗的
    assert!(!enemy_confirmed("enemy_dim", 38, 113).2);
    // 右头被干员的条盖住，血到哪不知道
    assert!(!enemy_confirmed("enemy_under", 80, 126).2);
    // 空槽过了尽头还暗着：同一行叠着两条
    assert!(!enemy_confirmed("enemy_two", 108, 113).2);
}

/// 标黄的 `kind` 条在小图的 (60, 20)，再核对一遍：（左头挪了多少，多长，有没有把握）。
/// `others` 是旁边别的条：（左头，上边，多长，有没有把握，种类）。
fn ends_confirmed(
    name: &str,
    kind: Kind,
    (fill, total): (i32, i32),
    others: &[(i32, i32, i32, bool, Kind)],
) -> (i32, i32, bool) {
    let pic = Pic::load(name);
    let image = Image::new(&pic.data, pic.w, pic.h, 3);
    let short = if kind == Kind::Enemy { 1.195 } else { 1.0 };
    let thick = (f64::from(total) * short / 18.0).round() as i32;
    let same = if kind == Kind::Enemy {
        kind
    } else {
        Kind::Operator
    };
    let known = (60, 400, total, true, same);
    let mut bars = vec![own_bar((60, 20), thick, (fill, total), kind)];
    bars.extend(others.iter().chain([&known]).map(|o| HpBar {
        sure: o.3,
        ..own_bar((o.0, o.1), thick, (o.2, total), o.4)
    }));
    let before = bars.clone();
    confirm_ends(&image, &mut bars);
    assert_eq!(bars.last(), before.last());
    (bars[0].x - 60, bars[0].fill, bars[0].sure)
}

const READY: Kind = Kind::Skill { active: false };
const ACTIVE: Kind = Kind::Skill { active: true };

#[test]
fn a_skill_or_operator_bar_with_clear_ends_is_sure() {
    // 只有技能条的单位，空槽一半压在白墙上
    let (x, fill, sure) = ends_confirmed("ends_skill", ACTIVE, (94, 135), &[]);
    assert!(x.abs() <= 1 && (93..=95).contains(&fill) && sure);
    // 空槽里透出地面的花纹，上面的血有把握
    let blood = (60, 13, 89, true, Kind::Operator);
    let (x, fill, sure) = ends_confirmed("ends_head", ACTIVE, (110, 135), &[blood]);
    assert!(x == 0 && (109..=111).contains(&fill) && sure);
    // 血条的空槽和背景差不多亮，断口很干脆
    let (x, fill, sure) = ends_confirmed("ends_blood", Kind::Operator, (55, 135), &[]);
    assert!(x.abs() <= 1 && (54..=56).contains(&fill) && sure);
    // 地面一明一暗，条也跟着变；上面的血还标着黄
    let other = (60, 12, 86, false, Kind::Operator);
    let (x, fill, sure) = ends_confirmed("ends_passed", READY, (106, 135), &[other]);
    assert!(x.abs() <= 1 && (105..=107).contains(&fill) && sure);
    // 右头一样，左头原来量短了一截
    let (x, fill, sure) = ends_confirmed("ends_far", READY, (52, 150), &[]);
    assert!((-47..=-45).contains(&x) && (97..=99).contains(&fill) && sure);
    // 中间横着「PAUSE」的字，两头都露着
    let (x, fill, sure) = ends_confirmed("ends_pause", READY, (117, 135), &[]);
    assert!(x.abs() <= 1 && (116..=118).contains(&fill) && sure);
    // 血后面接着白的护盾
    let (x, fill, sure) = ends_confirmed("ends_shield", Kind::Operator, (123, 150), &[]);
    assert!(x.abs() <= 1 && (122..=124).contains(&fill) && sure);
}

#[test]
fn a_covered_operator_bar_stays_doubtful() {
    let sure = |name, size| {
        let skill = [(60, 27, 54, true, READY)];
        let below = &skill[..usize::from(name == "ends_veil")];
        ends_confirmed(name, Kind::Operator, size, below).2
    };
    // 冰面的蓝边不是血的左头
    assert!(!sure("ends_ice", (64, 150)));
    // 右头被灰白的图案、回血的数字挡住
    assert!(!sure("ends_veil", (106, 135)));
    assert!(!sure("ends_digit", (37, 150)));
    // 快空的敌人血条压在满血上，后面的蓝只是被压暗了
    assert!(!sure("ends_under", (47, 150)));
    // 左头被「PAUSE」的字挡住，其实是满的
    assert!(!sure("ends_letter", (134, 150)));
}

#[test]
fn an_enemy_bar_needs_clear_ends_too() {
    let read = |name, size| ends_confirmed(name, Kind::Enemy, size, &[]);
    // 空槽和背景混在一起，两头很清楚
    let (x, fill, sure) = read("ends_enemy", (33, 113));
    assert!(x.abs() <= 1 && (32..=34).contains(&fill) && sure);
    for (name, size) in [
        // 条中间盖着字
        ("ends_cost", (126, 126)),
        // 左头两回量得不一样
        ("ends_shift", (63, 126)),
        // 后面、前面还接着暗红的
        ("ends_pile", (40, 126)),
        ("ends_dark", (14, 113)),
        // 箱子的红框线
        ("ends_box", (94, 94)),
        // 菜单里的小红点
        ("ends_menu", (10, 113)),
        // 空槽过了尽头还暗着
        ("ends_beyond", (107, 113)),
        // 下面带技能条的
        ("enemy_skill", (66, 113)),
    ] {
        assert!(!read(name, size).2, "{name}");
    }
}

#[test]
fn an_unclear_skill_bar_stays_doubtful() {
    let sure = |name, kind, size, others: &[_]| ends_confirmed(name, kind, size, others).2;
    let blood = |fill| (60, 13, fill, false, Kind::Operator);
    // 弹药条第一格就断了，两回量得不一样
    assert!(!sure("ends_ammo", ACTIVE, (21, 113), &[]));
    // 中间被别的窗口挡住，后面又冒出来
    assert!(!sure("ends_again", ACTIVE, (27, 125), &[blood(125)]));
    // 地面的花边，中间隔着一道窄缝
    assert!(!sure("ends_trim", READY, (82, 135), &[]));
    // 左头和标黄的血的左头对不上
    let other = (60, 12, 88, false, Kind::Operator);
    assert!(!sure("ends_apart", READY, (121, 135), &[other]));
    // 右头被鼠标箭头、「暂停中」的字挡住
    assert!(!sure("ends_arrow", ACTIVE, (60, 135), &[blood(58)]));
    let over = (60, 12, 150, false, Kind::Operator);
    assert!(!sure("ends_word", READY, (86, 150), &[over]));
    // 左头外面还接着同一种颜色；血先转成有把握的，左头就知道了
    assert!(!sure("ends_more", READY, (99, 135), &[]));
    assert!(sure("ends_more", READY, (99, 135), &[blood(30)]));
    // 空槽被旁边干员的条盖住一截
    let own = (60, 13, 99, true, Kind::Operator);
    let near = [own, (172, 13, 113, true, Kind::Operator)];
    assert!(sure("ends_over", READY, (88, 113), &near[..1]));
    assert!(!sure("ends_over", READY, (88, 113), &near));
    // 左头外面和条差不多暗，断口不够清楚
    assert!(!sure("ends_dim", READY, (135, 135), &[]));
}

#[test]
fn wood_and_stairs_are_not_enemy_bars() {
    let pattern = |name: &str, fill: i32, total: i32, sure: bool| {
        let pic = Pic::load(name);
        let bar = HpBar {
            sure,
            ..own_bar((60, 20), 6, (fill, total), Kind::Enemy)
        };
        is_pattern(&Image::new(&pic.data, pic.w, pic.h, 3), &bar)
    };
    // 木箱的边：颜色很匀，偏黄
    assert!(pattern("pattern_wood", 94, 94, false));
    // 楼梯：上下还是一样的颜色
    assert!(pattern("pattern_stairs", 20, 94, false));
    // 有把握的不碰
    assert!(!pattern("pattern_wood", 94, 94, true));
    // 真的血条留着，暗的、被盖住一截的也是
    assert!(!pattern("enemy_white", 100, 126, false));
    assert!(!pattern("enemy_dim", 38, 113, false));
    assert!(!pattern("enemy_under", 80, 126, false));
}

/// 照样子再找一遍之后剩下的 `kind` 条：（左头，多长，有没有把握）。
/// 裁块里条的左上角在 (40, 16) 附近；干员的整条长 `total`。
fn completed(name: &str, bars: &[HpBar], total: i32, kind: Kind) -> Vec<(i32, i32, bool)> {
    let p = Pic::load(name);
    let size = (p.w as i32, p.h as i32);
    let usual = (f64::from(total) / 1.195).round() as i32;
    let mut a = Adjust::new(bars, &[], Some(usual), size);
    let whole = Rect {
        x: 0,
        y: 0,
        w: size.0,
        h: size.1,
    };
    a.complete(&Image::new(&p.data, p.w, p.h, 3), whole);
    let of = a.bars.iter().filter(|b| b.kind == kind);
    of.map(|b| (b.x, b.fill, b.sure)).collect()
}

#[test]
fn a_bar_under_a_cost_sign_is_found_by_its_ends() {
    // 2026-12-28 录像：费用标志横在中间，第一遍一条都没找到
    let found = completed("fit_missing", &[], 125, READY);
    assert_eq!(found, [(40, 125, true)]);
}

#[test]
fn flames_on_a_dragon_are_not_a_sure_enemy() {
    // 2026-12-28 录像：龙身上斜着的火焰纹，右头没有断口
    let fire = HpBar {
        sure: true,
        ..own_bar((40, 16), 7, (46, 113), Kind::Enemy)
    };
    let found = completed("fit_flame", &[fire], 135, Kind::Enemy);
    assert!(found.iter().all(|b| !b.2), "{found:?}");
}

#[test]
fn a_skill_bar_running_under_an_icon_is_not_sure() {
    // 2026-12-28 录像：时钟图标盖着右头，图标右边还露着一点绿
    let found = completed("fit_clock", &[], 113, READY);
    assert!(found.iter().all(|b| !b.2), "{found:?}");
}

#[test]
fn a_bar_read_a_few_columns_short_is_stretched() {
    // 2026-12-28 录像：最后 4 列颜色一模一样，没读进去
    let short = HpBar {
        sure: true,
        ..own_bar((40, 23), 6, (106, 113), READY)
    };
    let blood = HpBar {
        sure: true,
        ..own_bar((40, 18), 6, (113, 113), Kind::Operator)
    };
    let found = completed("fit_short", &[blood, short], 113, READY);
    assert_eq!(found, [(40, 110, true)]);
}

/// 整张 `w`×`h` 的灰画面，`name` 的裁块贴在正中间，条的左上角在 (1200, 700)。
fn on_a_screen(name: &str, (w, h): (usize, usize)) -> Vec<u8> {
    let p = Pic::load(name);
    let mut data = vec![60u8; w * h * 3];
    for y in 0..p.h {
        let to = ((700 - 16 + y) * w + 1200 - 40) * 3;
        let row = &p.data[y * p.w * 3..(y + 1) * p.w * 3];
        data[to..to + row.len()].copy_from_slice(row);
    }
    data
}

#[test]
fn a_bar_in_a_game_window_keeps_its_own_length() {
    // 2026-12-28 录像：游戏开在窗口里，整条 127，不是铺满屏幕的 135
    let data = on_a_screen("fit_window", (2304, 1440));
    let blood = HpBar {
        sure: false,
        ..own_bar((1200, 700), 7, (127, 127), Kind::Operator)
    };
    let skill = HpBar {
        sure: false,
        ..own_bar((1200, 707), 7, (69, 127), READY)
    };
    let mut a = Adjust::new(&[blood, skill], &[], None, (2304, 1440));
    let whole = Rect {
        x: 0,
        y: 0,
        w: 2304,
        h: 1440,
    };
    a.complete(&Image::new(&data, 2304, 1440, 3), whole);
    let blood = a.bars.iter().find(|b| b.kind == Kind::Operator).unwrap();
    assert!(!blood.sure || blood.total == 127, "{blood:?}");
}

#[test]
fn doubtful_stubs_on_a_full_screen_are_dropped() {
    // 地砖、菜单上的短花纹；和标准差不多长的、有把握的都留着
    let data = vec![60u8; 2560 * 1440 * 3];
    let doubtful = |x, total| HpBar {
        sure: false,
        ..own_bar((x, 700), 7, (30, total), Kind::Enemy)
    };
    let bars = [doubtful(300, 60), doubtful(700, 113)];
    let mut a = Adjust::new(&bars, &[], None, (2560, 1440));
    let whole = Rect {
        x: 0,
        y: 0,
        w: 2560,
        h: 1440,
    };
    a.complete(&Image::new(&data, 2560, 1440, 3), whole);
    let left: Vec<i32> = a.bars.iter().map(|b| b.x).collect();
    assert_eq!(left, [700]);
}

#[test]
fn a_guessed_length_is_not_shorter_than_a_bar_in_sight() {
    // 2026-12-28 录像：一条有把握的都没有，只能猜是 113 还是 125；敌人血有 102 长，不会是 113 那种
    let data = on_a_screen("fit_two_sizes", (1920, 1080));
    let enemy = HpBar {
        sure: false,
        ..own_bar((1203, 601), 6, (102, 105), Kind::Enemy)
    };
    let skill = HpBar {
        sure: false,
        ..own_bar((1200, 700), 6, (94, 155), READY)
    };
    let mut a = Adjust::new(&[enemy, skill], &[], None, (1920, 1080));
    let whole = Rect {
        x: 0,
        y: 0,
        w: 1920,
        h: 1080,
    };
    a.complete(&Image::new(&data, 1920, 1080, 3), whole);
    let skill = a.bars.iter().find(|b| b.kind == READY).unwrap();
    assert!(!skill.sure || skill.total == 125, "{skill:?}");
}

#[test]
fn a_thin_bar_past_the_right_edge_does_not_crash() {
    // 2026-12-28 考卷：缩放填 90% 时，细条的整条伸到画面外，程序直接退了
    let data = vec![60u8; 1920 * 1080 * 3];
    let image = Image::new(&data, 1920, 1080, 3);
    for (thick, x) in [(3, 1850), (4, 1850), (6, 1850), (6, 1919)] {
        let mut bar = own_bar((x, 700), thick, (30, 113), Kind::Operator);
        bar.sure = false;
        for known in [None, Some(94), Some(104)] {
            let mut a = Adjust::new(&[bar], &[], known, (1920, 1080));
            a.confirm(&image);
        }
    }
}

#[test]
fn a_wrong_scale_setting_does_not_change_the_lengths() {
    // 2026-12-28 考卷：填 90%（干员 135），其实是 100%（150），150 的条剩 140，整张图都按 140 算了
    let bars = [(777, 103), (622, 140), (750, 104)].map(|(x, fill)| HpBar {
        sure: true,
        ..own_bar((x, x), 8, (fill, 150), Kind::Operator)
    });
    let totals = |usual| {
        let a = Adjust::new(&bars, &bars, usual, (2304, 1440));
        a.bars.iter().map(|b| b.total).collect::<Vec<_>>()
    };
    for usual in [None, Some(100), Some(113), Some(126)] {
        assert_eq!(totals(usual), [150; 3], "{usual:?}");
    }
}

#[test]
fn a_right_end_fading_under_a_glare_is_doubtful() {
    // 2026-12-28 录像：白色刀光盖住了右头，血一列列褪掉，到哪为止看不见
    let blood = own_bar((40, 16), 6, (94, 126), Kind::Operator);
    let found = completed(
        "fit_glare",
        &[HpBar {
            sure: true,
            ..blood
        }],
        126,
        Kind::Operator,
    );
    assert_eq!(found, [(40, 94, false)]);
}

#[test]
fn plain_borders_are_not_part_of_the_game() {
    // 2026-12-28 录像：播放器里的游戏画面左右各留一条纯色边
    let wide = |left: usize, right: usize| {
        let mut p = Pic::plain(1920, 1080, [20; 3]);
        for x in (left..1920 - right).step_by(8) {
            p.paint(x, 0, 4, 1080, [90, 140, 60]);
        }
        if left + right < 1920 {
            p.paint(1916 - right, 0, 4, 1080, [90, 140, 60]);
        }
        playing_width(&Image::new(&p.data, p.w, p.h, 3))
    };
    assert!((1720..=1732).contains(&wide(96, 96)));
    // 没有边的、两边不一样宽的、整张一个颜色的，都算整张
    assert_eq!(wide(0, 0), 1920);
    assert_eq!(wide(96, 200), 1920);
    assert_eq!(wide(960, 960), 1920);
}

#[test]
fn lengths_follow_the_game_inside_plain_borders() {
    // 同一段录像：2304 宽的画面里游戏宽 2156，干员整条 126、敌人 106，不是 135 和 113
    let own = own_bar((1089, 480), 6, (127, 127), Kind::Operator);
    let other = own_bar((1089, 748), 6, (113, 127), Kind::Operator);
    let bars = [own, other].map(|b| HpBar { sure: true, ..b });
    let a = Adjust::playing(&bars, &bars, None, (2304, 1440), 2156);
    assert_eq!(
        a.bars.iter().map(|b| b.total).collect::<Vec<_>>(),
        [126, 126]
    );
}

#[test]
fn a_neighbour_under_the_slot_is_not_part_of_the_skill_bar() {
    // 2026-12-28 录像：两个干员挨着，右边那条的左头压在左边这条的空槽下面，110 读成了满的 125
    let skill = own_bar((40, 16), 7, (110, 125), Kind::Skill { active: true });
    let next = own_bar((165, 16), 7, (83, 125), Kind::Skill { active: true });
    let blood = own_bar((40, 9), 7, (125, 125), Kind::Operator);
    let other = own_bar((165, 9), 7, (113, 125), Kind::Operator);
    let skill = HpBar {
        sure: true,
        ..skill
    };
    let bars = [blood, other, skill, next];
    let found = completed("fit_neighbours", &bars, 125, Kind::Skill { active: true });
    assert_eq!(found[0], (40, 110, true));
}

#[test]
fn two_enemies_with_an_ear_between_are_not_one_full_bar() {
    // 2026-12-28 录像：两个敌人的血中间隔着一只耳朵，接成了一条满的
    let bars = [
        own_bar((40, 16), 8, (49, 113), Kind::Enemy),
        own_bar((126, 16), 8, (26, 113), Kind::Enemy),
    ];
    let found = completed("fit_two_enemies", &bars, 135, Kind::Enemy);
    assert_eq!(found, [(40, 49, false), (126, 26, false)]);
}

#[test]
fn a_pillar_seen_through_the_slot_is_not_charge() {
    // 2026-12-28 录像：技力条右头后面透出一截黄绿的石柱，76 读成了 84
    let blood = HpBar {
        sure: true,
        ..own_bar((40, 10), 6, (115, 135), Kind::Operator)
    };
    let charge = own_bar((40, 16), 6, (76, 135), READY);
    let found = completed("fit_pillar", &[blood, charge], 135, READY);
    assert_eq!(found, [(40, 76, false)]);
}

#[test]
fn a_red_glow_on_a_portrait_is_not_an_enemy() {
    // 2026-12-28 录像：选中干员时右边立绘上由暗到亮的红光，当成了 27% 的敌人
    let found = completed("red_glow", &[], 135, Kind::Enemy);
    assert_eq!(found, []);
}

#[test]
fn a_bar_close_to_the_top_does_not_crash() {
    // 2026-12-28：框得很紧，条离上边只有 2～6 行，看它上面几行时看到图外去了，程序直接退出
    let (w, h) = (300usize, 60usize);
    for top in 0..8usize {
        let mut data = vec![90u8; w * h * 3];
        for y in top..top + 8 {
            for x in 40..190 {
                data[(y * w + x) * 3..][..3].copy_from_slice(&[222, 189, 111]);
            }
        }
        let bar = HpBar {
            sure: true,
            ..own_bar((40, top as i32), 8, (150, 150), Kind::Operator)
        };
        let image = Image::new(&data, w, h, 3);
        let (w, h) = (w as i32, h as i32);
        let mut a = Adjust::new(&[bar], &[], Some(126), (w, h));
        a.confirm(&image);
        a.complete(&image, Rect { x: 0, y: 0, w, h });
        assert_eq!(a.bars.len(), 1);
    }
}

#[test]
fn two_low_enemies_far_apart_are_not_one_full_bar() {
    // 2026-12-28 录像：两个 18% 的敌人隔得远，中间什么都没盖着，接成了一条 99%
    let left = own_bar((20, 30), 7, (19, 105), Kind::Enemy);
    let found = completed("two_low_enemies_apart", &[left], 125, Kind::Enemy);
    assert!(found.iter().all(|b| b.1 < 40), "{found:?}");
}

#[test]
fn an_operator_two_columns_short_does_not_set_the_length() {
    // 2026-12-28 录像：干员的整条是 150，这条剩 148，全画面的整条都按 148 算了
    let own = HpBar {
        sure: true,
        ..own_bar((1076, 957), 8, (148, 150), Kind::Operator)
    };
    let enemy = HpBar {
        sure: true,
        ..own_bar((842, 823), 8, (114, 126), Kind::Enemy)
    };
    let bars = [own, enemy];
    let a = Adjust::playing(&bars, &bars, None, (2560, 1440), 2560);
    let mut totals: Vec<(i32, i32)> = a.bars.iter().map(|b| (b.x, b.total)).collect();
    totals.sort_unstable();
    assert_eq!(totals, [(842, 126), (1076, 150)]);
}

#[test]
fn two_staggered_enemies_are_not_one_full_bar() {
    // 2026-12-28 录像：两个敌人上下错开 3 行，连着量成了一条满的，还算有把握
    let p = Pic::load("enemies_three_rows_apart");
    let bars = [
        own_bar((64, 20), 7, (92, 113), Kind::Enemy),
        own_bar((40, 17), 8, (22, 113), Kind::Enemy),
        // 看整条多长用的
        HpBar {
            sure: true,
            ..own_bar((40, 40), 7, (60, 113), Kind::Enemy)
        },
    ];
    let mut found = bars;
    hp_reader::detect::confirm_enemies(&Image::new(&p.data, p.w, p.h, 3), &mut found);
    assert_eq!(found, bars);
}

#[test]
fn a_plain_enemy_with_a_slightly_low_score_is_still_shown() {
    // 特效的光盖着一点，打分 0.73，以前整条不显示（2026-12-29 用户截图）
    let bars = on_screen("enemy_under_beam", (1920, 1080), (280, 280));
    let one = bars
        .iter()
        .find(|b| (b.y - 495).abs() <= 3 && (b.x - 960).abs() <= 3);
    let one = one.expect("中间那条敌人没认出来");
    assert_eq!((one.kind, one.sure), (Kind::Enemy, false), "{one:?}");
    assert!((69..=76).contains(&one.fill), "{one:?}");
    // 补它的时候不能动到别的：被压住的干员还在
    assert!(bars.iter().filter(|b| b.kind == Kind::Operator).count() >= 9);
}

#[test]
fn long_red_bars_are_found_only_when_asked() {
    let whole = rect(0, 0, 1920, 1080);
    // 中间有小图案的：有空槽，整条也要量对
    let pic = pasted("pull_blurred_edge", (1920, 1080), (1300, 245));
    let image = Image::new(&pic.data, pic.w, pic.h, 3);
    let found = find_long(&image, whole, &[]);
    assert_eq!(found.len(), 1, "{found:?}");
    let (b, known) = found[0];
    assert!(known && b.kind == Kind::Boss && !b.sure, "{b:?}");
    assert!(
        (103..=107).contains(&b.fill) && (131..=135).contains(&b.total),
        "{b:?}"
    );
    // 标过的不再找出来；平时的识别不认它
    assert!(find_long(&image, whole, &[b]).is_empty());
    assert!(find_hp_bars(&image, whole)
        .iter()
        .all(|o| o.kind != Kind::Boss));

    // 红色警示框的边：两头连着往下拐的红线
    let red = [40, 40, 200];
    let mut pic = Pic::plain(1920, 1080, [90, 95, 100]);
    pic.paint(600, 500, 150, 10, red);
    let bar = |pic: &Pic| find_long(&Image::new(&pic.data, pic.w, pic.h, 3), whole, &[]).len();
    assert_eq!(bar(&pic), 1);
    pic.paint(600, 500, 8, 80, red);
    assert_eq!(bar(&pic), 0);
}

/// 照游戏画面那样摆几条：干员血条下面紧挨着技力条，还有两条敌人。
fn bars_on_ground() -> Pic {
    let mut pic = Pic::plain(1920, 1080, [84, 92, 88]);
    // 右下角纯白的费用数字、左上角的黑底，每个画面都有
    pic.paint(1800, 900, 60, 50, [255; 3]);
    pic.paint(0, 0, 120, 60, [0; 3]);
    let (blue, green, dark) = ([224, 189, 110], [66, 174, 153], [40, 40, 40]);
    for (x, y, hp, sp) in [
        (500, 400, 125, 60),
        (800, 500, 90, 80),
        (1100, 600, 60, 125),
    ] {
        pic.paint(x, y, 125, 12, dark);
        pic.paint(x, y, hp, 6, blue);
        pic.paint(x, y + 6, sp, 5, green);
    }
    for (x, y, hp) in [(600, 700, 70), (900, 300, 40)] {
        pic.paint(x, y, 105, 6, dark);
        pic.paint(x, y, hp, 6, ORANGE);
    }
    pic
}

#[test]
fn a_recolored_picture_is_put_back() {
    let whole = rect(0, 0, 1920, 1080);
    let pic = bars_on_ground();
    let image = Image::new(&pic.data, pic.w, pic.h, 3);
    // 没调过色的不动
    assert_eq!(correct(&image, whole).err(), Some(Kept::Fine));
    let lengths = |bars: &[HpBar]| {
        let mut all: Vec<(i32, i32)> = bars.iter().map(|b| (b.x, b.y)).collect();
        all.sort_unstable();
        all
    };
    let right = lengths(&read_once(&image, whole).adjust.bars);
    assert!(right.len() >= 5, "{right:?}");
    // 暗三成
    let dark: Vec<u8> = pic
        .data
        .iter()
        .map(|v| (f64::from(*v) * 0.7) as u8)
        .collect();
    let dark = Image::new(&dark, pic.w, pic.h, 3);
    let new = correct(&dark, whole).unwrap_or_else(|why| panic!("没校正：{why:?}"));
    assert_eq!(new.data.len(), pic.data.len());
    assert_eq!(lengths(&new.reading.adjust.bars), right, "{:?}", new.tune);
    // 画面里没有条，不乱猜
    let empty = Pic::plain(1920, 1080, [84, 92, 88]);
    let empty = Image::new(&empty.data, empty.w, empty.h, 3);
    assert_eq!(correct(&empty, whole).err(), Some(Kept::Failed));
}

#[test]
fn correcting_keeps_what_was_done_by_hand() {
    let pic = bars_on_ground();
    let whole = rect(0, 0, 1920, 1080);
    let image = Image::new(&pic.data, pic.w, pic.h, 3);
    let mut old = read_once(&image, whole).adjust;
    let full = Full {
        most: 3000,
        name: "a".into(),
    };
    old.pick(0, Some(full.clone()));
    let boss = old.add_boss(rect(1300, 200, 200, 10), Some(300));
    let by_hand = old.bars[boss];
    let mut new = read_once(&image, whole).adjust;
    let before = new.bars.len();
    new.take_over(&old, &image);
    assert_eq!(new.bars.len(), before + 1);
    assert!(new.bars.contains(&by_hand), "{:?}", new.bars);
    let filled = (0..new.bars.len()).filter(|i| new.picked(*i) == Some(&full));
    assert_eq!(filled.count(), 1);
    // 自动认的都要人核对
    assert!(new.bars.iter().all(|b| *b == by_hand || !b.sure));
}
