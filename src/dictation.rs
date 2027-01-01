use crate::{
    audio::{PAUSE, RUN, STOP},
    jobs::{Control, Job},
};
use std::{
    mem::size_of,
    sync::{atomic::Ordering::SeqCst, mpsc, Mutex},
    thread,
    time::{Duration, Instant},
};
use tauri::{AppHandle, Emitter, Manager, State};
use tauri_plugin_global_shortcut::ShortcutState;
use windows::Win32::{
    System::Com::{
        CoCreateInstance, CoInitializeEx, CoUninitialize, CLSCTX_INPROC_SERVER,
        COINIT_MULTITHREADED,
    },
    UI::Accessibility::{CUIAutomation, IUIAutomation},
};
use windows_sys::Win32::{
    Foundation::{HWND, RECT},
    Graphics::Gdi::{GetMonitorInfoW, MonitorFromWindow, MONITORINFO, MONITOR_DEFAULTTONEAREST},
    UI::{HiDpi::GetDpiForWindow, Input::KeyboardAndMouse::*, WindowsAndMessaging::*},
};

const MOVED: &str = "Фокус изменился. Текст остался в Sona.";
const BLOCKED: &str = "Ввод недоступен. Скопируйте текст из Sona.";
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct Target {
    top: isize,
    focus: isize,
    thread: u32,
    pid: u32,
}
impl Target {
    fn current() -> Option<Self> {
        // Snapshot only window identity. Do not query text, selection or other apps' contents.
        unsafe {
            let hwnd = GetForegroundWindow();
            if hwnd.is_null() {
                return None;
            }
            let mut pid = 0;
            let thread = GetWindowThreadProcessId(hwnd, &mut pid);
            let mut info = GUITHREADINFO {
                cbSize: size_of::<GUITHREADINFO>() as u32,
                ..Default::default()
            };
            if thread == 0
                || GetGUIThreadInfo(thread, &mut info) == 0
                || info.hwndFocus.is_null()
                || !info.hwndMenuOwner.is_null()
                || info.hwndActive != hwnd
            {
                return None;
            }
            Some(Self {
                top: hwnd as isize,
                focus: info.hwndFocus as isize,
                thread,
                pid,
            })
        }
    }
    fn matches(self) -> bool {
        Self::current() == Some(self)
    }
}
fn packets(text: &str) -> Vec<INPUT> {
    // Only Unicode characters. Never synthesize a shortcut, Tab or Enter.
    let mut keys = Vec::with_capacity(text.len() * 2);
    for unit in text.trim().encode_utf16() {
        let unit = if unit < 32 || matches!(unit, 127 | 0x2028 | 0x2029) {
            32
        } else {
            unit
        };
        for flags in [KEYEVENTF_UNICODE, KEYEVENTF_UNICODE | KEYEVENTF_KEYUP] {
            keys.push(INPUT {
                r#type: INPUT_KEYBOARD,
                Anonymous: INPUT_0 {
                    ki: KEYBDINPUT {
                        wVk: 0,
                        wScan: unit,
                        dwFlags: flags,
                        time: 0,
                        dwExtraInfo: 0,
                    },
                },
            });
        }
    }
    keys
}
fn insert(target: Target, text: &str, check: Option<&Guard>) -> Result<(), &'static str> {
    let keys = packets(text);
    if keys.is_empty() {
        return Ok(());
    }
    let start = Instant::now();
    loop {
        if !target.matches() {
            return Err(MOVED);
        }
        // A release from the global-shortcut plugin refers to the main key. Give
        // the user time to let go of Ctrl/Alt instead of forcing key-up events.
        let modified = [VK_CONTROL, VK_MENU, VK_SHIFT, VK_LWIN, VK_RWIN]
            .into_iter()
            .any(|k| unsafe { GetAsyncKeyState(k as i32) } < 0);
        if !modified {
            break;
        }
        if start.elapsed() > Duration::from_millis(1300) {
            return Err("Клавиши всё ещё зажаты. Текст остался в Sona.");
        }
        thread::sleep(Duration::from_millis(12));
    }
    // The active field can change within one browser while waiting for Ctrl/Alt.
    if let Some(check) = check {
        check.check()?;
    }
    if !target.matches() {
        return Err(MOVED);
    }
    // One contiguous batch. No application activation, clipboard write or retry.
    let n = unsafe { SendInput(keys.len() as u32, keys.as_ptr(), size_of::<INPUT>() as i32) };
    if n as usize == keys.len() {
        Ok(())
    } else {
        Err(BLOCKED)
    }
}

