use crate::jobs::Control;
use reqwest::blocking::Client;
use ring::signature::{UnparsedPublicKey, ECDSA_P256_SHA256_FIXED};
use semver::Version;
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::{
    env, fs,
    io::{Cursor, Read},
    path::{Path, PathBuf},
    process::Command,
    sync::atomic::Ordering::SeqCst,
    time::{Duration, Instant},
};
use tauri::{AppHandle, Emitter, Manager};

const REPO: &str = "fresh-milkshake/sona";
const ZIP: &str = "Sona-Windows-x64.zip";
const SIGNATURE: &str = "Sona-Windows-x64.zip.sig";
const CURRENT: &str = env!("CARGO_PKG_VERSION");
const LIMIT: u64 = 96 * 1024 * 1024;
const INSTALLING: u8 = 7;
const CHECK: &str = "Не удалось проверить обновления. Проверьте подключение к GitHub.";
const DOWNLOAD: &str = "Загрузка обновления прервалась. Попробуйте ещё раз.";
const INVALID: &str = "Обновление не прошло проверку подписи или формата.";
const DISK: &str =
    "Не удалось установить обновление. Проверьте доступ к папке Sona и свободное место.";
type Result<T> = std::result::Result<T, &'static str>;

#[derive(Deserialize)]
struct Release {
    tag_name: String,
    prerelease: bool,
    draft: bool,
    assets: Vec<Asset>,
}
#[derive(Deserialize)]
struct Asset {
    name: String,
    size: u64,
}

fn client() -> Result<Client> {
    Client::builder()
        .user_agent(concat!("Sona/", env!("CARGO_PKG_VERSION")))
        .https_only(true)
        .connect_timeout(Duration::from_secs(10))
        .timeout(Duration::from_secs(25))
        .build()
        .map_err(|_| CHECK)
}

fn candidate(release: Release, current: &str) -> Result<Option<(String, u64)>> {
    if release.draft || release.prerelease {
        return Ok(None);
    }
    let Some(tag) = release.tag_name.strip_prefix('v') else {
        return Ok(None);
    };
    let Ok(v) = Version::parse(tag) else {
        return Ok(None);
    };
    if !v.pre.is_empty()
        || !v.build.is_empty()
        || v <= Version::parse(current).map_err(|_| CHECK)?
    {
        return Ok(None);
    }
    let size = |name| {
        release
            .assets
            .iter()
            .find(|a| a.name == name)
            .map_or(0, |a| a.size)
    };
    if size(SIGNATURE) != 64 || !(1..=LIMIT).contains(&size(ZIP)) {
        return Err(INVALID);
    }
    Ok(Some((v.to_string(), size(ZIP))))
}
fn latest(client: &Client) -> Result<Option<(String, u64)>> {
    let resp = client
        .get(format!(
            "https://api.github.com/repos/{REPO}/releases/latest"
        ))
        .send()
        .and_then(|r| r.error_for_status())
        .map_err(|_| CHECK)?;
    let release = serde_json::from_reader(resp.take(1024 * 1024)).map_err(|_| CHECK)?;
    candidate(release, CURRENT)
}

#[tauri::command]
pub fn app_version() -> &'static str {
    CURRENT
}

#[tauri::command]
pub async fn check_update() -> Result<Option<String>> {
    tauri::async_runtime::spawn_blocking(|| Ok(latest(&client()?)?.map(|(v, _)| v)))
        .await
        .map_err(|_| CHECK)?
}

