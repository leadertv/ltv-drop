use crate::cookies::{with_login, Jar};
use crate::process::{command, run, STOP};
use crate::source::{resolved, source, Source};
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
    #[serde(default)]
    pub silent: bool,
    #[serde(default)]
    pub used_cookies: bool,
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
fn valid_format(id: &str) -> bool {
    id.len() <= 96
        && id
            .as_bytes()
            .first()
            .is_some_and(|c| c.is_ascii_alphanumeric())
        && id
            .bytes()
            .all(|ch| ch.is_ascii_alphanumeric() || b"_-.".contains(&ch))
        && !matches!(
            id,
            "all"
                | "mergeall"
                | "best"
                | "worst"
                | "bestaudio"
                | "bestvideo"
                | "allvideo"
                | "allaudio"
        )
}
fn downloader(tools: &Path, site: &Source, cookies: Option<&Path>) -> Command {
    let mut c = command(tools, "yt-dlp.exe");
    c.args([
        "--ignore-config",
        "--no-plugin-dirs",
        "--no-playlist",
        "--playlist-end",
        "1",
        "--use-extractors",
        site.extractors,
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
        // The native downloader assembles HLS/DASH fragments in sequence.
        // Never silently deliver an incomplete file if a fragment is missing.
        "--fragment-retries",
        "5",
        "--abort-on-unavailable-fragments",
        "--extractor-args",
        "youtube:lang=ru",
        "--ffmpeg-location",
    ])
    .arg(tools);
    if let Some(path) = cookies {
        c.args(["--no-cache-dir", "--cookies"]).arg(path);
    }
    c
}
pub fn inspect(
    tools: &Path,
    id: &str,
    stop: &AtomicBool,
    jar: Option<&Jar>,
) -> Result<Value, String> {
    let site = source(id)?;
    let (data, used) = with_login(site.site, jar, false, |path| {
        let mut cmd = downloader(tools, &site, path);
        cmd.args(["--dump-single-json", "--", &site.url]);
        let mut data = zeroize::Zeroizing::new(String::new());
        run(cmd, stop, 120, |line| data.push_str(line))?;
        Ok(data)
    })
    .map_err(|e| format!("{} · {e}", site.site))?;
    let info: Value = serde_json::from_str(&data)
        .map_err(|_| format!("Не удалось прочитать ответ {}.", site.site))?;
    let mut result = metadata(&site, id, &info)?;
    result["usedCookies"] = json!(used);
    Ok(result)
}

