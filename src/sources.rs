//! Short-lived, explicitly enabled hints. Raw titles, field text and paths
//! never enter the profile, an event payload or a cache.
use serde::Deserialize;
use std::{
    collections::VecDeque,
    fs, mem,
    os::windows::fs::MetadataExt,
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc, Arc,
    },
    time::{Duration, Instant},
};
use windows::Win32::{
    Foundation::HWND as Handle,
    System::{
        Com::{
            CoCreateInstance, CoInitializeEx, CoUninitialize, CLSCTX_INPROC_SERVER,
            COINIT_MULTITHREADED,
        },
        Variant::VT_BOOL,
    },
    UI::Accessibility::*,
};
use windows_sys::Win32::{
    Foundation::{CloseHandle, HWND},
    Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_CLOAKED},
    Storage::FileSystem::{GetDriveTypeW, FILE_ATTRIBUTE_REPARSE_POINT},
    System::Threading::{
        OpenProcess, QueryFullProcessImageNameW, PROCESS_QUERY_LIMITED_INFORMATION,
    },
    UI::WindowsAndMessaging::*,
};

#[derive(Default, Deserialize, Clone, Copy)]
#[serde(default, rename_all = "camelCase")]
pub struct Options {
    pub apps: bool,
    pub windows: bool,
    pub tabs: bool,
    pub caret: bool,
}

