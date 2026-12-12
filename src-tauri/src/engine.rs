use crate::process::{command, run, STOP};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
    sync::atomic::{AtomicBool, Ordering},
};

#[derive(Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Request {
    pub id: String,
    pub title: String,
    pub video: Option<String>,
    pub audio: Option<String>,
    pub ext: String,
    pub quality: String,
    pub language: String,
    pub section: Option<[u32; 2]>,
}
#[derive(Clone, Serialize)]
pub struct Progress<'a> {
    pub phase: &'a str,
    pub percent: f32,
    pub speed: &'a str,
}
fn valid_id(id: &str) -> bool {
    id.len() == 11
        && id
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"_-".contains(&c))
}
fn url(id: &str) -> Result<String, String> {
    if !valid_id(id) {
        return Err("Проверь ссылку на YouTube.".into());
    }
    Ok(format!("https://www.youtube.com/watch?v={id}"))
}
fn downloader(tools: &Path) -> Command {
    let mut c = command(tools, "yt-dlp.exe");
    c.args([
        "--ignore-config",
        "--no-plugin-dirs",
        "--no-playlist",
        "--no-warnings",
        "--no-colors",
        "--encoding",
        "utf-8",
        "--socket-timeout",
        "18",
        "--retries",
        "3",
        "--extractor-retries",
        "2",
        "--extractor-args",
        "youtube:lang=ru",
        "--ffmpeg-location",
    ])
    .arg(tools);
    c
}
pub fn inspect(tools: &Path, id: &str, stop: &AtomicBool) -> Result<Value, String> {
    let mut cmd = downloader(tools);
    cmd.args(["--dump-single-json", "--", &url(id)?]);
    let mut data = String::new();
    run(cmd, stop, 120, |line| data.push_str(line))?;
    let info: Value =
        serde_json::from_str(&data).map_err(|_| "Не удалось прочитать ответ YouTube.")?;
    if info["is_live"] == true || info["live_status"] == "is_upcoming" {
        return Err("Эфир ещё идёт или пока не начался. Добавь его после завершения.".into());
    }
    let mut streams = vec![];
    for f in info["formats"].as_array().into_iter().flatten() {
        if f["has_drm"] == true || f["protocol"] != "https" || f["vcodec"] == "images" {
            continue;
        }
        let mut item = json!({});
        for field in [
            "format_id",
            "ext",
            "height",
            "width",
            "fps",
            "vcodec",
            "acodec",
            "filesize",
            "filesize_approx",
            "tbr",
            "abr",
            "language",
            "language_preference",
            "dynamic_range",
            "format_note",
        ] {
            item[field] = f[field].clone()
        }
        streams.push(item);
    }
    if streams.is_empty() {
        return Err("Нет доступных дорожек. Обнови yt-dlp в настройках и проверь ссылку.".into());
    }
    Ok(
        json!({"id":id,"title":info["title"],"author":info["channel"].as_str().or(info["uploader"].as_str()).unwrap_or("YouTube"),
        "duration":info["duration"].as_f64().unwrap_or_default().floor(),"formats":streams}),
    )
}
fn validate(req: &Request) -> Result<String, String> {
    url(&req.id)?;
    let audio_only = matches!(req.ext.as_str(), "wav" | "m4a" | "mp3" | "opus");
    let video = matches!(req.ext.as_str(), "mp4" | "mov" | "mkv" | "webm");
    let ids: Vec<&str> = req
        .video
        .iter()
        .chain(req.audio.iter())
        .map(String::as_str)
        .collect();
    if (!video && !audio_only)
        || video != req.video.is_some()
        || ids.is_empty()
        || ids.iter().any(|id| {
            id.len() > 40
                || id.is_empty()
                || !id.starts_with(|c: char| c.is_ascii_digit())
                || !id
                    .bytes()
                    .all(|ch| ch.is_ascii_alphanumeric() || b"_-.".contains(&ch))
        })
    {
        return Err("Недопустимый формат дорожки.".into());
    }
    if let Some([a, b]) = req.section {
        if a >= b || b > 604800 || matches!(req.ext.as_str(), "mkv" | "webm") {
            return Err("Проверь границы фрагмента и режим.".into());
        }
    }
    Ok(ids.join("+"))
}
fn name(value: &str, limit: usize) -> String {
    let clean: String = value
        .chars()
        .take(limit)
        .map(|c| {
            if c.is_control() || r#"<>:"/\|?*"#.contains(c) {
                ' '
            } else {
                c
            }
        })
        .collect();
    clean
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .trim_matches([' ', '.'])
        .to_string()
}

