use crate::{process::LOGIN_REQUIRED, protected};
use serde::Serialize;
use std::{
    collections::BTreeMap,
    fs::{self, File},
    io::{ErrorKind, Read, Write},
    path::Path,
    sync::Arc,
    time::{SystemTime, UNIX_EPOCH},
};
use tempfile::NamedTempFile;
use zeroize::Zeroizing;

const LIMIT: u64 = 8 * 1024 * 1024;
const HEADER: &str = "# Netscape HTTP Cookie File";
const INVALID: &str =
    "Нужен cookies.txt в формате Netscape с семью полями, разделёнными табуляцией.";
const EXPIRED: &str = "Срок действия cookies истёк. Выбери свежий cookies.txt.";
const IO_ERROR: &str = "Не удалось прочитать cookies.txt. Проверь доступ к файлу.";
const TEMP_ERROR: &str = "Не удалось создать временную копию cookies.txt.";
const NEED_FILE: &str =
    "Нужен вход в аккаунт. Подключи свой cookies.txt или проверь доступ к видео в браузере.";
const REJECTED: &str =
    "Войти с этими cookies не удалось. Проверь доступ к видео и обнови cookies.txt.";

const STORE_ERROR: &str =
    "Не удалось сохранить настройки авторизации. Проверь доступ к папке данных приложения.";
const RESTORE_ERROR:&str="Windows не смогла прочитать сохранённые cookies. Выбери файл заново или удали сохранённую копию.";
const SEAL_ERROR:&str="Windows не смогла зашифровать cookies. Отключи запоминание, чтобы использовать файл до выхода.";
const SESSION_ONLY: &[u8] = b"LTV Drop session only v1";
const STORED_LIMIT: u64 = LIMIT + 64 * 1024;

// The webview gets only Status. Keep the cookie contents and source path out of IPC.
#[derive(Clone)]
pub struct Settings {
    selected: Option<Arc<Jar>>,
    enabled: bool,
    remember: bool,
    warning: Option<&'static str>,
}

#[derive(Serialize)]
pub struct Status {
    enabled: bool,
    remember: bool,
    warning: Option<&'static str>,
    sites: Vec<&'static str>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            selected: None,
            enabled: false,
            remember: true,
            warning: None,
        }
    }
}

pub enum Change {
    Replace(Jar),
    Enable(bool),
    Remember(bool),
    Forget,
}

impl Settings {
    pub fn restore(path: &Path) -> Self {
        Self::read(path).unwrap_or_else(|warning| Self {
            warning: Some(warning),
            ..Self::default()
        })
    }

