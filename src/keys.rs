//! 快捷键怎么写成字、怎么从字认回来、哪些键能用。

use std::fmt;

/// 一个快捷键；`vk` 是 Windows 的键码。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Hotkey {
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
    pub vk: u16,
}

impl Default for Hotkey {
    /// F9：WWR 用了 F5、F7、F8
    fn default() -> Self {
        Self {
            ctrl: false,
            alt: false,
            shift: false,
            vk: 0x78,
        }
    }
}

/// 除 F1～F24、字母、数字以外能用的键
const NAMED: [(u16, &str); 8] = [
    (0x13, "Pause"),
    (0x21, "PageUp"),
    (0x22, "PageDown"),
    (0x23, "End"),
    (0x24, "Home"),
    (0x2c, "PrintScreen"),
    (0x2d, "Insert"),
    (0xc0, "`"),
];

fn name(vk: u16) -> Option<String> {
    match vk {
        0x70..=0x87 => Some(format!("F{}", vk - 0x6f)),
        0x30..=0x39 | 0x41..=0x5a => Some(char::from(vk as u8).into()),
        0x60..=0x69 => Some(format!("小键盘{}", vk - 0x60)),
        _ => NAMED.iter().find(|k| k.0 == vk).map(|k| k.1.into()),
    }
}

impl Hotkey {
    /// 用不了就说为什么。
    pub fn check(&self) -> Result<(), &'static str> {
        const F4: u16 = 0x73;
        if name(self.vk).is_none() || (self.alt && self.vk == F4) {
            return Err("这个键用不了");
        }
        // 快捷键在哪个程序里都管用，光一个字母的话就再也打不出这个字母了
        let typed = matches!(self.vk, 0x30..=0x39 | 0x41..=0x5a | 0x60..=0x69 | 0xc0);
        if typed && !self.ctrl && !self.alt {
            return Err("字母、数字要带 Ctrl 或 Alt");
        }
        Ok(())
    }

    /// 从文件里的字认回来，比如 `Ctrl+Shift+A`。
    pub fn parse(text: &str) -> Option<Self> {
        let mut key = Self {
            vk: 0,
            ..Self::default()
        };
        for part in text.trim().split('+') {
            match part.trim() {
                "Ctrl" if key.vk == 0 => key.ctrl = true,
                "Alt" if key.vk == 0 => key.alt = true,
                "Shift" if key.vk == 0 => key.shift = true,
                other if key.vk == 0 => {
                    key.vk = (1..=0xfe).find(|vk| name(*vk).as_deref() == Some(other))?;
                }
                _ => return None,
            }
        }
        key.check().ok().map(|()| key)
    }
}

impl fmt::Display for Hotkey {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        for (on, text) in [
            (self.ctrl, "Ctrl+"),
            (self.alt, "Alt+"),
            (self.shift, "Shift+"),
        ] {
            if on {
                f.write_str(text)?;
            }
        }
        f.write_str(&name(self.vk).unwrap_or_default())
    }
}
