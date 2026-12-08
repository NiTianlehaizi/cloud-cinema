//! Chinese cloud-drive anti-censorship filename parser & technical tag extractor (MIT).
//!
//! Inspired by QuarkBox's MIT `MediaParser.cs`:
//! - Strips anti-censorship vertical bars / single-stroke CJK radicals (`黑丨镜`, `权|力|的|游|戏`)
//! - Detects & demasks sandwiched uppercase masks (`大BB朝1566`, `奥G赛`, `是A首A`)
//! - Strips edition / subtitle / danmaku noise tokens (`4K修复版`, `全弹幕版`, `内嵌双语字幕`)
//! - Extracts `SxxExx` / `EPxx` / `第x集`, year, Blu-ray disc type, and technical episode badges

use crate::models::{DiscType, MediaKind, ParsedMediaName};
use regex::Regex;
use std::sync::OnceLock;

fn re_cjk_sep() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r"([\u{4e00}-\u{9fa5}])\s*[丨丶丿乀乁乚乛亅\|｜¦‖╱╲★☆※➕✚✖✕]\s*([\u{4e00}-\u{9fa5}])")
            .unwrap()
    })
}

fn re_season_ep() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r"(?i)(?:S(\d{1,2})\s*[._\-]?\s*E(\d{1,3})|第\s*(\d{1,2})\s*季.*?第\s*(\d{1,3})\s*[集话]|(?:EP?|第)\s*0?(\d{1,3})\s*[集话]?)")
            .unwrap()
    })
}

fn re_year() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"\b(19\d{2}|20\d{2})\b").unwrap())
}

fn re_noise() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r"(?i)(\b(sample|trailer|teaser|featurette|behind[._\-\s]*the[._\-\s]*scenes?|deleted[._\-\s]*scenes?|making[._\-\s]*of|ncop|nced)\b|预告片?|先导片?|花絮|彩蛋|幕后|宣传片|片花|试看|样片|免责声明|加群|公众号)")
            .unwrap()
    })
}

fn re_brackets() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r"\[[^\]]*\]|【[^】]*】|「[^」]*」|『[^』]*』|\([^)]*\)|（[^）]*）").unwrap()
    })
}

fn re_edition_tokens() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r"(?i)((?:全|无)?弹幕版?|(?:内嵌|内封|外挂|软|硬|特效|双语|简英|繁英|中英|中日|简中|繁中|国英|国粤|国语|粤语|中文){1,4}(?:字幕|中字|双字|音轨|配音)?|(?:4K|2K|AI|高清)?修复版?|(?:蓝光|原盘|高清|纯净|无水印|限定|加长|未删减|重制|重映|珍藏|导演剪辑)版?|高码率|全\d+集|共\d+集|\b(?:2160p|1080[pi]|720p|4k|uhd|hdr10\+?|hdr|sdr|dovi|dv|blu-?ray|bdremux|remux|web-?dl|webrip|x\.?265|x\.?264|h\.?265|h\.?264|hevc|avc|10bit|atmos|truehd|dts(?:-?hd)?|ddp\d*(?:\.\d+)?|ac3)\b)")
            .unwrap()
    })
}

fn re_cjk_mask_tokens() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"[\u{4e00}-\u{9fa5}\d]+|[A-Z]{1,3}").unwrap())
}

pub fn has_cjk(s: &str) -> bool {
    s.chars().any(|c| ('\u{4E00}'..='\u{9FFF}').contains(&c))
}

