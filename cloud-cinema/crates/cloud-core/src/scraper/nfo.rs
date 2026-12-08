//! Kodi / Jellyfin compatible `.nfo` XML serializer & parser (MIT).
//!
//! Supports:
//! - `tvshow.nfo` (TV Series metadata + `<tmdbid>` + `<genre>` + `<studio>` + `<tag>`)
//! - `<episode>.nfo` (Episode title, plot, airdate, rating, director, guest stars, `<tag>` badges)
//! - `<movie>.nfo` (Movie metadata + `<tmdbid>` + `<tag>` badges)

use crate::error::{CloudError, Result};
use crate::models::EpisodeMetadata;
use crate::scraper::tmdb::{MovieDetail, TvSeriesDetail};
use quick_xml::events::{BytesEnd, BytesStart, BytesText, Event};
use quick_xml::{Reader, Writer};
use std::io::Cursor;

fn write_elem(w: &mut Writer<Cursor<Vec<u8>>>, tag: &str, val: &str) -> Result<()> {
    w.write_event(Event::Start(BytesStart::new(tag)))
        .map_err(|e| CloudError::Xml(e.to_string()))?;
    w.write_event(Event::Text(BytesText::new(val)))
        .map_err(|e| CloudError::Xml(e.to_string()))?;
    w.write_event(Event::End(BytesEnd::new(tag)))
        .map_err(|e| CloudError::Xml(e.to_string()))?;
    Ok(())
}

pub fn serialize_tvshow_nfo(show: &TvSeriesDetail) -> Result<String> {
    let mut writer = Writer::new_with_indent(Cursor::new(Vec::new()), b' ', 2);
    writer
        .write_event(Event::Start(BytesStart::new("tvshow")))
        .map_err(|e| CloudError::Xml(e.to_string()))?;

    write_elem(&mut writer, "title", &show.title)?;
    if let Some(orig) = &show.original_title {
        write_elem(&mut writer, "originaltitle", orig)?;
    }
    if let Some(y) = show.year {
        write_elem(&mut writer, "year", &y.to_string())?;
    }
    write_elem(&mut writer, "plot", &show.overview)?;
    write_elem(&mut writer, "tmdbid", &show.tmdb_id.to_string())?;
    if let Some(r) = show.rating {
        write_elem(&mut writer, "rating", &format!("{r:.1}"))?;
    }
    if let Some(st) = &show.status {
        write_elem(&mut writer, "status", st)?;
    }
    for g in &show.genres {
        write_elem(&mut writer, "genre", g)?;
    }
    for s in &show.studios {
        write_elem(&mut writer, "studio", s)?;
    }
    for k in &show.keywords {
        write_elem(&mut writer, "tag", k)?;
    }

    writer
        .write_event(Event::End(BytesEnd::new("tvshow")))
        .map_err(|e| CloudError::Xml(e.to_string()))?;

    let bytes = writer.into_inner().into_inner();
    let xml = String::from_utf8(bytes).map_err(|e| CloudError::Xml(e.to_string()))?;
    Ok(format!("<?xml version=\"1.0\" encoding=\"utf-8\" standalone=\"yes\"?>\n{xml}"))
}