type Target = (isize, isize, u32);
type Reply = (usize, Vec<String>);
const LIMIT: usize = 64;
const CARET: usize = 0;
const CAPTION: usize = 1;
const TAB: usize = 2;
const APP: usize = 3;
// A stalled third-party accessibility provider can occupy at most one
// worker per source. It can never delay microphone startup or insertion.
static BUSY: [AtomicBool; 3] = [const { AtomicBool::new(false) }; 3];
struct Slot(&'static AtomicBool);
impl Drop for Slot {
    fn drop(&mut self) {
        self.0.store(false, Ordering::Release);
    }
}
#[derive(Clone)]
struct Budget {
    until: Instant,
    cancelled: Arc<AtomicBool>,
}
impl Budget {
    fn open(&self) -> bool {
        !self.cancelled.load(Ordering::Acquire) && Instant::now() < self.until
    }
    fn run(&self, index: usize, work: impl FnOnce(Self) + Send + 'static) {
        if BUSY[index].swap(true, Ordering::AcqRel) {
            return;
        }
        let slot = Slot(&BUSY[index]);
        let budget = self.clone();
        let _ = std::thread::Builder::new().spawn(move || {
            let _slot = slot;
            if budget.open() {
                work(budget);
            }
        });
    }
}
pub struct Pending(Option<(Budget, mpsc::Receiver<Reply>)>);
impl Drop for Pending {
    fn drop(&mut self) {
        if let Some((budget, _)) = &self.0 {
            budget.cancelled.store(true, Ordering::Release);
        }
    }
}
impl Pending {
    pub fn finish(self) -> Vec<String> {
        let Some((budget, rx)) = &self.0 else {
            return Vec::new();
        };
        let stop = budget.until.min(Instant::now() + Duration::from_millis(24));
        let mut batches: [Vec<String>; 4] = Default::default();
        // Drain already-completed replies even when model load took longer.
        while let Ok((i, words)) = rx.recv_timeout(stop.saturating_duration_since(Instant::now())) {
            for name in words {
                if batches[i].len() < LIMIT && !batches[i].contains(&name) {
                    batches[i].push(name);
                }
            }
        }
        let mut result = Vec::new();
        for batch in batches {
            for name in batch {
                if !result
                    .iter()
                    .any(|a: &String| a.eq_ignore_ascii_case(&name))
                {
                    result.push(name);
                    if result.len() == LIMIT {
                        return result;
                    }
                }
            }
        }
        result
    }
}

pub fn begin(enabled: bool, opts: Options, target: Option<Target>) -> Pending {
    let field = target.filter(|&(_, _, pid)| opts.caret && pid != std::process::id());
    if !enabled || !(opts.apps || opts.windows || opts.tabs || field.is_some()) {
        return Pending(None);
    }
    let budget = Budget {
        until: Instant::now() + Duration::from_millis(140),
        cancelled: Arc::new(AtomicBool::new(false)),
    };
    let (tx, rx) = mpsc::channel::<Reply>();
    if let Some(target) = field {
        let tx = tx.clone();
        budget.run(0, move |b| {
            if focused(target) {
                automation(|api| {
                    if let Some(words) = caret_names(api, target, &b) {
                        let _ = tx.send((CARET, words));
                    }
                });
            }
        });
    }
    if opts.tabs || opts.windows {
        let tx = tx.clone();
        budget.run(1, move |b| windows(opts, &b, &tx));
    }
    if opts.apps {
        budget.run(2, move |b| shortcuts(&b, &tx));
    }
    Pending(Some((budget, rx)))
}

fn sensitive(s: &str) -> bool {
    let lower = s.to_lowercase();
    [
        "парол",
        "секрет",
        "код подтвержд",
        "пин-код",
        "ключ доступа",
        "токен",
        "password",
        "passcode",
        "one-time",
        "verification code",
        "secret",
        "private key",
        "token",
        "api key",
        "apikey",
        "api_key",
        "recovery",
        "credential",
        "bearer ",
        "otp",
        "cvv",
    ]
    .iter()
    .any(|part| lower.contains(part))
}

// Keep only short, distinctive names, never split a URL, e-mail, path, ID
// or assignment into reusable pieces. Drop suspicious snippets as a whole.
pub fn names_from_title(text: &str) -> Vec<String> {
    if text.len() > 1024 || sensitive(text) {
        return Vec::new();
    }
    text.split_whitespace()
        .filter_map(|s| {
            let stem = s.trim_matches(|c: char| ".,:;()[]{}«»“”\"'!?•—–".contains(c));
            let len = stem.chars().count();
            if !(3..=22).contains(&len)
                || !stem.chars().all(|c| c.is_alphanumeric())
                || stem.chars().filter(char::is_ascii_digit).count() > 3
                || !stem.chars().any(|c| c.is_alphabetic())
            {
                return None;
            }
            let capitals = stem.chars().filter(|c| c.is_uppercase()).count();
            let digits = stem.chars().any(|c| c.is_ascii_digit());
            if capitals == 0
                || (capitals > 5 && len > 10)
                || digits && len > 12
                || !stem.is_ascii() && capitals == 1 && !digits
                || matches!(
                    stem.to_ascii_lowercase().as_str(),
                    "new"
                        | "tab"
                        | "home"
                        | "page"
                        | "untitled"
                        | "window"
                        | "windows"
                        | "settings"
                        | "search"
                        | "the"
                        | "and"
                        | "for"
                        | "you"
                        | "app"
                        | "help"
                        | "open"
                        | "install"
                        | "uninstall"
                        | "update"
                        | "setup"
                        | "tools"
                        | "documentation"
                )
            {
                return None;
            }
            Some(stem.to_owned())
        })
        .take(8)
        .collect()
}

// Inspect shortcut filenames only. Never resolve a .lnk or follow a junction,
// network share or redirected/non-local profile.
fn local_dir(root: &Path) -> bool {
    let Some(s) = root.to_str() else { return false };
    let bytes = s.as_bytes();
    if bytes.len() < 3 || !bytes[0].is_ascii_alphabetic() || &bytes[1..3] != b":\\" {
        return false;
    }
    let drive = [bytes[0] as u16, 58, 92, 0];
    if unsafe { GetDriveTypeW(drive.as_ptr()) } != 3 {
        // DRIVE_FIXED
        return false;
    }
    let parts: Vec<_> = root.ancestors().collect();
    parts.iter().rev().all(|p| {
        fs::symlink_metadata(p)
            .is_ok_and(|m| m.is_dir() && m.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT == 0)
    })
}
fn shortcuts(budget: &Budget, tx: &mpsc::Sender<Reply>) {
    let mut pending = VecDeque::new();
    for key in ["APPDATA", "ProgramData"] {
        if let Some(dir) = std::env::var_os(key) {
            let programs = PathBuf::from(dir).join(r"Microsoft\Windows\Start Menu\Programs");
            if budget.open() && local_dir(&programs) {
                pending.push_back((programs, 0));
            }
        }
    }
    let mut remaining = 384;
    let mut words = Vec::new();
    while let Some((dir, depth)) = pending.pop_front() {
        if !budget.open() || remaining == 0 {
            break;
        }
        let Ok(items) = fs::read_dir(dir) else {
            continue;
        };
        for item in items.flatten() {
            if !budget.open() || remaining == 0 {
                break;
            }
            remaining -= 1;
            let Ok(info) = item.metadata() else { continue };
            if info.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
                continue;
            }
            let path = item.path();
            if info.is_dir() && depth < 2 {
                pending.push_back((path, depth + 1));
            } else if info.is_file()
                && path
                    .extension()
                    .is_some_and(|s| s.eq_ignore_ascii_case("lnk"))
            {
                if let Some(stem) = path.file_stem().and_then(|v| v.to_str()) {
                    words.extend(names_from_title(stem));
                }
            }
            if words.len() >= 12 && tx.send((APP, mem::take(&mut words))).is_err() {
                return;
            }
        }
    }
    let _ = tx.send((APP, words));
}

