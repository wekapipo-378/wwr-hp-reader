//! 只为了快：同一张画面里算过的记下来不重算，大块的活分给几个核同时做。
//! 结果和从头一遍遍算的完全一样。

use std::borrow::Cow;
use std::ops::Range;
use std::sync::{Mutex, OnceLock, PoisonError};

use super::solid::Piece;
use super::{to_hsv, Fill, HpBar, Image, Rect};

/// 一张画面里算过的。
#[derive(Default)]
pub(super) struct Seen {
    hsv: OnceLock<Vec<[u8; 3]>>,
    pub letters: OnceLock<Vec<u8>>,
    pub pieces: OnceLock<Vec<Piece>>,
    pub fills: Memo<FillsOf, Vec<Fill>>,
    pub sharp: Memo<Rect, Vec<HpBar>>,
}

/// 找色块时给的条件：哪一块、哪几种颜色、颜色能差多少、是不是细条的画面。
pub(super) type FillsOf = (
    (usize, usize, usize, usize),
    Vec<([u8; 3], [u8; 3])>,
    u64,
    bool,
);

pub(super) struct Memo<K, V>(Mutex<Vec<(K, V)>>);

impl<K, V> Default for Memo<K, V> {
    fn default() -> Self {
        Self(Mutex::new(Vec::new()))
    }
}

impl<K: PartialEq, V: Clone> Memo<K, V> {
    pub fn get(&self, key: K, make: impl FnOnce() -> V) -> V {
        let all = || self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let old = all().iter().find(|m| m.0 == key).map(|m| m.1.clone());
        old.unwrap_or_else(|| {
            let new = make(); // 算的时候不锁着，别的条件的可以同时算
            all().push((key, new.clone()));
            new
        })
    }
}

/// 记过的就用记下来的，这张画面没在记就现算。
pub(super) fn once<'a, T: Clone>(
    image: &Image<'a>,
    of: impl Fn(&'a Seen) -> &'a OnceLock<Vec<T>>,
    make: impl FnOnce() -> Vec<T>,
) -> Cow<'a, [T]> {
    match image.seen {
        Some(seen) => Cow::Borrowed(of(seen).get_or_init(make)),
        None => Cow::Owned(make()),
    }
}

/// 画面里每个像素的色相、饱和度、亮度，能只看其中一块。
pub(super) struct Hsv<'a> {
    all: Cow<'a, [[u8; 3]]>,
    /// 一行有几个
    w: usize,
    /// 左上角那个对着画面的哪里
    from: (usize, usize),
}

impl Hsv<'_> {
    /// 画面第 `y` 行的 `xs` 这几列。
    pub fn row(&self, xs: &Range<usize>, y: usize) -> &[[u8; 3]] {
        let start = (y - self.from.1) * self.w;
        &self.all[start + xs.start - self.from.0..start + xs.end - self.from.0]
    }
}

pub(super) fn hsv<'a>(image: &Image<'a>, xs: Range<usize>, ys: Range<usize>) -> Hsv<'a> {
    // 在记的就整张算好，后面别的块也用得上
    let (xs, ys) = match image.seen {
        Some(_) => (0..image.width, 0..image.height),
        None => (xs, ys),
    };
    let (w, from) = (xs.len(), (xs.start, ys.start));
    let make = || {
        by_rows(w, ys.len(), |y, row| {
            for (x, p) in row.iter_mut().enumerate() {
                *p = to_hsv(image.bgr(from.0 + x, from.1 + y));
            }
        })
    };
    let all = once(image, |s| &s.hsv, make);
    Hsv { all, w, from }
}

/// 一行一行填满 `w`×`h` 的格子，几个核同时填。
pub(super) fn by_rows<T: Copy + Default + Send>(
    w: usize,
    h: usize,
    fill: impl Fn(usize, &mut [T]) + Sync,
) -> Vec<T> {
    let mut all = vec![T::default(); w * h];
    if all.is_empty() {
        return all;
    }
    let (fill, rows) = (&fill, h.div_ceil(parts(h)));
    std::thread::scope(|scope| {
        for (i, part) in all.chunks_mut(rows * w).enumerate() {
            scope.spawn(move || {
                for (y, row) in part.chunks_mut(w).enumerate() {
                    fill(i * rows + y, row);
                }
            });
        }
    });
    all
}

/// 活分成几份。
fn parts(n: usize) -> usize {
    let cores = std::thread::available_parallelism().map_or(1, |c| c.get());
    cores.min(8).min(n).max(1)
}

/// 把 `0..n` 分成几截同时做，再按原来的先后接起来。
pub(super) fn in_order<T: Send>(n: usize, job: impl Fn(Range<usize>) -> Vec<T> + Sync) -> Vec<T> {
    let parts = parts(n);
    if parts == 1 {
        return job(0..n);
    }
    let job = &job;
    std::thread::scope(|scope| {
        let jobs: Vec<_> = (0..parts)
            .map(|i| scope.spawn(move || job(n * i / parts..n * (i + 1) / parts)))
            .collect();
        let mut all = Vec::with_capacity(n);
        for j in jobs {
            all.extend(j.join().unwrap());
        }
        all
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parts_come_back_in_order() {
        for n in [0, 1, 7, 8, 9, 1000] {
            let all = in_order(n, |part| part.collect());
            assert_eq!(all, (0..n).collect::<Vec<_>>());
        }
    }

    #[test]
    fn every_row_is_filled_once() {
        for (w, h) in [(0, 5), (5, 0), (3, 1), (4, 9), (7, 100)] {
            let all = by_rows(w, h, |y, row: &mut [usize]| {
                (0..w).for_each(|x| row[x] += y * w + x);
            });
            assert_eq!(all, (0..w * h).collect::<Vec<_>>());
        }
    }

    #[test]
    fn the_same_question_is_worked_out_once() {
        let memo: Memo<i32, i32> = Memo::default();
        assert_eq!(memo.get(1, || 10), 10);
        assert_eq!(memo.get(1, || unreachable!()), 10);
        assert_eq!(memo.get(2, || 20), 20);
    }

    #[test]
    fn remembered_hsv_is_the_same_as_a_fresh_one() {
        let data: Vec<u8> = (0..40 * 30 * 3).map(|i| (i * 37 % 251) as u8).collect();
        let image = Image::new(&data, 40, 30, 3);
        let seen = Seen::default();
        let kept = Image {
            seen: Some(&seen),
            ..image
        };
        let (fresh, kept) = (hsv(&image, 5..33, 4..29), hsv(&kept, 5..33, 4..29));
        for y in 4..29 {
            assert_eq!(fresh.row(&(5..33), y), kept.row(&(5..33), y));
        }
    }
}
