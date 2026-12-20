// Miniflux REST `/v1` client. Port of NNW `Modules/Account/Miniflux/`
// (PR #5405, base `ba63d5871`): `MinifluxAPICaller.swift`, the Codable
// models (`MinifluxEntry/Feed/Category/User/Version/Error.swift`), and
// `Miniflux.normalizedEndpointURL` (Miniflux.swift).
//
// The caller is deliberately stateless: every method takes the account
// endpoint and credentials, because credential validation runs before
// an `Account` exists (the v4.4.0 validate-before-store pattern) and
// the endpoint lives in the account's `db_info` table, not in the
// caller. Feature gating that upstream keys on the detected server
// version (`/v1/entries/ids` and batch starred updates, both 2.3.2+)
// arrives as explicit parameters — the delegate owns the version state.

use crate::error::{NetworkError, Result, ViaductError};
use crate::network::http::{build_api_client, read_error_body_excerpt, sensitive_header};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use url::Url;

/// Upstream `MinifluxAPICaller.entriesPageSize`.
pub const ENTRIES_PAGE_SIZE: usize = 500;
/// Miniflux caps `/v1/entries/ids` at 10000 per response, so page at that size.
pub const ENTRY_IDS_PAGE_SIZE: usize = 10000;
/// Upstream `statusChunkSize` for `PUT /v1/entries` batches.
pub const STATUS_CHUNK_SIZE: usize = 1000;

/// `/v1/version` appeared in 2.0.49; anything older cannot be synced.
pub fn minimum_version() -> MinifluxVersion {
    MinifluxVersion::new(&[2, 0, 49])
}

/// `/v1/entries/ids` and batch starred updates arrived together in 2.3.2.
pub fn entry_ids_minimum_version() -> MinifluxVersion {
    MinifluxVersion::new(&[2, 3, 2])
}
/// The ids-endpoint scan retries this many times before giving up when
/// `total` keeps changing mid-scan (upstream `entryIDsScanAttempts`).
const ENTRY_IDS_SCAN_ATTEMPTS: usize = 3;
/// Substring of the create-feed error body that means "already exists";
/// Miniflux has no dedicated error code for it.
const FEED_ALREADY_EXISTS_MESSAGE: &str = "already exists";

// --- Credentials ---

/// The two credential shapes Miniflux accepts, mirroring upstream's
/// `.minifluxAPIToken` / `.minifluxBasic` Secrets cases. The API token
/// is the recommended path; Basic exists for servers/clients that
/// prefer it.
#[derive(Clone, PartialEq)]
pub enum MinifluxCredentials {
    /// An API token generated in the server's settings page, sent in the
    /// `X-Auth-Token` header, the one Miniflux's API reference documents
    /// for API keys (it used to go out as `Authorization: Bearer`). `username` is what the user
    /// typed; `validate_credentials` fills it from `/v1/me` when empty,
    /// like upstream.
    ApiToken { username: String, token: String },
    /// HTTP Basic with the account's username and password.
    Basic { username: String, password: String },
}

/// Debug output names the kind and the username, never the secret.
impl std::fmt::Debug for MinifluxCredentials {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::ApiToken { username, .. } => f
                .debug_struct("ApiToken")
                .field("username", username)
                .field("token", &"<redacted>")
                .finish(),
            Self::Basic { username, .. } => f
                .debug_struct("Basic")
                .field("username", username)
                .field("password", &"<redacted>")
                .finish(),
        }
    }
}

impl MinifluxCredentials {
    fn apply(&self, request: reqwest::RequestBuilder) -> reqwest::RequestBuilder {
        match self {
            Self::ApiToken { token, .. } => match sensitive_header(token) {
                Some(value) => request.header("X-Auth-Token", value),
                // Not a valid header value: let reqwest report the error.
                None => request.header("X-Auth-Token", token.as_str()),
            },
            Self::Basic { username, password } => request.basic_auth(username, Some(password)),
        }
    }

    fn username(&self) -> &str {
        match self {
            Self::ApiToken { username, .. } => username,
            Self::Basic { username, .. } => username,
        }
    }

    /// The same shape with a (possibly filled) username.
    fn with_username(&self, username: String) -> Self {
        match self {
            Self::ApiToken { token, .. } => Self::ApiToken {
                username,
                token: token.clone(),
            },
            Self::Basic { password, .. } => Self::Basic {
                username,
                password: password.clone(),
            },
        }
    }
}

// --- Endpoint normalization (Miniflux.normalizedEndpointURL) ---

/// Turns what the user typed into a Miniflux base URL: adds `https://`
/// when there is no scheme, drops trailing slashes and a trailing
/// `/v1`, and requires a host. 1:1 with upstream's
/// `normalizedEndpointURL`.
pub fn normalized_endpoint_url(text: &str) -> Option<Url> {
    let mut text = text.trim().to_string();
    if text.is_empty() {
        return None;
    }
    if !text.contains("://") {
        text = format!("https://{text}");
    }
    while text.ends_with('/') {
        text.pop();
    }
    if text.ends_with("/v1") {
        for _ in 0..3 {
            text.pop();
        }
    }
    while text.ends_with('/') {
        text.pop();
    }
    let url = Url::parse(&text).ok()?;
    if url.host_str().map(|h| h.is_empty()).unwrap_or(true) {
        return None;
    }
    Some(url)
}

