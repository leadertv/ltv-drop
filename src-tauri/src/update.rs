use ring::{digest, signature};
use semver::Version;
use serde::Deserialize;
use std::{
    collections::HashSet,
    fs::{self, File},
    io::{self, Read, Write},
    os::windows::fs::MetadataExt,
    path::{Path, PathBuf},
    process::Command,
    time::Duration,
};

const REPO: &str = "leadertv/ltv-drop";
const APP: &str = "LTV Drop.exe";
const MAX_ZIP: u64 = 512 * 1024 * 1024;
const MAX_EXPANDED: u64 = 1024 * 1024 * 1024;
const NETWORK: &str = "Не удалось связаться с GitHub. Проверь подключение и повтори попытку.";
const INVALID: &str = "Пакет обновления повреждён или не подходит для LTV Drop.";
const DISK: &str = "Не удалось записать обновление. Проверь свободное место и права на папку.";

#[derive(Deserialize)]
struct Asset {
    name: String,
    size: u64,
}

#[derive(Deserialize)]
struct Release {
    tag_name: String,
    draft: bool,
    prerelease: bool,
    assets: Vec<Asset>,
}

fn get(url: &str, seconds: u64) -> Result<impl Read, String> {
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .user_agent(concat!("LTV-Drop/", env!("CARGO_PKG_VERSION")))
        .https_only(true)
        .timeout_connect(Some(Duration::from_secs(8)))
        .timeout_global(Some(Duration::from_secs(seconds)))
        .build()
        .into();
    let response = agent.get(url).call().map_err(|e| match e {
        ureq::Error::StatusCode(403 | 429) => "GitHub ограничил число запросов. Попробуй позже.",
        ureq::Error::StatusCode(404) => "Выпуск пока недоступен на GitHub.",
        _ => NETWORK,
    })?;
    Ok(response.into_body().into_reader())
}

fn latest(repo: &str) -> Result<Release, String> {
    let reader = get(
        &format!("https://api.github.com/repos/{repo}/releases/latest"),
        18,
    )?;
    let release: Release = serde_json::from_reader(reader.take(2 * 1024 * 1024))
        .map_err(|_| "GitHub вернул неполные данные о выпуске.")?;
    if release.draft || release.prerelease {
        return Err("Стабильная версия пока недоступна.".into());
    }
    Ok(release)
}

fn engine_number(s: &str) -> Option<[u32; 3]> {
    let mut parts = s.split('.');
    let mut result = [0; 3];
    for n in &mut result {
        *n = parts.next()?.parse().ok()?;
    }
    parts.next().is_none().then_some(result)
}

pub fn engine_check(current: &str) -> Result<Option<String>, String> {
    let tag = latest("yt-dlp/yt-dlp")?.tag_name;
    let parse = |s: &str| engine_number(s).ok_or("Не удалось сравнить версии yt-dlp.");
    Ok((parse(&tag)? > parse(current)?).then_some(tag))
}

fn app_version(tag: &str) -> Result<Version, String> {
    let version = Version::parse(tag.strip_prefix('v').ok_or(INVALID)?).map_err(|_| INVALID)?;
    if !version.pre.is_empty() || !version.build.is_empty() {
        return Err(INVALID.into());
    }
    Ok(version)
}

fn archive_name(version: &Version) -> String {
    format!("LTV-Drop-{version}-win64-portable.zip")
}

fn zip_size(release: &Release, name: &str) -> Result<u64, String> {
    if !release
        .assets
        .iter()
        .any(|a| a.name == format!("{name}.sig") && a.size == 64)
    {
        return Err("У выпуска нет подписи. Открой страницу релиза на GitHub.".into());
    }
    release
        .assets
        .iter()
        .find(|a| a.name == name && (1..=MAX_ZIP).contains(&a.size))
        .map(|a| a.size)
        .ok_or_else(|| INVALID.into())
}

pub fn check() -> Result<Option<String>, String> {
    let release = latest(REPO)?;
    let version = app_version(&release.tag_name)?;
    if version <= Version::parse(env!("CARGO_PKG_VERSION")).unwrap() {
        return Ok(None);
    }
    zip_size(&release, &archive_name(&version))?;
    Ok(Some(version.to_string()))
}