// Multiple controls in one browser can share a single HWND. Check the focused
// accessibility element too when available. Keep all COM objects on their MTA.
struct Guard {
    finish: mpsc::Sender<()>,
    answer: mpsc::Receiver<Result<(), &'static str>>,
}
impl Guard {
    fn begin(target: Target) -> Self {
        let (finish, rx) = mpsc::channel();
        let (tx, answer) = mpsc::channel();
        thread::spawn(move || unsafe {
            let init = CoInitializeEx(None, COINIT_MULTITHREADED).is_ok();
            if !init {
                let _ = tx.send(Ok(()));
                return;
            }
            let result = (|| {
                let Ok(uia): Result<IUIAutomation, _> =
                    CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER)
                else {
                    return Ok(());
                };
                if !target.matches() {
                    return Err(MOVED);
                }
                let Ok(first) = uia.GetFocusedElement() else {
                    return Ok(());
                };
                if first.CurrentIsPassword().is_ok_and(|v| v.as_bool()) {
                    return Err(BLOCKED);
                }
                if rx.recv().is_err() {
                    return Err(MOVED);
                }
                if !target.matches() {
                    return Err(MOVED);
                }
                let last = uia.GetFocusedElement().map_err(|_| MOVED)?;
                if last.CurrentIsPassword().is_ok_and(|v| v.as_bool()) {
                    return Err(BLOCKED);
                }
                if !uia
                    .CompareElements(&first, &last)
                    .is_ok_and(|v| v.as_bool())
                {
                    return Err(MOVED);
                }
                Ok(())
            })();
            let _ = tx.send(result);
            CoUninitialize();
        });
        Self { finish, answer }
    }
    fn check(&self) -> Result<(), &'static str> {
        let _ = self.finish.send(());
        self.answer
            .recv_timeout(Duration::from_millis(550))
            .unwrap_or(Err(BLOCKED))
    }
}
pub struct Delivery {
    pub id: u32,
    target: Option<Target>,
    check: Option<Guard>,
}
impl Delivery {
    pub fn external(&self) -> bool {
        self.target.is_some()
    }
    pub fn send(&self, text: &str) -> Result<(), &'static str> {
        if let Some(target) = self.target {
            insert(target, text, self.check.as_ref())?
        }
        Ok(())
    }
}