    fn read(path: &Path) -> Result<Self, &'static str> {
        let file = match File::open(path) {
            Ok(file) => file,
            Err(e) if e.kind() == ErrorKind::NotFound => return Ok(Self::default()),
            Err(_) => return Err(RESTORE_ERROR),
        };
        let mut bytes = Vec::new();
        file.take(STORED_LIMIT + 1)
            .read_to_end(&mut bytes)
            .map_err(|_| RESTORE_ERROR)?;
        if bytes == SESSION_ONLY {
            return Ok(Self {
                remember: false,
                ..Self::default()
            });
        }
        if bytes.len() as u64 > STORED_LIMIT {
            return Err(RESTORE_ERROR);
        }
        let data = protected::open(&bytes).ok_or(RESTORE_ERROR)?;
        let (mode, records) = data.split_first().ok_or(RESTORE_ERROR)?;
        if *mode > 1 {
            return Err(RESTORE_ERROR);
        }
        let text = std::str::from_utf8(records).map_err(|_| RESTORE_ERROR)?;
        // Recheck the allowlist and expiration on every start.
        let jar =
            Jar::parse(text, now())
                .map_err(|e| if e == EXPIRED { EXPIRED } else { RESTORE_ERROR })?;
        Ok(Self {
            selected: Some(Arc::new(jar)),
            enabled: *mode == 1,
            ..Self::default()
        })
    }

    fn save(&self, path: &Path) -> Result<(), String> {
        let bytes =
            match (&self.selected, self.remember) {
                // Only a preference marker remains after opting out.
                (_, false) => Zeroizing::new(SESSION_ONLY.to_vec()),
                (None, true) => return match fs::remove_file(path) {
                    Ok(()) => Ok(()),
                    Err(e) if e.kind() == ErrorKind::NotFound => Ok(()),
                    _ => Err(
                        "Не удалось удалить сохранённые cookies. Проверь права на папку данных."
                            .into(),
                    ),
                },
                (Some(jar), true) => {
                    let size = HEADER.len()
                        + 2
                        + jar
                            .0
                            .values()
                            .flatten()
                            .map(|r| r.text.len() + 1)
                            .sum::<usize>();
                    let mut data = Zeroizing::new(Vec::with_capacity(size));
                    data.push(u8::from(self.enabled));
                    data.extend_from_slice(HEADER.as_bytes());
                    data.push(b'\n');
                    for row in jar.0.values().flatten() {
                        data.extend_from_slice(row.text.as_bytes());
                        data.push(b'\n');
                    }
                    protected::seal(&data).ok_or(SEAL_ERROR)?
                }
            };
        let parent = path.parent().ok_or(STORE_ERROR)?;
        fs::create_dir_all(parent).map_err(|_| STORE_ERROR)?;
        let mut tmp = NamedTempFile::new_in(parent).map_err(|_| STORE_ERROR)?;
        tmp.write_all(&bytes).map_err(|_| STORE_ERROR)?;
        tmp.as_file().sync_all().map_err(|_| STORE_ERROR)?;
        tmp.persist(path).map_err(|_| STORE_ERROR)?;
        Ok(())
    }

    pub fn apply(&mut self, path: &Path, change: Change) -> Result<Status, String> {
        // Commit to memory only after the atomic on-disk update succeeds.
        let mut next = self.clone();
        match change {
            Change::Replace(jar) => {
                next.selected = Some(Arc::new(jar));
                next.enabled = true;
            }
            Change::Enable(enable) => {
                if enable && next.selected.is_none() {
                    return Err("Сначала выбери cookies.txt.".into());
                }
                next.enabled = enable;
            }
            Change::Remember(remember) => next.remember = remember,
            Change::Forget => {
                next.selected = None;
                next.enabled = false;
            }
        }
        next.warning = None;
        next.save(path)?;
        *self = next;
        Ok(self.status())
    }

    pub fn status(&self) -> Status {
        Status {
            enabled: self.enabled,
            remember: self.remember,
            warning: self.warning,
            sites: self
                .selected
                .as_ref()
                .map(|j| j.0.keys().copied().collect())
                .unwrap_or_default(),
        }
    }

    pub fn active(&self) -> Option<Arc<Jar>> {
        if self.enabled {
            self.selected.clone()
        } else {
            None
        }
    }
}

struct Row {
    expires: u64,
    text: Zeroizing<String>,
}

pub struct Jar(BTreeMap<&'static str, Vec<Row>>);

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

fn service(domain: &str) -> Option<&'static str> {
    let domain = domain
        .strip_prefix('.')
        .unwrap_or(domain)
        .to_ascii_lowercase();
    if domain.len() > 253
        || !domain.split('.').all(|label| {
            !label.is_empty()
                && label.len() <= 63
                && label
                    .bytes()
                    .all(|c| c.is_ascii_alphanumeric() || c == b'-')
        })
    {
        return None;
    }
    let mut parts = domain.rsplit('.');
    let last = parts.next()?;
    let root = parts.next()?;
    match (root, last) {
        ("youtube", "com") => Some("YouTube"),
        ("rutube", "ru") => Some("RUTUBE"),
        ("tiktok", "com") => Some("TikTok"),
        ("instagram", "com") => Some("Instagram"),
        ("vk", "com" | "ru") | ("vkvideo", "ru") => Some("VK Видео"),
        _ => None,
    }
}