fn hex(data: &[u8]) -> String {
    data.iter().map(|b| format!("{b:02x}")).collect()
}

fn verify(name: &str, sha: &[u8], sig: &[u8]) -> Result<(), String> {
    let key = include_str!("../update.pub").trim();
    let bytes = (0..32)
        .map(|i| u8::from_str_radix(&key[i * 2..i * 2 + 2], 16).unwrap())
        .collect::<Vec<_>>();
    let message = format!("{name}\n{}\n", hex(sha));
    signature::UnparsedPublicKey::new(&signature::ED25519, bytes)
        .verify(message.as_bytes(), sig)
        .map_err(|_| "Подпись обновления не прошла проверку. Файлы программы не изменены.".into())
}

fn fetch(version: &Version, size: u64, dest: &Path, progress: impl Fn(u8)) -> Result<(), String> {
    let name = archive_name(version);
    let url = format!("https://github.com/{REPO}/releases/download/v{version}/{name}");
    let mut sig = Vec::new();
    get(&format!("{url}.sig"), 18)?
        .take(65)
        .read_to_end(&mut sig)
        .map_err(|_| NETWORK)?;
    if sig.len() != 64 {
        return Err(INVALID.into());
    }
    let mut input = get(&url, 900)?;
    let mut file = File::create_new(dest).map_err(|_| DISK)?;
    let mut hash = digest::Context::new(&digest::SHA256);
    let mut total = 0;
    let mut last = 0;
    let mut buffer = vec![0; 128 * 1024];
    loop {
        let n = input.read(&mut buffer).map_err(|_| NETWORK)?;
        if n == 0 {
            break;
        }
        total += n as u64;
        if total > size {
            return Err(INVALID.into());
        }
        file.write_all(&buffer[..n]).map_err(|_| DISK)?;
        hash.update(&buffer[..n]);
        let percent = (total * 100 / size) as u8;
        if percent != last {
            progress(percent);
            last = percent;
        }
    }
    if total != size {
        return Err(NETWORK.into());
    }
    file.sync_all().map_err(|_| DISK)?;
    verify(&name, hash.finish().as_ref(), &sig)
}

// Only known portable files can enter the installation directory. Never
// extract user-controlled paths, links or duplicate Windows filenames.
fn permitted(name: &str) -> bool {
    if matches!(name, APP | "WebView2Loader.dll" | "START.txt") {
        return true;
    }
    let Some((folder, file)) = name.split_once('/') else {
        return false;
    };
    if file.starts_with('.')
        || !file
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"._-".contains(&c))
    {
        return false;
    }
    match folder {
        "resources" => {
            matches!(
                file,
                "yt-dlp.exe" | "ffmpeg.exe" | "ffprobe.exe" | "deno.exe"
            ) || file.ends_with(".dll")
        }
        "notices" => file.ends_with(".txt"),
        _ => false,
    }
}

fn unpack(archive: &Path, version: &Version, dest: &Path) -> Result<Vec<String>, String> {
    let mut zip =
        zip::ZipArchive::new(File::open(archive).map_err(|_| DISK)?).map_err(|_| INVALID)?;
    let prefix = format!("LTV-Drop-{version}-win64-portable/");
    let mut files = Vec::new();
    let mut seen = HashSet::new();
    let mut left = MAX_EXPANDED;
    if zip.len() > 256 {
        return Err(INVALID.into());
    }
    for i in 0..zip.len() {
        let mut entry = zip.by_index(i).map_err(|_| INVALID)?;
        let name = entry
            .name()
            .strip_prefix(&prefix)
            .ok_or(INVALID)?
            .to_owned();
        if !entry.is_file()
            || entry.is_symlink()
            || !permitted(&name)
            || !seen.insert(name.to_ascii_lowercase())
            || entry.size() > left
        {
            return Err(INVALID.into());
        }
        let path = dest.join(&name);
        fs::create_dir_all(path.parent().unwrap()).map_err(|_| DISK)?;
        let mut out = File::create_new(path).map_err(|_| DISK)?;
        let size = entry.size();
        if io::copy(&mut entry.by_ref().take(size + 1), &mut out).map_err(|_| DISK)? != size {
            return Err(INVALID.into());
        }
        left -= size;
        files.push(name);
    }
    for f in [
        APP,
        "START.txt",
        "resources/yt-dlp.exe",
        "resources/ffmpeg.exe",
        "resources/ffprobe.exe",
        "resources/deno.exe",
    ] {
        if !files.iter().any(|n| n == f) {
            return Err(INVALID.into());
        }
    }
    Ok(files)
}

