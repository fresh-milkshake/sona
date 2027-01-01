use crate::jobs::Control;
use reqwest::{
    blocking::{Client, Response},
    redirect::Policy,
    StatusCode,
};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::{Read, Write},
    os::windows::process::CommandExt,
    path::PathBuf,
    process::{Command, Stdio},
    sync::{
        atomic::{AtomicU8, Ordering::SeqCst},
        Arc, LazyLock,
    },
    time::{Duration, Instant},
};
use tauri::{AppHandle, Emitter, Manager, State};

#[derive(Deserialize)]
struct Asset {
    name: String,
    size: u64,
    sha256: String,
    id: u64,
}
#[derive(Deserialize)]
struct Catalog {
    repo: String,
    tag: String,
    tiny: Vec<Asset>,
    giga: Vec<Asset>,
}
static CATALOG: LazyLock<Catalog> =
    LazyLock::new(|| serde_json::from_str(include_str!("models.json")).unwrap());

const INSTALLING: u8 = 5;
const CANCELLED: u8 = 6;
const DISK: &str = "Не удалось записать модель. Проверьте свободное место и доступ к папке.";
const NETWORK: &str = "Не удалось скачать модель. Проверьте интернет и повторите попытку.";
const DAMAGED: &str = "Размер или SHA-256 не совпадает. Повторите загрузку.";
const LOGIN: &str = "Нет доступа. Войдите в Git Credential Manager или задайте SONA_GITHUB_TOKEN.";
type Result<T> = std::result::Result<T, &'static str>;

fn assets(model: &str) -> Result<&'static [Asset]> {
    match model {
        "tiny" => Ok(&CATALOG.tiny),
        "giga" => Ok(&CATALOG.giga),
        _ => Err("Неизвестная модель"),
    }
}

pub struct Store(pub PathBuf);

#[derive(Serialize)]
pub struct Status {
    size: u64,
    installed: bool,
}
impl Store {
    fn status(&self, model: &str) -> Result<Status> {
        let files = assets(model)?;
        let dir = self.0.join(model);
        let installed = files.iter().all(|asset| {
            fs::symlink_metadata(dir.join(&asset.name))
                .is_ok_and(|m| m.is_file() && m.len() == asset.size)
        });
        Ok(Status {
            size: files.iter().map(|f| f.size).sum(),
            installed,
        })
    }

    pub fn path(&self, model: &str) -> Result<PathBuf> {
        if !self.status(model)?.installed {
            return Err("Скачайте модель в меню выбора модели");
        }
        Ok(self.0.join(model))
    }

    fn remove(&self, model: &str) -> Result<()> {
        let files = assets(model)?;
        let dir = self.0.join(model);
        if !dir.exists() {
            return Ok(());
        }
        if !fs::symlink_metadata(&dir).is_ok_and(|m| m.is_dir()) {
            return Err(DISK);
        }
        for f in files {
            if let Err(e) = fs::remove_file(dir.join(&f.name)) {
                if e.kind() != std::io::ErrorKind::NotFound {
                    return Err("Модель занята. Закройте программы, которые её используют.");
                }
            }
        }
        // Never recursively delete a directory that could contain unrelated files.
        let _ = fs::remove_dir(dir);
        Ok(())
    }

    fn install(
        &self,
        model: &str,
        private: bool,
        flag: &AtomicU8,
        mut progress: impl FnMut(u64, u64),
    ) -> Result<()> {
        let files = assets(model)?;
        let total = self.status(model)?.size;
        fs::create_dir_all(&self.0).map_err(|_| DISK)?;
        let dir = self.0.join(model);
        let staging = tempfile::tempdir_in(&self.0).map_err(|_| DISK)?;
        let client = Client::builder()
            .user_agent(concat!("Sona/", env!("CARGO_PKG_VERSION")))
            .https_only(true)
            .redirect(Policy::none())
            .connect_timeout(Duration::from_secs(12))
            .timeout(Duration::from_secs(35))
            .build()
            .map_err(|_| NETWORK)?;
        let token = if private { Some(github_login()?) } else { None };
        let mut done = 0;
        let mut last = Instant::now();
        for f in files {
            check(flag)?;
            let response = download(&client, f, token.as_deref())?;
            let mut out = fs::File::create(staging.path().join(&f.name)).map_err(|_| DISK)?;
            save(response, &mut out, f, flag, |n| {
                if last.elapsed() >= Duration::from_millis(100) {
                    progress(done + n, total);
                    last = Instant::now();
                }
            })?;
            done += f.size;
            progress(done, total);
        }
        check(flag)?;
        // Staging is on the same volume. Only publish complete, verified downloads.
        if dir.exists() {
            self.remove(model)?;
        }
        fs::rename(staging.path(), dir).map_err(|_| DISK)
    }
}