/// The keyring server key: host, port, and path, so accounts on one
/// host don't share credentials (upstream `MinifluxAPICaller.server`).
/// Ours is single-account today, but the shape is recorded so a future
/// multi-endpoint split keeps it.
pub fn server_key(endpoint: &Url) -> String {
    let mut server = endpoint.host_str().unwrap_or_default().to_string();
    if let Some(port) = endpoint.port() {
        server.push_str(&format!(":{port}"));
    }
    let mut path = endpoint.path().to_string();
    while path.ends_with('/') {
        path.pop();
    }
    server.push_str(&path);
    server
}

// --- Version (MinifluxVersion) ---

/// `GET /v1/version` → `{"version":"2.3.2","commit":"…",…}`.
#[derive(Debug, Deserialize)]
pub struct MinifluxVersionResponse {
    pub version: String,
}

/// A dotted numeric version, e.g. "2.3.2". Tolerates a non-numeric
/// suffix on the last component ("2.3.2-dev") but fails to parse a
/// wholly non-numeric component. Port of upstream `MinifluxVersion`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MinifluxVersion {
    components: Vec<u64>,
}

impl MinifluxVersion {
    pub fn new(components: &[u64]) -> Self {
        Self {
            components: components.to_vec(),
        }
    }

    pub fn parse(text: &str) -> Option<Self> {
        let parts: Vec<&str> = text.split('.').collect();
        if parts.is_empty() {
            return None;
        }
        let mut parsed = Vec::with_capacity(parts.len());
        for part in parts {
            let digits: String = part.chars().take_while(char::is_ascii_digit).collect();
            if digits.is_empty() {
                return None;
            }
            parsed.push(digits.parse().ok()?);
        }
        Some(Self { components: parsed })
    }

    fn compare(&self, other: &Self) -> std::cmp::Ordering {
        let count = self.components.len().max(other.components.len());
        for i in 0..count {
            let a = self.components.get(i).copied().unwrap_or(0);
            let b = other.components.get(i).copied().unwrap_or(0);
            if a != b {
                return a.cmp(&b);
            }
        }
        std::cmp::Ordering::Equal
    }

    pub fn at_least(&self, other: &MinifluxVersion) -> bool {
        self.compare(other) != std::cmp::Ordering::Less
    }
}

impl std::fmt::Display for MinifluxVersion {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let parts: Vec<String> = self.components.iter().map(|c| c.to_string()).collect();
        write!(f, "{}", parts.join("."))
    }
}

// --- Models (serde ports of the Codable sources) ---

// GET /v1/me → {"id":35,"username":"…","is_admin":false,…}
#[derive(Debug, Deserialize)]
pub struct MinifluxUser {
    pub username: String,
}

// GET /v1/categories → [{"id":38,"title":"All","user_id":35,…},…]
// A Miniflux category maps one-to-one to an NNW folder.
#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct MinifluxCategory {
    #[serde(rename = "id")]
    pub category_id: i64,
    pub title: String,
}

// Used for both category creation and rename — Miniflux takes the same body.
#[derive(Debug, Serialize)]
struct MinifluxCategoryPayload {
    title: String,
}

// GET /v1/feeds → [{"id":311,"feed_url":"…","site_url":"…","title":"…",
//                   "category":{"id":39,…},…}]
#[derive(Debug, Clone, Deserialize)]
pub struct MinifluxFeed {
    #[serde(rename = "id")]
    pub feed_id: i64,
    #[serde(rename = "feed_url")]
    pub feed_url: String,
    #[serde(rename = "site_url")]
    pub site_url: Option<String>,
    pub title: Option<String>,
    /// Decoded leniently: older servers, or feeds mid-import, may omit
    /// or malform this.
    pub category: Option<MinifluxCategory>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "snake_case")]
struct MinifluxCreateFeed {
    feed_url: String,
    category_id: i64,
}

#[derive(Debug, Deserialize)]
struct MinifluxCreateFeedResponse {
    #[serde(rename = "feed_id")]
    feed_id: i64,
}

/// Only non-nil properties are encoded, so callers can send a
/// title-only or category-only update.
#[derive(Debug, Serialize)]
struct MinifluxUpdateFeed {
    #[serde(skip_serializing_if = "Option::is_none")]
    title: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none", rename = "category_id")]
    category_id: Option<i64>,
}

// GET /v1/entries → {"total":2043,"entries":[…]}
#[derive(Debug, Deserialize)]
pub struct MinifluxEntriesResponse {
    pub total: i64,
    pub entries: Vec<MinifluxEntry>,
}

// GET /v1/entries/ids?status=unread → {"total":1960,"entry_ids":[…]}
#[derive(Debug, Deserialize)]
struct MinifluxEntryIDsResponse {
    total: i64,
    #[serde(rename = "entry_ids")]
    entry_ids: Vec<i64>,
}

