//! TMDB v3 Metadata Scraper supporting:
//! - TV & Movie search (`search_tv`, `search_movie`)
//! - Full TV series detail (`fetch_tv_detail`: genres, studios, keywords, poster/backdrop)
//! - Single-call batch season scraping (`/tv/{id}/season/{season}`)
//! - Local image caching (`download_image`) + optional HTTP proxy & custom API/image mirrors

use crate::error::{CloudError, Result};
use crate::models::EpisodeMetadata;
use reqwest::{Client, Proxy};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::path::Path;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct TvSeriesDetail {
    pub tmdb_id: u64,
    pub title: String,
    pub original_title: Option<String>,
    pub year: Option<u16>,
    pub overview: String,
    pub rating: Option<f64>,
    pub status: Option<String>,
    pub poster_url: Option<String>,
    pub backdrop_url: Option<String>,
    pub genres: Vec<String>,
    pub studios: Vec<String>,
    pub keywords: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct MovieDetail {
    pub tmdb_id: u64,
    pub title: String,
    pub original_title: Option<String>,
    pub year: Option<u16>,
    pub overview: String,
    pub rating: Option<f64>,
    pub runtime_sec: Option<u32>,
    pub poster_url: Option<String>,
    pub backdrop_url: Option<String>,
    pub genres: Vec<String>,
    pub studios: Vec<String>,
    pub tags: Vec<String>,
}

#[derive(Debug, Clone)]
pub struct TmdbClient {
    api_key: String,
    api_base: String,
    image_base: String,
    language: String,
    http: Client,
}

impl TmdbClient {
    pub fn new(api_key: impl Into<String>, language: impl Into<String>) -> Result<Self> {
        Self::with_proxy(api_key, language, None)
    }

    pub fn with_proxy(
        api_key: impl Into<String>,
        language: impl Into<String>,
        proxy_url: Option<&str>,
    ) -> Result<Self> {
        let mut builder = Client::builder()
            .gzip(true)
            .timeout(std::time::Duration::from_secs(20));
        if let Some(p) = proxy_url.map(|s| s.trim()).filter(|s| !s.is_empty()) {
            builder = builder.proxy(Proxy::all(p)?);
        }
        Ok(Self {
            api_key: api_key.into(),
            api_base: "https://api.themoviedb.org/3".into(),
            image_base: "https://image.tmdb.org/t/p/w780".into(),
            language: language.into(),
            http: builder.build()?,
        })
    }

    pub fn with_api_base(mut self, base: impl Into<String>) -> Self {
        let b = base.into();
        if !b.trim().is_empty() {
            self.api_base = b.trim().trim_end_matches('/').to_string();
        }
        self
    }

    pub fn with_image_base(mut self, base: impl Into<String>) -> Self {
        let b = base.into();
        if !b.trim().is_empty() {
            self.image_base = b.trim().trim_end_matches('/').to_string();
        }
        self
    }

    fn build_img(&self, path: Option<&str>) -> Option<String> {
        path.filter(|s| !s.is_empty())
            .map(|p| format!("{}{}", self.image_base, p))
    }

    /// Searches TMDB TV shows by cleaned title + optional year, returning the best matching `tmdb_id`.
    pub async fn search_tv(&self, query: &str, year: Option<u16>) -> Result<Option<u64>> {
        if query.trim().is_empty() {
            return Ok(None);
        }
        let mut url = format!(
            "{}/search/tv?api_key={}&language={}&query={}",
            self.api_base,
            urlencoding::encode(&self.api_key),
            urlencoding::encode(&self.language),
            urlencoding::encode(query.trim())
        );
        if let Some(y) = year {
            url.push_str(&format!("&first_air_date_year={y}"));
        }
        let resp = self.http.get(&url).send().await?;
        if !resp.status().is_success() {
            return Err(CloudError::Upstream {
                code: resp.status().as_u16() as i64,
                message: format!("TMDB search_tv failed: HTTP {}", resp.status()),
            });
        }
        let json: Value = resp.json().await?;
        let first_id = json
            .get("results")
            .and_then(|v| v.as_array())
            .and_then(|arr| arr.first())
            .and_then(|item| item.get("id"))
            .and_then(|v| v.as_u64());

        // Retry without year constraint if year-filtered search returned nothing
        if first_id.is_none() && year.is_some() {
            return Box::pin(self.search_tv(query, None)).await;
        }
        Ok(first_id)
    }

    /// Fetches full TV series details including genres, studios, keywords, poster & backdrop.
    pub async fn fetch_tv_detail(&self, tmdb_tv_id: u64) -> Result<TvSeriesDetail> {
        let url = format!(
            "{}/tv/{tmdb_tv_id}?api_key={}&language={}&append_to_response=keywords",
            self.api_base,
            urlencoding::encode(&self.api_key),
            urlencoding::encode(&self.language)
        );
        let resp = self.http.get(&url).send().await?;
        if !resp.status().is_success() {
            return Err(CloudError::Upstream {
                code: resp.status().as_u16() as i64,
                message: format!("TMDB fetch_tv_detail failed: HTTP {}", resp.status()),
            });
        }
        let json: Value = resp.json().await?;
        let title = json
            .get("name")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        let original_title = json
            .get("original_name")
            .and_then(|v| v.as_str())
            .filter(|s| !s.is_empty())
            .map(|s| s.to_string());
        let year = json
            .get("first_air_date")
            .and_then(|v| v.as_str())
            .and_then(|d| d.get(0..4))
            .and_then(|y| y.parse::<u16>().ok());
        let overview = json
            .get("overview")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        let rating = json.get("vote_average").and_then(|v| v.as_f64());
        let status = json
            .get("status")
            .and_then(|v| v.as_str())
            .map(|s| s.to_string());
        let poster_url = self.build_img(json.get("poster_path").and_then(|v| v.as_str()));
        let backdrop_url = self.build_img(json.get("backdrop_path").and_then(|v| v.as_str()));

        let genres = json
            .get("genres")
            .and_then(|v| v.as_array())
            .map(|arr| {
                arr.iter()
                    .filter_map(|g| g.get("name").and_then(|n| n.as_str()).map(|s| s.to_string()))
                    .collect()
            })
            .unwrap_or_default();

        let studios = json
            .get("networks")
            .or_else(|| json.get("production_companies"))
            .and_then(|v| v.as_array())
            .map(|arr| {
                arr.iter()
                    .filter_map(|s| s.get("name").and_then(|n| n.as_str()).map(|x| x.to_string()))
                    .take(5)
                    .collect()
            })
            .unwrap_or_default();

        let keywords = json
            .pointer("/keywords/results")
            .and_then(|v| v.as_array())
            .map(|arr| {
                arr.iter()
                    .filter_map(|k| k.get("name").and_then(|n| n.as_str()).map(|s| s.to_string()))
                    .take(10)
                    .collect()
            })
            .unwrap_or_default();

        Ok(TvSeriesDetail {
            tmdb_id: tmdb_tv_id,
            title,
            original_title,
            year,
            overview,
            rating,
            status,
            poster_url,
            backdrop_url,
            genres,
            studios,
            keywords,
        })
    }

    /// Searches and fetches full Movie detail in two calls.
    pub async fn search_and_fetch_movie(
        &self,
        query: &str,
        year: Option<u16>,
    ) -> Result<Option<MovieDetail>> {
        if query.trim().is_empty() {
            return Ok(None);
        }
        let mut url = format!(
            "{}/search/movie?api_key={}&language={}&query={}",
            self.api_base,
            urlencoding::encode(&self.api_key),
            urlencoding::encode(&self.language),
            urlencoding::encode(query.trim())
        );
        if let Some(y) = year {
            url.push_str(&format!("&year={y}"));
        }
        let resp = self.http.get(&url).send().await?;
        if !resp.status().is_success() {
            return Err(CloudError::Upstream {
                code: resp.status().as_u16() as i64,
                message: format!("TMDB search_movie failed: HTTP {}", resp.status()),
            });
        }
        let json: Value = resp.json().await?;
        let Some(movie_id) = json
            .get("results")
            .and_then(|v| v.as_array())
            .and_then(|arr| arr.first())
            .and_then(|item| item.get("id"))
            .and_then(|v| v.as_u64())
        else {
            if year.is_some() {
                return Box::pin(self.search_and_fetch_movie(query, None)).await;
            }
            return Ok(None);
        };

        let detail_url = format!(
            "{}/movie/{movie_id}?api_key={}&language={}&append_to_response=keywords",
            self.api_base,
            urlencoding::encode(&self.api_key),
            urlencoding::encode(&self.language)
        );
        let dresp = self.http.get(&detail_url).send().await?;
        if !dresp.status().is_success() {
            return Ok(None);
        }
        let djson: Value = dresp.json().await?;
        let title = djson
            .get("title")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        let original_title = djson
            .get("original_title")
            .and_then(|v| v.as_str())
            .filter(|s| !s.is_empty())
            .map(|s| s.to_string());
        let parsed_year = djson
            .get("release_date")
            .and_then(|v| v.as_str())
            .and_then(|d| d.get(0..4))
            .and_then(|y| y.parse::<u16>().ok());
        let overview = djson
            .get("overview")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        let rating = djson.get("vote_average").and_then(|v| v.as_f64());
        let runtime_sec = djson
            .get("runtime")
            .and_then(|v| v.as_u64())
            .map(|m| (m * 60) as u32);
        let poster_url = self.build_img(djson.get("poster_path").and_then(|v| v.as_str()));
        let backdrop_url = self.build_img(djson.get("backdrop_path").and_then(|v| v.as_str()));

        let genres = djson
            .get("genres")
            .and_then(|v| v.as_array())
            .map(|arr| {
                arr.iter()
                    .filter_map(|g| g.get("name").and_then(|n| n.as_str()).map(|s| s.to_string()))
                    .collect()
            })
            .unwrap_or_default();
        let studios = djson
            .get("production_companies")
            .and_then(|v| v.as_array())
            .map(|arr| {
                arr.iter()
                    .filter_map(|s| s.get("name").and_then(|n| n.as_str()).map(|x| x.to_string()))
                    .take(4)
                    .collect()
            })
            .unwrap_or_default();
        let tags = djson
            .pointer("/keywords/keywords")
            .and_then(|v| v.as_array())
            .map(|arr| {
                arr.iter()
                    .filter_map(|k| k.get("name").and_then(|n| n.as_str()).map(|s| s.to_string()))
                    .take(8)
                    .collect()
            })
            .unwrap_or_default();

        Ok(Some(MovieDetail {
            tmdb_id: movie_id,
            title,
            original_title,
            year: parsed_year,
            overview,
            rating,
            runtime_sec,
            poster_url,
            backdrop_url,
            genres,
            studios,
            tags,
        }))
    }

    /// Fetches ALL episodes of a TV season in ONE HTTP call.
    pub async fn fetch_season_episodes(
        &self,
        tmdb_tv_id: u64,
        season_number: u32,
    ) -> Result<Vec<EpisodeMetadata>> {
        let url = format!(
            "{}/tv/{tmdb_tv_id}/season/{season_number}?api_key={}&language={}",
            self.api_base,
            urlencoding::encode(&self.api_key),
            urlencoding::encode(&self.language)
        );
        let resp = self.http.get(&url).send().await?;
        if !resp.status().is_success() {
            return Err(CloudError::Upstream {
                code: resp.status().as_u16() as i64,
                message: format!("TMDB season fetch failed: HTTP {}", resp.status()),
            });
        }
        let json: Value = resp.json().await?;
        let mut out = Vec::new();
        if let Some(arr) = json.get("episodes").and_then(|v| v.as_array()) {
            let total_in_season = arr.len();
            for (idx, item) in arr.iter().enumerate() {
                let ep_num = item
                    .get("episode_number")
                    .and_then(|v| v.as_u64())
                    .unwrap_or((idx + 1) as u64) as u32;
                let title = item
                    .get("name")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string();
                let overview = item
                    .get("overview")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string();
                let still_url = self.build_img(item.get("still_path").and_then(|v| v.as_str()));
                let air_date = item
                    .get("air_date")
                    .and_then(|v| v.as_str())
                    .filter(|s| !s.is_empty())
                    .map(|s| s.to_string());
                let runtime_sec = item
                    .get("runtime")
                    .and_then(|v| v.as_u64())
                    .map(|m| (m * 60) as u32);
                let rating = item.get("vote_average").and_then(|v| v.as_f64());

                let director = item
                    .get("crew")
                    .and_then(|v| v.as_array())
                    .and_then(|crew| {
                        crew.iter().find_map(|c| {
                            if c.get("job").and_then(|j| j.as_str()) == Some("Director") {
                                c.get("name").and_then(|n| n.as_str()).map(|s| s.to_string())
                            } else {
                                None
                            }
                        })
                    });

                let guest_stars: Vec<String> = item
                    .get("guest_stars")
                    .and_then(|v| v.as_array())
                    .map(|gs| {
                        gs.iter()
                            .filter_map(|g| g.get("name").and_then(|n| n.as_str()).map(|s| s.to_string()))
                            .take(6)
                            .collect()
                    })
                    .unwrap_or_default();

                let mut tags = Vec::new();
                if season_number == 0 {
                    tags.push("特别篇".into());
                }
                if idx + 1 == total_in_season && total_in_season > 1 && season_number > 0 {
                    tags.push("季终集".into());
                }
                if let Some(ep_type) = item.get("episode_type").and_then(|v| v.as_str()) {
                    if ep_type == "finale" && !tags.iter().any(|t| t == "季终集") {
                        tags.push("季终集".into());
                    }
                }
                if let Some(r) = rating {
                    if r >= 8.8 {
                        tags.push("高分神回".into());
                    }
                }

                out.push(EpisodeMetadata {
                    season_number,
                    episode_number: ep_num,
                    title,
                    overview,
                    still_url,
                    air_date,
                    runtime_sec,
                    rating,
                    director,
                    guest_stars,
                    tags,
                });
            }
        }
        Ok(out)
    }

    /// Downloads a TMDB poster/backdrop/still image locally so Jellyfin displays artwork with zero latency.
    pub async fn download_image(&self, url: &str, dest_path: &Path) -> Result<bool> {
        if dest_path.is_file() {
            return Ok(false);
        }
        let resp = self.http.get(url).send().await?;
        if !resp.status().is_success() {
            return Err(CloudError::Upstream {
                code: resp.status().as_u16() as i64,
                message: format!("Image download failed ({url}): HTTP {}", resp.status()),
            });
        }
        let bytes = resp.bytes().await?;
        if let Some(parent) = dest_path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::write(dest_path, &bytes)?;
        Ok(true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::{routing::get, Json, Router};
    use serde_json::json;
    use tokio::net::TcpListener;

    #[tokio::test]
    async fn tmdb_search_tv_detail_season_and_image_cache_work() {
        let app = Router::new()
            .route(
                "/search/tv",
                get(|| async { Json(json!({ "results": [{ "id": 1396 }] })) }),
            )
            .route(
                "/tv/1396",
                get(|| async {
                    Json(json!({
                        "id": 1396,
                        "name": "绝命毒师",
                        "original_name": "Breaking Bad",
                        "first_air_date": "2008-01-20",
                        "overview": "高中化学老师变身制毒师。",
                        "vote_average": 9.5,
                        "status": "Ended",
                        "poster_path": "/poster.jpg",
                        "backdrop_path": "/backdrop.jpg",
                        "genres": [{ "name": "剧情" }, { "name": "犯罪" }],
                        "networks": [{ "name": "AMC" }],
                        "keywords": { "results": [{ "name": "drug dealer" }] }
                    }))
                }),
            )
            .route(
                "/tv/1396/season/5",
                get(|| async {
                    Json(json!({
                        "episodes": [
                            {
                                "episode_number": 14,
                                "name": "奥兹曼迪亚斯",
                                "overview": "命运彻底崩塌的一集。",
                                "still_path": "/ozymandias.jpg",
                                "air_date": "2013-09-15",
                                "runtime": 48,
                                "vote_average": 9.9,
                                "crew": [{ "job": "Director", "name": "Rian Johnson" }],
                                "guest_stars": [{ "name": "Michael Bowen" }]
                            },
                            {
                                "episode_number": 16,
                                "name": "大结局",
                                "overview": "终章。",
                                "still_path": "/felina.jpg",
                                "air_date": "2013-09-29",
                                "runtime": 55,
                                "vote_average": 9.8,
                                "episode_type": "finale",
                                "crew": [{ "job": "Director", "name": "Vince Gilligan" }],
                                "guest_stars": []
                            }
                        ]
                    }))
                }),
            )
            .route("/img/ozymandias.jpg", get(|| async { b"FAKEJPEG".to_vec() }));

        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            axum::serve(listener, app).await.unwrap();
        });

        let client = TmdbClient::new("demo_key", "zh-CN")
            .unwrap()
            .with_api_base(format!("http://{addr}"))
            .with_image_base(format!("http://{addr}/img"));

        let tv_id = client.search_tv("绝命毒师", Some(2008)).await.unwrap().unwrap();
        assert_eq!(tv_id, 1396);

        let detail = client.fetch_tv_detail(tv_id).await.unwrap();
        assert_eq!(detail.title, "绝命毒师");
        assert_eq!(detail.genres, vec!["剧情", "犯罪"]);
        assert_eq!(detail.studios, vec!["AMC"]);

        let eps = client.fetch_season_episodes(1396, 5).await.unwrap();
        assert_eq!(eps.len(), 2);
        assert_eq!(eps[0].title, "奥兹曼迪亚斯");
        assert!(eps[0].tags.contains(&"高分神回".to_string()));
        assert!(eps[1].tags.contains(&"季终集".to_string()));

        let tmp = tempfile::tempdir().unwrap();
        let thumb_path = tmp.path().join("S05E14-thumb.jpg");
        let downloaded = client
            .download_image(eps[0].still_url.as_deref().unwrap(), &thumb_path)
            .await
            .unwrap();
        assert!(downloaded);
        assert_eq!(std::fs::read(&thumb_path).unwrap(), b"FAKEJPEG");
    }
}
