// ============ imports ============
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use windows::Win32::Foundation::{LPARAM, LRESULT, WPARAM};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, SendInput, INPUT, INPUT_0, INPUT_MOUSE, MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP,
    MOUSEINPUT, VK_CONTROL, VK_RETURN,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, SetWindowsHookExW, MSLLHOOKSTRUCT, WH_MOUSE_LL, WM_LBUTTONDOWN, WM_LBUTTONUP,
};

// ============ shared state ============
// two threads touch these (the mouse hook and the worker), so they are atomics.
static ARMED: AtomicBool = AtomicBool::new(false);      // start pressed
static ACTIVE: AtomicBool = AtomicBool::new(false);     // clicking now
static HOLD_START_MS: AtomicU64 = AtomicU64::new(0);    // press timestamp; 0 = not holding
static CPS_BITS: AtomicU64 = AtomicU64::new(0);         // cps stored as f64 bits
static DELAY_MS: AtomicU64 = AtomicU64::new(1000);      // hold time before clicking starts
static HOTKEY_KEYS: AtomicU64 = AtomicU64::new(0);      // gate keys packed one vk per byte; 0 = none

// milliseconds since the unix epoch
fn now_ms() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_millis() as u64
}

// ============ mouse hook ============
// global low-level hook: sees physical clicks anywhere on screen.
extern "system" fn hook(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code >= 0 {
        let info = unsafe { &*(lparam.0 as *const MSLLHOOKSTRUCT) };
        // skip clicks we injected ourselves (flags 0x01 / 0x02)
        if info.flags & 0x01 == 0 && info.flags & 0x02 == 0 {
            match wparam.0 as u32 {
                // button down -> record the press time
                WM_LBUTTONDOWN => if ARMED.load(Ordering::Relaxed) {
                    HOLD_START_MS.store(now_ms(), Ordering::Relaxed);
                },
                // button up -> clear press time and stop clicking
                WM_LBUTTONUP => {
                    HOLD_START_MS.store(0, Ordering::Relaxed);
                    ACTIVE.store(false, Ordering::Relaxed);
                }
                _ => {}
            }
        }
    }
    unsafe { CallNextHookEx(None, code, wparam, lparam) }
}

// ============ sending clicks ============
// press lasts 25ms so a game sampling per frame can't miss the down+up pair.
const PRESS_MS: u64 = 25;