#[derive(Debug, Serialize)]
struct MinifluxUpdateEntriesPayload {
    #[serde(rename = "entry_ids")]
    entry_ids: Vec<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    status: Option<MinifluxEntryStatus>,
    #[serde(skip_serializing_if = "Option::is_none")]
    starred: Option<bool>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum MinifluxEntryStatus {
    #[serde(rename = "read")]
    Read,
    #[serde(rename = "unread")]
    Unread,
    /// The server can report it; we never write it.
    #[serde(rename = "removed")]
    Removed,
}

// {"id":121624,"feed_id":310,"status":"unread","title":"…","url":"…",
//  "published_at":"2026-07-07T05:12:06Z","content":"…","author":"…",
//  "starred":false,"enclosures":[…]}
#[derive(Debug, Clone, Deserialize)]
pub struct MinifluxEntry {
    #[serde(rename = "id")]
    pub entry_id: i64,
    #[serde(rename = "feed_id")]
    pub feed_id: i64,
    pub title: Option<String>,
    pub url: Option<String>,
    pub author: Option<String>,
    #[serde(rename = "content")]
    pub content_html: Option<String>,
    #[serde(rename = "published_at")]
    pub date_published: Option<String>,
    pub enclosures: Option<Vec<MinifluxEnclosure>>,
    pub status: Option<MinifluxEntryStatus>,
    pub starred: Option<bool>,
}

impl MinifluxEntry {
    /// Miniflux emits RFC 3339 with optional fractional seconds
    /// ("2026-07-07T05:13:22.668113Z"), which is exactly the permissive
    /// ISO 8601 family `parser::date` already handles (the ported
    /// `DateParser`).
    pub fn parsed_date_published(&self) -> Option<chrono::DateTime<chrono::Utc>> {
        crate::parser::date::parse_date(self.date_published.as_deref()?)
    }

    /// First image enclosure's URL, upstream `imageURL`.
    pub fn image_url(&self) -> Option<&str> {
        self.enclosures
            .as_ref()?
            .iter()
            .find(|e| e.is_image())
            .and_then(|e| e.url.as_deref())
    }
}

#[derive(Debug, Clone, Deserialize)]
pub struct MinifluxEnclosure {
    pub url: Option<String>,
    #[serde(rename = "mime_type")]
    pub mime_type: Option<String>,
    pub size: Option<i64>,
}

impl MinifluxEnclosure {
    fn is_image(&self) -> bool {
        self.mime_type
            .as_deref()
            .map(|m| m.to_lowercase().starts_with("image/"))
            .unwrap_or(false)
    }
}

// Miniflux error responses look like:
// {"error_message":"This feed already exists (feed_id: 123)"}
#[derive(Debug, Deserialize)]
struct MinifluxErrorResponse {
    #[serde(rename = "error_message")]
    error_message: String,
}

// --- Caller ---

/// Errors the delegate can tell apart: an endpoint that never answered
/// like a Miniflux server (404 on a validated path), a server older
/// than the supported floor, or entries that kept changing during an
/// ids-endpoint scan. `Display` strings are user-facing.
#[derive(Debug, thiserror::Error)]
pub enum MinifluxError {
    #[error(
        "this Miniflux server is version {found}, but viaduct requires Miniflux 2.0.49 or later"
    )]
    ServerVersionTooOld { found: String },
    #[error("this endpoint does not answer like a Miniflux server (not found)")]
    UrlNotFound,
    #[error(
        "articles on the Miniflux server kept changing during sync; viaduct will try again on the next refresh"
    )]
    EntriesChangedDuringSync,
    #[error("the Miniflux server reported an error: {0}")]
    Server(String),
    #[error("a feed with this URL already exists on the server")]
    FeedAlreadyExists,
}

pub struct MinifluxAPICaller {
    client: reqwest::Client,
}

impl Default for MinifluxAPICaller {
    fn default() -> Self {
        Self::new()
    }
}

impl MinifluxAPICaller {
    pub fn new() -> Self {
        Self {
            // Inoreader's factory shares the UA, TLS, and pool config;
            // a Miniflux account talks to exactly one self-hosted host,
            // so the default pool is fine.
            client: build_api_client().unwrap_or_else(|_| reqwest::Client::new()),
        }
    }

    // --- Validation (pre-account; takes an explicit endpoint) ---

    /// Validates credentials against a caller-supplied endpoint. Runs
    /// before an Account exists, so it cannot lean on stored state.
    /// Returns the (possibly username-filled) credentials on success,
    /// or an `Auth` error on rejection. Mirrors upstream
    /// `validateCredentials(endpoint:)` + `validateServerVersion`.
    pub async fn validate_credentials(
        &self,
        endpoint: &Url,
        credentials: &MinifluxCredentials,
    ) -> Result<MinifluxCredentials> {
        let url = api_url(endpoint, "me", &[])?;
        let request = self.client.get(url);
        let response = credentials.apply(request).send().await.map_err(http_err)?;
        let status = response.status();
        if status == reqwest::StatusCode::UNAUTHORIZED {
            return Err(ViaductError::Network(NetworkError::Auth(
                "the Miniflux server rejected these credentials".to_string(),
            )));
        }
        if status == reqwest::StatusCode::NOT_FOUND {
            return Err(ViaductError::Network(NetworkError::Auth(
                "no Miniflux API at this endpoint".to_string(),
            )));
        }
        if !status.is_success() {
            return Err(status_error(response).await);
        }
        let me: MinifluxUser = response
            .json()
            .await
            .map_err(|e| ViaductError::Network(NetworkError::Http(e)))?;

        let validated = if credentials.username().is_empty() {
            credentials.with_username(me.username)
        } else {
            credentials.clone()
        };

        self.validate_server_version(endpoint, &validated).await?;
        Ok(validated)
    }