// Reuse the only WebView for a temporary bottom HUD. All Win32 window calls
// are made by the Tauri window thread. Never call set_focus on this path.
struct Panel {
    window: isize,
    style: isize,
    rect: RECT,
    visible: bool,
}
impl Panel {
    fn open(w: HWND, target: Target) -> Option<Self> {
        unsafe {
            let mut rect = RECT::default();
            let mon = MonitorFromWindow(target.top as HWND, MONITOR_DEFAULTTONEAREST);
            let mut info = MONITORINFO {
                cbSize: size_of::<MONITORINFO>() as u32,
                ..Default::default()
            };
            if GetWindowRect(w, &mut rect) == 0 || GetMonitorInfoW(mon, &mut info) == 0 {
                return None;
            }
            let style = GetWindowLongPtrW(w, GWL_EXSTYLE);
            let visible = IsWindowVisible(w) != 0;
            let scale = GetDpiForWindow(target.top as HWND).max(96) as f64 / 96.;
            let (width, height) = ((352. * scale).round() as i32, (88. * scale).round() as i32);
            let a = info.rcWork;
            let x = (a.left + a.right - width) / 2;
            let y = a.bottom - height - (30. * scale) as i32;
            SetWindowLongPtrW(
                w,
                GWL_EXSTYLE,
                style | (WS_EX_NOACTIVATE | WS_EX_TRANSPARENT) as isize,
            );
            if SetWindowPos(
                w,
                HWND_TOPMOST,
                x,
                y,
                width,
                height,
                SWP_NOACTIVATE | SWP_SHOWWINDOW | SWP_NOOWNERZORDER,
            ) == 0
            {
                SetWindowLongPtrW(w, GWL_EXSTYLE, style);
                return None;
            }
            Some(Self {
                window: w as isize,
                style,
                rect,
                visible,
            })
        }
    }
    fn restore(self) {
        let w = self.window as HWND;
        let r = self.rect;
        let z = if self.style & WS_EX_TOPMOST as isize != 0 {
            HWND_TOPMOST
        } else {
            HWND_NOTOPMOST
        };
        unsafe {
            let flags =
                SWP_NOACTIVATE | SWP_NOOWNERZORDER | if self.visible { 0 } else { SWP_HIDEWINDOW };
            SetWindowPos(
                w,
                z,
                r.left,
                r.top,
                r.right - r.left,
                r.bottom - r.top,
                flags,
            );
            SetWindowLongPtrW(w, GWL_EXSTYLE, self.style);
        }
    }
}
#[derive(Default)]
struct StateData {
    sequence: u32,
    down: Option<(u32, Option<Target>)>,
    active: Option<u32>,
    panel: Option<Panel>,
}
#[derive(Default)]
pub struct Holds(Mutex<StateData>);
pub fn hotkey(app: &AppHandle, phase: ShortcutState) {
    let state = app.state::<Holds>();
    let ctrl = app.state::<Control>();
    let mut data = state.0.lock().unwrap();
    if phase == ShortcutState::Pressed {
        if data.down.is_some() || data.active.is_some() {
            return;
        }
        let Some(target) = Target::current() else {
            return;
        };
        let external = target.pid != std::process::id();
        data.sequence = data.sequence.wrapping_add(1).max(1);
        let id = data.sequence;
        data.down = Some((id, external.then_some(target)));
        drop(data);
        let _ = app.emit("hold-down", (id, external));
    } else if let Some((id, _)) = data.down.take() {
        if data.active == Some(id) {
            let _ = ctrl
                .status
                .fetch_update(SeqCst, SeqCst, |s| matches!(s, RUN | PAUSE).then_some(STOP));
        }
        drop(data);
        let _ = app.emit("hold-up", id);
    }
}
#[tauri::command]
pub fn start_hold(
    window: tauri::WebviewWindow,
    state: State<Holds>,
    control: State<Control>,
    id: u32,
    mut job: Job,
) -> Result<bool, String> {
    let mut data = state.0.lock().unwrap();
    let Some((pressed, target)) = data.down else {
        return Ok(false);
    };
    if id != pressed || data.active.is_some() || job.file.is_some() {
        return Ok(false);
    }
    if target.is_some_and(|t| !t.matches()) {
        return Ok(false);
    }
    // The target cannot be supplied by the WebView. Optional source reads
    // independently revalidate the destination at capture time.
    job.source_target = target.map(|t| (t.top, t.focus, t.pid));
    if job.profile.enabled && job.profile.window_title {
        if let Some(t) = target {
            let mut title = [0u16; 256];
            let n =
                unsafe { GetWindowTextW(t.top as HWND, title.as_mut_ptr(), title.len() as i32) };
            if n > 0 {
                job.profile.heading = crate::sources::names_from_title(&String::from_utf16_lossy(
                    &title[..n as usize],
                ))
                .join(" ");
            }
        }
    }
    let w = window.hwnd().map_err(|_| "Окно Sona недоступно")?.0;
    job.hold = Some(Delivery {
        id,
        target,
        check: target.map(Guard::begin),
    });
    control.start(job)?;
    data.active = Some(id);
    data.panel = target.and_then(|t| Panel::open(w, t));
    Ok(true)
}
pub fn end(app: &AppHandle, id: u32) {
    let a = app.clone();
    let _ = app.run_on_main_thread(move || {
        let state = a.state::<Holds>();
        let mut data = state.0.lock().unwrap();
        if data.active == Some(id) {
            data.active = None;
            if let Some(panel) = data.panel.take() {
                panel.restore()
            }
        }
    });
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    #[ignore = "requires an interactive desktop for an isolated edit control"]
    fn focused_input() {
        use std::{ptr::null_mut, thread::sleep};
        use windows_sys::w;
        // Never send input unless our own test editor has the foreground.
        struct Windows(HWND, HWND);
        impl Drop for Windows {
            fn drop(&mut self) {
                unsafe {
                    DestroyWindow(self.1);
                    DestroyWindow(self.0);
                }
            }
        }
        fn pump(ms: u64) {
            let start = Instant::now();
            unsafe {
                let mut m = MSG::default();
                while start.elapsed() < Duration::from_millis(ms) {
                    while PeekMessageW(&mut m as *mut _, null_mut(), 0, 0, PM_REMOVE) != 0 {
                        TranslateMessage(&m);
                        DispatchMessageW(&m);
                    }
                    sleep(Duration::from_millis(3));
                }
            }
        }
        unsafe {
            let frame = CreateWindowExW(
                0,
                w!("STATIC"),
                w!("Sona • Тест ввода"),
                WS_VISIBLE | WS_OVERLAPPEDWINDOW,
                CW_USEDEFAULT,
                CW_USEDEFAULT,
                430,
                155,
                null_mut(),
                null_mut(),
                null_mut(),
                null_mut(),
            );
            let overlay = CreateWindowExW(
                WS_EX_TOOLWINDOW,
                w!("STATIC"),
                w!("Sona • Тест панели"),
                WS_POPUP,
                0,
                0,
                408,
                236,
                null_mut(),
                null_mut(),
                null_mut(),
                null_mut(),
            );
            let _windows = Windows(frame, overlay);
            assert!(!frame.is_null() && !overlay.is_null());
            let make_edit = |y| {
                CreateWindowExW(
                    0,
                    w!("EDIT"),
                    w!("До  после"),
                    WS_CHILD | WS_VISIBLE | WS_BORDER | ES_AUTOHSCROLL as u32,
                    10,
                    y,
                    380,
                    30,
                    frame,
                    null_mut(),
                    null_mut(),
                    null_mut(),
                )
            };
            let edit = make_edit(12);
            let other = make_edit(52);
            assert!(!edit.is_null() && !other.is_null());
            SetForegroundWindow(frame);
            // Windows can refuse foreground activation for a test process started
            // by a background terminal. Allow activation of this fixture by hand.
            let deadline = Instant::now() + Duration::from_secs(40);
            while GetForegroundWindow() != frame && Instant::now() < deadline {
                pump(50);
            }
            pump(550); // finish activation and the pending WM_SETFOCUS on the frame
            assert_eq!(
                GetForegroundWindow(),
                frame,
                "activate the test window before running the input test"
            );
            SetFocus(edit);
            SendMessageW(edit, 0xb1, 3, 3);
            pump(90);
            let target = Target::current().expect("test window is not active");
            assert_eq!(target.top, frame as isize);
            assert_eq!(target.focus, edit as isize);
            assert_eq!(target.pid, std::process::id());
            let task = Delivery {
                id: 1,
                target: Some(target),
                check: Some(Guard::begin(target)),
            };
            let hud = Panel::open(overlay, target).unwrap();
            pump(150);
            assert!(target.matches());
            assert_ne!(IsWindowVisible(overlay), 0);
            let worker = thread::spawn(move || task.send("ChatGPT и Rust"));
            let until = Instant::now() + Duration::from_secs(3);
            while !worker.is_finished() && Instant::now() < until {
                pump(10)
            }
            worker.join().unwrap().unwrap();
            pump(100);
            hud.restore();
            assert!(target.matches());
            assert_eq!(IsWindowVisible(overlay), 0);
            let content = |w| {
                let mut buf = [0u16; 80];
                let n = GetWindowTextW(w, buf.as_mut_ptr(), buf.len() as i32);
                String::from_utf16(&buf[..n as usize]).unwrap()
            };
            assert_eq!(content(edit), "До ChatGPT и Rust после");
            SetFocus(other);
            assert_eq!(insert(target, "нельзя", None), Err(MOVED));
            pump(60);
            assert_eq!(content(other), "До  после");
        }
    }
    #[test]
    fn unicode_not_commands() {
        let v = packets("Привет\nChatGPT\t🙌");
        let mut txt = Vec::new();
        for pair in v.chunks_exact(2) {
            unsafe {
                let a = pair[0].Anonymous.ki;
                let b = pair[1].Anonymous.ki;
                assert_eq!(a.wVk, 0);
                assert_eq!(a.wScan, b.wScan);
                assert_eq!(a.dwFlags, KEYEVENTF_UNICODE);
                assert_eq!(b.dwFlags, KEYEVENTF_UNICODE | KEYEVENTF_KEYUP);
                txt.push(a.wScan);
            }
        }
        assert_eq!(String::from_utf16(&txt).unwrap(), "Привет ChatGPT 🙌");
    }
}
pub fn released(app: &AppHandle, id: u32) -> bool {
    let state = app.state::<Holds>();
    let data = state.0.lock().unwrap();
    data.active == Some(id) && data.down.is_none()
}
