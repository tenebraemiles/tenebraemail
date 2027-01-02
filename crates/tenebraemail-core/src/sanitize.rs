use ammonia::Builder;
use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use url::Url;

const TRACKING_PARAMS: &[&str] = &[
    "utm_source",
    "utm_medium",
    "utm_campaign",
    "utm_term",
    "utm_content",
    "utm_id",
    "fbclid",
    "gclid",
    "dclid",
    "msclkid",
    "mc_cid",
    "mc_eid",
    "yclid",
    "igshid",
    "vero_id",
];

#[derive(Debug, Clone)]
pub struct SanitizedHtml {
    pub html: String,
    pub blocked_remote_images: bool,
}

/// Sanitizes untrusted HTML email bodies:
/// - Strips `<script>`, `<iframe>`, `<object>`, `<embed>`, `<form>`, `<input>`, `<meta>`, event handlers, `javascript:` URLs
/// - Optionally blocks remote image loads (`http://` / `https://`) to prevent tracking pixels
/// - Optionally strips common marketing/tracking query parameters from hyperlinks
pub fn sanitize_email_html(
    raw_html: &str,
    block_remote_images: bool,
    strip_tracking_params: bool,
) -> SanitizedHtml {
    let blocked_flag = Arc::new(AtomicBool::new(false));
    let blocked_clone = Arc::clone(&blocked_flag);

    let mut allowed_tags: HashSet<&str> = [
        "a",
        "abbr",
        "b",
        "blockquote",
        "br",
        "caption",
        "center",
        "cite",
        "code",
        "col",
        "colgroup",
        "dd",
        "del",
        "details",
        "div",
        "dl",
        "dt",
        "em",
        "font",
        "h1",
        "h2",
        "h3",
        "h4",
        "h5",
        "h6",
        "hr",
        "i",
        "img",
        "ins",
        "li",
        "mark",
        "ol",
        "p",
        "pre",
        "q",
        "s",
        "small",
        "span",
        "strike",
        "strong",
        "sub",
        "summary",
        "sup",
        "table",
        "tbody",
        "td",
        "tfoot",
        "th",
        "thead",
        "tr",
        "u",
        "ul",
    ]
    .into_iter()
    .collect();

    // Ensure dangerous tags are never included.
    allowed_tags.remove("script");
    allowed_tags.remove("iframe");
    allowed_tags.remove("object");
    allowed_tags.remove("form");

    let mut tag_attributes: HashMap<&str, HashSet<&str>> = HashMap::new();
    tag_attributes.insert("a", ["href", "title", "style"].into_iter().collect());
    tag_attributes.insert(
        "img",
        ["src", "alt", "title", "width", "height", "style"]
            .into_iter()
            .collect(),
    );
    tag_attributes.insert("font", ["color", "face", "size", "style"].into_iter().collect());
    tag_attributes.insert(
        "table",
        [
            "border",
            "cellpadding",
            "cellspacing",
            "width",
            "align",
            "bgcolor",
            "style",
            "role",
        ]
        .into_iter()
        .collect(),
    );
    tag_attributes.insert("tr", ["align", "valign", "bgcolor", "style"].into_iter().collect());
    tag_attributes.insert("tbody", ["style"].into_iter().collect());
    tag_attributes.insert("thead", ["style"].into_iter().collect());
    tag_attributes.insert("tfoot", ["style"].into_iter().collect());
    tag_attributes.insert(
        "td",
        ["colspan", "rowspan", "align", "valign", "width", "height", "bgcolor", "style"]
            .into_iter()
            .collect(),
    );
    tag_attributes.insert(
        "th",
        ["colspan", "rowspan", "align", "valign", "width", "height", "bgcolor", "style"]
            .into_iter()
            .collect(),
    );
    for styled_tag in [
        "p",
        "div",
        "span",
        "center",
        "h1",
        "h2",
        "h3",
        "h4",
        "h5",
        "h6",
        "blockquote",
        "ul",
        "ol",
        "li",
        "pre",
        "code",
        "hr",
        "strong",
        "b",
        "em",
        "i",
        "u",
        "small",
    ] {
        tag_attributes.insert(styled_tag, ["align", "style"].into_iter().collect());
    }

    let mut url_schemes: HashSet<&str> = ["http", "https", "mailto", "cid", "data"]
        .into_iter()
        .collect();
    // Only allow safe inline schemes; never javascript: or file:.
    url_schemes.remove("javascript");
    url_schemes.remove("file");

    let mut builder = Builder::empty();
    builder
        .tags(allowed_tags)
        .tag_attributes(tag_attributes)
        .url_schemes(url_schemes)
        .link_rel(Some("noopener noreferrer"))
        .attribute_filter(move |element, attribute, value| {
            if element == "img" && attribute == "src" {
                let lower = value.trim().to_ascii_lowercase();
                if lower.starts_with("http://") || lower.starts_with("https://") {
                    if block_remote_images {
                        blocked_clone.store(true, Ordering::Relaxed);
                        return None;
                    }
                    return Some(value.into());
                }
                // Allow only safe raster inline data URIs (never SVG/HTML).
                if is_safe_raster_data_uri(&lower) {
                    return Some(value.into());
                }
                // Drop empty, relative, or unresolved cid: image sources so Qt never tries
                // to resolve them against qrc:/.../MessageViewerPane.qml.
                return None;
            }
            if element == "a" && attribute == "href" {
                let trimmed = value.trim();
                let lower = trimmed.to_ascii_lowercase();
                if !(lower.starts_with("http://")
                    || lower.starts_with("https://")
                    || lower.starts_with("mailto:"))
                {
                    return None;
                }
                if strip_tracking_params {
                    if let Some(cleaned) = strip_url_tracking(trimmed) {
                        return Some(cleaned.into());
                    }
                }
                return Some(trimmed.to_string().into());
            }
            if attribute == "style" {
                // Keep only benign typography/color CSS rules.
                let safe_css = filter_safe_inline_css(value);
                if safe_css.is_empty() {
                    return None;
                }
                return Some(safe_css.into());
            }
            Some(value.into())
        });

    let cleaned = builder.clean(raw_html).to_string();
    let html = strip_sourceless_img_tags(&cleaned);
    SanitizedHtml {
        html,
        blocked_remote_images: blocked_flag.load(Ordering::Relaxed),
    }
}

