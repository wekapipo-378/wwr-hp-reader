//! 「颜色校正」：画面调过亮度、对比度、饱和度或偏了色，猜出怎么调的，倒回去再认。
//! 按了按钮才用，平时的识别不经过这里（用户 2026-12-29 定）。
//!
//! 游戏里几种条的颜色是定死的，暂停时正好暗一半。先找画面里像条的平直色块，再试各种调法：
//! 标准颜色照哪种调法变了以后，和这些色块最像，画面多半就是那样调的。

use crate::detect::{HpBar, Image, Rect};
use crate::steady::{read_once, Reading};

/// 画面是怎么调的：先饱和度、色相，再亮度，再对比度。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Tune {
    /// 亮度乘几倍
    pub light: f64,
    /// 离中间灰的距离乘几倍
    pub contrast: f64,
    /// 饱和度乘几倍
    pub color: f64,
    /// 色相偏多少，一圈是 180
    pub hue: f64,
}

/// 校正好的画面和认出来的。
pub struct Corrected {
    /// 一行接一行，每个像素蓝、绿、红
    pub data: Vec<u8>,
    pub reading: Reading,
    pub tune: Tune,
}

/// 标准颜色（色相、饱和度、亮度），从考卷里量的中间值：干员、技能时长、技力、敌人。
const STANDARD: [[f64; 3]; 4] = [
    [99.0, 128.0, 224.0],
    [20.0, 239.0, 214.0],
    [36.0, 158.0, 174.0],
    [8.0, 183.0, 210.0],
];
const LIGHTS: [f64; 11] = [0.5, 0.6, 0.7, 0.8, 0.9, 1.0, 1.1, 1.2, 1.3, 1.45, 1.6];
const CONTRASTS: [f64; 7] = [0.65, 0.75, 0.87, 1.0, 1.15, 1.3, 1.5];
const COLORS: [f64; 7] = [0.6, 0.7, 0.85, 1.0, 1.2, 1.4, 1.7];
const HUES: [f64; 9] = [-12.0, -9.0, -6.0, -3.0, 0.0, 3.0, 6.0, 9.0, 12.0];
/// 最像的这几种调法都整张认一遍，看哪种认出来的多
const TRIES: usize = 3;
/// 最多看这么多个色块，从长的看起
const MOST_STRIPS: usize = 300;

/// 为什么没校正。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kept {
    /// 颜色本来就对
    Fine,
    /// 倒回去也没多认出来
    Failed,
}

/// 倒回原来的颜色再认。
pub fn correct(image: &Image, region: Rect) -> Result<Corrected, Kept> {
    let guesses = guess(image);
    let first = guesses.first().ok_or(Kept::Failed)?;
    if first.is_small() {
        return Err(Kept::Fine);
    }
    let good = |bars: &[HpBar]| {
        let sure = bars.iter().filter(|b| b.sure).count();
        10 * sure + (bars.len() - sure) // 颜色不对时会乱认出一堆没把握的，不能按条数算
    };
    let mut most = good(&read_once(image, region).adjust.bars) + 10;
    let mut best = None;
    for tune in guesses.into_iter().filter(|t| !t.is_small()) {
        let data = undo(image, tune);
        let fixed = Image::new(&data, image.width, image.height, 3);
        let reading = read_once(&fixed, region);
        let new = good(&reading.adjust.bars);
        if new > most {
            // 最前面的多半就猜对了，后面的要多认两条有把握的才换
            most = new + 20;
            best = Some(Corrected {
                data,
                reading,
                tune,
            });
        }
    }
    best.ok_or(Kept::Failed)
}

impl Tune {
    const NONE: Self = Self {
        light: 1.0,
        contrast: 1.0,
        color: 1.0,
        hue: 0.0,
    };

    /// 和没调过差不多。
    fn is_small(&self) -> bool {
        let near = |v: f64, by: f64| (v - 1.0).abs() <= by;
        near(self.light, 0.06)
            && near(self.contrast, 0.06)
            && near(self.color, 0.08)
            && self.hue.abs() <= 1.5
    }