fn probe(tools: &Path, input: &Path, stop: &AtomicBool) -> Result<Value, String> {
    let mut cmd = command(tools, "ffprobe.exe");
    cmd.args([
        "-v",
        "error",
        "-show_entries",
        "stream=codec_type,codec_name,height,width:format=duration",
        "-of",
        "json",
    ])
    .arg(input);
    let mut body = String::new();
    run(cmd, stop, 60, |s| body.push_str(s))?;
    serde_json::from_str(&body).map_err(|_| "Не удалось проверить файл.".to_owned())
}
fn track<'a>(info: &'a Value, kind: &str) -> Option<&'a str> {
    info["streams"]
        .as_array()?
        .iter()
        .find(|f| f["codec_type"] == kind)?["codec_name"]
        .as_str()
}
fn convert(
    tools: &Path,
    input: &Path,
    output: &Path,
    req: &Request,
    stop: &AtomicBool,
    notify: &mut impl FnMut(Progress),
) -> Result<(), String> {
    let info = probe(tools, input, stop)?;
    let audio = track(&info, "audio").ok_or("В исходнике нет звуковой дорожки.")?;
    let mut duration = info["format"]["duration"]
        .as_str()
        .and_then(|s| s.parse::<f32>().ok())
        .unwrap_or_default();
    let mut cmd = command(tools, "ffmpeg.exe");
    cmd.args([
        "-hide_banner",
        "-nostdin",
        "-loglevel",
        "error",
        "-n",
        "-progress",
        "pipe:1",
        "-nostats",
    ]);
    if let Some([start, end]) = req.section {
        if duration > 0. && start as f32 >= duration {
            return Err("Начало отрезка выходит за длину видео.".into());
        }
        cmd.arg("-ss").arg(start.to_string());
        duration = (end - start) as f32;
    }
    cmd.arg("-i").arg(input);
    if req.section.is_some() {
        cmd.arg("-t").arg(duration.to_string());
    }
    let raw = matches!(req.ext.as_str(), "mkv" | "webm");
    let mut encode = false;
    if req.video.is_some() {
        let src = track(&info, "video").ok_or("В исходнике нет видеодорожки.")?;
        cmd.args(["-map", "0:v:0"]);
        if raw || (src == "h264" && req.section.is_none()) {
            cmd.args(["-c:v", "copy"]);
        } else {
            cmd.args([
                "-c:v", "libx264", "-preset", "veryfast", "-crf", "18", "-pix_fmt", "yuv420p",
            ]);
            encode = true;
        }
    }
    cmd.args([
        "-map",
        "0:a:0",
        "-map_metadata",
        "-1",
        "-map_chapters",
        "-1",
    ]);
    match req.ext.as_str() {
        "mp3" => {
            cmd.args(["-c:a", "libmp3lame", "-q:a", "2"]);
            encode = true
        }
        "wav" => {
            cmd.args(["-c:a", "pcm_s16le", "-ar", "48000"]);
            encode = true
        }
        "opus" if audio != "opus" || req.section.is_some() => {
            cmd.args(["-c:a", "libopus", "-b:a", "160k"]);
            encode = true
        }
        _ if raw || (req.section.is_none() && (audio == "aac" || req.ext == "opus")) => {
            cmd.args(["-c:a", "copy"]);
        }
        _ => {
            cmd.args(["-c:a", "aac", "-b:a", "192k"]);
            encode = true
        }
    };
    if matches!(req.ext.as_str(), "mp4" | "mov" | "m4a") {
        cmd.args(["-movflags", "+faststart"]);
    }
    cmd.arg(output);
    let phase = if encode {
        "Кодирование"
    } else {
        "Сборка файла"
    };
    notify(Progress {
        phase,
        percent: 0.,
        speed: "",
    });
    run(cmd, stop, 86400, |s| {
        if let Some(us) = s
            .strip_prefix("out_time_us=")
            .and_then(|v| v.parse::<f32>().ok())
        {
            notify(Progress {
                phase,
                percent: (us / 10000. / duration.max(0.01)).clamp(0., 99.),
                speed: "",
            });
        }
    })?;
    let info = probe(tools, output, stop)?;
    if track(&info, "audio").is_none() || (req.video.is_some() && track(&info, "video").is_none()) {
        return Err("Файл не прошёл проверку дорожек.".into());
    }
    Ok(())
}