fn check(flag: &AtomicU8) -> Result<()> {
    if flag.load(SeqCst) != INSTALLING {
        return Err("cancelled");
    }
    Ok(())
}

fn save(
    mut input: impl Read,
    out: &mut impl Write,
    file: &Asset,
    flag: &AtomicU8,
    mut notify: impl FnMut(u64),
) -> Result<()> {
    let mut hash = Sha256::new();
    let mut written = 0;
    let mut buf = vec![0; 128 * 1024];
    loop {
        check(flag)?;
        let n = input.read(&mut buf).map_err(|_| NETWORK)?;
        if n == 0 {
            break;
        }
        written += n as u64;
        if written > file.size {
            return Err(DAMAGED);
        }
        out.write_all(&buf[..n]).map_err(|_| DISK)?;
        hash.update(&buf[..n]);
        notify(written);
    }
    out.flush().map_err(|_| DISK)?;
    if written != file.size
        || hash
            .finalize()
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect::<String>()
            != file.sha256
    {
        return Err(DAMAGED);
    }
    Ok(())
}

// Only after explicit consent, and only for the fixed GitHub API endpoint.
// Git Credential Manager supplies authentication only. Downloads use HTTPS.
fn github_login() -> Result<String> {
    if let Ok(value) = std::env::var("SONA_GITHUB_TOKEN") {
        if !value.trim().is_empty() {
            return Ok(value);
        }
    }
    let path = std::env::var_os("PATH").ok_or(LOGIN)?;
    let git = std::env::split_paths(&path)
        .filter(|p| p.is_absolute())
        .map(|p| p.join("git.exe"))
        .find(|p| p.is_file())
        .ok_or(LOGIN)?;
    let mut child = Command::new(git)
        .args(["credential-manager", "get"])
        .env("GCM_INTERACTIVE", "never")
        .env("GIT_TERMINAL_PROMPT", "0")
        .creation_flags(0x08000000)
        .stdin(Stdio::piped())
        .stderr(Stdio::null())
        .stdout(Stdio::piped())
        .spawn()
        .map_err(|_| LOGIN)?;
    child
        .stdin
        .take()
        .ok_or(LOGIN)?
        .write_all(b"protocol=https\nhost=github.com\n\n")
        .map_err(|_| LOGIN)?;
    let output = child.wait_with_output().map_err(|_| LOGIN)?;
    if !output.status.success() {
        return Err(LOGIN);
    }
    std::str::from_utf8(&output.stdout)
        .map_err(|_| LOGIN)?
        .lines()
        .find_map(|line| line.strip_prefix("password="))
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .ok_or(LOGIN)
}

fn download(client: &Client, f: &Asset, token: Option<&str>) -> Result<Response> {
    let request = if let Some(token) = token {
        client
            .get(format!(
                "https://api.github.com/repos/fresh-milkshake/sona/releases/assets/{}",
                f.id
            ))
            .header("Accept", "application/octet-stream")
            .bearer_auth(token)
    } else {
        client.get(format!(
            "https://{}/releases/download/{}/{}",
            CATALOG.repo, CATALOG.tag, f.name
        ))
    };
    let mut response = request.send().map_err(|_| NETWORK)?;
    // Signed CDN URLs never receive the Authorization header.
    for _ in 0..3 {
        if !response.status().is_redirection() {
            break;
        }
        let url = response
            .headers()
            .get("location")
            .and_then(|v| v.to_str().ok())
            .ok_or(NETWORK)?;
        response = client.get(url).send().map_err(|_| NETWORK)?;
    }
    match response.status() {
        StatusCode::OK => Ok(response),
        StatusCode::NOT_FOUND | StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN => {
            Err(if token.is_none() { "private" } else { LOGIN })
        }
        _ => Err(NETWORK),
    }
}