    /// The caller has already validated the credentials, so a 404 here
    /// means the server predates `/v1/version` (2.0.49).
    async fn validate_server_version(
        &self,
        endpoint: &Url,
        credentials: &MinifluxCredentials,
    ) -> Result<()> {
        let response = match self.fetch_version_response(endpoint, credentials).await {
            Ok(response) => response,
            Err(ViaductError::Network(NetworkError::HttpStatus { status: 404, .. })) => {
                return Err(ViaductError::Miniflux(MinifluxError::ServerVersionTooOld {
                    found: String::new(),
                }));
            }
            Err(e) => return Err(e),
        };
        if MinifluxVersion::parse(&response.version)
            .is_some_and(|version| !version.at_least(&minimum_version()))
        {
            return Err(ViaductError::Miniflux(MinifluxError::ServerVersionTooOld {
                found: response.version,
            }));
        }
        Ok(())
    }

    async fn fetch_version_response(
        &self,
        endpoint: &Url,
        credentials: &MinifluxCredentials,
    ) -> Result<MinifluxVersionResponse> {
        let url = api_url(endpoint, "version", &[])?;
        let request = credentials.apply(self.client.get(url));
        self.decode(request.send().await.map_err(http_err)?).await
    }

    /// Saves the server version upstream-side into account settings so
    /// a later upgrade is noticed; ours returns it for the delegate to
    /// stamp into `db_info`. `None` when the endpoint has no
    /// `/v1/version` (pre-2.0.49) or the call fails: the previous
    /// detection stays authoritative.
    pub async fn detect_server_version(
        &self,
        endpoint: &Url,
        credentials: &MinifluxCredentials,
    ) -> Option<MinifluxVersion> {
        let response = self
            .fetch_version_response(endpoint, credentials)
            .await
            .ok()?;
        tracing::info!(version = %response.version, "miniflux: detected server version");
        MinifluxVersion::parse(&response.version)
    }

    // --- Categories (one-to-one with folders) ---

    pub async fn retrieve_categories(
        &self,
        endpoint: &Url,
        credentials: &MinifluxCredentials,
    ) -> Result<Vec<MinifluxCategory>> {
        let url = api_url(endpoint, "categories", &[])?;
        let request = credentials.apply(self.client.get(url));
        self.decode(request.send().await.map_err(http_err)?).await
    }

    pub async fn create_category(
        &self,
        endpoint: &Url,
        credentials: &MinifluxCredentials,
        title: &str,
    ) -> Result<MinifluxCategory> {
        let url = api_url(endpoint, "categories", &[])?;
        let payload = MinifluxCategoryPayload {
            title: title.to_string(),
        };
        let request = credentials.apply(self.client.post(url)).json(&payload);
        self.decode(request.send().await.map_err(http_err)?).await
    }

    pub async fn rename_category(
        &self,
        endpoint: &Url,
        credentials: &MinifluxCredentials,
        category_id: i64,
        title: &str,
    ) -> Result<()> {
        let url = api_url(endpoint, &format!("categories/{category_id}"), &[])?;
        let payload = MinifluxCategoryPayload {
            title: title.to_string(),
        };
        let request = credentials.apply(self.client.put(url)).json(&payload);
        self.expect_success(request.send().await.map_err(http_err)?)
            .await
    }

    /// Deleting a category also deletes its feeds (upstream's documented
    /// server behavior; the local half mirrors it).
    pub async fn delete_category(
        &self,
        endpoint: &Url,
        credentials: &MinifluxCredentials,
        category_id: i64,
    ) -> Result<()> {
        let url = api_url(endpoint, &format!("categories/{category_id}"), &[])?;
        let request = credentials.apply(self.client.delete(url));
        self.expect_success(request.send().await.map_err(http_err)?)
            .await
    }

    // --- Feeds ---

    pub async fn retrieve_feeds(
        &self,
        endpoint: &Url,
        credentials: &MinifluxCredentials,
    ) -> Result<Vec<MinifluxFeed>> {
        let url = api_url(endpoint, "feeds", &[])?;
        let request = credentials.apply(self.client.get(url));
        self.decode(request.send().await.map_err(http_err)?).await
    }

    /// Miniflux has no error code for an existing feed, so the error
    /// message text is the only way to tell (upstream
    /// `feedAlreadyExistsMessage`).
    pub async fn create_feed(
        &self,
        endpoint: &Url,
        credentials: &MinifluxCredentials,
        feed_url: &str,
        category_id: i64,
    ) -> Result<i64> {
        let url = api_url(endpoint, "feeds", &[])?;
        let payload = MinifluxCreateFeed {
            feed_url: feed_url.to_string(),
            category_id,
        };
        let request = credentials.apply(self.client.post(url)).json(&payload);
        let response = request.send().await.map_err(http_err)?;
        if !response.status().is_success() {
            let status = response.status();
            let body = read_error_body_excerpt(response).await.unwrap_or_default();
            if let Ok(error_response) = serde_json::from_str::<MinifluxErrorResponse>(&body) {
                if error_response
                    .error_message
                    .contains(FEED_ALREADY_EXISTS_MESSAGE)
                {
                    return Err(ViaductError::Miniflux(MinifluxError::FeedAlreadyExists));
                }
                return Err(ViaductError::Miniflux(MinifluxError::Server(
                    error_response.error_message,
                )));
            }
            return Err(ViaductError::Network(NetworkError::HttpStatus {
                status: status.as_u16(),
                response_body: (!body.is_empty()).then_some(body),
            }));
        }
        let decoded: MinifluxCreateFeedResponse = response
            .json()
            .await
            .map_err(|e| ViaductError::Network(NetworkError::Http(e)))?;
        Ok(decoded.feed_id)
    }

