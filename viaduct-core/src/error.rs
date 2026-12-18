// Copyright (c) 2002-2026 Brent Simmons, Ranchero Software
// Copyright (c) 2026 Brandon LaRocque
// Licensed under the MIT License. See LICENSE in the project root for details.

use std::path::PathBuf;

use thiserror::Error;

pub type Result<T> = std::result::Result<T, ViaductError>;

#[derive(Debug, Error)]
pub enum ViaductError {
    #[error("$HOME is not set; cannot resolve XDG fallback path")]
    MissingHome,

    #[error("failed to create directory {path}: {source}")]
    CreateDir {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },

    #[error(transparent)]
    Database(#[from] DatabaseError),

    #[error(transparent)]
    Network(#[from] NetworkError),

    #[error(transparent)]
    Parse(#[from] ParseError),

    /// Miniflux-specific sync errors (server too old, endpoint not a
    /// Miniflux server, entries changing mid-scan). Transparent over
    /// `miniflux::MinifluxError`, whose Display strings are user-facing.
    #[error(transparent)]
    Miniflux(#[from] crate::network::miniflux::MinifluxError),

    #[error(transparent)]
    Io(#[from] std::io::Error),

    #[error("credentials error: {0}")]
    Credentials(String),

    #[error(transparent)]
    Generic(#[from] anyhow::Error),
}

impl From<rusqlite::Error> for ViaductError {
    fn from(err: rusqlite::Error) -> Self {
        ViaductError::Database(DatabaseError::Sqlite(err))
    }
}

#[derive(Debug, Error)]
pub enum DatabaseError {
    #[error("sqlite error: {0}")]
    Sqlite(#[from] rusqlite::Error),

    #[error("writer task has shut down")]
    WriterGone,

    #[error("schema migration failed: {0}")]
    Migration(String),
}

#[derive(Debug, Error)]
pub enum NetworkError {
    #[error("http error: {0}")]
    Http(#[from] reqwest::Error),

    /// Used by `feed_discovery::discover_feed` when the response carries
    /// a `reqwest::Error` we want to surface verbatim (vs. the `Http`
    /// branch, which is only used for the `From` impl). Same shape, but
    /// the discoverer constructs it explicitly so the call site reads
    /// as "discovery failed at the network layer," not "general HTTP."
    #[error("reqwest error during feed discovery: {0}")]
    Reqwest(reqwest::Error),

    #[error("invalid url: {0}")]
    InvalidUrl(#[from] url::ParseError),

    #[error("rate limited; retry after {retry_after_secs}s")]
    RateLimited { retry_after_secs: u64 },

    /// Any other non-success HTTP status from a Reader API call, carrying
    /// the status code plus, per NNW `49dbebf67`, a whitespace-collapsed
    /// 500-char prefix of the error response's body — the body often says
    /// what the server didn't like (`None` when it was empty, non-UTF-8,
    /// or unreadable). Exists alongside `RateLimited` so the sync
    /// delegate can tell a real 429 (which arms the sync pause) apart
    /// from every other failure the server can return. Classification
    /// keys on the status only, never the body.
    #[error("http status {status}")]
    HttpStatus {
        status: u16,
        response_body: Option<String>,
    },

    /// Reader-API authentication failed: missing or incomplete keyring
    /// credentials, a rejected login, or a token request the server
    /// refused. Distinct from `HttpStatus`/`RateLimited` so diagnostics
    /// say "check your account" instead of "slow down" — the v3.5.0
    /// rate-limit work relies on `RateLimited` meaning a real 429, so
    /// auth problems must not alias into it.
    #[error("authentication failed: {0}")]
    Auth(String),

    /// `feed_discovery::discover_feed` exhausted both passes (URL
    /// didn't parse as a feed, no `<link rel="alternate">` in the HTML).
    #[error("no feed found at the supplied URL")]
    NoFeedFound,
}

impl NetworkError {
    /// The captured server-response excerpt, for presentation paths.
    /// Upstream keeps `errorDescription` keyed on the status alone and
    /// appends `-- server response: …` where the error message is
    /// built (NNW `AccountError.message`); callers here do the same.
    pub fn server_response(&self) -> Option<&str> {
        match self {
            NetworkError::HttpStatus {
                response_body: Some(body),
                ..
            } => Some(body),
            _ => None,
        }
    }
}

#[derive(Debug, Error)]
pub enum ParseError {
    #[error("xml parse error: {0}")]
    Xml(#[from] quick_xml::Error),

    #[error("xml deserialize error: {0}")]
    XmlDe(String),

    #[error("xml serialize error: {0}")]
    XmlSe(String),

    #[error("json parse error: {0}")]
    Json(#[from] serde_json::Error),

    #[error("unrecognized feed format")]
    UnknownFormat,

    #[error("malformed feed: {0}")]
    Malformed(String),
}