// inject one left click: down, wait, up.
fn send_click() {
    let down = INPUT { r#type: INPUT_MOUSE, Anonymous: INPUT_0 { mi: MOUSEINPUT { dwFlags: MOUSEEVENTF_LEFTDOWN, ..Default::default() } } };
    let up = INPUT { r#type: INPUT_MOUSE, Anonymous: INPUT_0 { mi: MOUSEINPUT { dwFlags: MOUSEEVENTF_LEFTUP, ..Default::default() } } };
    unsafe {
        SendInput(&[down], std::mem::size_of::<INPUT>() as i32);
    }
    std::thread::sleep(Duration::from_millis(PRESS_MS));
    unsafe {
        SendInput(&[up], std::mem::size_of::<INPUT>() as i32);
    }
}

// ============ hotkey parsing ============
// map one key name (or a single typed character) to its virtual-key code.
fn parse_key(s: &str) -> u32 {
    let lower = s.trim().to_ascii_lowercase();
    if lower.is_empty() {
        return 0;
    }
    let named: u32 = match lower.as_str() {
        "shift" => 0x10,
        "ctrl" | "control" => VK_CONTROL.0 as u32,
        "alt" => 0x12,
        "meta" | "win" | "windows" => 0x5B,
        "space" => 0x20,
        "enter" | "return" => VK_RETURN.0 as u32,
        "tab" => 0x09,
        "escape" | "esc" => 0x1B,
        "backspace" => 0x08,
        "delete" | "del" => 0x2E,
        "insert" | "ins" => 0x2D,
        "home" => 0x24,
        "end" => 0x23,
        "pageup" | "pgup" => 0x21,
        "pagedown" | "pgdn" => 0x22,
        "up" => 0x26,
        "down" => 0x28,
        "left" => 0x25,
        "right" => 0x27,
        _ => {
            // F1..F24 typed as "f<n>"
            if lower.len() >= 2 && lower.starts_with('f') {
                if let Ok(n) = lower[1..].parse::<u32>() {
                    if (1..=24).contains(&n) {
                        return 0x6F + n; // VK_F1 = 0x70
                    }
                }
            }
            0
        }
    };
    if named != 0 {
        return named;
    }
    let mut chars = lower.chars();
    let (Some(c), None) = (chars.next(), chars.next()) else {
        return 0;
    };
    if c.is_ascii_alphabetic() {
        c as u32 - 0x20 // 'a'..='z' -> VK 'A'..='Z'
    } else if c.is_ascii_digit() {
        c as u32 // '0'..='9' are VK 0x30..=0x39
    } else {
        0
    }
}

// map hotkey text ("g", "shift+ctrl") to gate keys packed one vk per byte, up to 8.
// any unrecognized component invalidates the whole hotkey.
fn parse_hotkey(s: &str) -> u64 {
    let mut packed: u64 = 0;
    let mut count = 0;
    for part in s.split('+') {
        let vk = parse_key(part);
        if vk == 0 {
            return 0;
        }
        if count < 8 {
            packed |= (vk as u64) << (count * 8);
        }
        count += 1;
    }
    if count == 0 {
        0
    } else {
        packed
    }
}

// true while every configured gate key is physically held. no hotkey = always true.
fn hotkey_down() -> bool {
    let packed = HOTKEY_KEYS.load(Ordering::Relaxed);
    if packed == 0 {
        return true;
    }
    (0..8).all(|i| {
        let vk = ((packed >> (i * 8)) & 0xFF) as u16;
        vk == 0 || unsafe { GetAsyncKeyState(vk as i32) } & 0x8000u16 as i16 != 0
    })
}

// ============ worker loop ============
// runs on its own thread; polls the shared state every 2ms and injects clicks.
fn worker() {
    let mut next_click = Instant::now();
    loop {
        std::thread::sleep(Duration::from_millis(2));
        if !ARMED.load(Ordering::Relaxed) {
            ACTIVE.store(false, Ordering::Relaxed);
            continue;
        }
        let hold = HOLD_START_MS.load(Ordering::Relaxed);
        // held long enough + gate key down -> start clicking
        if hold != 0 && !ACTIVE.load(Ordering::Relaxed)
            && now_ms() - hold >= DELAY_MS.load(Ordering::Relaxed)
            && hotkey_down()
        {
            // re-read to confirm the button is still held
            if HOLD_START_MS.load(Ordering::Relaxed) == hold {
                ACTIVE.store(true, Ordering::Relaxed);
                next_click = Instant::now();
            }
        }
        // mouse released -> stop
        if ACTIVE.load(Ordering::Relaxed) && HOLD_START_MS.load(Ordering::Relaxed) == 0 {
            ACTIVE.store(false, Ordering::Relaxed);
        }
        // gate key released mid-click -> pause; re-press resumes
        if ACTIVE.load(Ordering::Relaxed) && !hotkey_down() {
            ACTIVE.store(false, Ordering::Relaxed);
        }
        if ACTIVE.load(Ordering::Relaxed) {
            let now = Instant::now();
            if now >= next_click {
                send_click();
                let cps = f64::from_bits(CPS_BITS.load(Ordering::Relaxed)).max(0.1);
                let interval = Duration::from_secs_f64(1.0 / cps);
                next_click += interval;               // drift-corrected schedule
                if next_click < now { next_click = now + interval; }
            }
        }
    }
}

// ============ tauri commands ============
// called from the frontend via invoke("start", ...).
#[tauri::command]
fn start(cps: f64, delay_ms: u64, hotkey: String) {
    let cps = cps.min(35.0); // cap at 35
    CPS_BITS.store(cps.to_bits(), Ordering::Relaxed);
    DELAY_MS.store(delay_ms, Ordering::Relaxed);
    HOTKEY_KEYS.store(parse_hotkey(&hotkey), Ordering::Relaxed);
    HOLD_START_MS.store(0, Ordering::Relaxed);
    ACTIVE.store(false, Ordering::Relaxed);
    ARMED.store(true, Ordering::Relaxed);
}

#[tauri::command]
fn stop() {
    ARMED.store(false, Ordering::Relaxed);
    ACTIVE.store(false, Ordering::Relaxed);
    HOLD_START_MS.store(0, Ordering::Relaxed);
    HOTKEY_KEYS.store(0, Ordering::Relaxed);
}

// ============ app setup ============
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .invoke_handler(tauri::generate_handler![start, stop])
        .setup(|app| {
            use tauri::Manager;
            // window icon: config has no icon field; include_image! embeds the png so it works in dev + build
            for window in app.webview_windows().values() {
                let _ = window.set_icon(tauri::include_image!("icons/128x128.png"));
            }
            unsafe { SetWindowsHookExW(WH_MOUSE_LL, Some(hook), None, 0)?; }
            std::thread::spawn(worker);
            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}

// ============ tests ============
#[cfg(test)]
mod tests {
    use super::parse_hotkey;

    #[test]
    fn parses_single_and_combo_hotkeys() {
        assert_eq!(parse_hotkey(""), 0);
        assert_eq!(parse_hotkey("g"), 0x47);
        assert_eq!(parse_hotkey("G"), 0x47);
        assert_eq!(parse_hotkey("5"), 0x35);
        assert_eq!(parse_hotkey("f5"), 0x74);
        assert_eq!(parse_hotkey("shift"), 0x10);
        assert_eq!(parse_hotkey("shift+ctrl"), 0x10 | (0x11 << 8));
        assert_eq!(parse_hotkey(" ctrl + shift "), 0x11 | (0x10 << 8));
        assert_eq!(parse_hotkey("shift+bogus"), 0);
        assert_eq!(parse_hotkey("shift+"), 0);
        // plain-key combos (letters, numbers, mixed)
        assert_eq!(parse_hotkey("a+b"), 0x41 | (0x42 << 8));
        assert_eq!(parse_hotkey("1+2"), 0x31 | (0x32 << 8));
        assert_eq!(parse_hotkey("a+1"), 0x41 | (0x31 << 8));
    }
}