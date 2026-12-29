//! 「固定」的条关掉程序也记着（用户 2026-12-28 定），存在「settings.ini」里。

use std::io::{Error, ErrorKind, Result};

use hp_reader::pins::{read_pins, write_pins, Kept};
use hp_reader::view::Pin;

use crate::window::Place;
use crate::{log, result, settings, with};

const NAME: &str = "固定的条";

/// 还没存过就是没有。
fn load() -> Result<Vec<(Place, Pin)>> {
    let text = settings::get(NAME).unwrap_or_default();
    let bad = |line| Error::new(ErrorKind::InvalidData, format!("第 {line} 行看不懂"));
    let all = read_pins(&text).map_err(bad)?;
    all.into_iter()
        .enumerate()
        .map(|(i, k)| {
            let place = Place::named(&k.place, k.size).ok_or_else(|| bad(i + 1))?;
            Ok((place, k.pin))
        })
        .collect()
}

fn text_of(all: &[(Place, Pin)]) -> String {
    let one = |(place, pin): &(Place, Pin)| Kept {
        place: place.name().into(),
        size: place.size(),
        pin: *pin,
    };
    write_pins(&all.iter().map(one).collect::<Vec<_>>())
}

/// 打开程序时读上次的。返回读不了时要说的话；读不了的先不动它，等再固定了才换掉。
pub(crate) fn start() -> String {
    match load() {
        Ok(all) => {
            if !all.is_empty() {
                log::write(&format!("上次固定的：{} 条", all.len()));
            }
            with(|a| (a.saved_pins, a.pins) = (text_of(&all), all));
            String::new()
        }
        Err(why) => format!("固定的条读不了：{why}\n"),
    }
}

/// 现在结果里固定着的，位置从那个画面的左上角量。
pub(crate) fn shown() -> Vec<(Place, Pin)> {
    let Some((place, pins)) = result::pins() else {
        return Vec::new();
    };
    let (x, y) = place.at;
    let one = |p: Pin| (place, p.moved(-x, -y));
    pins.into_iter().map(one).collect()
}

/// 和上次存的不一样才写。
pub(crate) fn save() {
    let mut all = shown();
    with(|a| all.extend(a.pins.iter().copied()));
    let text = text_of(&all);
    if with(|a| a.saved_pins == text) {
        return;
    }
    if let Err(why) = settings::set(NAME, &text) {
        log::write(&format!("固定的条存不了：{why}"));
        result::say("固定的条没存上，关掉程序就没了");
    }
    // 存不了也只说一次，等下次再变
    with(|a| a.saved_pins = text);
}