    /// 一个颜色这样调过以后。
    fn apply(&self, [h, s, v]: [f64; 3]) -> [f64; 3] {
        let hue = (h + self.hue).rem_euclid(180.0);
        from_hsv([hue, (s * self.color).min(255.0), v])
            .map(|v| (v * self.light).min(255.0))
            .map(|v| ((v - 128.0) * self.contrast + 128.0).clamp(0.0, 255.0))
    }

    /// 几种标准颜色这样调过以后，和这些色块有多像。
    ///
    /// 颜色越挤在一起越要求像得准：不然全调成灰的，和背景里的灰线也「像」。
    fn fit(&self, scene: &Scene) -> f64 {
        let score = |dim: f64| {
            let colors = STANDARD.map(|[h, s, v]| self.apply([h, s, v * dim]));
            let near = 12.0 * spread(&colors) / spread(&STANDARD.map(from_hsv)) + 1.0;
            let like = |color: &[f64; 3]| {
                let one = |s: &Strip| {
                    s.weight * (-(farthest(&s.color, color) / near).powi(2) / 2.0).exp()
                };
                scene.strips.iter().map(one).sum::<f64>().sqrt()
            };
            colors.iter().map(like).sum::<f64>()
        };
        // 调得越狠越不像是真的
        let far = self.light.ln().abs() / 0.2
            + self.contrast.ln().abs() / 0.2
            + self.color.ln().abs() / 0.25
            + self.hue.abs() / 4.0;
        // 整张画面要么在动、要么暂停（暗一半）
        // 费用数字、暂停键总是纯白的，暂停也不变暗：整张最白、最黑的是多少，看得出亮度动没动
        let gray = |v: f64| self.apply([0.0, 0.0, v])[0];
        let ends = 0.25 * ((gray(255.0) - scene.white).abs() / 50.0).min(1.0)
            + 0.25 * ((gray(0.0) - scene.black).abs() / 40.0).min(1.0);
        score(1.0).max(score(0.5)) * (1.0 - 0.09 * far) * (1.0 - ends)
    }

    /// 四样里动一样，动一小步。
    fn steps(&self, step: f64) -> [Self; 8] {
        let t = *self;
        let (up, down) = (1.0 + step, 1.0 - step);
        [
            Self {
                light: t.light * up,
                ..t
            },
            Self {
                light: t.light * down,
                ..t
            },
            Self {
                contrast: t.contrast * up,
                ..t
            },
            Self {
                contrast: t.contrast * down,
                ..t
            },
            Self {
                color: t.color * up,
                ..t
            },
            Self {
                color: t.color * down,
                ..t
            },
            Self {
                hue: t.hue + step * 30.0,
                ..t
            },
            Self {
                hue: t.hue - step * 30.0,
                ..t
            },
        ]
    }
}

/// 画面可能是怎么调的，最像的在前。
fn guess(image: &Image) -> Vec<Tune> {
    let (white, black) = ends(image);
    let scene = Scene {
        strips: strips(image),
        white,
        black,
    };
    if scene.strips.is_empty() {
        return Vec::new();
    }
    let mut all = Vec::new();
    for (a, light) in LIGHTS.into_iter().enumerate() {
        for (b, contrast) in CONTRASTS.into_iter().enumerate() {
            for (c, color) in COLORS.into_iter().enumerate() {
                for (d, hue) in HUES.into_iter().enumerate() {
                    let tune = Tune {
                        light,
                        contrast,
                        color,
                        hue,
                    };
                    all.push((tune.fit(&scene), tune, [a, b, c, d]));
                }
            }
        }
    }
    all.sort_by(|a, b| b.0.total_cmp(&a.0));
    let mut top: Vec<(f64, Tune, [usize; 4])> = Vec::new();
    for new in all {
        let apart = |old: &[usize; 4]| (0..4).map(|i| old[i].abs_diff(new.2[i])).sum::<usize>();
        if top.iter().all(|old| apart(&old.2) >= 3) {
            top.push(new);
        }
        if top.len() == TRIES {
            break;
        }
    }
    let mut fine: Vec<(f64, Tune)> = top
        .into_iter()
        .map(|(mut fit, mut tune, _)| {
            for step in [0.05, 0.05, 0.05, 0.025, 0.025] {
                let new = tune.steps(step).map(|t| (t.fit(&scene), t));
                let best = new.into_iter().max_by(|a, b| a.0.total_cmp(&b.0));
                if let Some((better, t)) = best.filter(|b| b.0 > fit) {
                    (fit, tune) = (better, t);
                }
            }
            (fit, tune)
        })
        .collect();
    let same = Tune::NONE.fit(&scene);
    fine.push((same, Tune::NONE));
    fine.sort_by(|a, b| b.0.total_cmp(&a.0));
    fine.into_iter().map(|f| f.1).collect()
}

