//! Local SQLite persistence layer (MIT) supporting:
//! - Multi-source merged media items & episodes (Quark + 115 + OpenList/WebDAV + Local/STRM)
//! - Dual-layer tags: Series-level `media_tags` AND Episode-level `episode_tags`
//! - Playback progress tracking with automatic watched threshold (>=90%)
//! - Encrypted cloud accounts storage

use crate::error::Result;
use crate::models::{now_ms, MediaKind, TagRecord};
use rusqlite::{params, Connection};
use std::path::Path;
use std::sync::Mutex;

pub struct Database {
    conn: Mutex<Connection>,
}

#[derive(Debug, Clone)]
pub struct MediaItemRow {
    pub id: String,
    pub kind: MediaKind,
    pub tmdb_id: Option<i64>,
    pub title: String,
    pub year: Option<i64>,
    pub overview: Option<String>,
    pub manual_locked: bool,
}

#[derive(Debug, Clone)]
pub struct EpisodeRow {
    pub id: String,
    pub media_id: String,
    pub season_number: u32,
    pub episode_number: u32,
    pub title: String,
    pub overview: String,
    pub still_local: Option<String>,
    pub rating: Option<f64>,
    pub watched: bool,
    pub position_sec: u64,
    pub duration_sec: u64,
}

#[derive(Debug, Clone)]
pub struct MediaFileRow {
    pub id: String,
    pub episode_id: String,
    pub source_id: String,
    pub provider: String,
    pub remote_id: String,
    pub file_name: String,
    pub file_size: u64,
    pub disc_type: Option<String>,
    pub mpls_playlist: Option<String>,
}

impl Database {
    pub fn open_in_memory() -> Result<Self> {
        let conn = Connection::open_in_memory()?;
        let db = Self {
            conn: Mutex::new(conn),
        };
        db.migrate()?;
        Ok(db)
    }

