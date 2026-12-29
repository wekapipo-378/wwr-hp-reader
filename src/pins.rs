//! 「固定」的条写成文字、再读回来：一行一条。
//!
//! 每行：什么画面 宽 高 种类 左 上 粗 长 颜色 [没有右头]。位置从那个画面的左上角量。

use crate::detect::{HpBar, Kind};
use crate::view::{Group, Pin};

const KINDS: [(Kind, &str); 5] = [
    (Kind::Enemy, "敌人"),
    (Kind::Operator, "干员"),
    (Kind::Skill { active: false }, "技力"),
    (Kind::Skill { active: true }, "技能时长"),
    (Kind::Boss, "其他"),
];
const COLORS: [(Group, &str); 4] = [
    (Group::Enemy, "橙"),
    (Group::Operator, "蓝"),
    (Group::Charge, "绿"),
    (Group::Active, "黄"),
];
const OPEN: &str = "没有右头";
/// 画面再大也不会超过这么多像素
const MOST: i32 = 20000;

/// 固定在什么画面上的一条。
#[derive(Clone, Debug, PartialEq)]
pub struct Kept {
    /// 窗口、整个屏幕，还是图片
    pub place: String,
    pub size: (i32, i32),
    pub pin: Pin,
}

fn name<T: PartialEq>(all: &[(T, &'static str)], of: &T) -> &'static str {
    all.iter().find(|a| a.0 == *of).map_or("", |a| a.1)
}

fn named<T: Copy>(all: &[(T, &str)], text: &str) -> Option<T> {
    all.iter().find(|a| a.1 == text).map(|a| a.0)
}

/// 先后不一样、内容一样的，写出来也一样。
pub fn write_pins(all: &[Kept]) -> String {
    let one = |k: &Kept| {
        let (b, (w, h)) = (&k.pin.bar, k.size);
        let open = if k.pin.open {
            format!(" {OPEN}")
        } else {
            String::new()
        };
        format!(
            "{} {w} {h} {} {} {} {} {} {}{open}\n",
            k.place,
            name(&KINDS, &b.kind),
            b.x,
            b.y,
            b.thick,
            b.total,
            name(&COLORS, &k.pin.color),
        )
    };
    let mut lines: Vec<String> = all.iter().map(one).collect();
    lines.sort();
    lines.concat()
}

/// 有一行看不懂就返回它是第几行。
pub fn read_pins(text: &str) -> Result<Vec<Kept>, usize> {
    let lines = text.trim_start_matches('\u{feff}').lines().enumerate();
    lines
        .filter(|l| !l.1.trim().is_empty())
        .map(|(i, line)| read_line(line).ok_or(i + 1))
        .collect()
}

fn read_line(line: &str) -> Option<Kept> {
    let all: Vec<&str> = line.split_whitespace().collect();
    let (&[place, w, h, kind, x, y, thick, total, color], rest) = all.split_first_chunk::<9>()?;
    let open = match rest {
        [] => false,
        [OPEN] => true,
        _ => return None,
    };
    let number = |t: &str, least: i32| t.parse().ok().filter(|n| (least..=MOST).contains(n));
    let (w, h) = (number(w, 1)?, number(h, 1)?);
    let bar = HpBar {
        x: number(x, 0)?,
        y: number(y, 0)?,
        thick: number(thick, 1)?,
        fill: number(total, 1)?,
        total: number(total, 1)?,
        sure: false,
        kind: named(&KINDS, kind)?,
        skill: None,
        shield: 0,
    };
    let inside = bar.x < w && bar.y + bar.thick <= h;
    inside.then_some(Kept {
        place: place.into(),
        size: (w, h),
        pin: Pin {
            bar,
            color: named(&COLORS, color)?,
            open,
        },
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kept(kind: Kind, x: i32, color: Group, open: bool) -> Kept {
        let bar = HpBar {
            x,
            y: 128,
            thick: 11,
            fill: 796,
            total: 796,
            sure: false,
            kind,
            skill: None,
            shield: 0,
        };
        Kept {
            place: "窗口".into(),
            size: (1920, 1080),
            pin: Pin { bar, color, open },
        }
    }

    #[test]
    fn every_kind_comes_back_the_same() {
        for (i, (kind, _)) in KINDS.iter().enumerate() {
            for (color, _) in COLORS {
                for open in [false, true] {
                    let all = vec![kept(*kind, 500 + i as i32, color, open)];
                    assert_eq!(read_pins(&write_pins(&all)), Ok(all));
                }
            }
        }
    }

    #[test]
    fn order_does_not_matter() {
        let a = kept(Kind::Boss, 562, Group::Enemy, false);
        let b = kept(Kind::Operator, 90, Group::Operator, false);
        assert_eq!(write_pins(&[a.clone(), b.clone()]), write_pins(&[b, a]));
        assert_eq!(write_pins(&[]), "");
        assert_eq!(read_pins(""), Ok(vec![]));
    }

    #[test]
    fn a_line_nobody_can_read_is_told() {
        let good = "窗口 1920 1080 其他 562 128 11 796 橙";
        assert!(read_pins(good).is_ok());
        for bad in [
            "窗口 1920 1080 其他 562 128 11 796",
            "窗口 1920 1080 龙头 562 128 11 796 橙",
            "窗口 1920 1080 其他 -5 128 11 796 橙",
            "窗口 1920 1080 其他 562 128 0 796 橙",
            "窗口 1920 1080 其他 562 128 11 99999999999 橙",
            "窗口 1920 1080 其他 2000 128 11 796 橙",
            "窗口 1920 1080 其他 562 1075 11 796 橙",
            "窗口 1920 1080 其他 562 128 11 796 橙 什么",
        ] {
            assert_eq!(read_pins(&format!("{good}\n\n{bad}\n")), Err(3), "{bad}");
        }
    }
}