fn metadata(site: &Source, id: &str, info: &Value) -> Result<Value, String> {
    if info["entries"].is_array()
        || matches!(info["_type"].as_str(), Some("playlist" | "multi_video"))
    {
        return Err("Это подборка или карусель. Вставь ссылку на отдельное видео.".into());
    }
    if info["is_live"] == true || info["live_status"] == "is_upcoming" {
        return Err("Эфир ещё идёт или пока не начался. Добавь его после завершения.".into());
    }
    let mut streams = vec![];
    for f in info["formats"].as_array().into_iter().flatten() {
        let protocol = f["protocol"].as_str().unwrap_or_default();
        let segmented = matches!(protocol, "m3u8_native" | "m3u8" | "http_dash_segments");
        if f["has_drm"] == true
            || !(protocol == "https" || (site.site != "YouTube" && segmented))
            || matches!(f["vcodec"].as_str(), Some("images" | "image"))
            || !f["format_id"].as_str().is_some_and(valid_format)
        {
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
        // A direct MP4 or multiplexed HLS stream may omit codec names or
        // resolution. A literal "none" denotes an explicitly absent track.
        if item["vcodec"].is_null() {
            item["vcodec"] = json!(if matches!(
                item["ext"].as_str(),
                Some("m4a" | "mp3" | "aac" | "opus" | "ogg" | "wav")
            ) {
                "none"
            } else {
                "unknown"
            });
        }
        if item["acodec"].is_null() {
            item["acodec"] = json!("unknown");
        }
        if item["vcodec"] == "none" && item["acodec"] == "none" {
            continue;
        }
        streams.push(item);
    }
    if streams.is_empty() {
        return Err("Нет доступных дорожек. Обнови yt-dlp в настройках и проверь ссылку.".into());
    }
    let id = resolved(id, info["id"].as_str());
    let thumbnail = info["thumbnail"]
        .as_str()
        .filter(|url| url.starts_with("https://") && url.len() < 8192);
    let title = info["title"]
        .as_str()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or(site.site);
    Ok(
        json!({"id":id,"title":title,"author":info["channel"].as_str().or(info["uploader"].as_str()).unwrap_or(site.site),
        "thumbnail":thumbnail,"duration":info["duration"].as_f64().unwrap_or_default().ceil(),"formats":streams}),
    )
}
fn validate(req: &Request) -> Result<String, String> {
    source(&req.id)?;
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
        || (req.silent && (!video || req.audio.is_some()))
        || ids.iter().any(|id| !valid_format(id))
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
    let audio = track(&info, "audio");
    if audio.is_none() && !req.silent {
        return Err("В исходнике нет звуковой дорожки.".into());
    }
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
    cmd.args(["-map_metadata", "-1", "-map_chapters", "-1"]);
    if let Some(audio) = audio {
        cmd.args(["-map", "0:a:0"]);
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
    } else {
        cmd.arg("-an");
    }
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
    if (audio.is_some() && track(&info, "audio").is_none())
        || (req.video.is_some() && track(&info, "video").is_none())
    {
        return Err("Файл не прошёл проверку дорожек.".into());
    }
    Ok(())
}

pub fn download(
    tools: &Path,
    dir: &Path,
    req: &Request,
    stop: &AtomicBool,
    jar: Option<&Jar>,
    mut notify: impl FnMut(Progress),
) -> Result<Value, String> {
    let format = validate(req)?;
    fs::create_dir_all(dir).map_err(|e| format!("Не удалось создать папку. {e}"))?;
    let work = tempfile::Builder::new()
        .prefix(".ltv-")
        .tempdir_in(dir)
        .map_err(|e| format!("Ошибка записи в папку. {e}"))?;
    let site = source(&req.id)?;
    let (source, _) = with_login(site.site, jar, req.used_cookies, |path| {
        let mut cmd = downloader(tools, &site, path);
        cmd.current_dir(work.path());
        notify(Progress {
            phase: if path.is_some() {
                "Вход с cookies"
            } else {
                "Подключение"
            },
            percent: 0.,
            speed: "",
        });
        fetch_source(cmd, &site.url, &format, req, stop, &mut notify)
    })
    .map_err(|e| format!("{} · {e}", site.site))?;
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
    save(dir, req, &file, &site)
}

fn fetch_source(
    mut cmd: Command,
    url: &str,
    format: &str,
    req: &Request,
    stop: &AtomicBool,
    notify: &mut impl FnMut(Progress),
) -> Result<PathBuf, String> {
    cmd.args([
        "--no-simulate",
        "--progress",
        "--newline",
        "--progress-delta",
        "0.3",
        "--progress-template",
        "download:LTV|%(info.format_id)s|%(progress._percent_str)s|%(progress._speed_str)s|%(progress.fragment_index)s|%(progress.fragment_count)s",
        "--print",
        "after_move:FILE|%(filepath)s",
        "-f",
        format,
        "--merge-output-format",
        "mkv",
        "-o",
        "input.%(ext)s",
        "--",
        url,
    ]);
    let mut source = PathBuf::new();
    run(cmd, stop, 86400, |s| {
        if let Some(p) = s.strip_prefix("FILE|") {
            source = PathBuf::from(p)
        }
        if let ["LTV", id, pct, speed, index, count] = s.split('|').collect::<Vec<_>>().as_slice() {
            let fragments = match (index.parse::<u32>(), count.parse::<u32>()) {
                // yt-dlp reports the number of already completed fragments.
                (Ok(n), Ok(total)) if total > 1 => Some(format!(
                    "Часть {} из {total}",
                    n.saturating_add(1).min(total)
                )),
                _ => None,
            };
            let phase = if let Some(label) = fragments.as_deref() {
                label
            } else if Some(*id) == req.video.as_deref() {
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
    Ok(source)
}

fn save(dir: &Path, req: &Request, file: &Path, site: &Source) -> Result<Value, String> {
    let section = req
        .section
        .map(|[a, b]| format!(" {a}-{b}s"))
        .unwrap_or_default();
    let title = name(&req.title, 85);
    let stem = format!(
        "{} [{}] {} {}{}",
        if title.is_empty() { site.site } else { &title },
        req.id.replace(':', "-"),
        name(&req.quality, 12),
        name(&req.language, 12),
        section
    );
    let size = fs::metadata(file).map_err(|e| e.to_string())?.len();
    // Atomically claim a new name. Never replace an existing user's file.
    for i in 0..10000 {
        let suffix = if i == 0 {
            String::new()
        } else {
            format!(" ({i})")
        };
        let dest = dir.join(format!("{}{suffix}.{}", stem.trim(), req.ext));
        match fs::hard_link(file, &dest) {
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
                    fs::File::open(file).and_then(|mut f| std::io::copy(&mut f, &mut out))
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
            silent: false,
            used_cookies: false,
            ext: "mp4".into(),
            quality: "144p".into(),
            language: "ru".into(),
            section: Some([10, 14]),
        }
    }
    #[test]
    fn offline_cookie_round_trip_with_yt_dlp() {
        // Feed the real executable a local info file. Simulation never fetches the media.
        let t = Path::new(env!("CARGO_MANIFEST_DIR")).join("resources");
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("cookies.txt");
        let sample="# Netscape HTTP Cookie File\n.youtube.com\tTRUE\t/\tTRUE\t0\tLTV_TEST_ONLY\tfictional\n";
        fs::write(&path, sample).unwrap();
        let jar = Jar::read(&path).unwrap();
        let info = temp.path().join("sample.info.json");
        fs::write(&info,serde_json::to_vec(&json!({
            "id":"offline","title":"Sample","extractor":"test","extractor_key":"Test",
            "webpage_url":"https://www.youtube.com/","url":"https://www.youtube.com/never-requested.mp4",
            "ext":"mp4","format_id":"1","protocol":"https","vcodec":"h264","acodec":"aac"
        })).unwrap()).unwrap();
        let site = source("6tosaJKnzHc").unwrap();
        let mut copy = PathBuf::new();
        let mut output = String::new();
        with_login(site.site, Some(&jar), true, |file| {
            copy = file.unwrap().to_owned();
            let mut cmd = downloader(&t, &site, file);
            cmd.current_dir(temp.path())
                .args(["--simulate", "--print", "id", "--load-info-json"])
                .arg(&info);
            assert!(!cmd
                .get_args()
                .any(|arg| arg == path || arg.to_string_lossy().contains("fictional")));
            run(cmd, &AtomicBool::new(false), 30, |s| output.push_str(s))?;
            let after = fs::read_to_string(&copy).unwrap();
            assert!(after.contains("LTV_TEST_ONLY") && after.contains("yt-dlp"));
            Ok(())
        })
        .unwrap();
        assert_eq!(output, "offline");
        assert!(!copy.exists());
        assert_eq!(fs::read_to_string(path).unwrap(), sample);
    }
    #[test]
    fn check_requests() {
        let mut r = sample();
        assert_eq!(validate(&r).unwrap(), "160+140-1");
        assert!(source("https://x.y").is_err());
        assert_eq!(name("../hello:?*", 99), "hello");
        r.video = Some("137/other".into());
        assert!(validate(&r).is_err());
        r = sample();
        r.ext = "../bat".into();
        assert!(validate(&r).is_err());
        r = sample();
        r.section = Some([100, 30]);
        assert!(validate(&r).is_err());
        r = sample();
        for id in [
            "-o",
            "all",
            "137+140",
            "0,1",
            "best",
            "[ext=mp4]",
            "...",
            "-",
            "http://x",
        ] {
            r.video = Some(id.into());
            assert!(validate(&r).is_err());
        }
        r.video = Some("default-662-0".into());
        r.silent = true;
        assert!(validate(&r).is_err());
        r.audio = None;
        assert_eq!(validate(&r).unwrap(), "default-662-0");
    }

    #[test]
    fn public_single_video_metadata() {
        let id = "vk:-1_123";
        let site = source(id).unwrap();
        let mut data = json!({"duration":1.5,"thumbnail":"file:///bad","formats":[
            {"format_id":"default-662-0","ext":"mp4","protocol":"m3u8_native"},
            {"format_id":"dash_sep-10","ext":"m4a","protocol":"http_dash_segments","acodec":"aac"},
            {"format_id":"audio","protocol":"https","vcodec":"none","acodec":"mp3"},
            {"format_id":"bad","protocol":"https","has_drm":true},
            {"format_id":"slide","protocol":"https","vcodec":"images"},
            {"format_id":"err","protocol":"file"},
            {"format_id":"1+2","protocol":"https"}
        ]});
        let m = metadata(&site, id, &data).unwrap();
        assert_eq!(m["formats"].as_array().unwrap().len(), 3);
        assert_eq!(m["formats"][0]["vcodec"], "unknown");
        assert_eq!(m["formats"][1]["vcodec"], "none");
        assert!(m["thumbnail"].is_null());
        assert_eq!(m["duration"], 2.);
        data["is_live"] = json!(true);
        assert!(metadata(&site, id, &data).is_err());
        data["is_live"] = json!(false);
        data["entries"] = json!([]);
        assert!(metadata(&site, id, &data).is_err());
    }

    // Run the same TypeScript selector as the UI against fresh extractor data.
    fn check_public_video(id: &str, silent: bool, ext: &str) {
        use std::{os::windows::process::CommandExt, process::Stdio};
        let root = Path::new(env!("CARGO_MANIFEST_DIR"));
        let t = root.join("resources");
        let out = tempfile::tempdir().unwrap();
        let stop = AtomicBool::new(false);
        let meta = inspect(&t, id, &stop, None).unwrap();
        let mut select = Command::new("node")
            .current_dir(root.parent().unwrap())
            .args([
                "--experimental-strip-types",
                "--input-type=module",
                "-e",
                r#"
                import {choose} from './src/media.ts';
                import {readFileSync} from 'node:fs';
                const ext=process.argv[1];
                const {request}=choose(JSON.parse(readFileSync(0,'utf8')),
                    {mode:ext==='mp4'?'edit':'audio',ext,quality:720,language:'',section:null});
                console.log(JSON.stringify(request));
            "#,
                ext,
            ])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .creation_flags(crate::process::HIDDEN)
            .spawn()
            .unwrap();
        serde_json::to_writer(select.stdin.take().unwrap(), &meta).unwrap();
        let result = select.wait_with_output().unwrap();
        assert!(result.status.success());
        let req: Request = serde_json::from_slice(&result.stdout).unwrap();
        println!(
            "{id} {ext} selected {:?} + {:?}, silent {}",
            req.video, req.audio, req.silent
        );
        assert_eq!(req.silent, silent);
        let mut part = String::new();
        let saved = download(&t, out.path(), &req, &stop, None, |p| {
            if p.phase.starts_with("Часть ") {
                part = p.phase.into()
            }
        })
        .unwrap();
        assert_eq!(fs::read_dir(out.path()).unwrap().count(), 1);
        let path = Path::new(saved["path"].as_str().unwrap());
        let info = probe(&t, path, &stop).unwrap();
        println!("{id} {ext} {part} {info}");
        assert_eq!(track(&info, "video"), (ext == "mp4").then_some("h264"));
        assert_eq!(track(&info, "audio"), (!silent).then_some("aac"));
        let seconds = info["format"]["duration"]
            .as_str()
            .unwrap()
            .parse::<f64>()
            .unwrap();
        assert!(seconds > 0.);
        if let Some(duration) = meta["duration"].as_f64().filter(|d| *d > 0.) {
            assert!(
                (seconds - duration).abs() < 2.,
                "expected {duration}, got {seconds}"
            );
        }
        if id.starts_with("rutube:") {
            assert!(!part.is_empty())
        }
        let mut decode = command(&t, "ffmpeg.exe");
        decode
            .args(["-nostdin", "-v", "error", "-xerror", "-i"])
            .arg(path)
            .args(["-f", "null", "-"]);
        run(decode, &stop, 120, |_| {}).unwrap();
    }
    #[test]
    #[ignore = "public HLS sample"]
    fn rutube() {
        check_public_video("rutube:3eac3b4561676c17df9132a9a1e62e3e", false, "mp4")
    }
    #[test]
    #[ignore = "public HLS audio sample"]
    fn rutube_audio() {
        check_public_video("rutube:3eac3b4561676c17df9132a9a1e62e3e", false, "m4a")
    }
    #[test]
    #[ignore = "public VK sample"]
    fn vk() {
        check_public_video("vk:205387401_165548505", false, "mp4")
    }
    #[test]
    #[ignore = "public TikTok sample"]
    fn tiktok() {
        check_public_video("tiktok:7047596209028074758", false, "mp4")
    }
    #[test]
    #[ignore = "public TikTok audio mix"]
    fn tiktok_audio() {
        check_public_video("tiktok:7047596209028074758", false, "m4a")
    }
    #[test]
    #[ignore = "public VK clip"]
    fn vk_clip() {
        check_public_video("vk:30014565_456240946", false, "mp4")
    }
    #[test]
    #[ignore = "public Reel"]
    fn instagram() {
        check_public_video("instagram:CDUMkliABpa", false, "mp4")
    }
    #[test]
    #[ignore = "public silent video"]
    fn instagram_silent() {
        check_public_video("instagram:Chunk8-jurw", true, "mp4")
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
        let meta = inspect(&t, &r.id, &stop, None).unwrap();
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
        let file = download(&t, out.path(), &r, &stop, None, |p| {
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