impl Jar {
    pub fn read(path: &Path) -> Result<Self, String> {
        let file = File::open(path).map_err(|_| IO_ERROR)?;
        let stat = file.metadata().map_err(|_| IO_ERROR)?;
        if !stat.is_file() {
            return Err(IO_ERROR.into());
        }
        if stat.len() > LIMIT {
            return Err("Файл больше 8 МБ. Выбери cookies.txt только для нужной площадки.".into());
        }
        let mut data = Zeroizing::new(String::with_capacity(stat.len() as usize));
        file.take(LIMIT + 1)
            .read_to_string(&mut data)
            .map_err(|_| INVALID)?;
        if data.len() as u64 > LIMIT {
            return Err("Файл больше 8 МБ. Выбери cookies.txt только для нужной площадки.".into());
        }
        Self::parse(&data, now())
    }

    fn parse(text: &str, time: u64) -> Result<Self, String> {
        let mut lines = text.trim_start_matches('\u{feff}').lines();
        if !matches!(
            lines.next().map(str::trim),
            Some(HEADER | "# HTTP Cookie File")
        ) {
            return Err(INVALID.into());
        }
        let mut jar = Self(BTreeMap::new());
        let mut expired = false;
        for line in lines {
            if line.trim().is_empty() || (line.starts_with('#') && !line.starts_with("#HttpOnly_"))
            {
                continue;
            }
            let record = line.strip_prefix("#HttpOnly_").unwrap_or(line);
            let fields: Vec<_> = record.splitn(8, '\t').collect();
            let [domain, subdomains, path, secure, expires, name, value] = fields.as_slice() else {
                return Err(INVALID.into());
            };
            let Some(site) = service(domain) else {
                continue;
            };
            if line.len() > 65536
                || !matches!(*secure, "TRUE" | "FALSE")
                || !matches!(*subdomains, "TRUE" | "FALSE")
                || domain.starts_with('.') != (*subdomains == "TRUE")
                || !path.starts_with('/')
                || name.is_empty()
                || name.contains([';', '='])
                || value.contains(';')
                || line
                    .chars()
                    .any(|c| (c.is_control() && c != '\t') || matches!(c, '\u{2028}' | '\u{2029}'))
            {
                return Err(INVALID.into());
            }
            // Both an empty expiration and 0 denote a session cookie.
            let end = if expires.is_empty() {
                0
            } else if expires.bytes().all(|c| c.is_ascii_digit()) {
                expires.parse::<u64>().map_err(|_| INVALID)?
            } else {
                return Err(INVALID.into());
            };
            if end != 0 && end <= time {
                expired = true;
                continue;
            }
            jar.0.entry(site).or_default().push(Row {
                expires: end,
                text: Zeroizing::new(line.into()),
            });
        }
        if jar.0.is_empty() {
            return Err(if expired {
                EXPIRED
            } else {
                "В cookies.txt нет записей для поддерживаемых площадок."
            }
            .into());
        }
        Ok(jar)
    }

    // yt-dlp writes its cookie jar back to --cookies. Give each invocation
    // its own copy, outside the user's downloads, and never the original.
    fn temporary(&self, site: &str, time: u64) -> Result<NamedTempFile, String> {
        let rows = self
            .0
            .get(site)
            .ok_or("В cookies.txt нет записей для этой площадки. Выбери другой файл.")?;
        let mut temp = NamedTempFile::new().map_err(|_| TEMP_ERROR)?;
        writeln!(temp, "{HEADER}").map_err(|_| TEMP_ERROR)?;
        let mut any = false;
        for row in rows
            .iter()
            .filter(|row| row.expires == 0 || row.expires > time)
        {
            writeln!(temp, "{}", row.text.as_str()).map_err(|_| TEMP_ERROR)?;
            any = true;
        }
        if !any {
            return Err(EXPIRED.into());
        }
        temp.flush().map_err(|_| TEMP_ERROR)?;
        Ok(temp)
    }
}