    pub fn open_file(path: &Path) -> Result<Self> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let conn = Connection::open(path)?;
        let db = Self {
            conn: Mutex::new(conn),
        };
        db.migrate()?;
        Ok(db)
    }

    pub fn migrate(&self) -> Result<()> {
        let conn = self.conn.lock().unwrap();
        conn.execute_batch(
            r#"
            PRAGMA foreign_keys = ON;
            PRAGMA journal_mode = WAL;

            CREATE TABLE IF NOT EXISTS accounts (
                id              TEXT PRIMARY KEY,
                provider        TEXT NOT NULL,
                nickname        TEXT,
                encrypted_cred  TEXT NOT NULL,
                config_json     TEXT,
                updated_at      INTEGER NOT NULL
            );

            CREATE TABLE IF NOT EXISTS media_items (
                id              TEXT PRIMARY KEY,
                kind            TEXT NOT NULL,
                tmdb_id         INTEGER,
                douban_id       TEXT,
                bgm_id          INTEGER,
                title           TEXT NOT NULL,
                original_title  TEXT,
                year            INTEGER,
                overview        TEXT,
                poster_local    TEXT,
                backdrop_local  TEXT,
                logo_local      TEXT,
                rating          REAL,
                status          TEXT,
                manual_locked   INTEGER DEFAULT 0,
                created_at      INTEGER NOT NULL,
                updated_at      INTEGER NOT NULL
            );

            CREATE TABLE IF NOT EXISTS episodes (
                id                  TEXT PRIMARY KEY,
                media_id            TEXT NOT NULL REFERENCES media_items(id) ON DELETE CASCADE,
                season_number       INTEGER NOT NULL DEFAULT 1,
                episode_number      INTEGER NOT NULL DEFAULT 1,
                title               TEXT NOT NULL DEFAULT '',
                overview            TEXT NOT NULL DEFAULT '',
                still_local         TEXT,
                air_date            TEXT,
                runtime_sec         INTEGER,
                rating              REAL,
                director            TEXT,
                guest_stars_json    TEXT,
                skip_intro_sec      INTEGER DEFAULT 0,
                skip_ending_sec     INTEGER DEFAULT 0,
                watched             INTEGER DEFAULT 0,
                position_sec        INTEGER DEFAULT 0,
                duration_sec        INTEGER DEFAULT 0,
                favorite            INTEGER DEFAULT 0,
                last_played_at      INTEGER,
                manual_locked       INTEGER DEFAULT 0
            );

            CREATE TABLE IF NOT EXISTS media_files (
                id              TEXT PRIMARY KEY,
                episode_id      TEXT NOT NULL REFERENCES episodes(id) ON DELETE CASCADE,
                source_id       TEXT NOT NULL,
                provider        TEXT NOT NULL,
                remote_id       TEXT NOT NULL,
                file_name       TEXT NOT NULL,
                file_size       INTEGER DEFAULT 0,
                disc_type       TEXT,
                mpls_playlist   TEXT,
                tech_badges_json TEXT
            );

            CREATE TABLE IF NOT EXISTS tags (
                id          INTEGER PRIMARY KEY AUTOINCREMENT,
                name        TEXT NOT NULL,
                category    TEXT NOT NULL,
                UNIQUE(name, category)
            );

            CREATE TABLE IF NOT EXISTS media_tags (
                media_id    TEXT NOT NULL REFERENCES media_items(id) ON DELETE CASCADE,
                tag_id      INTEGER NOT NULL REFERENCES tags(id) ON DELETE CASCADE,
                PRIMARY KEY (media_id, tag_id)
            );

            CREATE TABLE IF NOT EXISTS episode_tags (
                episode_id  TEXT NOT NULL REFERENCES episodes(id) ON DELETE CASCADE,
                tag_id      INTEGER NOT NULL REFERENCES tags(id) ON DELETE CASCADE,
                origin      TEXT NOT NULL DEFAULT 'scraped',
                PRIMARY KEY (episode_id, tag_id)
            );
            "#,
        )?;
        Ok(())
    }

    pub fn upsert_media_item(&self, item: &MediaItemRow) -> Result<()> {
        let conn = self.conn.lock().unwrap();
        let now = now_ms();
        let kind_str = match item.kind {
            MediaKind::Movie => "movie",
            MediaKind::Tv => "tv",
        };
        conn.execute(
            r#"
            INSERT INTO media_items (id, kind, tmdb_id, title, year, overview, manual_locked, created_at, updated_at)
            VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?8)
            ON CONFLICT(id) DO UPDATE SET
                title = CASE WHEN media_items.manual_locked = 1 THEN media_items.title ELSE excluded.title END,
                tmdb_id = COALESCE(excluded.tmdb_id, media_items.tmdb_id),
                year = COALESCE(excluded.year, media_items.year),
                overview = COALESCE(excluded.overview, media_items.overview),
                updated_at = excluded.updated_at
            "#,
            params![
                item.id,
                kind_str,
                item.tmdb_id,
                item.title,
                item.year,
                item.overview,
                if item.manual_locked { 1 } else { 0 },
                now
            ],
        )?;
        Ok(())
    }

    pub fn upsert_episode(&self, ep: &EpisodeRow) -> Result<()> {
        let conn = self.conn.lock().unwrap();
        conn.execute(
            r#"
            INSERT INTO episodes (id, media_id, season_number, episode_number, title, overview, still_local, rating, watched, position_sec, duration_sec)
            VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)
            ON CONFLICT(id) DO UPDATE SET
                title = CASE WHEN episodes.manual_locked = 1 THEN episodes.title ELSE excluded.title END,
                overview = CASE WHEN episodes.manual_locked = 1 THEN episodes.overview ELSE excluded.overview END,
                still_local = COALESCE(excluded.still_local, episodes.still_local),
                rating = COALESCE(excluded.rating, episodes.rating)
            "#,
            params![
                ep.id,
                ep.media_id,
                ep.season_number,
                ep.episode_number,
                ep.title,
                ep.overview,
                ep.still_local,
                ep.rating,
                if ep.watched { 1 } else { 0 },
                ep.position_sec as i64,
                ep.duration_sec as i64
            ],
        )?;
        Ok(())
    }

    pub fn attach_media_file(&self, file: &MediaFileRow) -> Result<()> {
        let conn = self.conn.lock().unwrap();
        conn.execute(
            r#"
            INSERT OR REPLACE INTO media_files
                (id, episode_id, source_id, provider, remote_id, file_name, file_size, disc_type, mpls_playlist)
            VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)
            "#,
            params![
                file.id,
                file.episode_id,
                file.source_id,
                file.provider,
                file.remote_id,
                file.file_name,
                file.file_size as i64,
                file.disc_type,
                file.mpls_playlist
            ],
        )?;
        Ok(())
    }

    pub fn list_episode_files(&self, episode_id: &str) -> Result<Vec<MediaFileRow>> {
        let conn = self.conn.lock().unwrap();
        let mut stmt = conn.prepare(
            "SELECT id, episode_id, source_id, provider, remote_id, file_name, file_size, disc_type, mpls_playlist FROM media_files WHERE episode_id = ?1 ORDER BY file_size DESC",
        )?;
        let rows = stmt
            .query_map(params![episode_id], |row| {
                Ok(MediaFileRow {
                    id: row.get(0)?,
                    episode_id: row.get(1)?,
                    source_id: row.get(2)?,
                    provider: row.get(3)?,
                    remote_id: row.get(4)?,
                    file_name: row.get(5)?,
                    file_size: row.get::<_, i64>(6)? as u64,
                    disc_type: row.get(7)?,
                    mpls_playlist: row.get(8)?,
                })
            })?
            .collect::<std::result::Result<Vec<_>, _>>()?;
        Ok(rows)
    }

    fn ensure_tag(conn: &Connection, name: &str, category: &str) -> Result<i64> {
        conn.execute(
            "INSERT OR IGNORE INTO tags (name, category) VALUES (?1, ?2)",
            params![name, category],
        )?;
        let id: i64 = conn.query_row(
            "SELECT id FROM tags WHERE name = ?1 AND category = ?2",
            params![name, category],
            |r| r.get(0),
        )?;
        Ok(id)
    }

    pub fn add_media_tag(&self, media_id: &str, name: &str, category: &str) -> Result<()> {
        let conn = self.conn.lock().unwrap();
        let tag_id = Self::ensure_tag(&conn, name, category)?;
        conn.execute(
            "INSERT OR IGNORE INTO media_tags (media_id, tag_id) VALUES (?1, ?2)",
            params![media_id, tag_id],
        )?;
        Ok(())
    }

    pub fn add_episode_tag(
        &self,
        episode_id: &str,
        name: &str,
        category: &str,
        origin: &str,
    ) -> Result<()> {
        let conn = self.conn.lock().unwrap();
        let tag_id = Self::ensure_tag(&conn, name, category)?;
        conn.execute(
            "INSERT OR IGNORE INTO episode_tags (episode_id, tag_id, origin) VALUES (?1, ?2, ?3)",
            params![episode_id, tag_id, origin],
        )?;
        Ok(())
    }

    pub fn get_episode_tags(&self, episode_id: &str) -> Result<Vec<TagRecord>> {
        let conn = self.conn.lock().unwrap();
        let mut stmt = conn.prepare(
            r#"
            SELECT t.id, t.name, t.category
            FROM tags t
            INNER JOIN episode_tags et ON et.tag_id = t.id
            WHERE et.episode_id = ?1
            ORDER BY t.category, t.name
            "#,
        )?;
        let rows = stmt
            .query_map(params![episode_id], |r| {
                Ok(TagRecord {
                    id: r.get(0)?,
                    name: r.get(1)?,
                    category: r.get(2)?,
                })
            })?
            .collect::<std::result::Result<Vec<_>, _>>()?;
        Ok(rows)
    }

    pub fn find_episodes_by_tag(&self, tag_name: &str) -> Result<Vec<String>> {
        let conn = self.conn.lock().unwrap();
        let mut stmt = conn.prepare(
            r#"
            SELECT et.episode_id
            FROM episode_tags et
            INNER JOIN tags t ON t.id = et.tag_id
            WHERE t.name = ?1
            ORDER BY et.episode_id
            "#,
        )?;
        let rows = stmt
            .query_map(params![tag_name], |r| r.get::<_, String>(0))?
            .collect::<std::result::Result<Vec<_>, _>>()?;
        Ok(rows)
    }

    /// Updates playback progress and automatically marks watched when `position / duration >= threshold`.
    pub fn update_playback_progress(
        &self,
        episode_id: &str,
        position_sec: u64,
        duration_sec: u64,
        watched_threshold_percent: u8,
    ) -> Result<bool> {
        let watched = duration_sec > 0
            && (position_sec * 100) >= (duration_sec * (watched_threshold_percent as u64));
        let conn = self.conn.lock().unwrap();
        conn.execute(
            r#"
            UPDATE episodes
            SET position_sec = ?1,
                duration_sec = CASE WHEN ?2 > 0 THEN ?2 ELSE duration_sec END,
                watched = CASE WHEN ?3 = 1 THEN 1 ELSE watched END,
                last_played_at = ?4
            WHERE id = ?5
            "#,
            params![
                position_sec as i64,
                duration_sec as i64,
                if watched { 1 } else { 0 },
                now_ms(),
                episode_id
            ],
        )?;
        Ok(watched)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sqlite_multi_source_episode_and_dual_layer_tags_work() {
        let db = Database::open_in_memory().unwrap();
        db.upsert_media_item(&MediaItemRow {
            id: "tv_1396".into(),
            kind: MediaKind::Tv,
            tmdb_id: Some(1396),
            title: "绝命毒师".into(),
            year: Some(2008),
            overview: Some("化学老师制毒。".into()),
            manual_locked: true,
        })
        .unwrap();

        // ManualLocked protects local title from overwrite on rescan!
        db.upsert_media_item(&MediaItemRow {
            id: "tv_1396".into(),
            kind: MediaKind::Tv,
            tmdb_id: Some(1396),
            title: "ShouldNotOverwrite".into(),
            year: Some(2008),
            overview: None,
            manual_locked: false,
        })
        .unwrap();

        db.upsert_episode(&EpisodeRow {
            id: "ep_s05e14".into(),
            media_id: "tv_1396".into(),
            season_number: 5,
            episode_number: 14,
            title: "奥兹曼迪亚斯".into(),
            overview: "命运彻底崩塌。".into(),
            still_local: Some("cache/s05e14.jpg".into()),
            rating: Some(9.9),
            watched: false,
            position_sec: 0,
            duration_sec: 2880,
        })
        .unwrap();

        // Attach Quark + 115 multi-source files onto the exact same episode!
        db.attach_media_file(&MediaFileRow {
            id: "mf_quark".into(),
            episode_id: "ep_s05e14".into(),
            source_id: "acc_q1".into(),
            provider: "quark".into(),
            remote_id: "fid_q14".into(),
            file_name: "S05E14.4K.REMUX.mkv".into(),
            file_size: 25_000_000_000,
            disc_type: Some("remux".into()),
            mpls_playlist: None,
        })
        .unwrap();
        db.attach_media_file(&MediaFileRow {
            id: "mf_115".into(),
            episode_id: "ep_s05e14".into(),
            source_id: "acc_115".into(),
            provider: "115".into(),
            remote_id: "pc_14".into(),
            file_name: "S05E14.BluRay.iso".into(),
            file_size: 42_000_000_000,
            disc_type: Some("iso".into()),
            mpls_playlist: Some("00800.mpls".into()),
        })
        .unwrap();

        let files = db.list_episode_files("ep_s05e14").unwrap();
        assert_eq!(files.len(), 2);
        assert_eq!(files[0].provider, "115"); // sorted by size DESC

        // Dual-layer tags: series-level + episode-level
        db.add_media_tag("tv_1396", "犯罪", "genre").unwrap();
        db.add_episode_tag("ep_s05e14", "高分神回", "episode_type", "scraped")
            .unwrap();
        db.add_episode_tag("ep_s05e14", "4K", "tech", "parsed")
            .unwrap();
        db.add_episode_tag("ep_s05e14", "夸克直连", "source", "parsed")
            .unwrap();

        let ep_tags = db.get_episode_tags("ep_s05e14").unwrap();
        assert_eq!(ep_tags.len(), 3);
        let hits = db.find_episodes_by_tag("高分神回").unwrap();
        assert_eq!(hits, vec!["ep_s05e14"]);

        // Progress sync: 50% -> not watched; 92% -> auto watched!
        assert!(!db.update_playback_progress("ep_s05e14", 1440, 2880, 90).unwrap());
        assert!(db.update_playback_progress("ep_s05e14", 2650, 2880, 90).unwrap());
    }
}