fn fetch(
    client: &Client,
    version: &str,
    name: &str,
    size: u64,
    mut progress: impl FnMut(u64),
) -> Result<Vec<u8>> {
    let mut response = client
        .get(format!(
            "https://github.com/{REPO}/releases/download/v{version}/{name}"
        ))
        .send()
        .and_then(|r| r.error_for_status())
        .map_err(|_| DOWNLOAD)?;
    let mut bytes = Vec::with_capacity(size as usize);
    let mut buf = vec![0; 128 * 1024];
    let mut last = Instant::now();
    loop {
        let n = response.read(&mut buf).map_err(|_| DOWNLOAD)?;
        if n == 0 {
            break;
        }
        if (bytes.len() + n) as u64 > size {
            return Err(INVALID);
        }
        bytes.extend_from_slice(&buf[..n]);
        if last.elapsed() >= Duration::from_millis(100) {
            progress(bytes.len() as u64);
            last = Instant::now();
        }
    }
    if bytes.len() as u64 != size {
        return Err(DOWNLOAD);
    }
    Ok(bytes)
}
fn verify(version: &str, package: &[u8], signature: &[u8]) -> Result<()> {
    let hash = Sha256::digest(package)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect::<String>();
    let message = format!("Sona-Windows-x64 {version} {hash}");
    UnparsedPublicKey::new(&ECDSA_P256_SHA256_FIXED, include_bytes!("release.pub"))
        .verify(message.as_bytes(), signature)
        .map_err(|_| INVALID)
}

// Only the portable build's own files can be replaced. The model store, settings,
// extra files in the install directory and data from the webview are never inputs.
fn allowed(name: &str) -> bool {
    matches!(name, "Sona.exe" | "README.txt" | "assets/onnxruntime.dll")
        || name.strip_prefix("assets/licenses/").is_some_and(|s| {
            s.ends_with(".txt")
                && !s.starts_with('.')
                && s.bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b))
        })
}

fn unpack(package: &[u8], stage: &Path) -> Result<Vec<String>> {
    let mut archive = zip::ZipArchive::new(Cursor::new(package)).map_err(|_| INVALID)?;
    if archive.len() > 100 {
        return Err(INVALID);
    }
    let mut paths = Vec::<String>::new();
    let mut budget = LIMIT * 2;
    for i in 0..archive.len() {
        let mut file = archive.by_index(i).map_err(|_| INVALID)?;
        if file.is_dir() {
            continue;
        }
        let name = file
            .name()
            .strip_prefix("Sona/")
            .ok_or(INVALID)?
            .to_string();
        if !allowed(&name)
            || !file.is_file()
            || file.is_symlink()
            || file.size() > budget
            || file.size() == 0
            || paths.iter().any(|s| s.eq_ignore_ascii_case(&name))
        {
            return Err(INVALID);
        }
        let size = file.size();
        budget -= size;
        let mut out =
            fs::File::create_new(stage.join(format!("{}.new", paths.len()))).map_err(|_| DISK)?;
        if std::io::copy(&mut file.by_ref().take(size + 1), &mut out).map_err(|_| DISK)? != size {
            return Err(INVALID);
        }
        out.sync_all().map_err(|_| DISK)?;
        paths.push(name);
    }
    if !["Sona.exe", "assets/onnxruntime.dll"]
        .iter()
        .all(|p| paths.iter().any(|s| s == p))
    {
        return Err(INVALID);
    }
    Ok(paths)
}

fn rollback(files: &[(PathBuf, PathBuf)]) -> bool {
    let mut restored = true;
    for (target, backup) in files.iter().rev() {
        if target.exists() && fs::remove_file(target).is_err() {
            restored = false;
            continue;
        }
        if backup.exists() && fs::rename(backup, target).is_err() {
            restored = false
        }
    }
    restored
}

