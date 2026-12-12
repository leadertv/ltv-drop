#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
mod cookies;
mod engine;
mod process;
mod protected;
mod source;
mod update;
use process::HIDDEN;
use serde_json::{json, Value};
use std::{
    collections::{HashMap, HashSet},
    os::windows::process::CommandExt,
    path::{Path, PathBuf},
    process::Command,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex,
    },
};
use tauri::{AppHandle, Emitter, Manager, State};

#[derive(Default)]
struct Jobs {
    stop: HashMap<u32, Arc<AtomicBool>>,
    updating: bool,
    cookies: cookies::Settings,
}
#[derive(Default)]
struct Shared {
    jobs: Mutex<Jobs>,
    folders: Mutex<HashSet<PathBuf>>,
}
fn tools(app: &AppHandle) -> Result<PathBuf, String> {
    let path = app
        .path()
        .resource_dir()
        .map_err(|e| e.to_string())?
        .join("resources");
    for f in ["yt-dlp.exe", "ffmpeg.exe", "ffprobe.exe", "deno.exe"] {
        if !path.join(f).is_file() {
            return Err(format!(
                "В папке программы отсутствует {f}. Распакуй программу целиком."
            ));
        }
    }
    Ok(path)
}
fn config(app: &AppHandle) -> Result<PathBuf, String> {
    Ok(app
        .path()
        .app_config_dir()
        .map_err(|e| e.to_string())?
        .join("folder.txt"))
}
fn authorization_path(app: &AppHandle) -> Result<PathBuf, tauri::Error> {
    Ok(app.path().app_local_data_dir()?.join("cookies.dpapi"))
}
fn allowed(app: &AppHandle, dir: &Path) -> bool {
    app.state::<Shared>().folders.lock().unwrap().contains(dir)
}
#[tauri::command]
fn init(app: AppHandle) -> Result<Value, String> {
    let base = app
        .path()
        .download_dir()
        .map_err(|e| e.to_string())?
        .join("LTV Drop");
    let path = std::fs::read_to_string(config(&app)?)
        .ok()
        .map(PathBuf::from)
        .filter(|p| p.is_absolute() && p.is_dir())
        .unwrap_or(base);
    app.state::<Shared>()
        .folders
        .lock()
        .unwrap()
        .insert(path.clone());
    let cookies = app.state::<Shared>().jobs.lock().unwrap().cookies.status();
    Ok(
        json!({"folder":path,"version":app.package_info().version.to_string(),"portable":update::portable(),"error":tools(&app).err(),"cookies":cookies}),
    )
}

#[derive(serde::Deserialize, PartialEq)]
#[serde(rename_all = "lowercase")]
enum CookieAction {
    Choose,
    Enable,
    Disable,
    Remember,
    Session,
    Forget,
}