/// 倒回原来的颜色。太亮被截掉的部分回不来。
fn undo(image: &Image, tune: Tune) -> Vec<u8> {
    let table: Vec<f64> = (0..256)
        .map(|v| ((f64::from(v) - 128.0) / tune.contrast + 128.0) / tune.light)
        .map(|v| v.clamp(0.0, 255.0))
        .collect();
    let mut data = Vec::with_capacity(image.width * image.height * 3);
    for y in 0..image.height {
        for x in 0..image.width {
            let [h, s, v] = to_hsv(image.bgr(x, y).map(|v| table[v as usize]));
            let s = (s / tune.color).min(255.0);
            let old = from_hsv([(h - tune.hue).rem_euclid(180.0), s, v]);
            data.extend(old.map(|v| v.round() as u8));
        }
    }
    data
}

/// 颜色、长、左头、中间那行。
type Found = ([f64; 3], usize, usize, f64);

/// 画面里能看出颜色动过没有的东西。
struct Scene {
    strips: Vec<Strip>,
    /// 最白的、最黑的地方有多亮
    white: f64,
    black: f64,
}

/// 最白的、最黑的地方有多亮：各去掉两千分之一，免得算进杂点。
fn ends(image: &Image) -> (f64, f64) {
    let (mut low, mut high) = ([0usize; 256], [0usize; 256]);
    for y in 0..image.height {
        for x in 0..image.width {
            let c = image.bgr(x, y);
            low[c[0].min(c[1]).min(c[2]) as usize] += 1;
            high[c[0].max(c[1]).max(c[2]) as usize] += 1;
        }
    }
    let skip = image.width * image.height / 2000;
    let past = |count: &usize, sum: &mut usize| {
        *sum += count;
        *sum > skip
    };
    let (mut a, mut b) = (0, 0);
    let white = low.iter().rposition(|n| past(n, &mut a)).unwrap_or(255);
    let black = high.iter().position(|n| past(n, &mut b)).unwrap_or(0);
    (white as f64, black as f64)
}

/// 一段像条的色块。
struct Strip {
    color: [f64; 3],
    weight: f64,
}

