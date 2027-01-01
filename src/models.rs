use crate::jobs::Control;
use reqwest::blocking::{Client, Response};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::{Read, Write},
    path::PathBuf,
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
    #[serde(default)]
    codes: Vec<String>,
}
static PACKS: LazyLock<Vec<Asset>> =
    LazyLock::new(|| serde_json::from_str(include_str!("packs.json")).unwrap());
const BASE: &[&str] = &["en", "ru", "uk"];
const GIGA: &[&str] = &["en", "ru"];
const LANGUAGE: &str = "Язык недоступен для этой модели";

impl Asset {
    fn id(&self) -> &str {
        self.name.strip_suffix(".tzf").expect("pack filename")
    }
}

fn language_pack(model: &str, code: &str) -> Result<Option<&'static Asset>> {
    match model {
        "giga" if GIGA.contains(&code) => Ok(None),
        "tiny" if BASE.contains(&code) => Ok(None),
        "tiny" => PACKS
            .iter()
            .find(|p| p.codes.iter().any(|c| c == code))
            .map(Some)
            .ok_or(LANGUAGE),
        _ => Err(LANGUAGE),
    }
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
type Result<T> = std::result::Result<T, &'static str>;

fn assets(model: &str) -> Result<&'static [Asset]> {
    match model {
        "tiny" => Ok(&CATALOG.tiny),
        "giga" => Ok(&CATALOG.giga),
        _ => PACKS
            .iter()
            .find(|p| p.id() == model)
            .map(std::slice::from_ref)
            .ok_or("Неизвестная модель"),
    }
}

pub struct Store(pub PathBuf);

#[derive(Serialize)]
pub struct Status {
    size: u64,
    installed: bool,
    languages: &'static [&'static str],
    packs: Vec<PackStatus>,
}
#[derive(Serialize)]
struct PackStatus {
    id: &'static str,
    codes: &'static [String],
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
            languages: if model == "tiny" { BASE } else { GIGA },
            packs: vec![],
        })
    }

    pub fn weights(&self, model: &str, code: &str) -> Result<PathBuf> {
        let pack = language_pack(model, code)?;
        let base = self.path(model)?;
        match pack {
            Some(p) => Ok(self.path(p.id())?.join(&p.name)),
            None if model == "tiny" => Ok(base.join("main.tzf")),
            None => Ok(base),
        }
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
            .connect_timeout(Duration::from_secs(12))
            .timeout(Duration::from_secs(180))
            .build()
            .map_err(|_| NETWORK)?;
        let mut done = 0;
        let mut last = Instant::now();
        for f in files {
            check(flag)?;
            let response = download(&client, f)?;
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

fn download(client: &Client, f: &Asset) -> Result<Response> {
    client
        .get(format!(
            "https://{}/releases/download/{}/{}",
            CATALOG.repo, CATALOG.tag, f.name
        ))
        .send()
        .and_then(|r| r.error_for_status())
        .map_err(|_| NETWORK)
}

#[tauri::command]
pub fn model_status(store: State<Store>) -> Result<[Status; 2]> {
    let mut tiny = store.status("tiny")?;
    for p in PACKS.iter() {
        tiny.packs.push(PackStatus {
            id: p.id(),
            codes: &p.codes,
            size: p.size,
            installed: store.status(p.id())?.installed,
        });
    }
    Ok([tiny, store.status("giga")?])
}

struct Guard(Arc<AtomicU8>);
impl Drop for Guard {
    fn drop(&mut self) {
        self.0.store(0, SeqCst);
    }
}
#[tauri::command]
pub async fn manage_model(app: AppHandle, model: String, remove: bool) -> Result<()> {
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
            if model == "tiny" {
                for p in PACKS.iter() {
                    store.remove(p.id())?;
                }
            }
            return store.remove(&model);
        }
        if model != "tiny" && model != "giga" {
            store.path("tiny")?;
        }
        if store.status(&model)?.installed {
            return Ok(());
        }
        store.install(&model, &lease.0, |done, total| {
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
    fn catalog_is_unique_and_routes_only_supported_languages() {
        let mut codes = std::collections::HashSet::from(["en", "ru", "uk"]);
        for p in PACKS.iter() {
            assert!(p.id().starts_with("tiny-") && !p.name.contains(['/', '\\']));
            assert_eq!(assets(p.id()).unwrap()[0].name, p.name);
            for code in &p.codes {
                assert!(codes.insert(code.as_str()));
                assert_eq!(language_pack("tiny", code).unwrap().unwrap().name, p.name);
            }
        }
        assert!(codes.len() >= 75);
        for lang in ["ru", "en"] {
            assert!(language_pack("giga", lang).unwrap().is_none());
            assert!(language_pack("tiny", lang).unwrap().is_none());
        }
        assert!(language_pack("giga", "uk").is_err());
        assert!(language_pack("tiny", "../../").is_err());
    }
    #[test]
    fn rejects_bad_files_and_cancellation() {
        let mut f = Asset {
            name: "sample".into(),
            codes: vec![],
            size: 3,
            sha256: "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad".into(),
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
    #[ignore = "Downloads the TinyASR base and one shared language pack from GitHub"]
    fn language_pack_roundtrip() {
        let tmp = tempfile::tempdir().unwrap();
        let store = Store(tmp.path().to_owned());
        let flag = AtomicU8::new(INSTALLING);
        store.install("tiny", &flag, |_, _| {}).unwrap();
        let base = store.path("tiny").unwrap();
        let weights = store.weights("tiny", "ru").unwrap();
        assert_eq!(store.weights("tiny", "uk").unwrap(), weights);
        let mut engine = crate::engine::Engine::tiny(&weights, &base, 2).unwrap();
        let dict = crate::engine::Dictionary::new("", true).unwrap();
        for &code in BASE {
            let p = crate::context::Profile {
                speech_language: code.into(),
                ..Default::default()
            };
            for live in [true, false] {
                engine.configured(&dict, live, &p).unwrap();
            }
        }
        assert!(store.weights("tiny", "de").is_err());
        store.install("tiny-fr-de", &flag, |_, _| {}).unwrap();
        let extra = store.weights("tiny", "fr").unwrap();
        assert_eq!(extra, store.weights("tiny", "de").unwrap());
        let mut engine = crate::engine::Engine::tiny(&extra, &base, 2).unwrap();
        for code in ["fr", "de"] {
            let p = crate::context::Profile {
                speech_language: code.into(),
                ..Default::default()
            };
            engine.configured(&dict, true, &p).unwrap();
            engine.configured(&dict, false, &p).unwrap();
        }
        drop(engine);
        store.remove("tiny-fr-de").unwrap();
        assert!(store.weights("tiny", "fr").is_err());
        assert_eq!(store.weights("tiny", "en").unwrap(), weights);
    }

    #[test]
    #[ignore = "Downloads both packages from the public GitHub release"]
    fn github_roundtrip() {
        let tmp = tempfile::tempdir().unwrap();
        let store = Store(tmp.path().to_owned());
        let flag = AtomicU8::new(INSTALLING);
        for id in ["tiny", "giga"] {
            let start = Instant::now();
            let mut bytes = 0;
            store.install(id, &flag, |n, _| bytes = n).unwrap();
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
