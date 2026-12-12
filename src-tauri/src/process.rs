use std::{
    io::{BufRead, BufReader, Read},
    os::windows::{io::AsRawHandle, process::CommandExt},
    path::Path,
    process::{Command, Stdio},
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    thread,
    time::{Duration, Instant},
};
use windows_sys::Win32::{
    Foundation::{CloseHandle, HANDLE},
    System::JobObjects::{
        AssignProcessToJobObject, CreateJobObjectW, JobObjectExtendedLimitInformation,
        SetInformationJobObject, JOBOBJECT_EXTENDED_LIMIT_INFORMATION,
        JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
    },
};

pub const HIDDEN: u32 = 0x08000000;
pub const STOP: &str = "Отменено";

/// A closed job also stops the nested ffmpeg and Deno processes on Windows.
struct Job(HANDLE);
impl Drop for Job {
    fn drop(&mut self) {
        unsafe {
            CloseHandle(self.0);
        }
    }
}
impl Job {
    fn new() -> Result<Self, String> {
        unsafe {
            let handle = CreateJobObjectW(std::ptr::null(), std::ptr::null());
            if handle.is_null() {
                return Err(std::io::Error::last_os_error().to_string());
            }
            let job = Self(handle);
            let mut limits = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
            limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
            if SetInformationJobObject(
                handle,
                JobObjectExtendedLimitInformation,
                (&limits as *const JOBOBJECT_EXTENDED_LIMIT_INFORMATION).cast(),
                std::mem::size_of_val(&limits) as u32,
            ) == 0
            {
                return Err(std::io::Error::last_os_error().to_string());
            }
            Ok(job)
        }
    }
}

pub const LOGIN_REQUIRED: &str = "Площадка требует вход в аккаунт.";

fn clean_error(raw: &str, private: bool) -> String {
    let l = raw.to_lowercase();
    let msg = if l.contains("http error 429")
        || l.contains("rate limit")
        || l.contains("too many requests")
    {
        "Площадка ограничила частоту запросов. Попробуй позже."
    } else if l.contains("drm protected") || l.contains("drm-protected") {
        "Видео защищено DRM. Этот формат защиты не поддерживается."
    } else if [
        "not a bot",
        "sign in",
        "login required",
        "login is required",
        "you must be logged in",
        "requires authentication",
        "please login",
        "log in",
        "not logged in",
    ]
    .iter()
    .any(|s| l.contains(s))
    {
        LOGIN_REQUIRED
    } else if l.contains("private video")
        || l.contains("members-only")
        || l.contains("private account")
    {
        "Доступ к ролику ограничен автором."
    } else if l.contains("fragment")
        && (l.contains("unavailable") || l.contains("not found") || l.contains("giving up"))
    {
        "Не удалось получить все части видео. Проверь соединение и повтори загрузку."
    } else if l.contains("unsupported url") || l.contains("no suitable extractor") {
        "Ссылка устарела или ведёт не к ролику. Открой видео и скопируй полную ссылку."
    } else if l.contains("unavailable") || l.contains("not available in your country") {
        "Видео недоступно. Проверь ссылку и доступность ролика в браузере."
    } else if l.contains("requested format") || l.contains("no video formats") {
        "Этот вариант больше не доступен. Обнови данные ролика и выбери другое качество."
    } else if l.contains("no space") || l.contains("disk full") {
        "На диске закончилось место."
    } else if l.contains("permission denied") || l.contains("access is denied") {
        "Не удалось записать файл. Выбери другую папку."
    } else if l.contains("403") || l.contains("429") || l.contains("forbidden") {
        "Площадка отклонила запрос. Попробуй позже или обнови yt-dlp в настройках."
    } else if l.contains("timeout")
        || l.contains("timed out")
        || l.contains("connection")
        || l.contains("10054")
    {
        "Соединение прервалось. Проверь доступ к сайту и повтори загрузку."
    } else {
        ""
    };
    if !msg.is_empty() {
        return msg.into();
    }
    if private || l.contains("cookie") {
        return "Не удалось выполнить запрос. Проверь доступ к видео и свой cookies.txt.".into();
    }
    let last = raw
        .lines()
        .rev()
        .map(str::trim)
        .find(|line| !line.is_empty() && !line.contains("://") && !line.contains("videoplayback"))
        .unwrap_or("Не удалось обработать файл.");
    last.trim_start_matches("ERROR: ")
        .chars()
        .take(240)
        .collect()
}