fn same(a: &Path, b: &Path) -> io::Result<bool> {
    if !a.exists() || a.metadata()?.len() != b.metadata()?.len() {
        return Ok(false);
    }
    let mut first = File::open(a)?;
    let mut second = File::open(b)?;
    let (mut x, mut y) = (vec![0; 65536], vec![0; 65536]);
    loop {
        let n = first.read(&mut x)?;
        if n == 0 {
            return Ok(true);
        }
        second.read_exact(&mut y[..n])?;
        if x[..n] != y[..n] {
            return Ok(false);
        }
    }
}

pub fn portable() -> bool {
    std::env::current_exe().ok().is_some_and(|p| {
        p.file_name().is_some_and(|n| n == APP) && p.with_file_name("START.txt").is_file()
    })
}

fn replace_files(
    root: &Path,
    stage: &Path,
    backup: &Path,
    files: &[String],
    finish: impl FnOnce() -> io::Result<()>,
) -> Result<(), String> {
    let mut changed: Vec<(PathBuf, Option<PathBuf>)> = Vec::new();
    let result = (|| -> io::Result<()> {
        for dir in ["resources", "notices"] {
            if fs::symlink_metadata(root.join(dir))?.file_attributes() & 0x400 != 0 {
                return Err(io::Error::other("reparse point"));
            }
        }
        for name in files {
            if name == APP {
                continue;
            }
            let target = root.join(name);
            let new = stage.join(name);
            if same(&target, &new)? {
                continue;
            }
            if name == "resources/yt-dlp.exe" {
                let version = |dir: &Path| {
                    crate::engine::version(&dir.join("resources"))
                        .ok()
                        .and_then(|v| engine_number(&v))
                };
                if version(root) > version(stage) {
                    continue;
                }
            }
            let old = if target.exists() {
                if !target.is_file() {
                    return Err(io::Error::other("not a file"));
                }
                let old = backup.join(name);
                fs::create_dir_all(old.parent().unwrap())?;
                fs::rename(&target, &old)?;
                Some(old)
            } else {
                None
            };
            changed.push((target.clone(), old));
            fs::rename(new, target)?;
        }
        finish()
    })();
    if result.is_err() {
        let mut restored = true;
        for (target, old) in changed.into_iter().rev() {
            let undo = if let Some(old) = old {
                fs::rename(old, target)
            } else if target.exists() {
                fs::remove_file(target)
            } else {
                Ok(())
            };
            restored &= undo.is_ok();
        }
        if !restored {
            return Err("Не удалось восстановить все файлы. Скачай ZIP со страницы релиза.".into());
        }
        return Err(
            "Обновление не установлено. Закрой другие копии программы и проверь права на папку."
                .into(),
        );
    }
    Ok(())
}

