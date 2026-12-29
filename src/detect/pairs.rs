//! 低清画面专用：蓝条下面紧挨着绿条或橙条、左头对齐，这样成对的只会是干员。
//!
//! 480p、540p 里一条只有两三行，打分常常不够，规规矩矩的一对也会漏。
//! 2026-12-27 六十张缩小的画面里补出 32 条，27 条是真的；数字没那么准，一律算没把握。
//! 全屏游戏、2K、4K 不走这里。

use super::{median, to_hsv, HpBar, Image, Kind, Skill};

/// 一行里的一段：左、右（不含）
type Run = (i32, i32);

/// 上下两行都有的一段
struct Piece {
    from: f64,
    to: f64,
}

struct Pair {
    x: f64,
    y: i32,
    blood: f64,
    skill: f64,
    active: bool,
}

pub(super) fn add(image: &Image, bars: &mut Vec<HpBar>) {
    if !super::soft::is_small_screen(image.width, image.height) {
        return;
    }
    let known = super::screen::lengths_in(image);
    let ours: Vec<f64> = bars
        .iter()
        .filter(|b| b.kind == Kind::Operator)
        .map(|b| f64::from(b.total))
        .collect();
    let usual = (ours.len() >= 2).then(|| median(ours));
    for p in find(image, known[1]) {
        let gap = |w: &f64| (p.blood - w).abs().min((p.skill - w).abs());
        let [short, long] = known;
        let near = if gap(&long) < gap(&short) {
            long
        } else {
            short
        };
        let total = usual.unwrap_or(near).round() as i32;
        let (x, fill) = (p.x.round() as i32, (p.blood.round() as i32).min(total));
        let taken = |b: &HpBar| {
            let rows = if b.skill.is_some() { 2 } else { 1 } * b.thick;
            p.y < b.y + rows + 1 && b.y < p.y + 4 && x < b.x + b.total - 3 && b.x < x + fill - 3
        };
        if bars.iter().any(taken) {
            continue;
        }
        bars.push(HpBar {
            x,
            y: p.y,
            thick: (known[1] / 16.0).round() as i32,
            fill,
            total,
            sure: false,
            kind: Kind::Operator,
            skill: Some(Skill {
                fill: (p.skill.round() as i32).min(total),
                active: p.active,
            }),
            shield: 0,
        });
    }
}

pub(super) fn is_blue([h, s, v]: [u8; 3]) -> bool {
    (84..=107).contains(&h) && (62..=170).contains(&s) && v >= 85
}

pub(super) fn is_green([h, s, v]: [u8; 3]) -> bool {
    (30..=50).contains(&h) && s >= 80 && v >= 65
}

pub(super) fn is_gold([h, s, v]: [u8; 3]) -> bool {
    (11..=27).contains(&h) && s >= 120 && v >= 75
}

fn is_red([h, s, v]: [u8; 3]) -> bool {
    (h <= 14 || h >= 178) && s >= 110 && v >= 75
}

/// 低清画面里另外量一遍右头：只数颜色对的列。和原来量的差太多，标成没把握。
pub(super) fn check(image: &Image, bars: &mut [HpBar]) {
    for b in bars.iter_mut().filter(|b| b.sure) {
        if !super::slot::is_small(image, b) {
            continue;
        }
        let ends = |y: i32, fill: i32, is: fn([u8; 3]) -> bool| {
            // 够长的才量；两种量法差两列以内算一样
            fill < 3 * b.thick || count(image, (b.x, y, b.thick), is).abs_diff(fill) <= 2
        };
        let skill = |active| if active { is_gold } else { is_green };
        let blood = match b.kind {
            Kind::Enemy => ends(b.y, b.fill, is_red),
            Kind::Operator => ends(b.y, b.fill, is_blue),
            Kind::Skill { active } => ends(b.y, b.fill, skill(active)),
            Kind::Boss => true,
        };
        let below = b.skill.filter(|_| b.kind == Kind::Operator);
        let below = below.is_none_or(|s| ends(b.y + b.thick, s.fill, skill(s.active)));
        b.sure = blood && below;
    }
}