/// Removes anti-censorship separators (`黑丨镜` -> `黑镜`) and strips obfuscation uppercase masks (`大BB朝1566` -> `大朝1566` query).
pub fn demask_chinese_title(raw: &str) -> String {
    let mut s = raw.to_string();
    // Iteratively collapse CJK anti-censorship separators
    loop {
        let next = re_cjk_sep().replace_all(&s, "$1$2").to_string();
        if next == s {
            break;
        }
        s = next;
    }

    // If CJK characters sandwich short uppercase mask letters (not known acronyms), demask them
    if has_cjk(&s) {
        let legit = ["FA", "TV", "HD", "4K", "2K", "3D", "SP", "OVA", "OAD", "AI", "VR", "II", "III", "IV", "VIP"];
        let tokens: Vec<&str> = re_cjk_mask_tokens()
            .find_iter(&s)
            .map(|m| m.as_str())
            .collect();
        if tokens.len() >= 2 {
            let mut has_mask = false;
            let mut kept = Vec::new();
            for (i, tok) in tokens.iter().enumerate() {
                let is_upper = tok.chars().all(|c| c.is_ascii_uppercase());
                let prev_cjk = i > 0 && has_cjk(tokens[i - 1]);
                let next_cjk = i + 1 < tokens.len() && has_cjk(tokens[i + 1]);
                let is_trailing = i + 1 == tokens.len();
                if is_upper && (prev_cjk || next_cjk) && !(is_trailing && legit.contains(tok)) {
                    has_mask = true;
                } else {
                    kept.push(*tok);
                }
            }
            if has_mask && !kept.is_empty() {
                return kept.concat();
            }
        }
    }
    s
}

/// Extracts technical & release badges suitable for episode-level tags.
pub fn extract_tech_badges(filename: &str) -> Vec<String> {
    let lower = filename.to_ascii_lowercase();
    let mut badges = Vec::new();
    let mut push = |tag: &str| {
        if !badges.iter().any(|x| x == tag) {
            badges.push(tag.to_string());
        }
    };

    if lower.contains("2160p") || lower.contains("4k") || lower.contains("uhd") {
        push("4K");
    } else if lower.contains("1080p") || lower.contains("1080i") {
        push("1080P");
    } else if lower.contains("720p") {
        push("720P");
    }

    if lower.ends_with(".iso") {
        push("ISO原盘");
    } else if lower.contains("bdmv") {
        push("BDMV原盘");
    } else if lower.contains("remux") || lower.ends_with(".m2ts") {
        push("REMUX");
    } else if lower.contains("web-dl") || lower.contains("webdl") {
        push("WEB-DL");
    }

    if lower.contains("dovi") || lower.contains(".dv.") || lower.contains("dolby.vision") || filename.contains("杜比视界") {
        push("杜比视界");
    }
    if lower.contains("hdr10+") {
        push("HDR10+");
    } else if lower.contains("hdr") {
        push("HDR");
    }

    if lower.contains("atmos") || filename.contains("全景声") {
        push("Atmos");
    }
    if lower.contains("truehd") {
        push("TrueHD");
    } else if lower.contains("dts-hd") || lower.contains("dtshd") {
        push("DTS-HD");
    }

    if filename.contains("中字")
        || filename.contains("中英")
        || filename.contains("双语")
        || filename.contains("简中")
        || filename.contains("繁中")
    {
        push("中字");
    }
    if filename.contains("弹幕") {
        push("弹幕版");
    }

    badges
}

