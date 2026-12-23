//! Limpieza de enlaces: quita los parámetros de rastreo (`utm_…`, `fbclid`…)
//! de una URL copiada y deja el resto tal cual.

/// Parámetros de rastreo en cualquier web.
const TRACKING: &[&str] = &[
    "fbclid", "gclid", "dclid", "gbraid", "wbraid", "msclkid", "yclid", "twclid", "ttclid", "igshid", "igsh",
    "mc_cid", "mc_eid", "_hsenc", "_hsmi", "__hstc", "__hssc", "__hsfp", "hsctatracking", "mkt_tok", "ref_src",
    "ref_url", "li_fat_id", "srsltid", "_gl", "_ga", "oly_anon_id", "oly_enc_id", "rb_clickid", "vero_id", "spm",
];

/// Parámetros que solo son rastreo en ciertas webs (en otras pueden ser útiles).
/// Con un punto al final, el nombre vale en cualquier país (`amazon.es`).
const BY_HOST: &[(&str, &[&str])] = &[
    ("youtube.com", &["si", "feature", "pp"]),
    ("youtu.be", &["si", "feature"]),
    ("spotify.com", &["si", "context"]),
    ("x.com", &["s", "t"]),
    ("twitter.com", &["s", "t"]),
    ("amazon.", &["ref", "ref_", "pd_rd_r", "pd_rd_w", "pd_rd_wg", "pf_rd_p", "pf_rd_r", "psc", "content-id"]),
    ("linkedin.com", &["trk", "trackingid", "lipi"]),
    ("tiktok.com", &["_r", "_t", "is_from_webapp", "sender_device"]),
];

/// La URL sin rastreo, o `None` si no es un enlace o no hay nada que quitar.
pub fn clean_url(text: &str) -> Option<String> {
    let url = text.trim();
    let lower = url.to_ascii_lowercase();
    if !(lower.starts_with("https://") || lower.starts_with("http://")) || url.chars().any(char::is_whitespace) {
        return None;
    }
    let (base, fragment) = match url.find('#') {
        Some(i) => url.split_at(i),
        None => (url, ""),
    };
    let (path, query) = base.split_once('?')?;
    let host = host(path);
    let site: Vec<&str> =
        BY_HOST.iter().filter(|(h, _)| belongs(&host, h)).flat_map(|(_, keys)| keys.iter().copied()).collect();
    let kept: Vec<&str> = query
        .split('&')
        .filter(|pair| {
            let key = pair.split('=').next().unwrap_or("").to_ascii_lowercase();
            !(key.starts_with("utm_") || TRACKING.contains(&key.as_str()) || site.contains(&key.as_str()))
        })
        .filter(|pair| !pair.is_empty())
        .collect();
    if kept.len() == query.split('&').filter(|p| !p.is_empty()).count() {
        return None;
    }
    let mut clean = path.to_string();
    if !kept.is_empty() {
        clean.push('?');
        clean.push_str(&kept.join("&"));
    }
    clean.push_str(fragment);
    Some(clean)
}

/// Es esa web o una parte suya (`www.x.com`), no otra que acabe igual (`netflix.com`).
fn belongs(host: &str, site: &str) -> bool {
    match site.strip_suffix('.') {
        Some(name) => host.split('.').any(|part| part == name),
        None => host.strip_suffix(site).is_some_and(|rest| rest.is_empty() || rest.ends_with('.')),
    }
}

fn host(url: &str) -> String {
    let rest = url.split_once("://").map(|(_, r)| r).unwrap_or(url);
    let host = rest.split(['/', ':']).next().unwrap_or("");
    host.to_ascii_lowercase()
}

#[cfg(test)]
mod tests {
    use super::clean_url;

    #[test]
    fn strips_tracking_and_keeps_the_rest() {
        assert_eq!(
            clean_url("https://example.com/a?id=7&utm_source=x&utm_medium=y&fbclid=abc#top").as_deref(),
            Some("https://example.com/a?id=7#top")
        );
        assert_eq!(clean_url("https://youtu.be/dQw4w9WgXcQ?si=abc").as_deref(), Some("https://youtu.be/dQw4w9WgXcQ"));
        assert_eq!(
            clean_url("https://www.youtube.com/watch?v=dQw4w9WgXcQ&si=xyz&t=42").as_deref(),
            Some("https://www.youtube.com/watch?v=dQw4w9WgXcQ&t=42")
        );
    }

    #[test]
    fn a_site_is_not_another_that_ends_the_same() {
        assert_eq!(clean_url("https://x.com/a/status/1?s=20&t=abc").as_deref(), Some("https://x.com/a/status/1"));
        assert_eq!(clean_url("https://www.netflix.com/watch/1?t=90"), None, "ahí es el minuto");
        assert_eq!(clean_url("https://www.dropbox.com/a?s=1"), None);
        assert_eq!(clean_url("https://www.amazon.com.mx/dp/B0?psc=1").as_deref(), Some("https://www.amazon.com.mx/dp/B0"));
        assert_eq!(clean_url("https://www.instagram.com/p/a/?img_index=3"), None, "es la foto que se ve");
    }

    #[test]
    fn leaves_clean_links_and_text_alone() {
        assert_eq!(clean_url("https://example.com/a?id=7"), None);
        assert_eq!(clean_url("https://example.com/"), None);
        assert_eq!(clean_url("hola utm_source=x"), None);
        assert_eq!(clean_url("https://a.com/?q=1 https://b.com/?utm_source=x"), None, "dos enlaces: no es un enlace");
        // "si" solo es rastreo en ciertas webs.
        assert_eq!(clean_url("https://example.com/?si=1"), None);
    }
}