    pub async fn retrieve_feed(
        &self,
        endpoint: &Url,
        credentials: &MinifluxCredentials,
        feed_id: i64,
    ) -> Result<MinifluxFeed> {
        let url = api_url(endpoint, &format!("feeds/{feed_id}"), &[])?;
        let request = credentials.apply(self.client.get(url));
        self.decode(request.send().await.map_err(http_err)?).await
    }

    pub async fn rename_feed(
        &self,
        endpoint: &Url,
        credentials: &MinifluxCredentials,
        feed_id: i64,
        title: &str,
    ) -> Result<()> {
        let url = api_url(endpoint, &format!("feeds/{feed_id}"), &[])?;
        let payload = MinifluxUpdateFeed {
            title: Some(title.to_string()),
            category_id: None,
        };
        let request = credentials.apply(self.client.put(url)).json(&payload);
        self.expect_success(request.send().await.map_err(http_err)?)
            .await
    }

    pub async fn move_feed(
        &self,
        endpoint: &Url,
        credentials: &MinifluxCredentials,
        feed_id: i64,
        category_id: i64,
    ) -> Result<()> {
        let url = api_url(endpoint, &format!("feeds/{feed_id}"), &[])?;
        let payload = MinifluxUpdateFeed {
            title: None,
            category_id: Some(category_id),
        };
        let request = credentials.apply(self.client.put(url)).json(&payload);
        self.expect_success(request.send().await.map_err(http_err)?)
            .await
    }

    pub async fn delete_feed(
        &self,
        endpoint: &Url,
        credentials: &MinifluxCredentials,
        feed_id: i64,
    ) -> Result<()> {
        let url = api_url(endpoint, &format!("feeds/{feed_id}"), &[])?;
        let request = credentials.apply(self.client.delete(url));
        self.expect_success(request.send().await.map_err(http_err)?)
            .await
    }

    // --- Entries ---

    #[allow(clippy::too_many_arguments)]
    pub async fn retrieve_entries_page(
        &self,
        endpoint: &Url,
        credentials: &MinifluxCredentials,
        offset: usize,
        changed_after: Option<i64>,
        published_after: Option<i64>,
    ) -> Result<MinifluxEntriesResponse> {
        let mut query: Vec<(String, String)> = entries_page_query(offset);
        if let Some(ts) = changed_after {
            query.push(("changed_after".to_string(), ts.to_string()));
        }
        if let Some(ts) = published_after {
            query.push(("published_after".to_string(), ts.to_string()));
        }
        let url = api_url(endpoint, "entries", &query)?;
        let request = credentials.apply(self.client.get(url));
        self.decode(request.send().await.map_err(http_err)?).await
    }

    pub async fn retrieve_feed_entries(
        &self,
        endpoint: &Url,
        credentials: &MinifluxCredentials,
        feed_id: i64,
        offset: usize,
    ) -> Result<MinifluxEntriesResponse> {
        let query = entries_page_query(offset);
        let url = api_url(endpoint, &format!("feeds/{feed_id}/entries"), &query)?;
        let request = credentials.apply(self.client.get(url));
        self.decode(request.send().await.map_err(http_err)?).await
    }

    /// Returns `None` if the entry has been removed server-side (404):
    /// the missing-article backfill's deletion signal.
    pub async fn retrieve_entry(
        &self,
        endpoint: &Url,
        credentials: &MinifluxCredentials,
        entry_id: i64,
    ) -> Result<Option<MinifluxEntry>> {
        let url = api_url(endpoint, &format!("entries/{entry_id}"), &[])?;
        let request = credentials.apply(self.client.get(url));
        let response = request.send().await.map_err(http_err)?;
        let status = response.status();
        if status == reqwest::StatusCode::NOT_FOUND {
            return Ok(None);
        }
        if !status.is_success() {
            return Err(status_error(response).await);
        }
        let entry: MinifluxEntry = response
            .json()
            .await
            .map_err(|e| ViaductError::Network(NetworkError::Http(e)))?;
        Ok(Some(entry))
    }

    /// Uses `/v1/entries/ids` when the server has it (2.3.2+), and keys
    /// `/v1/entries` otherwise. `Err(EntriesChangedDuringSync)` when the
    /// ids scan keeps seeing the set change under it.
    pub async fn retrieve_unread_entry_ids(
        &self,
        endpoint: &Url,
        credentials: &MinifluxCredentials,
        supports_entry_ids: bool,
    ) -> Result<HashSet<i64>> {
        self.retrieve_entry_ids_matching(
            endpoint,
            credentials,
            supports_entry_ids,
            &[("status", "unread")],
        )
        .await
    }

    pub async fn retrieve_starred_entry_ids(
        &self,
        endpoint: &Url,
        credentials: &MinifluxCredentials,
        supports_entry_ids: bool,
    ) -> Result<HashSet<i64>> {
        self.retrieve_entry_ids_matching(
            endpoint,
            credentials,
            supports_entry_ids,
            &[("starred", "true")],
        )
        .await
    }

    async fn retrieve_entry_ids_matching(
        &self,
        endpoint: &Url,
        credentials: &MinifluxCredentials,
        supports_entry_ids: bool,
        filter: &[(&str, &str)],
    ) -> Result<HashSet<i64>> {
        if !supports_entry_ids {
            return self
                .entry_ids_by_paging_entries(endpoint, credentials, filter)
                .await;
        }

        for _ in 0..ENTRY_IDS_SCAN_ATTEMPTS {
            if let Some(entry_ids) = self.scan_entry_ids(endpoint, credentials, filter).await? {
                return Ok(entry_ids);
            }
        }
        Err(ViaductError::Miniflux(
            MinifluxError::EntriesChangedDuringSync,
        ))
    }

