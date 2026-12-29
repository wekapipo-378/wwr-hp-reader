//! 框选的快捷键：窗口里点一下格子再按新的键就改好，存在「settings.ini」里。

use hp_reader::keys::Hotkey;
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

use crate::{log, settings, tell, wide, with};

const NAME: &str = "快捷键";
const ID: i32 = 1;

fn register(main: HWND, key: Hotkey) -> bool {
    let mut how = MOD_NOREPEAT;
    for (on, flag) in [
        (key.ctrl, MOD_CONTROL),
        (key.alt, MOD_ALT),
        (key.shift, MOD_SHIFT),
    ] {
        if on {
            how |= flag;
        }
    }
    unsafe { RegisterHotKey(main, ID, how, u32::from(key.vk)) != 0 }
}

/// 开程序时登记上次的快捷键；有问题就返回要写在窗口里的话。
pub(crate) fn start(main: HWND) -> String {
    let mut note = String::new();
    let key = match settings::get(NAME) {
        Some(text) => Hotkey::parse(&text).unwrap_or_else(|| {
            note += "settings.ini 里的快捷键看不懂，先用 F9\n";
            Hotkey::default()
        }),
        None => Hotkey::default(),
    };
    let works = register(main, key);
    if !works {
        note += &format!("{key} 被占用\n");
        log::write(&format!("{key} 没登记上，可能被别的程序占用"));
    }
    with(|a| (a.hotkey, a.hotkey_works) = (key, works));
    show();
    note
}

/// 把现在的快捷键写到两个按钮上。
fn show() {
    let (key, works, asking, select, cell) = with(|a| {
        (
            a.hotkey,
            a.hotkey_works,
            a.asking_key,
            a.button,
            a.key_button,
        )
    });
    let on_select = if works && !asking {
        format!("框选（{key}）")
    } else {
        "框选".into()
    };
    let on_cell = if asking {
        "按新的键…".into()
    } else {
        key.to_string()
    };
    for (button, text) in [(select, on_select), (cell, on_cell)] {
        if let Some(button) = button {
            unsafe { SetWindowTextW(button, wide(&text).as_ptr()) };
        }
    }
}

/// 点了快捷键那一格：等人按新的键；再点一下就不改了。
pub(crate) fn ask() {
    if with(|a| a.asking_key) {
        return cancel();
    }
    if let Some(main) = with(|a| a.main) {
        // 先松开原来的，不然再按它就直接去框选了
        unsafe { UnregisterHotKey(main, ID) };
        with(|a| a.asking_key = true);
        tell("");
        show();
    }
}

/// 不改了，还用原来的。
pub(crate) fn cancel() {
    if !with(|a| std::mem::take(&mut a.asking_key)) {
        return;
    }
    keep_old();
}

fn keep_old() {
    let (main, key) = with(|a| (a.main.unwrap_or_default(), a.hotkey));
    let works = register(main, key);
    with(|a| a.hotkey_works = works);
    show();
}

/// 正在等新的键时，按的键都归这里；用掉了就返回 `true`。
pub(crate) fn key(msg: &MSG) -> bool {
    if !with(|a| a.asking_key) {
        return false;
    }
    let vk = msg.wParam as u16;
    match msg.message {
        WM_KEYDOWN | WM_SYSKEYDOWN => {}
        WM_KEYUP | WM_SYSKEYUP if vk == VK_SNAPSHOT => {} // 截屏键只有松开时才有消息
        _ => return false,
    }
    match vk {
        VK_SHIFT | VK_CONTROL | VK_MENU | VK_LWIN | VK_RWIN => {}
        VK_ESCAPE => cancel(),
        _ => {
            let down = |k: u16| unsafe { GetKeyState(i32::from(k)) } < 0;
            change(Hotkey {
                ctrl: down(VK_CONTROL),
                alt: down(VK_MENU),
                shift: down(VK_SHIFT),
                vk,
            });
        }
    }
    true
}

fn change(new: Hotkey) {
    if let Err(why) = new.check() {
        return tell(why); // 接着等
    }
    let (main, old) = with(|a| {
        a.asking_key = false;
        (a.main.unwrap_or_default(), a.hotkey)
    });
    if !register(main, new) {
        keep_old();
        log::write(&format!("快捷键 {new} 登记不上，还用 {old}"));
        return tell(&format!("{new} 被占用，还用 {old}"));
    }
    with(|a| (a.hotkey, a.hotkey_works) = (new, true));
    show();
    log::write(&format!("快捷键：{old} -> {new}"));
    let saved = settings::set(NAME, &new.to_string());
    match saved {
        Ok(()) => tell(""),
        Err(why) => tell(&format!("快捷键存不了：{why}")),
    }
}