// Public requests stay anonymous. Only a login challenge may trigger one
// retry. An authenticated preview carries that decision to its download.
pub fn with_login<T>(
    site: &str,
    jar: Option<&Jar>,
    required: bool,
    mut request: impl FnMut(Option<&Path>) -> Result<T, String>,
) -> Result<(T, bool), String> {
    if !required {
        match request(None) {
            Err(message) if message == LOGIN_REQUIRED => {}
            result => return result.map(|value| (value, false)),
        }
    }
    let temp = jar.ok_or(NEED_FILE)?.temporary(site, now())?;
    let result = request(Some(temp.path()));
    temp.close().map_err(|_| {
        "Не удалось удалить временный файл cookies.txt. Проверь доступ к папке временных файлов."
    })?;
    result.map(|value| (value, true)).map_err(|msg| {
        if msg == LOGIN_REQUIRED {
            REJECTED.into()
        } else {
            msg
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::process::STOP;
    use std::{fs, path::PathBuf};

    const SAMPLE: &str = concat!(
        "\u{feff}# Netscape HTTP Cookie File\r\n# test fixture\r\n",
        "#HttpOnly_.youtube.com\tTRUE\t/\tTRUE\t0\tDEMO\tone\r\n",
        "www.youtube.com\tFALSE\t/\tTRUE\t1\tOLD\texpired\r\n",
        ".instagram.com\tTRUE\t/\tTRUE\t0\tDEMO\ttwo\r\n",
        ".other.example\tTRUE\t/\tTRUE\t0\tIGNORED\tthree\r\n",
        ".youtube.com.other.example\tTRUE\t/\tTRUE\t0\tFAKE\tfour\r\n"
    );

    #[test]
    fn accept_supported_domains_only() {
        for (domain, site) in [
            (".rutube.ru", "RUTUBE"),
            ("WWW.TIKTOK.COM", "TikTok"),
            ("m.vk.com", "VK Видео"),
            (".vk.ru", "VK Видео"),
            ("vkvideo.ru", "VK Видео"),
            ("youtube.com", "YouTube"),
            ("instagram.com", "Instagram"),
        ] {
            assert_eq!(service(domain), Some(site));
        }
        for domain in [
            "com",
            ".ru",
            "other-vk.com",
            "youtube.com.other.org",
            "x..tiktok.com",
            "www.youtube.com/",
            "*.youtube.com",
            "localhost",
            "instagram.com:8000",
            "google.com",
        ] {
            assert_eq!(service(domain), None);
        }
    }

    #[test]
    fn settings_expose_only_status_and_site_names() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("cookies.dpapi");
        let mut settings = Settings::default();
        assert!(settings.active().is_none());
        assert!(settings.apply(&path, Change::Enable(true)).is_err());
        settings
            .apply(&path, Change::Replace(Jar::parse(SAMPLE, 100).unwrap()))
            .unwrap();
        assert_eq!(
            serde_json::to_value(settings.status()).unwrap(),
            serde_json::json!({"enabled":true,"remember":true,"warning":null,"sites":["Instagram","YouTube"]})
        );
        settings.apply(&path, Change::Enable(false)).unwrap();
        assert!(settings.active().is_none());
        settings.apply(&path, Change::Enable(true)).unwrap();
        assert!(settings.active().is_some());
        settings.apply(&path, Change::Forget).unwrap();
        assert!(settings.status().sites.is_empty() && !settings.status().enabled);
    }

    #[test]
    fn dpapi_restart_disable_refresh_and_forget() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("local/cookies.dpapi");
        let input = dir.path().join("private-source.txt");
        fs::write(&input, SAMPLE).unwrap();
        let mut settings = Settings::restore(&path);
        assert!(!settings.status().enabled && settings.status().remember);
        settings
            .apply(&path, Change::Replace(Jar::read(&input).unwrap()))
            .unwrap();
        let on_disk = fs::read(&path).unwrap();
        for key in ["DEMO", "youtube.com", "private-source.txt", HEADER] {
            assert!(!on_disk.windows(key.len()).any(|x| x == key.as_bytes()));
        }
        let clear = protected::open(&on_disk).unwrap();
        let text = std::str::from_utf8(&clear[1..]).unwrap();
        assert!(
            text.contains("DEMO\tone")
                && !text.contains("other.example")
                && !text.contains("expired")
        );
        fs::remove_file(input).unwrap();
        drop(settings);
        let mut settings = Settings::restore(&path);
        let copy = settings
            .active()
            .unwrap()
            .temporary("Instagram", now())
            .unwrap();
        let payload = fs::read_to_string(copy.path()).unwrap();
        assert!(payload.contains("DEMO\ttwo") && !payload.contains("youtube"));
        settings.apply(&path, Change::Enable(false)).unwrap();
        let mut settings = Settings::restore(&path);
        assert!(settings.active().is_none() && settings.status().sites.len() == 2);
        settings.apply(&path, Change::Enable(true)).unwrap();
        assert!(Settings::restore(&path).active().is_some());
        let updated = Jar::parse(
            "# HTTP Cookie File\n.vk.com\tTRUE\t/\tTRUE\t0\tDEMO\tnew",
            now(),
        )
        .unwrap();
        settings.apply(&path, Change::Replace(updated)).unwrap();
        assert_eq!(Settings::restore(&path).status().sites, vec!["VK Видео"]);
        settings.apply(&path, Change::Forget).unwrap();
        assert!(!path.exists());
        assert!(Settings::restore(&path).active().is_none());
    }

    #[test]
    fn session_only_removes_saved_data_and_survives_restart_as_a_preference() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("cookies.dpapi");
        let mut settings = Settings::default();
        settings
            .apply(&path, Change::Replace(Jar::parse(SAMPLE, now()).unwrap()))
            .unwrap();
        settings.apply(&path, Change::Remember(false)).unwrap();
        assert!(settings.active().is_some());
        assert_eq!(fs::read(&path).unwrap(), SESSION_ONLY);
        let mut settings = Settings::restore(&path);
        assert!(settings.active().is_none() && !settings.status().remember);
        settings
            .apply(&path, Change::Replace(Jar::parse(SAMPLE, now()).unwrap()))
            .unwrap();
        assert_eq!(fs::read(&path).unwrap(), SESSION_ONLY);
        settings.apply(&path, Change::Remember(true)).unwrap();
        assert!(Settings::restore(&path).active().is_some());
    }

    #[test]
    fn corrupted_or_expired_storage_never_enables_login() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("cookies.dpapi");
        let expired =
            protected::seal(b"\x01# HTTP Cookie File\n.vk.com\tTRUE\t/\tTRUE\t1\tDEMO\told\n")
                .unwrap();
        fs::write(&path, &expired[..]).unwrap();
        assert_eq!(Settings::restore(&path).status().warning, Some(EXPIRED));
        let mut broken = expired.to_vec();
        broken[0] ^= 1;
        fs::write(&path, &broken).unwrap();
        let mut settings = Settings::restore(&path);
        assert_eq!(settings.status().warning, Some(RESTORE_ERROR));
        assert!(settings.active().is_none());
        settings.apply(&path, Change::Forget).unwrap();
        assert!(!path.exists());
    }

    #[test]
    fn failed_write_does_not_change_active_settings() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("cookies.dpapi");
        let mut settings = Settings::default();
        settings
            .apply(&path, Change::Replace(Jar::parse(SAMPLE, now()).unwrap()))
            .unwrap();
        let invalid = path.join("blocked");
        assert!(settings.apply(&invalid, Change::Enable(false)).is_err());
        assert!(settings.active().is_some() && Settings::restore(&path).active().is_some());
    }

    #[test]
    fn reject_invalid_expired_and_unrelated_files() {
        for data in [
            "",
            "[]",
            "<html>",
            HEADER,
            "# Netscape HTTP Cookie File\nnot-a-cookie",
            "# HTTP Cookie File\n.vk.com\tFALSE\t/\tTRUE\t0\ta\tone",
            "# HTTP Cookie File\n.vk.com\tTRUE\t/\tTRUE\tabc\ta\tone",
            "# HTTP Cookie File\n.vk.com\tTRUE\t/\tTRUE\t0\ta\tone\textra",
            "# HTTP Cookie File\n.vk.com\tTRUE\t/\tTRUE\t0\ta\tone\rtest",
            "# HTTP Cookie File\n.example.com\tTRUE\t/\tTRUE\t0\ta\tone",
        ] {
            assert!(Jar::parse(data, 100).is_err());
        }
        let sample = "# HTTP Cookie File\n.vk.com\tTRUE\t/\tTRUE\t120\ta\tone";
        assert_eq!(Jar::parse(sample, 120).err().unwrap(), EXPIRED);
        let jar = Jar::parse(sample, 100).unwrap();
        assert_eq!(jar.temporary("VK Видео", 120).err().unwrap(), EXPIRED);
        let big = NamedTempFile::new().unwrap();
        big.as_file().set_len(LIMIT + 1).unwrap();
        assert!(Jar::read(big.path()).is_err());
    }

    #[test]
    fn public_and_network_failures_stay_anonymous() {
        let jar = Jar::parse(SAMPLE, 100).unwrap();
        for result in [
            Ok("success"),
            Err("403".into()),
            Err("429".into()),
            Err(STOP.into()),
        ] {
            let mut count = 0;
            let actual = with_login("Instagram", Some(&jar), false, |path| {
                count += 1;
                assert!(path.is_none());
                result.clone()
            });
            assert_eq!(count, 1);
            assert_eq!(actual, result.map(|v| (v, false)));
        }
    }

    #[test]
    fn scoped_retry_preserves_original_and_removes_temporary_copy() {
        let input = NamedTempFile::new().unwrap();
        fs::write(input.path(), SAMPLE).unwrap();
        let jar = Jar::read(input.path()).unwrap();
        let mut attempts = vec![];
        let mut tmp = PathBuf::new();
        let (_, used) = with_login("YouTube", Some(&jar), false, |path| {
            attempts.push(path.is_some());
            let Some(p) = path else {
                return Err(LOGIN_REQUIRED.into());
            };
            assert_ne!(p, input.path());
            tmp = p.to_owned();
            let data = fs::read_to_string(p).unwrap();
            assert_eq!(
                data,
                format!("{HEADER}\n#HttpOnly_.youtube.com\tTRUE\t/\tTRUE\t0\tDEMO\tone\n")
            );
            fs::write(p, "simulated yt-dlp writeback").unwrap();
            Ok(())
        })
        .unwrap();
        assert_eq!(attempts, vec![false, true]);
        assert!(used && !tmp.exists());
        assert_eq!(fs::read_to_string(input.path()).unwrap(), SAMPLE);
        let mut calls = 0;
        let err = with_login("YouTube", Some(&jar), used, |path| {
            calls += 1;
            tmp = path.unwrap().to_owned();
            assert!(fs::read_to_string(&tmp).unwrap().contains("DEMO\tone"));
            Err::<(), _>(STOP.to_owned())
        })
        .unwrap_err();
        assert_eq!(calls, 1);
        assert_eq!(err, STOP);
        assert!(!tmp.exists());
    }

    #[test]
    fn missing_or_rejected_login_does_not_loop() {
        let jar = Jar::parse(SAMPLE, 100).unwrap();
        for (site, selection, expected) in [
            ("YouTube", None, 1),
            ("TikTok", Some(&jar), 1),
            ("Instagram", Some(&jar), 2),
        ] {
            let mut count = 0;
            let error = with_login(site, selection, false, |_| {
                count += 1;
                Err::<(), _>(LOGIN_REQUIRED.into())
            })
            .unwrap_err();
            assert_eq!(count, expected);
            assert!(error.contains("cookies.txt"));
        }
    }
}