    /// Returns `None` when `total` changed during the scan, since
    /// offset paging may then have skipped IDs.
    async fn scan_entry_ids(
        &self,
        endpoint: &Url,
        credentials: &MinifluxCredentials,
        filter: &[(&str, &str)],
    ) -> Result<Option<HashSet<i64>>> {
        let mut entry_ids = HashSet::new();
        let mut offset = 0usize;
        let mut first_total: Option<i64> = None;

        loop {
            let mut query: Vec<(String, String)> = filter
                .iter()
                .map(|(k, v)| ((*k).to_string(), (*v).to_string()))
                .collect();
            query.push(("limit".to_string(), ENTRY_IDS_PAGE_SIZE.to_string()));
            query.push(("offset".to_string(), offset.to_string()));
            let url = api_url(endpoint, "entries/ids", &query)?;
            let request = credentials.apply(self.client.get(url));
            let response: MinifluxEntryIDsResponse =
                self.decode(request.send().await.map_err(http_err)?).await?;

            if let Some(first_total) = first_total {
                if first_total != response.total {
                    return Ok(None);
                }
            } else {
                first_total = Some(response.total);
            }

            let page_len = response.entry_ids.len();
            entry_ids.extend(response.entry_ids);
            offset += page_len;
            if page_len == 0 || response.total <= 0 || offset as i64 >= response.total {
                break;
            }
        }

        Ok(Some(entry_ids))
    }

    /// For servers without `/v1/entries/ids`: keyset paging, since
    /// offset paging skips IDs when the filtered set shrinks during the
    /// scan.
    async fn entry_ids_by_paging_entries(
        &self,
        endpoint: &Url,
        credentials: &MinifluxCredentials,
        filter: &[(&str, &str)],
    ) -> Result<HashSet<i64>> {
        let mut entry_ids = HashSet::new();
        let mut after_entry_id: i64 = 0;

        loop {
            let mut query: Vec<(String, String)> = filter
                .iter()
                .map(|(k, v)| ((*k).to_string(), (*v).to_string()))
                .collect();
            query.push(("order".to_string(), "id".to_string()));
            query.push(("direction".to_string(), "asc".to_string()));
            query.push(("limit".to_string(), ENTRIES_PAGE_SIZE.to_string()));
            query.push(("after_entry_id".to_string(), after_entry_id.to_string()));
            let url = api_url(endpoint, "entries", &query)?;
            let request = credentials.apply(self.client.get(url));
            let response: MinifluxEntriesResponse =
                self.decode(request.send().await.map_err(http_err)?).await?;

            let last_entry_id = response.entries.iter().map(|e| e.entry_id).max();
            let Some(last_entry_id) = last_entry_id else {
                break;
            };
            entry_ids.extend(response.entries.iter().map(|e| e.entry_id));
            if response.entries.len() as i64 >= response.total {
                break;
            }
            after_entry_id = last_entry_id;
        }

        Ok(entry_ids)
    }

    pub async fn update_entries_read(
        &self,
        endpoint: &Url,
        credentials: &MinifluxCredentials,
        entry_ids: &[i64],
        read: bool,
    ) -> Result<()> {
        if entry_ids.is_empty() {
            return Ok(());
        }
        let payload = MinifluxUpdateEntriesPayload {
            entry_ids: entry_ids.to_vec(),
            status: Some(if read {
                MinifluxEntryStatus::Read
            } else {
                MinifluxEntryStatus::Unread
            }),
            starred: None,
        };
        self.update_entries(endpoint, credentials, payload).await
    }

    /// Batch starred updates arrived in 2.3.2 along with the ids
    /// endpoint; older servers only have a per-entry toggle, so
    /// `supports_batch_starred` routes to the fallback (upstream
    /// `updateEntriesStarredFallback`): toggle only entries whose
    /// starred state differs. Not atomic — a change made elsewhere
    /// between the fetch and the toggle gets flipped — exactly as
    /// upstream documents.
    ///
    /// Returns the ids whose state couldn't be confirmed (the fallback
    /// fetched an entry that carried no `starred` field), so the caller
    /// keeps them queued for the next sync. They used to count as sent,
    /// and the queued change was dropped although nothing had changed on
    /// the server. An entry the server no longer has counts as done.
    pub async fn update_entries_starred(
        &self,
        endpoint: &Url,
        credentials: &MinifluxCredentials,
        entry_ids: &[i64],
        starred: bool,
        supports_batch_starred: bool,
    ) -> Result<Vec<i64>> {
        if entry_ids.is_empty() {
            return Ok(Vec::new());
        }
        if supports_batch_starred {
            let payload = MinifluxUpdateEntriesPayload {
                entry_ids: entry_ids.to_vec(),
                status: None,
                starred: Some(starred),
            };
            self.update_entries(endpoint, credentials, payload).await?;
            return Ok(Vec::new());
        }
        let mut unconfirmed = Vec::new();
        for entry_id in entry_ids {
            let Some(entry) = self
                .retrieve_entry(endpoint, credentials, *entry_id)
                .await?
            else {
                continue;
            };
            // Unknown state can't be toggled safely; keep it for a retry.
            let Some(entry_starred) = entry.starred else {
                unconfirmed.push(*entry_id);
                continue;
            };
            // The correct state needs no toggle.
            if entry_starred == starred {
                continue;
            }
            let url = api_url(endpoint, &format!("entries/{entry_id}/bookmark"), &[])?;
            let request = credentials.apply(self.client.put(url));
            self.expect_success(request.send().await.map_err(http_err)?)
                .await?;
        }
        Ok(unconfirmed)
    }