pub fn serialize_movie_nfo(movie: &MovieDetail, extra_tags: &[String]) -> Result<String> {
    let mut writer = Writer::new_with_indent(Cursor::new(Vec::new()), b' ', 2);
    writer
        .write_event(Event::Start(BytesStart::new("movie")))
        .map_err(|e| CloudError::Xml(e.to_string()))?;

    write_elem(&mut writer, "title", &movie.title)?;
    if let Some(orig) = &movie.original_title {
        write_elem(&mut writer, "originaltitle", orig)?;
    }
    if let Some(y) = movie.year {
        write_elem(&mut writer, "year", &y.to_string())?;
    }
    write_elem(&mut writer, "plot", &movie.overview)?;
    write_elem(&mut writer, "tmdbid", &movie.tmdb_id.to_string())?;
    if let Some(r) = movie.rating {
        write_elem(&mut writer, "rating", &format!("{r:.1}"))?;
    }
    if let Some(rt) = movie.runtime_sec {
        write_elem(&mut writer, "runtime", &(rt / 60).to_string())?;
    }
    for g in &movie.genres {
        write_elem(&mut writer, "genre", g)?;
    }
    for s in &movie.studios {
        write_elem(&mut writer, "studio", s)?;
    }
    for t in &movie.tags {
        write_elem(&mut writer, "tag", t)?;
    }
    for t in extra_tags {
        write_elem(&mut writer, "tag", t)?;
    }

    writer
        .write_event(Event::End(BytesEnd::new("movie")))
        .map_err(|e| CloudError::Xml(e.to_string()))?;

    let bytes = writer.into_inner().into_inner();
    let xml = String::from_utf8(bytes).map_err(|e| CloudError::Xml(e.to_string()))?;
    Ok(format!("<?xml version=\"1.0\" encoding=\"utf-8\" standalone=\"yes\"?>\n{xml}"))
}

pub fn serialize_episode_nfo(ep: &EpisodeMetadata) -> Result<String> {
    let mut writer = Writer::new_with_indent(Cursor::new(Vec::new()), b' ', 2);

    writer
        .write_event(Event::Start(BytesStart::new("episodedetails")))
        .map_err(|e| CloudError::Xml(e.to_string()))?;

    write_elem(&mut writer, "title", &ep.title)?;
    write_elem(&mut writer, "season", &ep.season_number.to_string())?;
    write_elem(&mut writer, "episode", &ep.episode_number.to_string())?;
    write_elem(&mut writer, "plot", &ep.overview)?;

    if let Some(aired) = &ep.air_date {
        write_elem(&mut writer, "aired", aired)?;
    }
    if let Some(r) = ep.rating {
        write_elem(&mut writer, "rating", &format!("{r:.1}"))?;
    }
    if let Some(rt) = ep.runtime_sec {
        write_elem(&mut writer, "runtime", &(rt / 60).to_string())?;
    }
    if let Some(dir) = &ep.director {
        write_elem(&mut writer, "director", dir)?;
    }
    if let Some(still) = &ep.still_url {
        write_elem(&mut writer, "thumb", still)?;
    }
    for guest in &ep.guest_stars {
        writer
            .write_event(Event::Start(BytesStart::new("actor")))
            .map_err(|e| CloudError::Xml(e.to_string()))?;
        write_elem(&mut writer, "name", guest)?;
        write_elem(&mut writer, "type", "GuestStar")?;
        writer
            .write_event(Event::End(BytesEnd::new("actor")))
            .map_err(|e| CloudError::Xml(e.to_string()))?;
    }
    for tag in &ep.tags {
        write_elem(&mut writer, "tag", tag)?;
    }

    writer
        .write_event(Event::End(BytesEnd::new("episodedetails")))
        .map_err(|e| CloudError::Xml(e.to_string()))?;

    let bytes = writer.into_inner().into_inner();
    let xml = String::from_utf8(bytes).map_err(|e| CloudError::Xml(e.to_string()))?;
    Ok(format!("<?xml version=\"1.0\" encoding=\"utf-8\" standalone=\"yes\"?>\n{xml}"))
}