fn browser(pid: u32) -> bool {
    unsafe {
        let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if handle.is_null() {
            return false;
        }
        let mut path = [0u16; 512];
        let mut n = path.len() as u32;
        let success = QueryFullProcessImageNameW(handle, 0, path.as_mut_ptr(), &mut n);
        CloseHandle(handle);
        if success == 0 {
            return false;
        }
        let exe = String::from_utf16_lossy(&path[..n as usize]);
        matches!(
            exe.rsplit('\\')
                .next()
                .unwrap_or("")
                .to_ascii_lowercase()
                .as_str(),
            "chrome.exe"
                | "chromium.exe"
                | "msedge.exe"
                | "firefox.exe"
                | "brave.exe"
                | "vivaldi.exe"
                | "opera.exe"
                | "librewolf.exe"
                | "waterfox.exe"
        )
    }
}

fn windows(opts: Options, budget: &Budget, tx: &mpsc::Sender<Reply>) {
    unsafe extern "system" fn collect(hwnd: HWND, data: isize) -> i32 {
        // EnumWindows calls back synchronously, with this local vec alive.
        let windows = &mut *(data as *mut Vec<HWND>);
        let mut cloaked = 0u32;
        if IsWindowVisible(hwnd) != 0
            && GetWindow(hwnd, GW_OWNER).is_null()
            && GetWindowLongW(hwnd, GWL_EXSTYLE) as u32 & WS_EX_TOOLWINDOW == 0
            && DwmGetWindowAttribute(
                hwnd,
                DWMWA_CLOAKED as u32,
                (&mut cloaked as *mut u32).cast(),
                4,
            ) >= 0
            && cloaked == 0
        {
            windows.push(hwnd);
        }
        i32::from(windows.len() < 40)
    }
    let mut windows = Vec::<HWND>::with_capacity(40);
    unsafe {
        EnumWindows(Some(collect), (&mut windows as *mut Vec<HWND>) as isize);
    }
    let mut browsers = Vec::new();
    for hwnd in windows {
        if !budget.open() {
            break;
        }
        let mut pid = 0;
        if unsafe { GetWindowThreadProcessId(hwnd, &mut pid) } == 0 || pid == std::process::id() {
            continue;
        }
        if opts.windows {
            let mut title = [0u16; 256];
            let n = unsafe { GetWindowTextW(hwnd, title.as_mut_ptr(), title.len() as i32) };
            if n > 0 && n < 255 {
                let words = names_from_title(&String::from_utf16_lossy(&title[..n as usize]));
                if !words.is_empty() && tx.send((CAPTION, words)).is_err() {
                    return;
                }
            }
        }
        if opts.tabs && browsers.len() < 3 && browser(pid) {
            browsers.push((hwnd, pid));
        }
    }
    if !browsers.is_empty() && budget.open() {
        automation(|api| {
            for (window, pid) in browsers {
                if !budget.open() {
                    break;
                }
                tabs(api, window, pid, budget, tx);
            }
        });
    }
}

