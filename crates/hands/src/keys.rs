//! Chord parsing to Windows virtual-key codes. Pure, so it is tested on
//! every platform even though only Windows presses the keys.

pub const VK_CONTROL: u16 = 0x11;
pub const VK_SHIFT: u16 = 0x10;
pub const VK_MENU: u16 = 0x12; // Alt
pub const VK_RETURN: u16 = 0x0D;

/// `"ctrl+shift+s"` -> (modifier codes in press order, key code).
/// Returns `None` for anything it does not know, including the Windows key
/// (which the policy forbids anyway).
pub fn parse_chord(combo: &str) -> Option<(Vec<u16>, u16)> {
    let mut mods = vec![];
    let mut key = None;
    for raw in combo.split('+') {
        let p = raw.trim().to_lowercase();
        let m = match p.as_str() {
            "ctrl" | "control" => Some(VK_CONTROL),
            "shift" => Some(VK_SHIFT),
            "alt" => Some(VK_MENU),
            _ => None,
        };
        if let Some(m) = m {
            if !mods.contains(&m) {
                mods.push(m);
            }
        } else if key.replace(key_code(&p)?).is_some() {
            return None; // two non-modifier keys
        }
    }
    Some((mods, key?))
}

fn key_code(name: &str) -> Option<u16> {
    Some(match name {
        "enter" | "return" => VK_RETURN,
        "tab" => 0x09,
        "esc" | "escape" => 0x1B,
        "backspace" => 0x08,
        "del" | "delete" => 0x2E,
        "space" => 0x20,
        "left" => 0x25,
        "up" => 0x26,
        "right" => 0x27,
        "down" => 0x28,
        "home" => 0x24,
        "end" => 0x23,
        "pageup" | "pgup" => 0x21,
        "pagedown" | "pgdn" => 0x22,
        n if n.len() == 1 => {
            let c = n.chars().next()?;
            if c.is_ascii_alphanumeric() {
                c.to_ascii_uppercase() as u16
            } else {
                return None;
            }
        }
        n if n.starts_with('f') => {
            let k: u16 = n[1..].parse().ok()?;
            if (1..=11).contains(&k) {
                0x70 + k - 1
            } else {
                return None;
            }
        }
        _ => return None,
    })
}