pub fn command(tools: &Path, file: &str) -> Command {
    let mut cmd = Command::new(tools.join(file));
    cmd.current_dir(tools)
        .stdin(Stdio::null())
        .creation_flags(HIDDEN);
    cmd
}

pub fn run(
    mut cmd: Command,
    cancel: &AtomicBool,
    timeout: u64,
    mut output: impl FnMut(&str),
) -> Result<(), String> {
    if cancel.load(Ordering::Acquire) {
        return Err(STOP.into());
    }
    let private = cmd.get_args().any(|arg| arg == "--cookies");
    let job = Job::new()?;
    let mut child = cmd
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| {
            format!(
                "Не удалось запустить {}. {e}",
                cmd.get_program().to_string_lossy()
            )
        })?;
    if unsafe { AssignProcessToJobObject(job.0, child.as_raw_handle()) } == 0 {
        let err = std::io::Error::last_os_error();
        let _ = child.kill();
        let _ = child.wait();
        return Err(format!("Не удалось запустить задачу. {err}"));
    }
    let stdout = child.stdout.take().unwrap();
    let stderr = child.stderr.take().unwrap();
    let (tx, rx) = mpsc::channel();
    let lines = thread::spawn(move || {
        for line in BufReader::new(stdout).lines().map_while(Result::ok) {
            if tx.send(line).is_err() {
                break;
            }
        }
    });
    let errors = thread::spawn(move || {
        let mut tail = Vec::new();
        let mut reader = BufReader::new(stderr);
        let mut buf = [0u8; 4096];
        while let Ok(n) = reader.read(&mut buf) {
            if n == 0 {
                break;
            }
            tail.extend_from_slice(&buf[..n]);
            if tail.len() > 32768 {
                tail.drain(..16384);
            }
        }
        String::from_utf8_lossy(&tail).into_owned()
    });
    let started = Instant::now();
    loop {
        while let Ok(line) = rx.try_recv() {
            output(&line)
        }
        if cancel.load(Ordering::Acquire) || started.elapsed().as_secs() > timeout {
            drop(job);
            let _ = child.wait();
            return Err(if cancel.load(Ordering::Acquire) {
                STOP.into()
            } else {
                "Сервер слишком долго не отвечает. Повтори попытку.".into()
            });
        }
        if let Some(code) = child.try_wait().map_err(|e| e.to_string())? {
            let _ = lines.join();
            for line in rx.try_iter() {
                output(&line)
            }
            let raw = errors.join().unwrap_or_default();
            if code.success() {
                return Ok(());
            }
            return Err(clean_error(&raw, private));
        }
        thread::sleep(Duration::from_millis(70));
    }
}

#[cfg(test)]
mod error_tests {
    use super::*;
    #[test]
    fn login_is_distinct_from_network_errors_and_opaque_secrets() {
        for raw in [
            "ERROR: Login required",
            "Please sign in to confirm your age",
            "You must be logged in",
        ] {
            assert_eq!(clean_error(raw, false), LOGIN_REQUIRED);
        }
        for raw in [
            "HTTP Error 429: Too many requests. Sign in",
            "HTTP Error 403: Forbidden",
            "DRM protected. Sign in",
            "Connection timed out",
            "Empty media response",
        ] {
            assert_ne!(clean_error(raw, false), LOGIN_REQUIRED);
        }
        assert!(
            !clean_error("ERROR: sensitive_fixture_data", true).contains("sensitive_fixture_data")
        );
        assert!(!clean_error("Cookie: HIDDEN_TEST", false).contains("HIDDEN_TEST"));
    }
}