fn replace(
    root: &Path,
    package: &[u8],
    launch: impl FnOnce(&Path) -> std::io::Result<()>,
) -> Result<()> {
    let stage = tempfile::Builder::new()
        .prefix(".sona-update-")
        .tempdir_in(root)
        .map_err(|_| DISK)?;
    let paths = unpack(package, stage.path())?;
    for dir in ["assets", "assets/licenses"] {
        let folder = root.join(dir);
        if !folder.exists() {
            fs::create_dir(&folder).map_err(|_| DISK)?
        }
        if !fs::symlink_metadata(&folder).is_ok_and(|m| m.is_dir()) {
            return Err(DISK);
        }
    }
    let mut backups = Vec::new();
    let install = || -> std::io::Result<()> {
        // Swap the executable last. Unchanged libraries may still be mapped by ONNX.
        let mut order: Vec<usize> = (0..paths.len()).collect();
        order.sort_by_key(|&i| paths[i] == "Sona.exe");
        for i in order {
            let target = root.join(&paths[i]);
            let src = stage.path().join(format!("{i}.new"));
            let backup = stage.path().join(format!("{i}.old"));
            if target.try_exists()? {
                if !fs::symlink_metadata(&target)?.is_file() {
                    return Err(std::io::ErrorKind::InvalidInput.into());
                }
                if fs::metadata(&src)?.len() == fs::metadata(&target)?.len()
                    && fs::read(&src)? == fs::read(&target)?
                {
                    fs::remove_file(src)?;
                    continue;
                }
                fs::rename(&target, &backup)?;
            }
            backups.push((target.clone(), backup));
            fs::rename(src, target)?;
        }
        launch(stage.path())
    };
    if install().is_err() {
        if !rollback(&backups) {
            let _ = stage.keep();
        }
        return Err(DISK);
    }
    let _ = stage.keep();
    Ok(())
}

fn install(app: &AppHandle, expected: &str) -> Result<()> {
    let client = client()?;
    // Re-check the current release. The UI can never supply an arbitrary URL or a downgrade.
    let (version, size) = latest(&client)?
        .filter(|(v, _)| v == expected)
        .ok_or(CHECK)?;
    let sig = fetch(&client, &version, SIGNATURE, 64, |_| {})?;
    let package = fetch(&client, &version, ZIP, size, |n| {
        let _ = app.emit("update-progress", n * 100 / size);
    })?;
    verify(&version, &package, &sig)?;
    let _ = app.emit("update-progress", 100);
    let exe = env::current_exe().map_err(|_| DISK)?;
    let root = exe.parent().ok_or(DISK)?;
    if !exe
        .file_name()
        .unwrap_or_default()
        .eq_ignore_ascii_case("Sona.exe")
    {
        return Err(DISK);
    }
    replace(root, &package, |stage| {
        Command::new(&exe)
            .current_dir(root)
            .arg("--updated")
            .arg(std::process::id().to_string())
            .arg(stage.file_name().unwrap())
            .spawn()
            .map(|_| ())
    })
}

#[tauri::command]
pub async fn install_update(app: AppHandle, version: String) -> Result<()> {
    let status = app.state::<Control>().status.clone();
    status
        .compare_exchange(0, INSTALLING, SeqCst, SeqCst)
        .map_err(|_| "Дождитесь завершения текущей задачи")?;
    let handle = app.clone();
    let result = tauri::async_runtime::spawn_blocking(move || install(&handle, &version))
        .await
        .unwrap_or(Err(DISK));
    if result.is_ok() {
        app.exit(0)
    } else {
        status.store(0, SeqCst)
    }
    result
}

