//! The real desktop: SendInput for keys and mouse, the foreground window for
//! the focus. Only compiled on Windows, and only used when the user starts
//! the hands with `KALLISTO_HANDS=live`.

use crate::keys::parse_chord;
use crate::Desktop;
use kallisto_policy::{Action, Focus};
use std::mem::size_of;
use windows_sys::Win32::Foundation::{CloseHandle, HWND, POINT};
use windows_sys::Win32::System::Threading::{
    OpenProcess, QueryFullProcessImageNameW, PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, INPUT_MOUSE, KEYBDINPUT, KEYEVENTF_KEYUP,
    KEYEVENTF_UNICODE, MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP, MOUSEEVENTF_WHEEL, MOUSEINPUT,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    GetAncestor, GetClassNameW, GetForegroundWindow, GetWindowTextW, GetWindowThreadProcessId,
    SetCursorPos, WindowFromPoint, GA_ROOT,
};

pub struct WindowsDesktop;

fn key(vk: u16, scan: u16, flags: u32) -> INPUT {
    INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: vk,
                wScan: scan,
                dwFlags: flags,
                time: 0,
                dwExtraInfo: 0,
            },
        },
    }
}

fn mouse(flags: u32, data: i32) -> INPUT {
    INPUT {
        r#type: INPUT_MOUSE,
        Anonymous: INPUT_0 {
            mi: MOUSEINPUT {
                dx: 0,
                dy: 0,
                mouseData: data as u32, // wheel deltas are two's complement
                dwFlags: flags,
                time: 0,
                dwExtraInfo: 0,
            },
        },
    }
}

fn send(inputs: &[INPUT]) -> Result<(), String> {
    // SAFETY: `inputs` is a valid slice of correctly sized INPUT structures.
    let sent = unsafe {
        SendInput(
            inputs.len() as u32,
            inputs.as_ptr(),
            size_of::<INPUT>() as i32,
        )
    };
    if sent as usize == inputs.len() {
        Ok(())
    } else {
        Err(format!(
            "SendInput accepted {sent} of {} events",
            inputs.len()
        ))
    }
}

fn process_name(hwnd: HWND) -> String {
    let mut pid = 0u32;
    // SAFETY: hwnd comes from GetForegroundWindow; pid is a valid out pointer.
    unsafe { GetWindowThreadProcessId(hwnd, &mut pid) };
    if pid == 0 {
        return String::new();
    }
    // SAFETY: plain Win32 calls with valid arguments; the handle is closed below.
    unsafe {
        let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if h.is_null() {
            return String::new();
        }
        let mut buf = [0u16; 520];
        let mut len = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(h, 0, buf.as_mut_ptr(), &mut len);
        CloseHandle(h);
        if ok == 0 {
            return String::new();
        }
        let path = String::from_utf16_lossy(&buf[..len as usize]);
        path.rsplit(['\\', '/']).next().unwrap_or("").to_owned()
    }
}

impl Desktop for WindowsDesktop {
    fn focus_token(&self) -> u64 {
        // SAFETY: plain Win32 calls; null handles are handled.
        unsafe {
            let fg = GetForegroundWindow();
            if fg.is_null() {
                return 0;
            }
            let root = GetAncestor(fg, GA_ROOT);
            (if root.is_null() { fg } else { root }) as usize as u64
        }
    }

    fn point_in_window(&self, token: u64, x: i32, y: i32) -> bool {
        // SAFETY: plain Win32 calls; null handles are handled.
        unsafe {
            let under = WindowFromPoint(POINT { x, y });
            if under.is_null() || token == 0 {
                return false;
            }
            let root = GetAncestor(under, GA_ROOT);
            (if root.is_null() { under } else { root }) as usize as u64 == token
        }
    }

    fn focus(&self) -> Option<Focus> {
        // SAFETY: no arguments; may return a null handle.
        let hwnd = unsafe { GetForegroundWindow() };
        if hwnd.is_null() {
            return None;
        }
        // Dialogs (class #32770: Save As, Open, message boxes, elevation prompts)
        // are treated as unknown: typed text there can pick files or confirm things.
        let mut class = [0u16; 64];
        // SAFETY: class is valid for 64 u16.
        let cn = unsafe { GetClassNameW(hwnd, class.as_mut_ptr(), class.len() as i32) };
        if String::from_utf16_lossy(&class[..cn.max(0) as usize]) == "#32770" {
            return None;
        }
        let mut buf = [0u16; 512];
        // SAFETY: buf is valid for 512 u16.
        let n = unsafe { GetWindowTextW(hwnd, buf.as_mut_ptr(), buf.len() as i32) };
        let title = String::from_utf16_lossy(&buf[..n.max(0) as usize]);
        let app = process_name(hwnd);
        // A window we cannot even name is treated as unknown, never as harmless.
        if app.is_empty() {
            return None;
        }
        Some(Focus { app, title })
    }

    fn perform(&self, action: &Action, cancelled: &dyn Fn() -> bool) -> Result<(), String> {
        match action {
            Action::Click { x, y } => {
                if cancelled() {
                    return Err("cancelled: the window changed or the switch was thrown".into());
                }
                // SAFETY: plain Win32 call.
                if unsafe { SetCursorPos(*x, *y) } == 0 {
                    return Err("SetCursorPos failed".into());
                }
                // Last look before the button goes down.
                if cancelled() {
                    return Err("cancelled: the window changed or the switch was thrown".into());
                }
                send(&[mouse(MOUSEEVENTF_LEFTDOWN, 0), mouse(MOUSEEVENTF_LEFTUP, 0)])
            }
            Action::Scroll { dy } => {
                if cancelled() {
                    return Err("cancelled: the window changed or the switch was thrown".into());
                }
                send(&[mouse(MOUSEEVENTF_WHEEL, dy * 120)])
            }
            Action::Type { text } => {
                for ch in text.chars() {
                    if cancelled() {
                        return Err("cancelled by the kill switch".into());
                    }
                    let mut units = [0u16; 2];
                    for u in ch.encode_utf16(&mut units).iter() {
                        send(&[
                            key(0, *u, KEYEVENTF_UNICODE),
                            key(0, *u, KEYEVENTF_UNICODE | KEYEVENTF_KEYUP),
                        ])?;
                    }
                    std::thread::sleep(std::time::Duration::from_millis(8));
                }
                Ok(())
            }
            Action::Key { combo } => {
                let (mods, k) =
                    parse_chord(combo).ok_or_else(|| format!("unknown key '{combo}'"))?;
                let mut seq: Vec<INPUT> = mods.iter().map(|m| key(*m, 0, 0)).collect();
                seq.push(key(k, 0, 0));
                seq.push(key(k, 0, KEYEVENTF_KEYUP));
                seq.extend(mods.iter().rev().map(|m| key(*m, 0, KEYEVENTF_KEYUP)));
                send(&seq)
            }
        }
    }
}