    async fn update_entries(
        &self,
        endpoint: &Url,
        credentials: &MinifluxCredentials,
        payload: MinifluxUpdateEntriesPayload,
    ) -> Result<()> {
        if payload.entry_ids.is_empty() {
            return Ok(());
        }
        let url = api_url(endpoint, "entries", &[])?;
        let request = credentials.apply(self.client.put(url)).json(&payload);
        self.expect_success(request.send().await.map_err(http_err)?)
            .await
    }

    // --- OPML import (synchronous upstream: Miniflux's import doesn't
    // require polling for completion) ---

    pub async fn import_opml(
        &self,
        endpoint: &Url,
        credentials: &MinifluxCredentials,
        opml_xml: &str,
    ) -> Result<()> {
        let url = api_url(endpoint, "import", &[])?;
        let request = credentials
            .apply(self.client.post(url))
            .header(reqwest::header::CONTENT_TYPE, "text/xml; charset=utf-8")
            .body(opml_xml.to_string());
        self.expect_success(request.send().await.map_err(http_err)?)
            .await
    }

    // --- Plumbing ---

    /// Decodes the JSON body of a 2xx response; anything else becomes
    /// the status error.
    async fn decode<T: serde::de::DeserializeOwned>(
        &self,
        response: reqwest::Response,
    ) -> Result<T> {
        if response.status().is_success() {
            response
                .json()
                .await
                .map_err(|e| ViaductError::Network(NetworkError::Http(e)))
        } else {
            Err(status_error(response).await)
        }
    }

    async fn expect_success(&self, response: reqwest::Response) -> Result<()> {
        if response.status().is_success() {
            Ok(())
        } else {
            Err(status_error(response).await)
        }
    }
}

fn entries_page_query(offset: usize) -> Vec<(String, String)> {
    vec![
        ("order".to_string(), "id".to_string()),
        ("direction".to_string(), "asc".to_string()),
        ("limit".to_string(), ENTRIES_PAGE_SIZE.to_string()),
        ("offset".to_string(), offset.to_string()),
    ]
}

/// Builds the `v1/<path>` URL relative to the account endpoint
/// (upstream `apiURL(path:queryItems:)`). Path components are
/// appended, not URL-joined: `join` would replace the endpoint's last
/// path segment, so `http://box:8080/rss` + `v1/me` must read
/// `http://box:8080/rss/v1/me`.
fn api_url(endpoint: &Url, path: &str, query: &[(String, String)]) -> Result<Url> {
    let base = endpoint.as_str().trim_end_matches('/');
    let mut text = format!("{base}/v1/{path}");
    if !query.is_empty() {
        let pairs = query
            .iter()
            .map(|(k, v)| format!("{k}={}", urlencoding_encode(v)))
            .collect::<Vec<_>>()
            .join("&");
        text.push('?');
        text.push_str(&pairs);
    }
    Url::parse(&text).map_err(|e| ViaductError::Network(NetworkError::InvalidUrl(e)))
}

/// Percent-encode one query value (RFC 3986 unreserved set kept bare),
/// the no-regex byte-scanner discipline. `form_urlencoded` would pull
/// in a serializer for one call site.
fn urlencoding_encode(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for byte in value.as_bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => {
                out.push(*byte as char)
            }
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}

/// The error mapper the delegate's rate-limit logic leans on: only a
/// real 429 maps to `RateLimited` (so only a real 429 can arm a sync
/// pause), everything else carries the status and, per NNW
/// `49dbebf67`, a collapsed excerpt of the body. Same contract as the
/// Reader API's mapper.
fn http_err(e: reqwest::Error) -> ViaductError {
    ViaductError::Network(NetworkError::Http(e))
}