#[tauri::command]
pub fn model_status(store: State<Store>) -> Result<[Status; 2]> {
    Ok([store.status("tiny")?, store.status("giga")?])
}

struct Guard(Arc<AtomicU8>);
impl Drop for Guard {
    fn drop(&mut self) {
        self.0.store(0, SeqCst);
    }
}
#[tauri::command]
pub async fn manage_model(
    app: AppHandle,
    model: String,
    remove: bool,
    private: bool,
) -> Result<()> {
    assets(&model)?;
    let control = app.state::<Control>();
    control
        .status
        .compare_exchange(0, INSTALLING, SeqCst, SeqCst)
        .map_err(|_| "Дождитесь завершения текущей задачи")?;
    let guard = Guard(control.status.clone());
    control.hide(); // discard cached engine before changing its files
    tauri::async_runtime::spawn_blocking(move || {
        let lease = guard;
        let store = app.state::<Store>();
        if remove {
            return store.remove(&model);
        }
        if store.status(&model)?.installed {
            return Ok(());
        }
        store.install(&model, private, &lease.0, |done, total| {
            let _ = app.emit("model-progress", (&model, done, total));
        })
    })
    .await
    .map_err(|_| "Ошибка установки модели")?
}
#[tauri::command]
pub fn cancel_download(control: State<Control>) {
    let _ = control
        .status
        .compare_exchange(INSTALLING, CANCELLED, SeqCst, SeqCst);
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;
    #[test]
    fn rejects_bad_files_and_cancellation() {
        let mut f = Asset {
            name: "sample".into(),
            size: 3,
            sha256: "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad".into(),
            id: 0,
        };
        let state = AtomicU8::new(INSTALLING);
        let mut output = Vec::new();
        save(&b"abc"[..], &mut output, &f, &state, |_| {}).unwrap();
        assert_eq!(output, b"abc");
        for bad in ["abcd", "ab", "xyz"] {
            assert_eq!(
                save(bad.as_bytes(), &mut Vec::new(), &f, &state, |_| {}),
                Err(DAMAGED)
            );
        }
        f.size = 0;
        state.store(CANCELLED, SeqCst);
        assert_eq!(
            save(&b""[..], &mut Vec::new(), &f, &state, |_| {}),
            Err("cancelled")
        );
    }
    #[test]
    fn only_removes_known_assets() {
        let tmp = tempfile::tempdir().unwrap();
        let store = Store(tmp.path().to_owned());
        assert!(store.remove("../").is_err());
        assert!(store.path("tiny").is_err());
        fs::create_dir(tmp.path().join("tiny")).unwrap();
        for file in ["main.tzf", "notes.txt"] {
            fs::write(tmp.path().join("tiny").join(file), b"x").unwrap();
        }
        assert!(!store.status("tiny").unwrap().installed);
        store.remove("tiny").unwrap();
        assert!(tmp.path().join("tiny/notes.txt").exists());
        assert!(!tmp.path().join("tiny/main.tzf").exists());
    }
    #[test]
    #[ignore = "Downloads both packages from GitHub with optional private authentication"]
    fn github_roundtrip() {
        let tmp = tempfile::tempdir().unwrap();
        let store = Store(tmp.path().to_owned());
        let flag = AtomicU8::new(INSTALLING);
        for id in ["tiny", "giga"] {
            let private = std::env::var_os("SONA_PRIVATE_TEST").is_some();
            let start = Instant::now();
            let mut bytes = 0;
            let result = store.install(id, false, &flag, |n, _| bytes = n);
            if private && result == Err("private") {
                assert!(!store.status(id).unwrap().installed);
                store.install(id, true, &flag, |n, _| bytes = n).unwrap();
            } else {
                result.unwrap();
            }
            assert_eq!(bytes, store.status(id).unwrap().size);
            println!("{id}: {bytes} bytes in {:?}", start.elapsed());
            let path = store.path(id).unwrap();
            let engine = crate::engine::Engine::load(&path, id, 2, Path::new("assets")).unwrap();
            drop(engine);
            store.remove(id).unwrap();
            assert!(!store.status(id).unwrap().installed);
        }
    }
}