pub fn install(expected: &str, progress: impl Fn(u8)) -> Result<(), String> {
    if !portable() {
        return Err("Для этой сборки скачай ZIP на странице релиза.".into());
    }
    let release = latest(REPO)?;
    let version = app_version(&release.tag_name)?;
    if version.to_string() != expected
        || version <= Version::parse(env!("CARGO_PKG_VERSION")).unwrap()
    {
        return Err("Версия изменилась. Проверь обновления ещё раз.".into());
    }
    let size = zip_size(&release, &archive_name(&version))?;
    let exe = std::env::current_exe().map_err(|_| DISK)?;
    let root = exe.parent().ok_or(DISK)?;
    let temp = tempfile::Builder::new()
        .prefix(".ltv-update-")
        .tempdir_in(root)
        .map_err(|_| DISK)?;
    let archive = temp.path().join("package.zip");
    fetch(&version, size, &archive, progress)?;
    let stage = temp.path().join("stage");
    let files = unpack(&archive, &version, &stage)?;
    let backup = temp.path().join("backup");
    fs::create_dir(&backup).map_err(|_| DISK)?;
    let original = backup.join(APP);
    fs::copy(&exe, &original).map_err(|_| DISK)?;
    let result = replace_files(root, &stage, &backup, &files, || {
        if let Err(e) = self_replace::self_replace(stage.join(APP)) {
            if !exe.exists() {
                fs::rename(&original, &exe)?;
            }
            return Err(e);
        }
        if let Err(e) = Command::new(&exe).current_dir(root).spawn() {
            fs::rename(&original, &exe)?;
            return Err(e);
        }
        Ok(())
    });
    if result.is_err()
        && (!exe.is_file()
            || backup.read_dir().is_ok_and(|entries| {
                entries.flatten().any(|entry| {
                    let path = entry.path();
                    if path.is_dir() {
                        path.read_dir()
                            .is_ok_and(|mut children| children.next().is_some())
                    } else {
                        path != original
                    }
                })
            }))
    {
        return Err(format!(
            "Сохранил резервные файлы в {}",
            temp.keep().display()
        ));
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions_and_paths() {
        assert!(app_version("v0.10.0").unwrap() > app_version("v0.9.9").unwrap());
        for bad in ["v0.3.0-beta.1", "v1.2.3+build", "1.2.3", "v1.2.3/../other"] {
            assert!(app_version(bad).is_err());
        }
        assert!(engine_number("2026.12.06") > engine_number("2026.9.20"));
        assert!(engine_number("2026.12").is_none());
        for bad in [
            "../LTV Drop.exe",
            "resources/../../x.dll",
            "notices/a:b.txt",
            r"resources/a\c.dll",
            "other.exe",
            "resources/unexpected.exe",
        ] {
            assert!(!permitted(bad));
        }
        assert!(permitted("resources/yt-dlp.exe"));
        assert!(permitted("notices/Components.txt"));
        assert!(verify("test", &[0; 32], &[0; 64]).is_err());
    }

    #[test]
    fn rollback_and_unrelated_files() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let stage = root.join("stage");
        let backup = root.join("backup");
        for base in [root, &stage] {
            fs::create_dir_all(base.join("resources")).unwrap();
            fs::create_dir_all(base.join("notices")).unwrap();
        }
        let file = "resources/test.dll";
        fs::write(root.join(file), "old").unwrap();
        fs::write(root.join("video.mp4"), "video").unwrap();
        for ok in [false, true] {
            fs::write(stage.join(file), "new").unwrap();
            fs::write(stage.join("START.txt"), "readme").unwrap();
            let result = replace_files(
                root,
                &stage,
                &backup,
                &[file.into(), "START.txt".into()],
                || {
                    if ok {
                        Ok(())
                    } else {
                        Err(io::Error::other("busy"))
                    }
                },
            );
            assert_eq!(result.is_ok(), ok);
            assert_eq!(
                fs::read_to_string(root.join(file)).unwrap(),
                if ok { "new" } else { "old" }
            );
            assert_eq!(root.join("START.txt").exists(), ok);
            assert_eq!(fs::read_to_string(root.join("video.mp4")).unwrap(), "video");
        }
    }

    #[test]
    #[ignore = "requires public GitHub access"]
    fn engine_online() {
        assert!(engine_check("2000.01.01").unwrap().is_some());
    }

    #[test]
    #[ignore = "requires a signed portable ZIP"]
    fn signed_package() {
        let v = Version::parse(env!("CARGO_PKG_VERSION")).unwrap();
        let name = archive_name(&v);
        let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("../release");
        let path = folder.join(&name);
        let signature = fs::read(folder.join(format!("{name}.sig"))).unwrap();
        let sha = digest::digest(&digest::SHA256, &fs::read(&path).unwrap());
        verify(&name, sha.as_ref(), &signature).unwrap();
        assert!(verify("other.zip", sha.as_ref(), &signature).is_err());
        assert!(verify(&name, &[0; 32], &signature).is_err());
        let dir = tempfile::tempdir().unwrap();
        let files = unpack(&path, &v, dir.path()).unwrap();
        for f in files {
            assert!(same(
                &dir.path().join(&f),
                &folder.join(name.trim_end_matches(".zip")).join(&f)
            )
            .unwrap())
        }
    }
}