pub fn parse_media_filename(filename: &str, parent_dir: Option<&str>) -> ParsedMediaName {
    let is_noise = re_noise().is_match(filename);
    let lower = filename.to_ascii_lowercase();
    let disc_type = if lower.ends_with(".iso") {
        Some(DiscType::Iso)
    } else if lower == "bdmv" || lower.contains("bdmv") {
        Some(DiscType::Bdmv)
    } else if lower.contains("remux") || lower.ends_with(".m2ts") {
        Some(DiscType::Remux)
    } else {
        None
    };

    // Strip extension
    let stem = filename
        .rsplit_once('.')
        .map(|(s, ext)| if ext.len() <= 5 { s } else { filename })
        .unwrap_or(filename);

    let tech_badges = extract_tech_badges(filename);

    let mut season: Option<u32> = None;
    let mut episode: Option<u32> = None;
    let mut title_cut_idx = stem.len();

    if let Some(cap) = re_season_ep().captures(stem) {
        if let (Some(s), Some(e)) = (cap.get(1), cap.get(2)) {
            season = s.as_str().parse().ok();
            episode = e.as_str().parse().ok();
        } else if let (Some(s), Some(e)) = (cap.get(3), cap.get(4)) {
            season = s.as_str().parse().ok();
            episode = e.as_str().parse().ok();
        } else if let Some(e) = cap.get(5) {
            season = Some(1);
            episode = e.as_str().parse().ok();
        }
        if let Some(m) = cap.get(0) {
            title_cut_idx = title_cut_idx.min(m.start());
        }
    }

    // Extract year (ignore 1080/2160)
    let mut year: Option<u16> = None;
    for cap in re_year().captures_iter(stem) {
        if let Some(m) = cap.get(1) {
            if let Ok(y) = m.as_str().parse::<u16>() {
                if (1920..=2035).contains(&y) {
                    year = Some(y);
                    if m.start() > 0 {
                        title_cut_idx = title_cut_idx.min(m.start());
                    }
                    break;
                }
            }
        }
    }

    let raw_candidate = &stem[..title_cut_idx];
    let mut clean = re_brackets().replace_all(raw_candidate, " ").to_string();
    clean = re_edition_tokens().replace_all(&clean, " ").to_string();
    clean = clean.replace(['.', '_'], " ");
    clean = demask_chinese_title(&clean);
    clean = clean
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .trim_matches(|c: char| {
            matches!(
                c,
                '-' | '_' | '.' | ':' | '：' | ' ' | '(' | ')' | '（' | '）' | '[' | ']' | '【' | '】'
            )
        })
        .to_string();

    // Fallback to parent directory if filename is bare like "01.mkv" or "EP02.mp4"
    if (clean.is_empty() || clean.chars().all(|c| c.is_ascii_digit())) && parent_dir.is_some() {
        let p = parent_dir.unwrap();
        let mut p_clean = re_brackets().replace_all(p, " ").to_string();
        p_clean = re_edition_tokens().replace_all(&p_clean, " ").to_string();
        p_clean = demask_chinese_title(&p_clean);
        p_clean = p_clean
            .replace(['.', '_'], " ")
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
            .trim_matches(|c: char| {
                matches!(
                    c,
                    '-' | '_' | '.' | ':' | '：' | ' ' | '(' | ')' | '（' | '）' | '[' | ']' | '【' | '】'
                )
            })
            .to_string();
        if !p_clean.is_empty() {
            clean = p_clean;
        }
    }

    let kind = if episode.is_some() {
        MediaKind::Tv
    } else {
        MediaKind::Movie
    };

    ParsedMediaName {
        clean_title: clean,
        raw_title: stem.to_string(),
        kind,
        year,
        season,
        episode,
        disc_type,
        tech_badges,
        is_noise,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn demasks_anti_censorship_chinese_titles() {
        assert_eq!(demask_chinese_title("黑丨镜"), "黑镜");
        assert_eq!(demask_chinese_title("权|力|的|游|戏"), "权力的游戏");
        assert_eq!(demask_chinese_title("大BB朝1566"), "大朝1566");
        assert_eq!(demask_chinese_title("钢JJ金术师FA"), "钢金术师FA");
    }

    #[test]
    fn parses_tv_episode_with_badges_and_parent_fallback() {
        let p1 = parse_media_filename(
            "Breaking.Bad.S05E14.2160p.REMUX.DV.Atmos.TrueHD.中英双字.mkv",
            None,
        );
        assert_eq!(p1.kind, MediaKind::Tv);
        assert_eq!(p1.clean_title, "Breaking Bad");
        assert_eq!(p1.season, Some(5));
        assert_eq!(p1.episode, Some(14));
        assert_eq!(p1.disc_type, Some(DiscType::Remux));
        assert!(p1.tech_badges.contains(&"4K".to_string()));
        assert!(p1.tech_badges.contains(&"REMUX".to_string()));
        assert!(p1.tech_badges.contains(&"杜比视界".to_string()));
        assert!(p1.tech_badges.contains(&"Atmos".to_string()));
        assert!(p1.tech_badges.contains(&"中字".to_string()));

        let p2 = parse_media_filename("EP03.mkv", Some("黑丨镜 4K修复版 全弹幕版"));
        assert_eq!(p2.kind, MediaKind::Tv);
        assert_eq!(p2.episode, Some(3));
        assert_eq!(p2.clean_title, "黑镜");
        assert!(!p2.is_noise);

        let noise = parse_media_filename("Movie.2024.Trailer.mp4", None);
        assert!(noise.is_noise);
    }
}
