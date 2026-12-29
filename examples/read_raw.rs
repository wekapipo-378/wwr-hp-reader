//! 批量读裸 BGR 图，和 Python 版对照用。标准输入每行：路径 宽 高 框x 框y 框w 框h
//! 加参数 share 就输出统一长度以后的，后面可以再写按缩放算的整条长度
use hp_reader::detect::{find_here_and_all, Image, Rect};
use hp_reader::view::Adjust;
use std::io::BufRead;

fn main() {
    let share = std::env::args().any(|a| a == "share");
    let known = std::env::args().next_back().and_then(|a| a.parse().ok());
    for line in std::io::stdin().lock().lines() {
        let line = line.unwrap();
        let p: Vec<&str> = line.split_whitespace().collect();
        let n: Vec<i32> = p[1..].iter().map(|v| v.parse().unwrap()).collect();
        let data = std::fs::read(p[0]).unwrap();
        let image = Image::new(&data, n[0] as usize, n[1] as usize, 3);
        let (mut bars, screen) = find_here_and_all(
            &image,
            Rect {
                x: n[2],
                y: n[3],
                w: n[4],
                h: n[5],
            },
        );
        if share {
            let mut adjust = Adjust::new(&bars, &screen, known, (n[0], n[1]));
            adjust.find_shields(&image);
            adjust.fill_up(&image);
            bars = adjust.bars;
        }
        let out: Vec<String> = bars
            .iter()
            .map(|b| {
                format!(
                    "{},{},{},{},{},{},{:?},{}{}",
                    b.x,
                    b.y,
                    b.thick,
                    b.fill,
                    b.total,
                    b.sure as u8,
                    b.kind,
                    b.skill.map_or("-".into(), |s| format!(
                        "{}{}",
                        s.fill,
                        if s.active { "A" } else { "C" }
                    )),
                    match b.white() {
                        0 => String::new(),
                        n => format!("+{n}"),
                    }
                )
            })
            .collect();
        println!("{}", out.join(" "));
    }
}