#[tauri::command]
async fn cookie_settings(
    app: AppHandle,
    action: CookieAction,
) -> Result<Option<cookies::Status>, String> {
    use cookies::Change;
    // The webview never supplies a path or receives cookie contents.
    let change = match action {
        CookieAction::Choose => {
            let Some(selected) = rfd::AsyncFileDialog::new()
                .set_title("Выбери свой cookies.txt в формате Netscape")
                .add_filter("Cookies (Netscape)", &["txt"])
                .pick_file()
                .await
            else {
                return Ok(None);
            };
            Change::Replace(
                tauri::async_runtime::spawn_blocking(move || cookies::Jar::read(selected.path()))
                    .await
                    .map_err(|_| "Не удалось обработать файл.")??,
            )
        }
        CookieAction::Enable => Change::Enable(true),
        CookieAction::Disable => Change::Enable(false),
        CookieAction::Remember => Change::Remember(true),
        CookieAction::Session => Change::Remember(false),
        CookieAction::Forget => Change::Forget,
    };
    tauri::async_runtime::spawn_blocking(move || {
        let path = authorization_path(&app).map_err(|_| "Недоступна папка данных LTV Drop.")?;
        let state = app.state::<Shared>();
        let mut jobs = state.jobs.lock().unwrap();
        if jobs.updating || !jobs.stop.is_empty() {
            return Err("Дождись завершения текущей задачи.".into());
        }
        jobs.cookies.apply(&path, change).map(Some)
    })
    .await
    .map_err(|_| "Не удалось изменить настройки авторизации.")?
}
#[tauri::command]
async fn pick_folder(app: AppHandle, current: PathBuf) -> Result<Option<PathBuf>, String> {
    let mut dialog = rfd::AsyncFileDialog::new().set_title("Сохранять материалы в папку");
    if allowed(&app, &current) && current.is_dir() {
        dialog = dialog.set_directory(current)
    }
    if let Some(selected) = dialog.pick_folder().await {
        let path = selected.path().to_path_buf();
        let file = config(&app)?;
        std::fs::create_dir_all(file.parent().unwrap()).map_err(|e| e.to_string())?;
        std::fs::write(file, path.to_string_lossy().as_bytes()).map_err(|e| e.to_string())?;
        app.state::<Shared>()
            .folders
            .lock()
            .unwrap()
            .insert(path.clone());
        return Ok(Some(path));
    }
    Ok(None)
}
#[tauri::command]
fn reveal(app: AppHandle, path: PathBuf, select: bool) -> Result<(), String> {
    let root = std::env::var_os("SystemRoot").ok_or("Не найден Проводник.")?;
    let mut explorer = Command::new(PathBuf::from(root).join("explorer.exe"));
    if select {
        let allowed_ext = matches!(
            path.extension().and_then(|v| v.to_str()),
            Some("mp4" | "mov" | "mkv" | "webm" | "m4a" | "mp3" | "opus" | "wav")
        );
        if !path.is_absolute() || !allowed_ext || !path.is_file() {
            return Err("Файл перемещён или удалён.".into());
        }
        explorer.arg("/select,");
    } else {
        if !allowed(&app, &path) {
            return Err("Выбери папку ещё раз.".into());
        }
        std::fs::create_dir_all(&path).map_err(|e| e.to_string())?;
    }
    explorer
        .arg(path)
        .creation_flags(HIDDEN)
        .spawn()
        .map_err(|e| e.to_string())?;
    Ok(())
}
#[tauri::command]
fn external(target: String) -> Result<(), String> {
    let link = match target.as_str() {
        "site" => "https://leadertv.ru/",
        "support" => "https://boosty.to/leadertv",
        "releases" => "https://github.com/leadertv/ltv-drop/releases/latest",
        _ => return Err("Неизвестный адрес.".into()),
    };
    let root = std::env::var_os("SystemRoot").ok_or("Не найден браузер.")?;
    Command::new(PathBuf::from(root).join("explorer.exe"))
        .creation_flags(HIDDEN)
        .arg(link)
        .spawn()
        .map_err(|e| e.to_string())?;
    Ok(())
}
#[tauri::command]
fn paste_links() -> Result<String, String> {
    clipboard_win::get_clipboard_string().map_err(|_| "В буфере обмена нет текста.".to_string())
}
#[tauri::command]
fn cancel(state: State<Shared>, key: u32) {
    if let Some(flag) = state.jobs.lock().unwrap().stop.get(&key) {
        flag.store(true, Ordering::Release)
    }
}
async fn task<T, F>(app: AppHandle, key: u32, work: F) -> Result<T, String>
where
    T: Send + 'static,
    F: FnOnce(PathBuf, Arc<AtomicBool>, Option<Arc<cookies::Jar>>) -> Result<T, String>
        + Send
        + 'static,
{
    let dir = tools(&app)?;
    let state = app.state::<Shared>();
    let flag = Arc::new(AtomicBool::new(false));
    let jar = {
        let mut jobs = state.jobs.lock().unwrap();
        if jobs.updating || jobs.stop.contains_key(&key) {
            return Err("Дождись завершения текущей задачи.".into());
        }
        jobs.stop.insert(key, flag.clone());
        jobs.cookies.active()
    };
    let result = tauri::async_runtime::spawn_blocking(move || work(dir, flag, jar)).await;
    state.jobs.lock().unwrap().stop.remove(&key);
    result.map_err(|e| e.to_string())?
}
#[tauri::command]
async fn inspect(app: AppHandle, key: u32, id: String) -> Result<Value, String> {
    task(app, key, move |dir, flag, jar| {
        engine::inspect(&dir, &id, &flag, jar.as_deref())
    })
    .await
}
#[tauri::command]
async fn download(
    app: AppHandle,
    key: u32,
    folder: PathBuf,
    request: engine::Request,
) -> Result<Value, String> {
    if !allowed(&app, &folder) {
        return Err("Выбери папку для сохранения.".into());
    }
    task(app.clone(), key, move |dir, flag, jar| {
        engine::download(&dir, &folder, &request, &flag, jar.as_deref(), |p| {
            let _ = app.emit("drop-progress", json!({"key":key,"progress":p}));
        })
    })
    .await
}
#[tauri::command]
async fn engine_version(app: AppHandle, update: bool) -> Result<String, String> {
    let path = tools(&app)?;
    let state = app.state::<Shared>();
    {
        let mut jobs = state.jobs.lock().unwrap();
        if jobs.updating || (update && !jobs.stop.is_empty()) {
            return Err("Для обновления дождись завершения всех загрузок.".into());
        }
        if update {
            jobs.updating = true;
        }
    }
    let result = tauri::async_runtime::spawn_blocking(move || {
        if update {
            engine::update(&path)
        } else {
            engine::version(&path)
        }
    })
    .await;
    if update {
        state.jobs.lock().unwrap().updating = false;
    }
    result.map_err(|e| e.to_string())?
}
#[tauri::command]
async fn check_release(engine: Option<String>) -> Result<Option<String>, String> {
    tauri::async_runtime::spawn_blocking(move || match engine {
        Some(version) => update::engine_check(&version),
        None => update::check(),
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn install_release(app: AppHandle, version: String) -> Result<(), String> {
    let state = app.state::<Shared>();
    {
        let mut jobs = state.jobs.lock().unwrap();
        if jobs.updating || !jobs.stop.is_empty() {
            return Err("Дождись завершения всех загрузок.".into());
        }
        jobs.updating = true;
    }
    let window = app.clone();
    let result = tauri::async_runtime::spawn_blocking(move || {
        update::install(&version, |percent| {
            let _ = window.emit("update-progress", percent);
        })
    })
    .await
    .map_err(|e| e.to_string())
    .and_then(|r| r);
    if result.is_ok() {
        app.exit(0);
    } else {
        state.jobs.lock().unwrap().updating = false;
    }
    result
}

fn main() {
    tauri::Builder::default()
        .manage(Shared::default())
        .setup(|app| {
            let path = authorization_path(app.handle())?;
            app.state::<Shared>().jobs.lock().unwrap().cookies = cookies::Settings::restore(&path);
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            init,
            cookie_settings,
            pick_folder,
            reveal,
            external,
            paste_links,
            inspect,
            download,
            cancel,
            engine_version,
            check_release,
            install_release
        ])
        .run(tauri::generate_context!())
        .expect("Не удалось запустить LTV Drop");
}
