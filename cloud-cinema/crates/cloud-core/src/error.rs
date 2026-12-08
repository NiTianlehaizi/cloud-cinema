use thiserror::Error;

pub type Result<T> = std::result::Result<T, CloudError>;

#[derive(Debug, Error)]
pub enum CloudError {
    #[error("authentication expired or invalid: {0}")]
    AuthExpired(String),

    #[error("rate limited by upstream provider: {0}")]
    RateLimited(String),

    #[error("not found: {0}")]
    NotFound(String),

    #[error("upstream protocol error (code={code}): {message}")]
    Upstream { code: i64, message: String },

    #[error("http error: {0}")]
    Http(#[from] reqwest::Error),

    #[error("json error: {0}")]
    Json(#[from] serde_json::Error),

    #[error("io error: {0}")]
    Io(#[from] std::io::Error),

    #[error("database error: {0}")]
    Db(#[from] rusqlite::Error),

    #[error("crypto error: {0}")]
    Crypto(String),

    #[error("bluray parse error: {0}")]
    BluRay(String),

    #[error("xml/nfo parse error: {0}")]
    Xml(String),

    #[error("player launch/sync error: {0}")]
    Player(String),

    #[error("external provider plugin error: {0}")]
    ExternalPlugin(String),

    #[error("invalid argument: {0}")]
    InvalidArgument(String),
}
