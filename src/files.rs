use serde::Serialize;
use std::{
    fs,
    io::{ErrorKind, Write},
    os::windows::fs::MetadataExt,
    path::{Path, PathBuf},
};
use tauri::{AppHandle, Manager};

#[derive(Serialize)]
pub struct Place {
    name: String,
    path: PathBuf,
    icon: String,
}
#[derive(Serialize)]
pub struct Entry {
    name: String,
    folder: bool,
    size: u64,
    path: PathBuf,
}
#[derive(Serialize)]
pub struct Listing {
    location: PathBuf,
    up: Option<PathBuf>,
    items: Vec<Entry>,
}

#[tauri::command]
pub async fn places(app: AppHandle) -> Vec<Place> {
    let p = app.path();
    let mut list = Vec::new();
    for (name, icon, dir) in [
        ("Загрузки", "download", p.download_dir()),
        ("Рабочий стол", "monitor", p.desktop_dir()),
        ("Документы", "file-text", p.document_dir()),
        ("Музыка", "music", p.audio_dir()),
        ("Домой", "house", p.home_dir()),
    ] {
        if let Ok(path) = dir {
            list.push(Place {
                name: name.to_string(),
                path,
                icon: icon.to_string(),
            })
        }
    }
    // Read the Windows drive mask without polling removable or network devices.
    let mask = unsafe { windows_sys::Win32::Storage::FileSystem::GetLogicalDrives() };
    for n in 0..26 {
        if mask & (1 << n) != 0 {
            let name = format!("{}:", (b'A' + n) as char);
            list.push(Place {
                path: PathBuf::from(format!("{name}\\")),
                name,
                icon: "hard-drive".into(),
            })
        }
    }
    list
}
fn browse(path: PathBuf, save: bool, all: bool) -> Result<Listing, String> {
    if !path.is_absolute() {
        return Err("Укажите полный путь к папке".into());
    }
    let mut items = Vec::new();
    let dir =
        fs::read_dir(&path).map_err(|_| "Не удалось открыть папку. Проверьте путь и доступ.")?;
    for f in dir.flatten() {
        let Ok(meta) = f.metadata() else { continue };
        if meta.file_attributes() & 6 != 0 {
            continue;
        }
        let folder = meta.is_dir();
        let name = f.file_name().to_string_lossy().to_string();
        let ext = name.rsplit('.').next().unwrap_or("").to_ascii_lowercase();
        if !folder
            && !all
            && !(if save {
                ext == "txt"
            } else {
                matches!(
                    ext.as_str(),
                    "wav"
                        | "mp3"
                        | "ogg"
                        | "oga"
                        | "opus"
                        | "flac"
                        | "aac"
                        | "m4a"
                        | "wma"
                        | "webm"
                        | "mp4"
                        | "mkv"
                        | "mov"
                        | "avi"
                        | "m4b"
                        | "amr"
                        | "aiff"
                        | "aif"
                        | "mpga"
                        | "mp2"
                        | "m4v"
                        | "caf"
                        | "ac3"
                        | "3gp"
                )
            })
        {
            continue;
        }
        items.push(Entry {
            name,
            folder,
            size: meta.len(),
            path: f.path(),
        });
    }
    items.sort_by_cached_key(|e| (!e.folder, e.name.to_lowercase()));
    Ok(Listing {
        up: path.parent().map(Path::to_path_buf),
        location: path,
        items,
    })
}
#[tauri::command]
pub async fn list_dir(path: PathBuf, save: bool, all: bool) -> Result<Listing, String> {
    tauri::async_runtime::spawn_blocking(move || browse(path, save, all && !save))
        .await
        .map_err(|_| "Ошибка чтения папки")?
}
fn write_txt(dir: &Path, name: &str, text: &str, replace: bool) -> Result<bool, String> {
    let name = name.trim();
    if !dir.is_absolute()
        || name.is_empty()
        || name.contains([':', '/', '\\', '*', '?', '"', '<', '>', '|'])
        || name.ends_with('.')
        || name.chars().any(|c| c.is_control())
    {
        return Err("Введите имя файла без пути и специальных символов".into());
    }
    let stem = name.split('.').next().unwrap_or("").trim().to_uppercase();
    if matches!(
        stem.as_str(),
        "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$"
    ) || (stem.starts_with("COM") || stem.starts_with("LPT"))
        && stem.len() == 4
        && stem.as_bytes()[3].is_ascii_digit()
    {
        return Err("Имя зарезервировано Windows".into());
    }
    let dest = dir.join(if name.to_lowercase().ends_with(".txt") {
        name.to_owned()
    } else {
        format!("{name}.txt")
    });
    // A temp file in the same folder prevents truncation on failed writes.
    let mut file =
        tempfile::NamedTempFile::new_in(dir).map_err(|_| "Не удалось создать файл в этой папке")?;
    file.write_all(text.as_bytes())
        .and_then(|_| file.as_file().sync_all())
        .map_err(|_| "Ошибка при записи текста")?;
    let result = if replace {
        file.persist(dest)
    } else {
        file.persist_noclobber(dest)
    };
    match result {
        Ok(_) => Ok(true),
        Err(e) if !replace && e.error.kind() == ErrorKind::AlreadyExists => Ok(false),
        Err(_) => Err("Не удалось сохранить файл. Проверьте имя и права доступа.".into()),
    }
}
#[tauri::command]
pub async fn save_txt(
    dir: PathBuf,
    name: String,
    text: String,
    replace: bool,
) -> Result<bool, String> {
    tauri::async_runtime::spawn_blocking(move || write_txt(&dir, &name, &text, replace))
        .await
        .map_err(|_| "Ошибка сохранения")?
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn safe_export() {
        let d = tempfile::tempdir().unwrap();
        let dir = d.path();
        assert!(write_txt(dir, "Тест", "Первый", false).unwrap());
        assert!(!write_txt(dir, "Тест.txt", "Второй", false).unwrap());
        assert_eq!(fs::read_to_string(dir.join("Тест.txt")).unwrap(), "Первый");
        assert!(write_txt(dir, "Тест", "Второй", true).unwrap());
        assert_eq!(fs::read_to_string(dir.join("Тест.txt")).unwrap(), "Второй");
        for bad in ["..\\a", "/file", "LPT1", "aux.txt", "a:b", "CON", ""] {
            assert!(write_txt(dir, bad, "", false).is_err())
        }
        fs::write(dir.join("voice.OGA"), "").unwrap();
        assert_eq!(
            browse(dir.into(), false, false).unwrap().items[0].name,
            "voice.OGA"
        );
        assert_eq!(browse(dir.into(), true, false).unwrap().items.len(), 1);
    }
}