pub fn parse_episode_nfo(xml: &str) -> Result<EpisodeMetadata> {
    let mut reader = Reader::from_str(xml);
    reader.config_mut().trim_text(true);
    let mut buf = Vec::new();

    let mut ep = EpisodeMetadata {
        season_number: 1,
        episode_number: 1,
        title: String::new(),
        overview: String::new(),
        still_url: None,
        air_date: None,
        runtime_sec: None,
        rating: None,
        director: None,
        guest_stars: Vec::new(),
        tags: Vec::new(),
    };

    let mut stack: Vec<String> = Vec::new();
    let mut actor_name = String::new();

    loop {
        match reader.read_event_into(&mut buf) {
            Ok(Event::Start(e)) => {
                let name = String::from_utf8_lossy(e.local_name().as_ref()).to_ascii_lowercase();
                if name == "actor" {
                    actor_name.clear();
                }
                stack.push(name);
            }
            Ok(Event::Text(t)) => {
                let text = t.unescape().unwrap_or_default().to_string();
                let current = stack.last().map(|s| s.as_str()).unwrap_or("");
                let parent = if stack.len() >= 2 {
                    stack[stack.len() - 2].as_str()
                } else {
                    ""
                };
                if parent == "actor" && current == "name" {
                    actor_name = text;
                } else {
                    match current {
                        "title" => ep.title = text,
                        "season" => {
                            if let Ok(n) = text.parse() {
                                ep.season_number = n;
                            }
                        }
                        "episode" => {
                            if let Ok(n) = text.parse() {
                                ep.episode_number = n;
                            }
                        }
                        "plot" => ep.overview = text,
                        "aired" => ep.air_date = Some(text),
                        "rating" => ep.rating = text.parse().ok(),
                        "runtime" => {
                            ep.runtime_sec = text.parse::<u32>().ok().map(|m| m * 60);
                        }
                        "director" => ep.director = Some(text),
                        "thumb" => ep.still_url = Some(text),
                        "tag" => {
                            if !text.is_empty() && !ep.tags.contains(&text) {
                                ep.tags.push(text);
                            }
                        }
                        _ => {}
                    }
                }
            }
            Ok(Event::End(e)) => {
                let name = String::from_utf8_lossy(e.local_name().as_ref()).to_ascii_lowercase();
                if name == "actor" && !actor_name.is_empty() {
                    ep.guest_stars.push(actor_name.clone());
                    actor_name.clear();
                }
                stack.pop();
            }
            Ok(Event::Eof) => break,
            Err(e) => return Err(CloudError::Xml(format!("NFO parse error: {e}"))),
            _ => {}
        }
        buf.clear();
    }

    Ok(ep)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn episode_and_tvshow_nfo_roundtrip_preserve_tags_and_tmdbid() {
        let ep = EpisodeMetadata {
            season_number: 5,
            episode_number: 14,
            title: "Ozymandias".into(),
            overview: "Everyone copes with radically changed circumstances.".into(),
            still_url: Some("https://image.tmdb.org/t/p/original/still.jpg".into()),
            air_date: Some("2013-09-15".into()),
            runtime_sec: Some(2880),
            rating: Some(9.9),
            director: Some("Rian Johnson".into()),
            guest_stars: vec!["Michael Bowen".into(), "Kevin Rankin".into()],
            tags: vec!["4K".into(), "REMUX".into(), "夸克直连".into(), "神回".into()],
        };

        let xml = serialize_episode_nfo(&ep).unwrap();
        assert!(xml.contains("<tag>神回</tag>"));
        let parsed = parse_episode_nfo(&xml).unwrap();
        assert_eq!(parsed.tags, ep.tags);

        let tv_xml = serialize_tvshow_nfo(&TvSeriesDetail {
            tmdb_id: 1396,
            title: "绝命毒师".into(),
            original_title: Some("Breaking Bad".into()),
            year: Some(2008),
            overview: "化学老师制毒。".into(),
            rating: Some(9.5),
            status: Some("Ended".into()),
            poster_url: None,
            backdrop_url: None,
            genres: vec!["犯罪".into()],
            studios: vec!["AMC".into()],
            keywords: vec!["毒枭".into()],
        })
        .unwrap();
        assert!(tv_xml.contains("<tmdbid>1396</tmdbid>"));
        assert!(tv_xml.contains("<genre>犯罪</genre>"));
    }
}