/// 低清画面里左头有时定在了条的中间：左边颜色还连着、接上也不超过整条的，接回去，标成没把握。
/// 超过整条的是紧挨着的另一条，不动。
pub(super) fn mend_left(image: &Image, bars: &mut [HpBar]) {
    for b in bars.iter_mut() {
        if !super::slot::is_small(image, b) || b.fill < 3 * b.thick {
            continue;
        }
        let is = match b.kind {
            Kind::Enemy => is_red,
            Kind::Operator => is_blue,
            // 技能条左边常是绿的地、橙的台子，分不清
            _ => continue,
        };
        // 上下两行容易混进别的颜色：中间两行都对才算
        let rows = [b.y + (b.thick - 1) / 2, b.y + b.thick / 2];
        let color = |x: i32, y: i32| image.bgr(x as usize, y as usize);
        let body = |x: i32| color(x, rows[0]).map(i32::from);
        let own = body(b.x + b.thick);
        let good = |x: i32| {
            let same = |x: i32| (0..3).all(|k| (body(x)[k] - own[k]).abs() <= 24);
            x >= 0 && same(x) && rows.iter().all(|y| is(to_hsv(color(x, *y))))
        };
        if rows[1] >= image.height as i32 || b.x + b.thick >= image.width as i32 {
            continue;
        }
        let more = (1..=b.total).take_while(|d| good(b.x - d)).count() as i32;
        if more < 3 || b.fill + more > b.total + 1 {
            continue;
        }
        b.x -= more;
        b.fill = (b.fill + more).min(b.total);
        if let Some(s) = &mut b.skill {
            s.fill = (s.fill + more).min(b.total);
        }
        b.sure = false;
    }
}

/// 从左头往右，颜色一直对的有几列；断开一两列还算。
fn count(image: &Image, (x, y, thick): (i32, i32, i32), is: fn([u8; 3]) -> bool) -> i32 {
    let good = |x: i32| {
        (y..y + thick).any(|y| {
            let inside =
                (0..image.width as i32).contains(&x) && (0..image.height as i32).contains(&y);
            inside && is(to_hsv(image.bgr(x as usize, y as usize)))
        })
    };
    let mut end = x;
    for at in x..x + 40 * thick {
        if good(at) {
            end = at + 1;
        } else if at - end >= 2 {
            break;
        }
    }
    end - x
}

fn find(image: &Image, most: f64) -> Vec<Pair> {
    let blue = pieces(image, is_blue);
    let green = pieces(image, is_green);
    let gold = pieces(image, is_gold);
    // 技能条的上边在血条上边下面几行
    let down = if image.width < 1000 { 2..=4 } else { 3..=5 };
    let mut all: Vec<Pair> = Vec::new();
    for (y, row) in blue.iter().enumerate() {
        for b in row {
            for (rows, active) in [(&green, false), (&gold, true)] {
                for s in down.clone().filter_map(|d| rows.get(y + d)).flatten() {
                    if (s.from - b.from).abs() <= 2.0 {
                        all.push(Pair {
                            x: b.from,
                            y: y as i32,
                            blood: b.to - b.from,
                            skill: s.to - s.from,
                            active,
                        });
                    }
                }
            }
        }
    }
    // 同一条会在好几行里各找到一遍，合起来
    let mut found = Vec::new();
    while !all.is_empty() {
        let (x, y) = (all[0].x, all[0].y);
        let same = |p: &Pair| (p.x - x).abs() <= 3.0 && (p.y - y).abs() <= 4;
        let (group, rest): (Vec<Pair>, Vec<Pair>) = all.into_iter().partition(same);
        all = rest;
        let gold = group.iter().filter(|p| p.active).count();
        let active = 2 * gold > group.len();
        let group: Vec<Pair> = group.into_iter().filter(|p| p.active == active).collect();
        let of = |f: fn(&Pair) -> f64| median(group.iter().map(f).collect());
        let pair = Pair {
            x: of(|p| p.x),
            y: group.iter().map(|p| p.y).min().unwrap_or(y),
            blood: of(|p| p.blood),
            skill: of(|p| p.skill),
            active,
        };
        let longest = pair.blood.max(pair.skill);
        if longest <= most + 2.5 && longest >= 0.35 * most {
            found.push(pair);
        }
    }
    found
}

/// 每一行里颜色对的、下一行也差不多一样长的那些段。
fn pieces(image: &Image, is: impl Fn([u8; 3]) -> bool) -> Vec<Vec<Piece>> {
    let rows: Vec<Vec<Run>> = (0..image.height)
        .map(|y| {
            let mut runs: Vec<Run> = Vec::new();
            for x in 0..image.width {
                if !is(to_hsv(image.bgr(x, y))) {
                    continue;
                }
                let x = x as i32;
                match runs.last_mut() {
                    // 竖着的细线压在上面，断开一两列还是一条
                    Some(last) if x - last.1 <= 2 => last.1 = x + 1,
                    _ => runs.push((x, x + 1)),
                }
            }
            runs.retain(|r| r.1 - r.0 >= 4);
            runs
        })
        .collect();
    rows.windows(2)
        .map(|two| {
            let mut out = Vec::new();
            for a in &two[0] {
                for b in &two[1] {
                    if (a.0 - b.0).abs() <= 2 && (a.1 - b.1).abs() <= 3 {
                        out.push(Piece {
                            from: f64::from(a.0 + b.0) / 2.0,
                            to: f64::from(a.1 + b.1) / 2.0,
                        });
                    }
                }
            }
            out
        })
        .collect()
}