/// 画面里平直、有颜色、粗细和长短都像条的色块。
fn strips(image: &Image) -> Vec<Strip> {
    let (w, h) = (image.width, image.height);
    let scale = w as f64 / 1920.0;
    let deep = ((5.0 * scale).round() as usize).max(3);
    let least = ((26.0 * scale) as usize).max(16);
    if h < 2 * deep + 1 || w < least {
        return Vec::new();
    }
    let far = |a: [u8; 3], b: [u8; 3]| (0..3).map(|k| a[k].abs_diff(b[k])).max().unwrap_or(0);
    // 自己有颜色，往上往下几行就不是这个颜色了
    let inside = |x: usize, y: usize| {
        let c = image.bgr(x, y);
        let (low, high) = (c[0].min(c[1]).min(c[2]), c[0].max(c[1]).max(c[2]));
        high - low >= 24
            && far(c, image.bgr(x, y - 1)) <= 14
            && far(c, image.bgr(x, y - deep)) >= 22
            && far(c, image.bgr(x, y + deep)) >= 22
    };
    // 最上面、最下面是按钮和干员头像
    let rows = (12.max(deep))..(h * 86 / 100).min(h - deep);
    let mut runs: Vec<(usize, usize, usize)> = Vec::new(); // 长、行、左头
    for y in rows {
        let mut start = None;
        for x in 1..=w {
            let on = x < w && far(image.bgr(x, y), image.bgr(x - 1, y)) <= 7 && inside(x, y);
            match (on, start) {
                (true, None) => start = Some(x),
                (false, Some(from)) => {
                    let long = x - from;
                    if long >= least && long as f64 <= 140.0 * scale {
                        runs.push((long, y, from));
                    }
                    start = None;
                }
                _ => {}
            }
        }
    }
    runs.sort_by_key(|r| (std::cmp::Reverse(r.0), r.1, r.2));
    let mut taken: Vec<(usize, usize, usize)> = Vec::new();
    let mut found: Vec<Found> = Vec::new();
    for (long, y, x) in runs {
        let middle = x + long / 2;
        let same = |t: &(usize, usize, usize)| {
            y.abs_diff(t.1) <= deep && (t.2..t.2 + t.0).contains(&middle)
        };
        if taken.iter().any(same) {
            continue;
        }
        taken.push((long, y, x));
        let color = |y: usize| -> [f64; 3] {
            [0, 1, 2].map(|k| {
                let mut all: Vec<u8> = (x..x + long).map(|x| image.bgr(x, y)[k]).collect();
                all.sort_unstable();
                f64::from(all[all.len() / 2])
            })
        };
        let own = color(y);
        let reach = (9.0 * scale) as usize + 2;
        let alike = |y: &usize| farthest(&color(*y), &own) <= 16.0;
        let up = (y.saturating_sub(reach)..y).rev().take_while(alike).count();
        let down = (y + 1..(y + reach + 1).min(h)).take_while(alike).count();
        let thick = (up + down + 1) as f64;
        if (3.0 * scale..=9.5 * scale).contains(&thick) {
            found.push((own, long, x, y as f64 + (down as f64 - up as f64) / 2.0));
        }
        if found.len() == MOST_STRIPS {
            break;
        }
    }
    // 血条正下方紧挨着技能条、左边对齐：最可信
    let pair = |a: &Found, b: &Found| {
        let below = (a.3 - b.3).abs();
        (4.0 * scale..=11.0 * scale).contains(&below)
            && a.2.abs_diff(b.2) <= 4
            && farthest(&a.0, &b.0) > 25.0
    };
    let weight = |s: &Found| {
        let times = if found.iter().any(|o| pair(o, s)) {
            4.0
        } else {
            1.0
        };
        times * (s.1 as f64 / scale).sqrt()
    };
    let one = |s: &Found| Strip {
        color: s.0,
        weight: weight(s),
    };
    found.iter().map(one).collect()
}

fn farthest(a: &[f64; 3], b: &[f64; 3]) -> f64 {
    (0..3).map(|k| (a[k] - b[k]).abs()).fold(0.0, f64::max)
}

/// 几种颜色两两平均差多少。
fn spread(colors: &[[f64; 3]; 4]) -> f64 {
    let pairs = (0..4).flat_map(|i| (0..i).map(move |j| (i, j)));
    pairs
        .map(|(i, j)| farthest(&colors[i], &colors[j]))
        .sum::<f64>()
        / 6.0
}

/// 蓝绿红变成色相（一圈 180）、饱和度、亮度，不取整。
fn to_hsv([b, g, r]: [f64; 3]) -> [f64; 3] {
    let v = b.max(g).max(r);
    let diff = v - b.min(g).min(r);
    if diff <= 0.0 {
        return [0.0, 0.0, v];
    }
    let sixth = if v == r {
        (g - b) / diff
    } else if v == g {
        (b - r) / diff + 2.0
    } else {
        (r - g) / diff + 4.0
    };
    [(sixth * 30.0).rem_euclid(180.0), diff / v * 255.0, v]
}

fn from_hsv([h, s, v]: [f64; 3]) -> [f64; 3] {
    let (h, s) = (h / 30.0, s / 255.0);
    let part = |n: f64| {
        let k = (n + h).rem_euclid(6.0);
        v - v * s * k.min(4.0 - k).clamp(0.0, 1.0)
    };
    [part(1.0), part(3.0), part(5.0)]
}