// Wait for the previous process to release its single-instance mutex and loaded DLLs.
pub fn after_restart() {
    let mut args = env::args_os().skip(1);
    if args.next().as_deref() != Some(std::ffi::OsStr::new("--updated")) {
        return;
    }
    let Some(pid) = args.next().and_then(|s| s.to_str()?.parse::<u32>().ok()) else {
        return;
    };
    let Some(dir) = args.next().and_then(|s| s.into_string().ok()) else {
        return;
    };
    if !dir
        .strip_prefix(".sona-update-")
        .is_some_and(|s| s.len() == 6 && s.bytes().all(|c| c.is_ascii_alphanumeric()))
    {
        return;
    }
    use windows_sys::Win32::{
        Foundation::CloseHandle,
        System::Threading::{OpenProcess, WaitForSingleObject, PROCESS_SYNCHRONIZE},
    };
    unsafe {
        let h = OpenProcess(PROCESS_SYNCHRONIZE, 0, pid);
        if !h.is_null() {
            WaitForSingleObject(h, 15000);
            CloseHandle(h);
        }
    }
    let Ok(exe) = env::current_exe() else { return };
    let Some(root) = exe.parent() else { return };
    let stage = root.join(dir);
    if !fs::symlink_metadata(&stage).is_ok_and(|m| m.is_dir()) {
        return;
    }
    for i in 0..100 {
        let _ = fs::remove_file(stage.join(format!("{i}.old")));
    }
    let _ = fs::remove_dir(stage);
}
#[cfg(test)]
mod tests {
    use super::*;
    fn sample(tag: &str) -> Release {
        Release {
            tag_name: tag.into(),
            prerelease: false,
            draft: false,
            assets: vec![
                Asset {
                    name: ZIP.into(),
                    size: 120,
                },
                Asset {
                    name: SIGNATURE.into(),
                    size: 64,
                },
            ],
        }
    }
    #[test]
    fn stable_upgrades_only() {
        for tag in [
            "v1.7.9",
            "v1.8.0",
            "v1.9.0-beta.1",
            "models-v1",
            "v2.0.0+build",
        ] {
            assert_eq!(candidate(sample(tag), "1.8.0").unwrap(), None);
        }
        assert_eq!(
            candidate(sample("v1.10.0"), "1.9.0").unwrap().unwrap().0,
            "1.10.0"
        );
        let mut r = sample("v1.9.0");
        r.assets.pop();
        assert_eq!(candidate(r, "1.8.0"), Err(INVALID));
        let mut r = sample("v1.9.0");
        r.draft = true;
        assert_eq!(candidate(r, "1.8.0").unwrap(), None);
    }
    #[test]
    fn invalid_packages() {
        assert_eq!(verify("1.8.0", b"data", &[0; 64]), Err(INVALID));
        for n in [
            "../Sona.exe",
            "C:/Sona.exe",
            "assets/main.tzf",
            "assets/licenses/../x.txt",
            "assets/licenses/a:stream.txt",
        ] {
            assert!(!allowed(n))
        }
    }
    #[test]
    fn failed_restart_restores_files() {
        use std::io::Write;
        let tmp = tempfile::tempdir().unwrap();
        let exe = tmp.path().join("Sona.exe");
        fs::write(&exe, b"old").unwrap();
        let mut z = zip::ZipWriter::new(Cursor::new(Vec::new()));
        for name in ["Sona/Sona.exe", "Sona/assets/onnxruntime.dll"] {
            z.start_file(name, zip::write::SimpleFileOptions::default())
                .unwrap();
            z.write_all(b"new").unwrap();
        }
        let bytes = z.finish().unwrap().into_inner();
        assert!(replace(tmp.path(), &bytes, |_| Err(
            std::io::ErrorKind::PermissionDenied.into()
        ))
        .is_err());
        assert_eq!(fs::read(exe).unwrap(), b"old");
        assert!(!tmp.path().join("assets/onnxruntime.dll").exists());
    }
    #[test]
    #[ignore = "Uses a local, signed portable release"]
    fn signed_package() {
        let archive = env::var("SONA_TEST_ZIP").unwrap();
        let sig = fs::read(format!("{archive}.sig")).unwrap();
        let mut package = fs::read(archive).unwrap();
        verify(CURRENT, &package, &sig).unwrap();
        assert!(verify("0.0.0", &package, &sig).is_err());
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        fs::write(root.join("Sona.exe"), b"old").unwrap();
        replace(root, &package, |_| Ok(())).unwrap();
        assert!(fs::metadata(root.join("Sona.exe")).unwrap().len() > 100000);
        package[0] ^= 1;
        assert!(verify(CURRENT, &package, &sig).is_err());
    }
}