fn is_safe_raster_data_uri(lower: &str) -> bool {
    lower.starts_with("data:image/png;")
        || lower.starts_with("data:image/jpeg;")
        || lower.starts_with("data:image/jpg;")
        || lower.starts_with("data:image/gif;")
        || lower.starts_with("data:image/webp;")
}

/// Finds the closing `>` of an HTML tag while respecting quoted attribute values.
fn find_tag_close(s: &str) -> Option<usize> {
    let bytes = s.as_bytes();
    let mut quote: u8 = 0;
    for (idx, &b) in bytes.iter().enumerate() {
        if quote != 0 {
            if b == quote {
                quote = 0;
            }
        } else if b == b'"' || b == b'\'' {
            quote = b;
        } else if b == b'>' {
            return Some(idx);
        }
    }
    None
}

/// Removes `<img>` tags whose `src` attribute was stripped (blocked remote images,
/// empty `src`, relative URLs, or unresolved `cid:` links) so Qt's `QQuickTextEdit`
/// never attempts to resolve them against the QML resource `baseUrl`.
fn strip_sourceless_img_tags(html: &str) -> String {
    let bytes = html.as_bytes();
    let mut out = String::with_capacity(html.len());
    let mut i = 0;

    while i < bytes.len() {
        if bytes[i] == b'<' {
            let rest = &html[i..];
            let rb = rest.as_bytes();
            let is_img = rb.len() >= 4
                && rb[1..4].eq_ignore_ascii_case(b"img")
                && matches!(
                    rb.get(4),
                    Some(b' ' | b'>' | b'/' | b'\t' | b'\n' | b'\r')
                );
            if is_img {
                if let Some(close_rel) = find_tag_close(rest) {
                    let tag = &rest[..=close_rel];
                    let tag_lower = tag.to_ascii_lowercase();
                    let has_valid_src = tag_lower.contains(" src=\"http://")
                        || tag_lower.contains(" src=\"https://")
                        || tag_lower.contains(" src=\"data:image/png;")
                        || tag_lower.contains(" src=\"data:image/jpeg;")
                        || tag_lower.contains(" src=\"data:image/jpg;")
                        || tag_lower.contains(" src=\"data:image/gif;")
                        || tag_lower.contains(" src=\"data:image/webp;");
                    if has_valid_src {
                        out.push_str(tag);
                    }
                    i += close_rel + 1;
                    continue;
                }
            }
        }
        let ch = html[i..].chars().next().unwrap();
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

fn filter_safe_inline_css(style: &str) -> String {
    let mut kept = Vec::new();
    for decl in style.split(';') {
        let Some((prop, val)) = decl.split_once(':') else {
            continue;
        };
        let p = prop.trim().to_ascii_lowercase();
        let v = val.trim();
        let v_lower = v.to_ascii_lowercase();
        // Reject CSS escape sequences, comments, external resource fetchers, and legacy JS hooks.
        if v.contains('\\')
            || v.contains("/*")
            || v.contains("*/")
            || v.contains('@')
            || v_lower.contains("url")
            || v_lower.contains("image-set")
            || v_lower.contains("src(")
            || v_lower.contains("expression")
            || v_lower.contains("behavior")
            || v_lower.contains("-moz-binding")
            || v_lower.contains("import")
        {
            continue;
        }
        if p == "font-size" && is_non_positive_css_size(&v_lower) {
            continue;
        }
        if matches!(
            p.as_str(),
            "color"
                | "background"
                | "background-color"
                | "font"
                | "font-weight"
                | "font-style"
                | "font-size"
                | "font-family"
                | "line-height"
                | "letter-spacing"
                | "text-decoration"
                | "text-align"
                | "text-transform"
                | "vertical-align"
                | "white-space"
                | "word-break"
                | "overflow-wrap"
                | "margin"
                | "margin-top"
                | "margin-right"
                | "margin-bottom"
                | "margin-left"
                | "padding"
                | "padding-top"
                | "padding-right"
                | "padding-bottom"
                | "padding-left"
                | "border"
                | "border-top"
                | "border-right"
                | "border-bottom"
                | "border-left"
                | "border-color"
                | "border-width"
                | "border-style"
                | "border-radius"
                | "border-collapse"
                | "border-spacing"
                | "width"
                | "max-width"
                | "min-width"
                | "height"
                | "max-height"
                | "display"
                | "list-style"
                | "list-style-type"
                | "box-sizing"
        ) {
            kept.push(format!("{p}: {v}"));
        }
    }
    kept.join("; ")
}

fn is_non_positive_css_size(val_lower: &str) -> bool {
    let trimmed = val_lower.trim().trim_end_matches("!important").trim();
    if trimmed.starts_with('-') {
        return true;
    }
    let num_part: String = trimmed
        .chars()
        .take_while(|c| c.is_ascii_digit() || *c == '.')
        .collect();
    if let Ok(n) = num_part.parse::<f32>() {
        return n <= 0.0;
    }
    false
}

fn strip_url_tracking(raw: &str) -> Option<String> {
    let mut url = Url::parse(raw).ok()?;
    if url.scheme() != "http" && url.scheme() != "https" {
        return None;
    }
    let pairs: Vec<(String, String)> = url
        .query_pairs()
        .filter(|(k, _)| {
            let kl = k.to_ascii_lowercase();
            !TRACKING_PARAMS.iter().any(|tp| *tp == kl)
        })
        .map(|(k, v)| (k.into_owned(), v.into_owned()))
        .collect();

    if url.query().is_none() {
        return None;
    }
    if pairs.is_empty() {
        url.set_query(None);
    } else {
        let mut qp = url.query_pairs_mut();
        qp.clear();
        for (k, v) in pairs {
            qp.append_pair(&k, &v);
        }
    }
    Some(url.to_string())
}

/// Single-pass HTML-to-plain-text converter (used for `multipart/alternative` and snippets).
/// Avoids chained full-document `.replace()` allocations and strips `<style>`/`<script>` blocks.
pub fn html_to_plain_text(html: &str) -> String {
    html_to_plain_text_limited(html, usize::MAX)
}

fn html_to_plain_text_limited(html: &str, max_chars: usize) -> String {
    let bytes = html.as_bytes();
    let mut raw = String::with_capacity(html.len().min(max_chars.saturating_mul(2).max(256)));
    let mut i = 0;

    while i < bytes.len() && raw.len() < max_chars.saturating_mul(4) {
        if bytes[i] == b'<' {
            let rest = &html[i..];
            if let Some(close_rel) = find_tag_close(rest) {
                let tag_inner = rest[1..close_rel].trim();
                let mut parts = tag_inner.split_whitespace();
                let tag_name = parts.next().unwrap_or("").trim_end_matches('/');

                if tag_name.eq_ignore_ascii_case("style") || tag_name.eq_ignore_ascii_case("script")
                {
                    let close_pat = if tag_name.eq_ignore_ascii_case("style") {
                        "</style>"
                    } else {
                        "</script>"
                    };
                    let after_open = i + close_rel + 1;
                    if let Some(end_rel) = find_ascii_case_insensitive(&html[after_open..], close_pat)
                    {
                        i = after_open + end_rel + close_pat.len();
                    } else {
                        break;
                    }
                    continue;
                } else if tag_name.eq_ignore_ascii_case("br")
                    || tag_name.eq_ignore_ascii_case("/div")
                    || tag_name.eq_ignore_ascii_case("/li")
                    || tag_name.eq_ignore_ascii_case("/tr")
                {
                    raw.push('\n');
                } else if tag_name.eq_ignore_ascii_case("/p") {
                    raw.push_str("\n\n");
                } else if tag_name.eq_ignore_ascii_case("li") {
                    raw.push_str(" • ");
                } else if tag_name.eq_ignore_ascii_case("/td") {
                    raw.push('\t');
                }
                i += close_rel + 1;
                continue;
            }
        }
        if bytes[i] == b'&' {
            let rest = &html[i..];
            if let Some((decoded, len)) = decode_entity_at(rest) {
                raw.push(decoded);
                i += len;
                continue;
            }
        }
        let ch = html[i..].chars().next().unwrap();
        raw.push(ch);
        i += ch.len_utf8();
    }

    // Collapse excessive blank lines.
    let mut result = String::with_capacity(raw.len());
    let mut blank_run = 0;
    for line in raw.lines() {
        let trimmed = line.trim_end();
        if trimmed.is_empty() {
            blank_run += 1;
            if blank_run <= 1 {
                result.push('\n');
            }
        } else {
            blank_run = 0;
            result.push_str(trimmed);
            result.push('\n');
        }
    }
    result.trim().to_string()
}

fn find_ascii_case_insensitive(haystack: &str, needle_lower: &str) -> Option<usize> {
    let hb = haystack.as_bytes();
    let nb = needle_lower.as_bytes();
    if nb.is_empty() || nb.len() > hb.len() {
        return None;
    }
    let first = nb[0];
    let mut i = 0;
    while i + nb.len() <= hb.len() {
        if hb[i].to_ascii_lowercase() == first
            && hb[i..i + nb.len()].eq_ignore_ascii_case(nb)
        {
            return Some(i);
        }
        i += 1;
    }
    None
}

fn decode_entity_at(s: &str) -> Option<(char, usize)> {
    const ENTITIES: &[(&str, char)] = &[
        ("&nbsp;", ' '),
        ("&amp;", '&'),
        ("&lt;", '<'),
        ("&gt;", '>'),
        ("&quot;", '"'),
        ("&#39;", '\''),
        ("&apos;", '\''),
    ];
    for &(pat, ch) in ENTITIES {
        if s.len() >= pat.len() && s.as_bytes()[..pat.len()].eq_ignore_ascii_case(pat.as_bytes()) {
            return Some((ch, pat.len()));
        }
    }
    None
}

/// Sanitizes an untrusted attachment filename to prevent path traversal (`../`),
/// Unicode BiDi spoofing, excessive lengths, and Windows reserved device names.
pub fn sanitize_attachment_filename(raw: &str) -> String {
    let base = raw
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or("attachment.bin")
        .trim();

    let mut clean: String = base
        .chars()
        .filter(|c| !matches!(c, '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}' | '\u{200E}' | '\u{200F}'))
        .map(|c| match c {
            '\0'..='\x1f' | '\x7f' | '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*' => '_',
            _ => c,
        })
        .collect();

    clean = clean.trim_matches(['.', ' ']).to_string();
    if clean.is_empty() {
        clean = "attachment.bin".to_string();
    }
    if clean.chars().count() > 200 {
        clean = clean.chars().take(200).collect();
    }

    let stem_upper = clean
        .split('.')
        .next()
        .unwrap_or("")
        .trim()
        .to_ascii_uppercase();
    let is_windows_reserved = matches!(
        stem_upper.as_str(),
        "CON"
            | "PRN"
            | "AUX"
            | "NUL"
            | "COM1"
            | "COM2"
            | "COM3"
            | "COM4"
            | "COM5"
            | "COM6"
            | "COM7"
            | "COM8"
            | "COM9"
            | "LPT1"
            | "LPT2"
            | "LPT3"
            | "LPT4"
            | "LPT5"
            | "LPT6"
            | "LPT7"
            | "LPT8"
            | "LPT9"
    );
    if is_windows_reserved {
        clean = format!("_{clean}");
    }
    clean
}

/// Generates a short single-line preview snippet from text/HTML.
pub fn make_snippet(text: Option<&str>, html: Option<&str>, max_chars: usize) -> String {
    let source = match text {
        Some(t) if !t.trim().is_empty() => t.to_string(),
        _ => html.map(html_to_plain_text).unwrap_or_default(),
    };
    let collapsed: String = source
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    if collapsed.chars().count() <= max_chars {
        collapsed
    } else {
        let mut s: String = collapsed.chars().take(max_chars.saturating_sub(1)).collect();
        s.push('…');
        s
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strips_xss_and_blocks_tracking_pixels() {
        let evil = r#"<p>© 2026 — Café 🚀</p><div>Hello<script>alert(1)</script><img src="https://tracker.example/p.gif" alt="px" /><img src="" /><img src="cid:missing" /><a href="https://example.com/?utm_source=ads&id=7" onclick="evil()">Link</a></div>"#;
        let res = sanitize_email_html(evil, true, true);
        assert!(!res.html.contains("<script"));
        assert!(!res.html.contains("onclick"));
        assert!(!res.html.contains("tracker.example"));
        assert!(!res.html.contains("<img"));
        assert!(res.blocked_remote_images);
        assert!(res.html.contains("id=7"));
        assert!(!res.html.contains("utm_source"));
    }

    #[test]
    fn sanitizes_traversal_and_windows_reserved_filenames() {
        assert_eq!(sanitize_attachment_filename("../../etc/passwd"), "passwd");
        assert_eq!(sanitize_attachment_filename("CON.txt"), "_CON.txt");
        assert_eq!(sanitize_attachment_filename("CON .txt"), "_CON .txt");
        assert_eq!(sanitize_attachment_filename("..\\evil:file?.pdf"), "evil_file_.pdf");
        assert_eq!(
            sanitize_attachment_filename("invoice\u{202E}fdp.exe"),
            "invoicefdp.exe"
        );
        assert!(sanitize_attachment_filename(&"a".repeat(300)).chars().count() <= 200);
    }

    #[test]
    fn blocks_svg_data_uri_and_css_escape_smuggling() {
        let html = r#"<a href="data:text/html,<script>alert(1)</script>">Bad</a><img src="data:image/svg+xml;base64,PHN2Zz4=" /><img src="data:image/png;base64,AAAA" /><div style="background: \75 rl(https://evil.example/track); color: red">Hi</div>"#;
        let res = sanitize_email_html(html, true, false);
        assert!(!res.html.contains("data:text/html"));
        assert!(!res.html.contains("svg+xml"));
        assert!(res.html.contains("data:image/png;base64,AAAA"));
        assert!(!res.html.contains("evil.example"));
        assert!(res.html.contains("color: red"));
    }

    #[test]
    fn html_to_plain_text_strips_style_script_and_decodes_entities() {
        let html = "<style>body{color:red}</style><script>alert(1)</script><p>Hello &amp; <b>world</b><br>Line 2</p>";
        let plain = html_to_plain_text(html);
        assert!(!plain.contains("color:red"));
        assert!(!plain.contains("alert"));
        assert!(plain.contains("Hello & world"));
        assert!(plain.contains("Line 2"));
    }
}