pub fn download(
    tools: &Path,
    dir: &Path,
    req: &Request,
    stop: &AtomicBool,
    mut notify: impl FnMut(Progress),
) -> Result<Value, String> {
    let format = validate(req)?;
    fs::create_dir_all(dir).map_err(|e| format!("Не удалось создать папку. {e}"))?;
    let work = tempfile::Builder::new()
        .prefix(".ltv-")
        .tempdir_in(dir)
        .map_err(|e| format!("Ошибка записи в папку. {e}"))?;
    let mut cmd = downloader(tools);
    cmd.current_dir(work.path());
    cmd.args([
        "--no-simulate",
        "--progress",
        "--newline",
        "--progress-delta",
        "0.3",
        "--progress-template",
        "download:LTV|%(info.format_id)s|%(progress._percent_str)s|%(progress._speed_str)s",
        "--print",
        "after_move:FILE|%(filepath)s",
        "-f",
        &format,
        "--merge-output-format",
        "mkv",
        "-o",
        "input.%(ext)s",
        "--",
        &url(&req.id)?,
    ]);
    let mut source = PathBuf::new();
    notify(Progress {
        phase: "Подключение",
        percent: 0.,
        speed: "",
    });
    run(cmd, stop, 86400, |s| {
        if let Some(p) = s.strip_prefix("FILE|") {
            source = PathBuf::from(p)
        }
        if let ["LTV", id, pct, speed] = s.split('|').collect::<Vec<_>>().as_slice() {
            let phase = if Some(*id) == req.video.as_deref() {
                "Загрузка видео"
            } else {
                "Загрузка звука"
            };
            let percent = pct
                .trim()
                .trim_end_matches('%')
                .parse::<f32>()
                .unwrap_or_default()
                .clamp(0., 100.);
            notify(Progress {
                phase,
                percent,
                speed: if *speed == "NA" { "" } else { speed.trim() },
            });
        }
    })?;
    if !source.is_file()
        || source.parent().and_then(|p| p.canonicalize().ok()) != work.path().canonicalize().ok()
    {
        return Err("Загрузчик не вернул готовый файл.".into());
    }
    let file = work.path().join(format!("ready.{}", req.ext));
    convert(tools, &source, &file, req, stop, &mut notify)?;
    if stop.load(Ordering::Acquire) {
        return Err(STOP.into());
    }
    let section = req
        .section
        .map(|[a, b]| format!(" {a}-{b}s"))
        .unwrap_or_default();
    let title = name(&req.title, 85);
    let stem = format!(
        "{} [{}] {} {}{}",
        if title.is_empty() { "YouTube" } else { &title },
        req.id,
        name(&req.quality, 12),
        name(&req.language, 12),
        section
    );
    let size = fs::metadata(&file).map_err(|e| e.to_string())?.len();
    // Atomically claim a new name. Never replace an existing user's file.
    for i in 0..10000 {
        let suffix = if i == 0 {
            String::new()
        } else {
            format!(" ({i})")
        };
        let dest = dir.join(format!("{}{suffix}.{}", stem.trim(), req.ext));
        match fs::hard_link(&file, &dest) {
            Ok(()) => (),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(_) => {
                let mut out = match fs::OpenOptions::new()
                    .write(true)
                    .create_new(true)
                    .open(&dest)
                {
                    Ok(f) => f,
                    Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
                    Err(e) => return Err(e.to_string()),
                };
                if let Err(e) =
                    fs::File::open(&file).and_then(|mut f| std::io::copy(&mut f, &mut out))
                {
                    drop(out);
                    let _ = fs::remove_file(&dest);
                    return Err(e.to_string());
                }
            }
        }
        return Ok(json!({"path":dest,"bytes":size}));
    }
    Err("Выбери другую папку для сохранения.".into())
}
pub fn update(tools: &Path) -> Result<String, String> {
    let mut cmd = command(tools, "yt-dlp.exe");
    cmd.args([
        "--ignore-config",
        "--no-plugin-dirs",
        "--encoding",
        "utf-8",
        "--update",
    ]);
    run(cmd, &AtomicBool::new(false), 300, |_| {})?;
    version(tools)
}
pub fn version(tools: &Path) -> Result<String, String> {
    let mut cmd = command(tools, "yt-dlp.exe");
    cmd.args(["--ignore-config", "--version"]);
    let mut v = String::new();
    run(cmd, &AtomicBool::new(false), 25, |s| v = s.into())?;
    Ok(v)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn sample() -> Request {
        Request {
            id: "6tosaJKnzHc".into(),
            title: "Тест / Монтаж".into(),
            video: Some("160".into()),
            audio: Some("140-1".into()),
            ext: "mp4".into(),
            quality: "144p".into(),
            language: "ru".into(),
            section: Some([10, 14]),
        }
    }
    #[test]
    fn check_requests() {
        let mut r = sample();
        assert_eq!(validate(&r).unwrap(), "160+140-1");
        assert!(url("https://x.y").is_err());
        assert_eq!(name("../hello:?*", 99), "hello");
        r.video = Some("137/other".into());
        assert!(validate(&r).is_err());
        r = sample();
        r.ext = "../bat".into();
        assert!(validate(&r).is_err());
        r = sample();
        r.section = Some([100, 30]);
        assert!(validate(&r).is_err());
    }
    #[test]
    fn export_formats() {
        let t = Path::new(env!("CARGO_MANIFEST_DIR")).join("resources");
        let out = tempfile::tempdir().unwrap();
        let stop = AtomicBool::new(false);
        for (src, vc, ac, extensions) in [
            (
                "sample.mkv",
                "libx264",
                "aac",
                &["mp4", "mov", "mkv", "mp3", "m4a", "wav", "opus"][..],
            ),
            (
                "sample.webm",
                "libvpx-vp9",
                "libopus",
                &["webm", "mp4", "opus"][..],
            ),
        ] {
            let input = out.path().join(src);
            let mut cmd = command(&t, "ffmpeg.exe");
            cmd.args([
                "-v",
                "error",
                "-f",
                "lavfi",
                "-i",
                "color=size=128x72:duration=1",
                "-f",
                "lavfi",
                "-i",
                "anullsrc=sample_rate=48000:duration=1",
                "-c:v",
                vc,
                "-c:a",
                ac,
            ])
            .arg(&input);
            run(cmd, &stop, 30, |_| {}).unwrap();
            for ext in extensions {
                let mut r = sample();
                r.ext = ext.to_string();
                r.section = None;
                if matches!(*ext, "opus" | "mp3" | "m4a" | "wav") {
                    r.video = None
                }
                let output = out.path().join(format!("{src}.{ext}"));
                convert(&t, &input, &output, &r, &stop, &mut |_| {}).unwrap();
                let info = probe(&t, &output, &stop).unwrap();
                assert_eq!(track(&info, "video").is_some(), r.video.is_some());
                assert!(track(&info, "audio").is_some());
                if *ext == "mp4" {
                    assert_eq!(track(&info, "video"), Some("h264"));
                    assert_eq!(track(&info, "audio"), Some("aac"))
                }
            }
        }
    }
    #[test]
    #[ignore = "online integration test with a public LeadER TV video"]
    fn youtube() {
        let t = Path::new(env!("CARGO_MANIFEST_DIR")).join("resources");
        let out = tempfile::tempdir().unwrap();
        let stop = AtomicBool::new(false);
        let mut r = sample();
        let meta = inspect(&t, &r.id, &stop).unwrap();
        assert!(meta["formats"].as_array().unwrap().len() > 1);
        let formats = meta["formats"].as_array().unwrap();
        r.audio = Some(
            formats
                .iter()
                .find(|f| {
                    f["ext"] == "m4a"
                        && f["language"] == "ru"
                        && f["format_id"].as_str().unwrap_or("").starts_with("140")
                })
                .unwrap()["format_id"]
                .as_str()
                .unwrap()
                .to_string(),
        );
        r.title = meta["title"].as_str().unwrap().to_string();
        let file = download(&t, out.path(), &r, &stop, |p| {
            println!("{} {}", p.phase, p.percent)
        })
        .unwrap();
        let path = Path::new(file["path"].as_str().unwrap());
        let meta = probe(&t, path, &stop).unwrap();
        assert_eq!(track(&meta, "audio"), Some("aac"));
        assert_eq!(track(&meta, "video"), Some("h264"));
        assert!(
            (meta["format"]["duration"]
                .as_str()
                .unwrap()
                .parse::<f32>()
                .unwrap()
                - 4.)
                .abs()
                < 0.2
        );
        println!("{}", meta);
    }
}