fn automation(f: impl FnOnce(&IUIAutomation)) {
    unsafe {
        if CoInitializeEx(None, COINIT_MULTITHREADED).is_err() {
            return;
        }
        if let Ok(api) =
            CoCreateInstance::<_, IUIAutomation2>(&CUIAutomation8, None, CLSCTX_INPROC_SERVER)
        {
            let _ = api.SetConnectionTimeout(60);
            let _ = api.SetTransactionTimeout(60);
            f(&api);
        }
        CoUninitialize();
    }
}

// Walk the browser chrome only, pruning web documents and text controls.
// CurrentName is queried exclusively for TabItem controls in a tab strip.
fn tabs(api: &IUIAutomation, window: HWND, pid: u32, budget: &Budget, tx: &mpsc::Sender<Reply>) {
    unsafe {
        let Ok(root) = api.ElementFromHandle(Handle(window)) else {
            return;
        };
        if root.CurrentProcessId().ok() != Some(pid as i32) {
            return;
        }
        let Ok(walker) = api.ControlViewWalker() else {
            return;
        };
        let mut queue = VecDeque::from([(root, 0, false)]);
        let mut left = 96;
        while let Some((parent, depth, strip)) = queue.pop_front() {
            if left == 0 || !budget.open() {
                break;
            }
            let mut child = walker.GetFirstChildElement(&parent);
            while let Ok(el) = child {
                if left == 0 || !budget.open() {
                    return;
                }
                left -= 1;
                let Ok(kind) = el.CurrentControlType() else {
                    break;
                };
                if strip
                    && kind == UIA_TabItemControlTypeId
                    && el.CurrentProcessId().ok() == Some(pid as i32)
                    && budget.open()
                {
                    if let Ok(name) = el.CurrentName() {
                        if name.len() <= 256 {
                            let words = names_from_title(&name.to_string());
                            if !words.is_empty() && tx.send((TAB, words)).is_err() {
                                return;
                            }
                        }
                    }
                } else if depth < 7
                    && [
                        UIA_TabControlTypeId,
                        UIA_PaneControlTypeId,
                        UIA_GroupControlTypeId,
                        UIA_WindowControlTypeId,
                        UIA_ToolBarControlTypeId,
                        UIA_CustomControlTypeId,
                    ]
                    .contains(&kind)
                {
                    let in_strip = strip || kind == UIA_TabControlTypeId;
                    if in_strip {
                        queue.push_front((el.clone(), depth + 1, true));
                    } else {
                        queue.push_back((el.clone(), depth + 1, false));
                    }
                }
                if !budget.open() {
                    break;
                }
                child = walker.GetNextSiblingElement(&el);
            }
        }
    }
}