async fn status_error(resp: reqwest::Response) -> ViaductError {
    let status = resp.status();
    if status == reqwest::StatusCode::TOO_MANY_REQUESTS {
        // The sync-side Retry-After default (one hour on a missing or
        // unusable header) matches what the Inoreader delegate arms.
        let retry_after = resp
            .headers()
            .get(reqwest::header::RETRY_AFTER)
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.trim().parse::<u64>().ok())
            .unwrap_or(3600);
        ViaductError::Network(NetworkError::RateLimited {
            retry_after_secs: retry_after,
        })
    } else {
        let response_body = read_error_body_excerpt(resp).await;
        ViaductError::Network(NetworkError::HttpStatus {
            status: status.as_u16(),
            response_body,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn endpoint_normalization_matches_upstream() {
        // Bare host → https, trailing slashes and /v1 stripped, host required.
        assert_eq!(
            normalized_endpoint_url("miniflux.example")
                .unwrap()
                .as_str(),
            "https://miniflux.example/"
        );
        assert_eq!(
            normalized_endpoint_url("http://box:8080/rss/")
                .unwrap()
                .as_str(),
            "http://box:8080/rss"
        );
        assert_eq!(
            normalized_endpoint_url("https://m.example/v1/")
                .unwrap()
                .as_str(),
            "https://m.example/"
        );
        assert_eq!(
            normalized_endpoint_url("  https://m.example/// ")
                .unwrap()
                .as_str(),
            "https://m.example/"
        );
        assert!(normalized_endpoint_url("   ").is_none());
    }

    #[test]
    fn version_parse_tolerates_suffix_and_compares_numerically() {
        assert_eq!(
            MinifluxVersion::parse("2.3.2").unwrap(),
            MinifluxVersion::new(&[2, 3, 2])
        );
        assert!(MinifluxVersion::parse("2.3.2-dev").is_some());
        assert!(MinifluxVersion::parse("dev").is_none());
        assert!(MinifluxVersion::parse("2.x").is_none());
        assert!(MinifluxVersion::new(&[2, 3, 2]).at_least(&entry_ids_minimum_version()));
        assert!(!MinifluxVersion::new(&[2, 3, 1]).at_least(&entry_ids_minimum_version()));
        assert!(MinifluxVersion::new(&[2, 10, 0]).at_least(&minimum_version()));
        // Missing components read as zero, like upstream's compare.
        assert!(
            MinifluxVersion::new(&[2, 3]).compare(&MinifluxVersion::new(&[2, 3, 0]))
                == std::cmp::Ordering::Equal
        );
    }

    #[test]
    fn server_key_carries_host_port_and_path() {
        let endpoint = normalized_endpoint_url("http://box:8080/rss").unwrap();
        assert_eq!(server_key(&endpoint), "box:8080/rss");
        let bare = normalized_endpoint_url("miniflux.example").unwrap();
        assert_eq!(server_key(&bare), "miniflux.example");
    }

    #[test]
    fn entry_decodes_the_fixture_shape_and_parses_fractional_dates() {
        // Shape from the upstream comment block on MinifluxEntry.
        let json = r#"{
            "id": 121624, "feed_id": 310, "status": "unread",
            "hash": "x", "title": "A title", "url": "https://e.example/a",
            "published_at": "2026-07-07T05:13:22.668113Z",
            "created_at": "2026-07-07T05:13:22.668113Z",
            "changed_at": "2026-07-07T05:13:22.668113Z",
            "content": "<p>Hello</p>", "author": "Ann Author",
            "starred": false, "reading_time": 1,
            "enclosures": [
                {"url": "https://e.example/a.png", "mime_type": "image/png", "size": 10},
                {"url": "https://e.example/a.mp3", "mime_type": "audio/mpeg", "size": 9999}
            ]
        }"#;
        let entry: MinifluxEntry = serde_json::from_str(json).unwrap();
        assert_eq!(entry.entry_id, 121624);
        assert_eq!(entry.feed_id, 310);
        assert_eq!(entry.status, Some(MinifluxEntryStatus::Unread));
        assert_eq!(entry.content_html.as_deref(), Some("<p>Hello</p>"));
        let published = entry.parsed_date_published().unwrap();
        // Our DateParser reads fractional seconds to millisecond
        // precision (the 668113 microseconds truncate to 668000);
        // sub-millisecond precision is below the second-precision DB
        // storage, so nothing downstream cares.
        assert_eq!(published.timestamp_subsec_millis(), 668);
        assert_eq!(entry.image_url(), Some("https://e.example/a.png"));

        // A missing optional field decodes as absent, not an error.
        let bare: MinifluxEntry = serde_json::from_str(r#"{"id":1,"feed_id":2}"#).unwrap();
        assert_eq!(bare.title, None);
        assert_eq!(bare.status, None);
        assert_eq!(bare.image_url(), None);
    }

    #[test]
    fn feed_and_ids_response_decode_the_fixture_shape() {
        let feed: MinifluxFeed = serde_json::from_str(
            r#"{"id":311,"feed_url":"https://f.example/rss","site_url":"https://f.example",
                "title":"F","category":{"id":39,"title":"All","user_id":35,"hide_globally":false}}"#,
        )
        .unwrap();
        assert_eq!(feed.feed_id, 311);
        assert_eq!(feed.category.as_ref().unwrap().category_id, 39);
        // A feed with no category (lenient decode) stays usable.
        let bare: MinifluxFeed =
            serde_json::from_str(r#"{"id":1,"feed_url":"https://x"}"#).unwrap();
        assert!(bare.category.is_none());

        let ids: MinifluxEntryIDsResponse =
            serde_json::from_str(r#"{"total":2,"entry_ids":[121634,121624]}"#).unwrap();
        assert_eq!(ids.total, 2);
        assert_eq!(ids.entry_ids.len(), 2);
    }

    #[test]
    fn error_response_and_update_payload_round_trip() {
        let err: MinifluxErrorResponse =
            serde_json::from_str(r#"{"error_message":"This feed already exists (feed_id: 123)"}"#)
                .unwrap();
        assert!(err.error_message.contains(FEED_ALREADY_EXISTS_MESSAGE));

        let payload = MinifluxUpdateEntriesPayload {
            entry_ids: vec![1, 2],
            status: Some(MinifluxEntryStatus::Read),
            starred: None,
        };
        let json = serde_json::to_string(&payload).unwrap();
        assert!(json.contains(r#""entry_ids":[1,2]"#));
        assert!(json.contains(r#""status":"read""#));
        assert!(
            !json.contains("starred"),
            "skip_serializing_if must omit absent fields: {json}"
        );
    }
}
