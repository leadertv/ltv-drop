// Only construct URLs for public single-video extractors. The webview
// passes a namespaced key, never an arbitrary URL or a yt-dlp argument.
pub struct Source {
    pub url: String,
    pub site: &'static str,
    pub extractors: &'static str,
}

fn token(s: &str, min: usize, max: usize) -> bool {
    (min..=max).contains(&s.len())
        && s.bytes()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'_' | b'-'))
}

fn digits(s: &str, min: usize, max: usize) -> bool {
    (min..=max).contains(&s.len()) && s.bytes().all(|c| c.is_ascii_digit())
}

pub fn source(id: &str) -> Result<Source, String> {
    let (kind, key) = id.split_once(':').unwrap_or(("", id));
    let (url, site, extractors) = match kind {
        "" if token(id, 11, 11) => (
            format!("https://www.youtube.com/watch?v={id}"),
            "YouTube",
            "youtube",
        ),
        "rutube" if key.len() == 32 && key.bytes().all(|c| c.is_ascii_alphanumeric()) => (
            format!("https://rutube.ru/video/{key}/"),
            "RUTUBE",
            "rutube",
        ),
        "ruembed" if digits(key, 1, 15) => (
            format!("https://rutube.ru/play/embed/{key}"),
            "RUTUBE",
            "rutube:embed,rutube",
        ),
        "vk" if key.split_once('_').is_some_and(|(owner, video)| {
            digits(owner.strip_prefix('-').unwrap_or(owner), 1, 15) && digits(video, 1, 15)
        }) =>
        {
            (format!("https://vkvideo.ru/video{key}"), "VK Видео", "vk")
        }
        "instagram" if token(key, 5, 32) => (
            format!("https://www.instagram.com/p/{key}/"),
            "Instagram",
            "instagram",
        ),
        "tiktok" if digits(key, 8, 22) => (
            format!("https://www.tiktok.com/@/video/{key}"),
            "TikTok",
            "tiktok",
        ),
        "vm" | "vt" | "tt" if token(key, 5, 32) && !key.contains('-') => {
            let url = if kind == "tt" {
                format!("https://www.tiktok.com/t/{key}/")
            } else {
                format!("https://{kind}.tiktok.com/{key}/")
            };
            (url, "TikTok", r"vm\.tiktok,tiktok")
        }
        _ => return Err("Проверь ссылку на отдельный открытый ролик.".into()),
    };
    Ok(Source {
        url,
        site,
        extractors,
    })
}

// Keep a durable key in history when a share link resolves to a video.
pub fn resolved(id: &str, actual: Option<&str>) -> String {
    if let Some(key) = actual {
        if ["vm:", "vt:", "tt:"].iter().any(|p| id.starts_with(p)) && digits(key, 8, 22) {
            return format!("tiktok:{key}");
        }
        if id.starts_with("ruembed:")
            && key.len() == 32
            && key.bytes().all(|c| c.is_ascii_alphanumeric())
        {
            return format!("rutube:{key}");
        }
    }
    id.into()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn public_urls_only() {
        for id in [
            "6tosaJKnzHc",
            "rutube:3eac3b4561676c17df9132a9a1e62e3e",
            "ruembed:123",
            "tiktok:7047596209028074758",
            "tt:ZTRC5xgJp",
            "vt:ZaBcDeFg",
            "vm:ZTR45GpSF",
            "instagram:Chunk8-jurw",
            "vk:-77521_162222515",
            "vk:123_456",
        ] {
            assert!(source(id).unwrap().url.starts_with("https://"));
        }
        for id in [
            "https://example.com",
            "vk:-12_3?test",
            "instagram:../abc",
            "rutube:invalid",
            "vm:a/b/",
            "tiktok:--format",
            "vk:-1_-3",
            "youtube:6tosaJKnzHc",
            "vk:123_456:7",
        ] {
            assert!(source(id).is_err());
        }
        assert_eq!(
            resolved("vm:ZTR45GpSF", Some("7047596209028074758")),
            "tiktok:7047596209028074758"
        );
    }
}