fn focused((top, field, pid): Target) -> bool {
    unsafe {
        let active = GetForegroundWindow();
        let mut owner = 0;
        let thread = GetWindowThreadProcessId(active, &mut owner);
        let mut info = GUITHREADINFO {
            cbSize: mem::size_of::<GUITHREADINFO>() as u32,
            ..Default::default()
        };
        active as isize == top
            && pid == owner
            && thread != 0
            && GetGUIThreadInfo(thread, &mut info) != 0
            && info.hwndActive == active
            && info.hwndFocus as isize == field
            && !info.hwndFocus.is_null()
            && info.hwndMenuOwner.is_null()
    }
}
fn plain_edit(el: &IUIAutomationElement, pid: u32) -> Option<()> {
    unsafe {
        // Fail closed on missing IsPassword. UIA's default false is unsafe.
        let password = el
            .GetCurrentPropertyValueEx(UIA_IsPasswordPropertyId, true)
            .ok()?;
        if password.vt() != VT_BOOL
            || bool::try_from(&password).ok()?
            || el.CurrentControlType().ok()? != UIA_EditControlTypeId
            || el.CurrentProcessId().ok()? != pid as i32
            || !el.CurrentHasKeyboardFocus().ok()?.as_bool()
            || !el.CurrentIsEnabled().ok()?.as_bool()
            || sensitive(&el.CurrentAutomationId().ok()?.to_string())
        {
            return None;
        }
        Some(())
    }
}
fn caret_names(api: &IUIAutomation, target: Target, budget: &Budget) -> Option<Vec<String>> {
    unsafe {
        if !budget.open() || !focused(target) {
            return None;
        }
        let field = api.GetFocusedElement().ok()?;
        plain_edit(&field, target.2)?;
        let pattern: IUIAutomationTextPattern =
            field.GetCurrentPatternAs(UIA_TextPatternId).ok()?;
        let selected = pattern.GetSelection().ok()?;
        if selected.Length().ok()? != 1 {
            return None;
        }
        let range = selected.GetElement(0).ok()?;
        if range
            .CompareEndpoints(
                TextPatternRangeEndpoint_Start,
                &range,
                TextPatternRangeEndpoint_End,
            )
            .ok()?
            != 0
        {
            return None; // Never read a selection.
        }
        range
            .MoveEndpointByUnit(TextPatternRangeEndpoint_Start, TextUnit_Character, -64)
            .ok()?;
        range
            .MoveEndpointByUnit(TextPatternRangeEndpoint_End, TextUnit_Character, 32)
            .ok()?;
        if !budget.open()
            || !focused(target)
            || !api
                .CompareElements(&field, &api.GetFocusedElement().ok()?)
                .ok()?
                .as_bool()
        {
            return None;
        }
        plain_edit(&field, target.2)?;
        if !budget.open() || !focused(target) {
            return None;
        }
        let snippet = range.GetText(96).ok()?;
        if snippet.len() > 96 || !budget.open() || !focused(target) {
            return None;
        }
        Some(names_from_title(&snippet.to_string()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn no_collection_by_default_or_without_external_focus() {
        let all = Options {
            apps: true,
            windows: true,
            tabs: true,
            caret: true,
        };
        assert!(begin(false, all, Some((1, 1, 1))).0.is_none());
        let no = serde_json::from_str::<Options>("{}").unwrap();
        assert!(begin(true, no, Some((1, 1, 1))).0.is_none());
        let caret = Options { caret: true, ..no };
        assert!(begin(true, caret, None).0.is_none());
        assert!(begin(true, caret, Some((1, 1, std::process::id())))
            .0
            .is_none());
    }
    #[test]
    fn keep_names_without_paths_or_sensitive_data() {
        assert_eq!(
            names_from_title("MiraJet • Project7 — Нужный текст"),
            ["MiraJet", "Project7"]
        );
        for phrase in [
            "AsterID@example.invalid",
            "https://example.invalid/SomeName",
            r"C:\Test\File",
            "ID246890",
            "password: SomeName",
            "пароль MiraJet",
            "Secret=BlueBall",
            "Token123",
            "key=StarPilot",
        ] {
            assert!(names_from_title(phrase).is_empty());
        }
    }
    #[test]
    fn replies_are_bounded_and_ordered_even_after_timeout() {
        let (tx, rx) = mpsc::channel();
        tx.send((APP, vec!["Mirajet".into(), "Lima".into()]))
            .unwrap();
        tx.send((CARET, vec!["MiraJet".into()])).unwrap();
        let cancelled = Arc::new(AtomicBool::new(false));
        let b = Budget {
            until: Instant::now(),
            cancelled: cancelled.clone(),
        };
        assert_eq!(Pending(Some((b, rx))).finish(), ["MiraJet", "Lima"]);
        assert!(cancelled.load(Ordering::Relaxed));
    }
}
