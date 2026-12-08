//! Pure-Rust Blu-ray `.mpls` binary playlist parser & virtual contiguous `.m2ts` segment mapper.
//!
//! Enables zero-driver Blu-ray disc inspection over remote cloud/WebDAV storage using only
//! a few KB of HTTP Range requests: identifies the main movie playlist or individual TV
//! disc episode playlists, chapters, and seamless-branching `.m2ts` clip sequences.

use crate::error::{CloudError, Result};
use serde::{Deserialize, Serialize};

const TICKS_PER_SECOND: f64 = 45_000.0;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct MplsPlayItem {
    pub clip_name: String, // e.g. "00001.m2ts"
    pub in_time_ticks: u32,
    pub out_time_ticks: u32,
    pub duration_sec: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct MplsChapter {
    pub play_item_ref: u16,
    pub mark_time_ticks: u32,
    pub timestamp_sec: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct MplsPlaylist {
    pub version: String, // "0100" | "0200" | "0300"
    pub items: Vec<MplsPlayItem>,
    pub chapters: Vec<MplsChapter>,
    pub total_duration_sec: f64,
}

/// Parses a Blu-ray `BDMV/PLAYLIST/*.mpls` binary buffer.
pub fn parse_mpls(bytes: &[u8]) -> Result<MplsPlaylist> {
    if bytes.len() < 40 {
        return Err(CloudError::BluRay("MPLS file shorter than 40-byte header".into()));
    }
    if &bytes[0..4] != b"MPLS" {
        return Err(CloudError::BluRay("Invalid MPLS magic header".into()));
    }
    let version = String::from_utf8_lossy(&bytes[4..8]).to_string();
    let playlist_start = read_u32_be(bytes, 8)? as usize;
    let playlist_mark_start = read_u32_be(bytes, 12)? as usize;

    // Parse PlayList section
    if playlist_start + 10 > bytes.len() {
        return Err(CloudError::BluRay("PlayList offset out of bounds".into()));
    }
    let item_count = read_u16_be(bytes, playlist_start + 6)? as usize;
    let mut cursor = playlist_start + 10;
    let mut items = Vec::with_capacity(item_count);
    let mut item_offsets_sec = Vec::with_capacity(item_count);
    let mut acc_sec = 0.0f64;

    for _ in 0..item_count {
        if cursor + 2 > bytes.len() {
            return Err(CloudError::BluRay("PlayItem length truncated".into()));
        }
        let item_len = read_u16_be(bytes, cursor)? as usize;
        let item_start = cursor + 2;
        if item_start + item_len > bytes.len() || item_len < 22 {
            return Err(CloudError::BluRay("PlayItem body out of bounds".into()));
        }
        let clip_id = String::from_utf8_lossy(&bytes[item_start..item_start + 5])
            .trim()
            .to_string();
        let codec_id = String::from_utf8_lossy(&bytes[item_start + 5..item_start + 9])
            .trim()
            .to_string();
        let ext = if codec_id.eq_ignore_ascii_case("M2TS") {
            "m2ts"
        } else {
            "m2ts"
        };
        let in_time = read_u32_be(bytes, item_start + 14)?;
        let out_time = read_u32_be(bytes, item_start + 18)?;
        let dur_sec = if out_time >= in_time {
            (out_time - in_time) as f64 / TICKS_PER_SECOND
        } else {
            0.0
        };
        item_offsets_sec.push(acc_sec);
        acc_sec += dur_sec;

        items.push(MplsPlayItem {
            clip_name: format!("{clip_id}.{ext}"),
            in_time_ticks: in_time,
            out_time_ticks: out_time,
            duration_sec: dur_sec,
        });
        cursor = item_start + item_len;
    }

    // Parse PlayListMark (chapters)
    let mut chapters = Vec::new();
    if playlist_mark_start > 0 && playlist_mark_start + 6 <= bytes.len() {
        let mark_count = read_u16_be(bytes, playlist_mark_start + 4)? as usize;
        let mut mcur = playlist_mark_start + 6;
        for _ in 0..mark_count {
            if mcur + 14 > bytes.len() {
                break;
            }
            let mark_type = bytes[mcur + 1];
            let play_item_ref = read_u16_be(bytes, mcur + 2)?;
            let mark_time = read_u32_be(bytes, mcur + 4)?;
            // 0x01 = entry mark (chapter)
            if mark_type == 0x01 {
                if let Some(item) = items.get(play_item_ref as usize) {
                    let base = item_offsets_sec[play_item_ref as usize];
                    let rel = mark_time.saturating_sub(item.in_time_ticks) as f64 / TICKS_PER_SECOND;
                    chapters.push(MplsChapter {
                        play_item_ref,
                        mark_time_ticks: mark_time,
                        timestamp_sec: base + rel,
                    });
                }
            }
            mcur += 14;
        }
    }

    Ok(MplsPlaylist {
        version,
        items,
        chapters,
        total_duration_sec: acc_sec,
    })
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VirtualSegment {
    pub clip_name: String,
    pub size: u64,
    pub virtual_start: u64,
    pub virtual_end: u64, // inclusive
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MappedSlice {
    pub segment_index: usize,
    pub clip_name: String,
    pub clip_start: u64,
    pub clip_end: u64, // inclusive
}

/// Maps contiguous byte ranges onto a multi-clip seamless-branching Blu-ray playlist.
#[derive(Debug, Clone)]
pub struct VirtualSegmentMap {
    segments: Vec<VirtualSegment>,
    total_size: u64,
}

impl VirtualSegmentMap {
    pub fn from_clips(clips: Vec<(String, u64)>) -> Self {
        let mut segments = Vec::new();
        let mut offset = 0u64;
        for (name, size) in clips {
            if size == 0 {
                continue;
            }
            segments.push(VirtualSegment {
                clip_name: name,
                size,
                virtual_start: offset,
                virtual_end: offset + size - 1,
            });
            offset += size;
        }
        Self {
            segments,
            total_size: offset,
        }
    }

    pub fn total_size(&self) -> u64 {
        self.total_size
    }

    pub fn segments(&self) -> &[VirtualSegment] {
        &self.segments
    }

    /// Resolves a virtual byte range `[start, end]` (inclusive) into ordered underlying clip slices.
    pub fn map_range(&self, start: u64, end: u64) -> Result<Vec<MappedSlice>> {
        if self.total_size == 0 || start > end || end >= self.total_size {
            return Err(CloudError::BluRay(format!(
                "Virtual byte range [{start}..={end}] out of bounds (total={})",
                self.total_size
            )));
        }
        let mut out = Vec::new();
        for (idx, seg) in self.segments.iter().enumerate() {
            if seg.virtual_end < start {
                continue;
            }
            if seg.virtual_start > end {
                break;
            }
            let overlap_start = start.max(seg.virtual_start);
            let overlap_end = end.min(seg.virtual_end);
            out.push(MappedSlice {
                segment_index: idx,
                clip_name: seg.clip_name.clone(),
                clip_start: overlap_start - seg.virtual_start,
                clip_end: overlap_end - seg.virtual_start,
            });
        }
        Ok(out)
    }
}

fn read_u16_be(buf: &[u8], off: usize) -> Result<u16> {
    if off + 2 > buf.len() {
        return Err(CloudError::BluRay("unexpected EOF reading u16".into()));
    }
    Ok(u16::from_be_bytes([buf[off], buf[off + 1]]))
}

fn read_u32_be(buf: &[u8], off: usize) -> Result<u32> {
    if off + 4 > buf.len() {
        return Err(CloudError::BluRay("unexpected EOF reading u32".into()));
    }
    Ok(u32::from_be_bytes([
        buf[off],
        buf[off + 1],
        buf[off + 2],
        buf[off + 3],
    ]))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn build_synthetic_mpls() -> Vec<u8> {
        let mut buf = vec![0u8; 40];
        buf[0..8].copy_from_slice(b"MPLS0200");
        let pl_start: u32 = 40;
        buf[8..12].copy_from_slice(&pl_start.to_be_bytes());

        // PlayList header (10 bytes): len(4), reserved(2), item_count(2)=2, subitem_count(2)=0
        let mut pl = Vec::new();
        pl.extend_from_slice(&0u32.to_be_bytes()); // placeholder length
        pl.extend_from_slice(&0u16.to_be_bytes());
        pl.extend_from_slice(&2u16.to_be_bytes());
        pl.extend_from_slice(&0u16.to_be_bytes());

        // PlayItem 0: 00001.m2ts, 600s (in=45000, out=45000 + 600*45000)
        let mut item0 = vec![0u8; 22];
        item0[0..5].copy_from_slice(b"00001");
        item0[5..9].copy_from_slice(b"M2TS");
        item0[14..18].copy_from_slice(&45_000u32.to_be_bytes());
        item0[18..22].copy_from_slice(&(45_000u32 + 600 * 45_000).to_be_bytes());
        pl.extend_from_slice(&(item0.len() as u16).to_be_bytes());
        pl.extend_from_slice(&item0);

        // PlayItem 1: 00002.m2ts, 300s (in=45000, out=45000 + 300*45000)
        let mut item1 = vec![0u8; 22];
        item1[0..5].copy_from_slice(b"00002");
        item1[5..9].copy_from_slice(b"M2TS");
        item1[14..18].copy_from_slice(&45_000u32.to_be_bytes());
        item1[18..22].copy_from_slice(&(45_000u32 + 300 * 45_000).to_be_bytes());
        pl.extend_from_slice(&(item1.len() as u16).to_be_bytes());
        pl.extend_from_slice(&item1);

        buf.extend_from_slice(&pl);

        // PlayListMark section
        let mark_start = buf.len() as u32;
        buf[12..16].copy_from_slice(&mark_start.to_be_bytes());
        buf.extend_from_slice(&30u32.to_be_bytes()); // section length
        buf.extend_from_slice(&2u16.to_be_bytes()); // 2 marks

        // Chapter 1 at 0s of item 0
        let mut m0 = vec![0u8; 14];
        m0[1] = 0x01;
        m0[2..4].copy_from_slice(&0u16.to_be_bytes());
        m0[4..8].copy_from_slice(&45_000u32.to_be_bytes());
        buf.extend_from_slice(&m0);

        // Chapter 2 at +120s into item 1 (total 720s)
        let mut m1 = vec![0u8; 14];
        m1[1] = 0x01;
        m1[2..4].copy_from_slice(&1u16.to_be_bytes());
        m1[4..8].copy_from_slice(&(45_000u32 + 120 * 45_000).to_be_bytes());
        buf.extend_from_slice(&m1);

        buf
    }

    #[test]
    fn parses_mpls_playlist_items_durations_and_chapters() {
        let bin = build_synthetic_mpls();
        let pl = parse_mpls(&bin).unwrap();
        assert_eq!(pl.version, "0200");
        assert_eq!(pl.items.len(), 2);
        assert_eq!(pl.items[0].clip_name, "00001.m2ts");
        assert_eq!(pl.items[1].clip_name, "00002.m2ts");
        assert!((pl.total_duration_sec - 900.0).abs() < 1e-6);
        assert_eq!(pl.chapters.len(), 2);
        assert!((pl.chapters[1].timestamp_sec - 720.0).abs() < 1e-6);
    }

    #[test]
    fn virtual_segment_map_splits_cross_clip_ranges() {
        let map = VirtualSegmentMap::from_clips(vec![
            ("00001.m2ts".into(), 1000),
            ("00002.m2ts".into(), 500),
            ("00003.m2ts".into(), 800),
        ]);
        assert_eq!(map.total_size(), 2300);

        let slices = map.map_range(800, 1699).unwrap();
        assert_eq!(slices.len(), 3);
        assert_eq!(slices[0].clip_name, "00001.m2ts");
        assert_eq!((slices[0].clip_start, slices[0].clip_end), (800, 999));
        assert_eq!(slices[1].clip_name, "00002.m2ts");
        assert_eq!((slices[1].clip_start, slices[1].clip_end), (0, 499));
        assert_eq!(slices[2].clip_name, "00003.m2ts");
        assert_eq!((slices[2].clip_start, slices[2].clip_end), (0, 199));
    }
}
