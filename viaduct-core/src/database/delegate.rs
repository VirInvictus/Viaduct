// Copyright (c) 2002-2026 Brent Simmons, Ranchero Software
// Copyright (c) 2026 Brandon LaRocque
// Licensed under the MIT License. See LICENSE in the project root for details.

use crate::database::accounts::Account;
use crate::error::{NetworkError, Result, ViaductError};
use crate::network::credentials::fetch_credentials;
use crate::network::inoreader::{
    ConditionalGetHeaders, ItemIDType, ReaderAPICaller, ReaderAPIListResult, ReaderAPIVariant,
};
use std::sync::Arc;

/// Fraction of the reported Zone 1 daily limit at which status downloads
/// stop until the limits reset (NNW `zone1UsageThreshold`, `2cd0e1781`).
const ZONE1_USAGE_THRESHOLD: f64 = 0.9;

/// Pure quota test so the threshold boundary is unit-tested without a
/// caller. True when `usage` is at or above `ZONE1_USAGE_THRESHOLD` of a
/// positive `limit`.
fn zone1_usage_near_limit(usage: i64, limit: i64) -> bool {
    limit > 0 && usage as f64 >= limit as f64 * ZONE1_USAGE_THRESHOLD
}

/// Pauses syncing after a rate-limit response until the server's
/// `Retry-After` (or the default) elapses. Port of NNW `SyncRateLimiter`
/// (`fafd5bd80`) in its ReaderAPI posture: only 429 arms the pause
/// (upstream passes `treatsForbiddenAsRateLimited: false`; a 403 here is
/// an auth/token problem that `with_write_token` already retries).
struct SyncRateLimiter {
    resume_at: tokio::sync::RwLock<Option<chrono::DateTime<chrono::Utc>>>,
}

impl SyncRateLimiter {
    fn new() -> Self {
        Self {
            resume_at: tokio::sync::RwLock::new(None),
        }
    }

    /// True while a rate-limit pause is in force; an expired pause
    /// clears itself so the next cycle runs normally.
    async fn should_skip(&self) -> bool {
        let mut guard = self.resume_at.write().await;
        match *guard {
            None => false,
            Some(resume_at) if resume_at > chrono::Utc::now() => true,
            Some(_) => {
                *guard = None;
                false
            }
        }
    }

    /// Arm (or extend) the pause. Returns the resume time for logging.
    async fn note_rate_limited(&self, retry_after_secs: u64) -> chrono::DateTime<chrono::Utc> {
        let resume_at = chrono::Utc::now() + chrono::Duration::seconds(retry_after_secs as i64);
        tracing::warn!(
            ?resume_at,
            "inoreader: rate limited; pausing syncing until then"
        );
        crate::network::activity::ActivityLog::push_sync(format!(
            "Sync paused until {} (rate limited)",
            resume_at.to_rfc2822()
        ));
        *self.resume_at.write().await = Some(resume_at);
        resume_at
    }

    /// The Retry-After of an error that arms a pause. The one shape that
    /// qualifies: a real 429 mapped by `inoreader::status_error`, whose
    /// `retry_after_secs` is always the parsed header or a positive
    /// default. Auth failures (missing keyring credentials, a rejected
    /// login) surface as `NetworkError::Auth` and never pause, so a
    /// broken keyring can't stall sync.
    fn retry_after_of(err: &ViaductError) -> Option<u64> {
        match err {
            ViaductError::Network(NetworkError::RateLimited { retry_after_secs })
                if *retry_after_secs > 0 =>
            {
                Some(*retry_after_secs)
            }
            _ => None,
        }
    }
}

/// `db_info` key prefixes for the account-level conditional-GET markers
/// on the sync's two list calls (NNW keys these "subscriptions" /
/// "tags" in its account settings; our account-level store is the
/// articles `db_info` table). Each carries `-etag` and `-last-modified`
/// suffixes; an empty value means "absent".
const SYNC_CGET_SUBSCRIPTIONS: &str = "sync-cget-subscriptions";
const SYNC_CGET_TAGS: &str = "sync-cget-tags";

/// `db_info` flag: Inoreader articles are stored under the server's
/// canonical decimal item id (NNW's `syncServiceID` contract, the shape
/// the Miniflux delegate already uses). They used to be stored under
/// `article_id_for(stream, id)` hashes while the server's unread/starred
/// lists and the status-send path speak decimal ids, so nothing ever
/// matched: every local read or star change was dropped instead of sent,
/// and each reconcile marked every local unread article read, removed
/// every local star and downloaded the server's unread and starred items
/// again. The first sync that knows its subscription list drops the
/// unstarred hashed rows in those feeds (the reconcile and backfill bring
/// the server's articles back under their real ids) and sets this flag.
/// `db_info` key: start of the last Inoreader all-items fetch (Unix
/// seconds), the next one's `ot` (NNW `lastArticleFetchStartTime`).
const INOREADER_LAST_ARTICLE_FETCH_KEY: &str = "inoreader-last-article-fetch";
/// How far back the first all-items fetch reaches (NNW: three months).
const ARTICLE_HISTORY_SECS: i64 = 90 * 24 * 60 * 60;

const INOREADER_DECIMAL_IDS_KEY: &str = "inoreader-decimal-ids-v1";

/// `db_info` flag: "1" arms the not-news rule for the decimal-ids
/// migration backlog and the fresh account's first download — both
/// re-draw the account's own history, so step 4's backfill counts drain
/// instead of reaching the refresh tally. Cleared back to "0" once the
/// missing-articles backlog demonstrably ends (the db-info surface has
/// no delete). See `refresh_all_inner`.
const INOREADER_BACKFILL_QUIET_KEY: &str = "inoreader-backfill-quiet-v1";

/// `db_info` flag: the Miniflux account's full unread/starred status
/// reconcile has completed at least once.
const MINIFLUX_FULL_STATUS_RECONCILED_KEY: &str = "miniflux-full-status-reconciled";

async fn load_conditional_get(account: &Account, key: &str) -> Result<ConditionalGetHeaders> {
    let etag = account
        .db_info_get(&format!("{key}-etag"))
        .await?
        .unwrap_or_default();
    let last_modified = account
        .db_info_get(&format!("{key}-last-modified"))
        .await?
        .unwrap_or_default();
    Ok(ConditionalGetHeaders {
        etag: (!etag.is_empty()).then_some(etag),
        last_modified: (!last_modified.is_empty()).then_some(last_modified),
    })
}

/// Store the next round's markers. Called only after the reconcile has
/// been applied (the v3.4.0 `5e33560da` ordering rule: never commit a
/// marker for content that wasn't ingested, or a 304 could hide the list
/// from a future sync).
async fn store_conditional_get(
    account: &Account,
    key: &str,
    headers: &ConditionalGetHeaders,
) -> Result<()> {
    account
        .db_info_set(
            &format!("{key}-etag"),
            headers.etag.as_deref().unwrap_or(""),
        )
        .await?;
    account
        .db_info_set(
            &format!("{key}-last-modified"),
            headers.last_modified.as_deref().unwrap_or(""),
        )
        .await
}

pub trait AccountDelegate: Send + Sync {
    fn refresh_all(
        &self,
        account: Arc<Account>,
    ) -> std::pin::Pin<Box<dyn std::future::Future<Output = Result<()>> + Send + '_>>;
    fn sync_article_status(
        &self,
        account: Arc<Account>,
    ) -> std::pin::Pin<Box<dyn std::future::Future<Output = Result<()>> + Send + '_>>;
    fn import_opml(
        &self,
        account: Arc<Account>,
        path: &std::path::Path,
    ) -> std::pin::Pin<
        Box<dyn std::future::Future<Output = Result<Vec<crate::models::Feed>>> + Send + '_>,
    >;
    /// Whether this delegate is the local-only one. Used by v2.6.5
    /// `cleanup_at_startup` to decide if `syncStatus` rows are by
    /// definition ghost (yes for local — the table is only used by
    /// remote-sync delegates, so any row here is leftover from a
    /// previous Inoreader session).
    fn is_local(&self) -> bool {
        false
    }

    /// True when this delegate is the Miniflux one. Its feeds are
    /// fetched server-side, so the per-feed HTTP refresher must skip
    /// them entirely (`Account::is_miniflux_account` gates the
    /// refresher; see that method for the identity-collision reason).
    fn is_miniflux(&self) -> bool {
        false
    }

    // --- Server halves of the sidebar CRUD ops. The Account performs
    // the local OPML mutation only after the server half succeeds, so
    // the server-authoritative reconcile can never drop or resurrect a
    // change it never saw (the write-half of the v3.6.0 sync driver).
    // NNW counterparts: the `AccountDelegate` protocol's addFeed /
    // removeFeed / renameFeed / moveFeedToFolder. Defaults do nothing:
    // for a local account the OPML is the authority.

    /// Subscribe to `url` server-side; `folder` (a bare label name) is
    /// tagged in the same breath when given. Returns the server's
    /// canonical stream id for the feed, or `None` from a delegate with
    /// no server concept (the local default) — the Account then keeps
    /// the URL as the id, as it always has.
    fn server_add_feed(
        &self,
        _account: Arc<Account>,
        _url: &str,
        _folder: Option<&str>,
    ) -> std::pin::Pin<Box<dyn std::future::Future<Output = Result<Option<String>>> + Send + '_>>
    {
        Box::pin(async move { Ok(None) })
    }

    fn server_delete_feed(
        &self,
        _account: Arc<Account>,
        _feed_id: &str,
    ) -> std::pin::Pin<Box<dyn std::future::Future<Output = Result<()>> + Send + '_>> {
        Box::pin(async move { Ok(()) })
    }

    fn server_rename_feed(
        &self,
        _account: Arc<Account>,
        _feed_id: &str,
        _new_name: &str,
    ) -> std::pin::Pin<Box<dyn std::future::Future<Output = Result<()>> + Send + '_>> {
        Box::pin(async move { Ok(()) })
    }

    /// Re-home a feed server-side. `source_folder` / `dest_folder` are
    /// bare label names; `None` means top level. Reader-API tagging is
    /// add/remove of `user/-/label/<name>`, so each quadrant maps to one
    /// call: folder→folder moves, top-level→folder tags, folder→top
    /// untags, and top→top is a no-op.
    fn server_move_feed(
        &self,
        _account: Arc<Account>,
        _feed_id: &str,
        _source_folder: Option<&str>,
        _dest_folder: Option<&str>,
    ) -> std::pin::Pin<Box<dyn std::future::Future<Output = Result<()>> + Send + '_>> {
        Box::pin(async move { Ok(()) })
    }

    /// Create a folder server-side. Returns the server-assigned
    /// external id to stamp on the local `Folder` (the Miniflux
    /// category id), or `None` from a delegate with no server folder
    /// concept (local, Inoreader: its folders are tags created as a
    /// side effect of tagging). The Account only mutates the OPML
    /// after this returns.
    fn server_create_folder(
        &self,
        _account: Arc<Account>,
        _name: &str,
    ) -> std::pin::Pin<Box<dyn std::future::Future<Output = Result<Option<String>>> + Send + '_>>
    {
        Box::pin(async move { Ok(None) })
    }
}

pub struct LocalAccountDelegate;

impl AccountDelegate for LocalAccountDelegate {
    fn refresh_all(
        &self,
        _account: Arc<Account>,
    ) -> std::pin::Pin<Box<dyn std::future::Future<Output = Result<()>> + Send + '_>> {
        Box::pin(async move { Ok(()) })
    }

    fn sync_article_status(
        &self,
        _account: Arc<Account>,
    ) -> std::pin::Pin<Box<dyn std::future::Future<Output = Result<()>> + Send + '_>> {
        Box::pin(async move { Ok(()) })
    }

    fn import_opml(
        &self,
        account: Arc<Account>,
        path: &std::path::Path,
    ) -> std::pin::Pin<
        Box<dyn std::future::Future<Output = Result<Vec<crate::models::Feed>>> + Send + '_>,
    > {
        let path = path.to_path_buf();
        Box::pin(async move { account.import_opml_internal(&path).await })
    }

    fn is_local(&self) -> bool {
        true
    }
}

pub struct InoreaderAccountDelegate {
    caller: ReaderAPICaller,
    rate_limiter: SyncRateLimiter,
}

impl Default for InoreaderAccountDelegate {
    fn default() -> Self {
        Self::new()
    }
}

impl InoreaderAccountDelegate {
    pub fn new() -> Self {
        Self {
            caller: ReaderAPICaller::new(ReaderAPIVariant::Inoreader),
            rate_limiter: SyncRateLimiter::new(),
        }
    }

    /// True when Inoreader's Zone 1 (read) usage is close enough to the
    /// daily limit that the status downloads should be skipped until the
    /// limits reset. Port of NNW `shouldSkipStatusDownloadsToConserveQuota`
    /// (`2cd0e1781`).
    async fn should_skip_status_downloads_to_conserve_quota(&self) -> bool {
        let Some(limits) = self.caller.usage_limits().await else {
            return false;
        };
        if limits.reset_at <= chrono::Utc::now() {
            return false;
        }
        if !zone1_usage_near_limit(limits.zone1_usage, limits.zone1_limit) {
            return false;
        }
        tracing::info!(
            usage = limits.zone1_usage,
            limit = limits.zone1_limit,
            "inoreader: skipping status downloads; Zone 1 API usage near the daily limit"
        );
        crate::network::activity::ActivityLog::push_sync(
            "Status downloads skipped: Inoreader API quota near the daily limit",
        );
        true
    }

    async fn get_auth_token(&self) -> Result<String> {
        let creds = fetch_credentials("inoreader").await?.ok_or_else(|| {
            ViaductError::Network(NetworkError::Auth(
                "no Inoreader credentials in the keyring".to_string(),
            ))
        })?;

        let password = creds.password.ok_or_else(|| {
            ViaductError::Network(NetworkError::Auth(
                "stored Inoreader credentials carry no password".to_string(),
            ))
        })?;
        self.caller
            .validate_credentials(&creds.username, &password)
            .await
    }

    /// The four-phase sync body. Kept separate from `refresh_all` so the
    /// rate-limit catch can wrap every phase without re-nesting the
    /// steps (NNW wraps `refreshAccount` the same way).
    async fn refresh_all_inner(&self, account: &Arc<Account>, auth_token: &str) -> Result<()> {
        // 1. Sync Folders and Feeds. Both lists ride account-level
        // conditional GET (NNW `e69cb835a`); a 304 skips the reconcile
        // rather than reconciling against a half-present server picture.
        let sub_cget = load_conditional_get(account, SYNC_CGET_SUBSCRIPTIONS).await?;
        let tags_cget = load_conditional_get(account, SYNC_CGET_TAGS).await?;
        let mut subscriptions = self
            .caller
            .retrieve_subscriptions(auth_token, &sub_cget)
            .await?;
        let mut tags = self.caller.retrieve_tags(auth_token, &tags_cget).await?;
        // The reconcile needs both lists. When only one comes back 304,
        // fetch that one again without validators: skipping the reconcile
        // instead meant an unchanged tag list kept a new subscription from
        // ever appearing (and the other way round).
        match (subscriptions.items.is_some(), tags.items.is_some()) {
            (true, false) => {
                tags = self
                    .caller
                    .retrieve_tags(auth_token, &ConditionalGetHeaders::default())
                    .await?;
            }
            (false, true) => {
                subscriptions = self
                    .caller
                    .retrieve_subscriptions(auth_token, &ConditionalGetHeaders::default())
                    .await?;
            }
            _ => {}
        }

        let ReaderAPIListResult {
            items: subscription_items,
            conditional_get: subscription_cget,
        } = subscriptions;
        let ReaderAPIListResult {
            items: tag_items,
            conditional_get: tag_cget,
        } = tags;

        match (subscription_items, tag_items) {
            (Some(subscriptions), Some(tags)) => {
                account
                    .update_opml(|opml| {
                        *opml = crate::database::opml::sync_inoreader_account(
                            opml,
                            subscriptions,
                            tags,
                        );
                        (true, ())
                    })
                    .await?;

                // Markers commit only after the reconcile is applied, so an
                // interrupted cycle can't 304 away its own retry (the
                // v3.4.0 `5e33560da` ordering rule, list-shaped).
                store_conditional_get(account, SYNC_CGET_SUBSCRIPTIONS, &subscription_cget).await?;
                store_conditional_get(account, SYNC_CGET_TAGS, &tag_cget).await?;
            }
            // Both lists 304 (or a refetch above still came back without
            // a list): nothing changed server-side, so skipping loses
            // nothing.
            _ => {
                tracing::debug!(
                    "inoreader: subscription/tag lists unmodified (304); reconcile skipped"
                );
            }
        }

        // One-time move to canonical ids (see `INOREADER_DECIMAL_IDS_KEY`),
        // once the subscription list is known. Only hashed rows in this
        // account's own feeds go, and starred ones stay, so articles a
        // local account keeps in the same database are left alone.
        let opml = account.load_opml().await?;
        let feed_ids = crate::database::accounts::opml_feed_ids(&opml);
        let fresh_account = feed_ids.is_empty();
        let stamp_missing = account
            .db_info_get(INOREADER_DECIMAL_IDS_KEY)
            .await?
            .is_none();
        if stamp_missing && !fresh_account {
            let removed = account.delete_non_decimal_articles(feed_ids).await?;
            tracing::info!(
                removed,
                "inoreader: dropped articles stored under hashed ids"
            );
            account.db_info_set(INOREADER_DECIMAL_IDS_KEY, "1").await?;
        }
        // Arm the not-news marker for the migration backlog and the
        // fresh account's first download (the rule the empty-list
        // first-download path in `refresh.rs` records). The backfill cap
        // in step 4 spreads that history over many refresh cycles, so a
        // one-cycle drain would silence only the first 250; the marker
        // keeps every cycle of it quiet until step 4 disarms it.
        if stamp_missing || fresh_account {
            account
                .db_info_set(INOREADER_BACKFILL_QUIET_KEY, "1")
                .await?;
        }

        // 2. Send Article Status (Local -> Remote)
        let sync_statuses = account.select_sync_statuses_for_processing(None).await?;
        if !sync_statuses.is_empty() {
            let mut read_ids = Vec::new();
            let mut unread_ids = Vec::new();
            let mut starred_ids = Vec::new();
            let mut unstarred_ids = Vec::new();

            for s in &sync_statuses {
                match (s.key.as_str(), s.flag) {
                    ("read", true) => read_ids.push(s.article_id.clone()),
                    ("read", false) => unread_ids.push(s.article_id.clone()),
                    ("starred", true) => starred_ids.push(s.article_id.clone()),
                    ("starred", false) => unstarred_ids.push(s.article_id.clone()),
                    _ => {}
                }
            }

            // A failed status send must not abort the refresh: the status
            // pull and article fetch below still need to run, or the
            // account silently stops updating until a send happens to
            // succeed. Failed rows stay selected and step 3's
            // reset-all re-arms them for the next cycle.
            // <https://discourse.netnewswire.com/t/no-feed-updates/336>
            // Each landed batch is deleted key-scoped (NNW
            // `e5171cbb0`): clearing a read row must not drop the
            // same article's queued starred row.
            let batches: [(&[String], &str, &str, bool); 4] = [
                (&read_ids, "read", "user/-/state/com.google/read", true),
                (&unread_ids, "read", "user/-/state/com.google/read", false),
                (
                    &starred_ids,
                    "starred",
                    "user/-/state/com.google/starred",
                    true,
                ),
                (
                    &unstarred_ids,
                    "starred",
                    "user/-/state/com.google/starred",
                    false,
                ),
            ];
            for (ids, key, state, flag) in batches {
                if ids.is_empty() {
                    continue;
                }
                match self
                    .caller
                    .update_state_to_entries(auth_token, ids, state, flag)
                    .await
                {
                    Ok(()) => {
                        let pairs: Vec<(String, String)> =
                            ids.iter().map(|id| (id.clone(), key.to_string())).collect();
                        if let Err(e) = account
                            .delete_sync_statuses_selected_for_processing(pairs)
                            .await
                        {
                            tracing::warn!(
                                ?e,
                                key,
                                "landed status rows could not be cleared; reset-all will re-arm them"
                            );
                        }
                    }
                    Err(e) => {
                        if let Some(retry_after_secs) = SyncRateLimiter::retry_after_of(&e) {
                            // The shared per-application quota is
                            // burning: arm the pause and stop sending
                            // further batches this cycle (NNW
                            // `fe285e217` pauses on the first 429).
                            self.rate_limiter.note_rate_limited(retry_after_secs).await;
                            break;
                        }
                        tracing::warn!(
                            ?e,
                            state,
                            flag,
                            count = ids.len(),
                            "status send failed; rows stay queued for the next cycle"
                        );
                    }
                }
            }
        }

        // 3. Refresh Article Status (Remote -> Local). The whole
        // reconcile is skipped when Inoreader reports Zone 1 usage
        // near the daily limit (NNW `2cd0e1781` + `e69cb835a`): these
        // item-ID downloads are what burn the read quota, and
        // upstream treats the mark-as-read + unread-download pair as
        // atomic, so we skip or run the whole step, never half.
        if self.should_skip_status_downloads_to_conserve_quota().await {
            tracing::debug!("inoreader: status reconcile skipped for quota");
        } else {
            // NNW's `allForAccount` step: every item in the reading list
            // since the last article fetch (three months back on the
            // first sync) is marked read, the unread download below puts
            // back the ones still unread, and step 4 fetches the bodies.
            // Without it only unread and starred items ever arrived, so a
            // new profile had none of the account's read history.
            let fetch_start = chrono::Utc::now().timestamp();
            let since = account
                .db_info_get(INOREADER_LAST_ARTICLE_FETCH_KEY)
                .await?
                .and_then(|v| v.parse::<i64>().ok())
                .unwrap_or(fetch_start - ARTICLE_HISTORY_SECS);
            let all_ids = self
                .caller
                .retrieve_item_ids_since(auth_token, ItemIDType::AllForAccount, None, Some(since))
                .await?;
            if !all_ids.is_empty() {
                account.update_statuses_read(all_ids, true).await?;
            }

            let remote_unread_ids: std::collections::HashSet<String> = self
                .caller
                .retrieve_item_ids(auth_token, ItemIDType::Unread, None)
                .await?
                .into_iter()
                .collect();
            let remote_starred_ids: std::collections::HashSet<String> = self
                .caller
                .retrieve_item_ids(auth_token, ItemIDType::Starred, None)
                .await?
                .into_iter()
                .collect();

            let pending_statuses = account.select_sync_statuses_for_processing(None).await?;
            let mut pending_read_ids = std::collections::HashSet::new();
            let mut pending_starred_ids = std::collections::HashSet::new();
            for s in &pending_statuses {
                if s.key == "read" {
                    pending_read_ids.insert(s.article_id.clone());
                }
                if s.key == "starred" {
                    pending_starred_ids.insert(s.article_id.clone());
                }
            }
            // Reset them so they can be processed again later if needed (but they are technically processed now)
            account
                .reset_all_sync_statuses_selected_for_processing()
                .await?;

            let local_unread_ids = account.fetch_unread_article_ids().await?;
            let local_starred_ids = account.fetch_starred_article_ids().await?;

            // Updatable = Remote - Pending
            let updatable_remote_unread: Vec<String> = remote_unread_ids
                .iter()
                .filter(|id| !pending_read_ids.contains(*id))
                .cloned()
                .collect();
            let updatable_remote_starred: Vec<String> = remote_starred_ids
                .iter()
                .filter(|id| !pending_starred_ids.contains(*id))
                .cloned()
                .collect();

            // Delta Unread = UpdatableRemoteUnread - LocalUnread
            let delta_unread: Vec<String> = updatable_remote_unread
                .iter()
                .filter(|id| !local_unread_ids.contains(*id))
                .cloned()
                .collect();
            // Delta Read = LocalUnread - UpdatableRemoteUnread
            let delta_read: Vec<String> = local_unread_ids
                .iter()
                .filter(|id| !remote_unread_ids.contains(*id) && !pending_read_ids.contains(*id))
                .cloned()
                .collect();

            // Delta Starred = UpdatableRemoteStarred - LocalStarred
            let delta_starred: Vec<String> = updatable_remote_starred
                .iter()
                .filter(|id| !local_starred_ids.contains(*id))
                .cloned()
                .collect();
            // Delta Unstarred = LocalStarred - UpdatableRemoteStarred
            let delta_unstarred: Vec<String> = local_starred_ids
                .iter()
                .filter(|id| {
                    !remote_starred_ids.contains(*id) && !pending_starred_ids.contains(*id)
                })
                .cloned()
                .collect();

            if !delta_unread.is_empty() {
                account.update_statuses_read(delta_unread, false).await?;
            }
            if !delta_read.is_empty() {
                account.update_statuses_read(delta_read, true).await?;
            }
            if !delta_starred.is_empty() {
                account.update_statuses_starred(delta_starred, true).await?;
            }
            if !delta_unstarred.is_empty() {
                account
                    .update_statuses_starred(delta_unstarred, false)
                    .await?;
            }
            account
                .db_info_set(INOREADER_LAST_ARTICLE_FETCH_KEY, &fetch_start.to_string())
                .await?;
        }

        // 4. Refresh Missing Articles
        let mut missing_ids = account.fetch_missing_article_ids().await?;
        // Per-cycle budget, the same shape as the Miniflux delegate's:
        // the read-history step can queue months of ids on the migration
        // cycle, and an uncapped loop turns that into thousands of
        // `retrieve_entries` calls in one refresh (long cycle, quota
        // burn, an extended pause-on-429 stretch). The missing set is
        // recomputed every cycle, so truncating carries the remainder
        // forward.
        let backlog_ends_here = missing_ids.len() <= MISSING_ARTICLES_FETCH_LIMIT;
        // While the not-news marker is armed, every backfill batch's
        // counts drain immediately, so even an error later in the cycle
        // can't leak them into the refresh toast. A set at or under the
        // cap means this cycle fetched the backlog's remainder: disarm,
        // and later arrivals are genuinely new again.
        let backfill_is_quiet = account
            .db_info_get(INOREADER_BACKFILL_QUIET_KEY)
            .await?
            .is_some_and(|v| v == "1");
        missing_ids.truncate(MISSING_ARTICLES_FETCH_LIMIT);
        if !missing_ids.is_empty() {
            for chunk in missing_ids.chunks(100) {
                let entries = self.caller.retrieve_entries(auth_token, chunk).await?;
                let mut articles = Vec::new();
                for entry in entries {
                    if let Some(ref stream_id) = entry.origin.stream_id {
                        let stream_id = stream_id.clone();
                        // The server's decimal item id, the same id its
                        // unread/starred lists and the status sends use.
                        let article_id = entry.unique_id();

                        let date_published = entry
                            .published_timestamp
                            .and_then(|ts| chrono::DateTime::from_timestamp(ts as i64, 0));

                        let external_url = entry
                            .alternates
                            .as_ref()
                            .and_then(|a| a.first())
                            .and_then(|a| a.url.clone());

                        let content = entry.summary.content.clone();
                        let authors = entry
                            .author
                            .clone()
                            .map(|name| {
                                vec![crate::models::Author {
                                    name: Some(name),
                                    url: None,
                                    avatar_url: None,
                                    email: None,
                                }]
                            })
                            .unwrap_or_default();

                        articles.push(crate::models::Article {
                            article_id,
                            feed_id: stream_id,
                            title: entry.title,
                            content_html: content.clone(),
                            content_text: None,
                            url: None,
                            external_url,
                            summary: content,
                            image_url: None,
                            date_published,
                            date_modified: None,
                            authors,
                            attachments: Vec::new(),
                        });
                    }
                }
                if !articles.is_empty() {
                    // Through the counting upsert, so the refresh cycle
                    // hears about the new articles (notifications, toast):
                    // the per-feed refresher no longer fetches Inoreader
                    // feeds. The reconcile has already written these
                    // items' statuses; the default only fills a gap.
                    account.upsert_synced_articles(articles, false).await?;
                    if backfill_is_quiet {
                        account.take_synced_new_counts();
                    }
                }
            }
        }
        if backfill_is_quiet && backlog_ends_here {
            account
                .db_info_set(INOREADER_BACKFILL_QUIET_KEY, "0")
                .await?;
        }

        Ok(())
    }
}

impl AccountDelegate for InoreaderAccountDelegate {
    fn refresh_all(
        &self,
        account: Arc<Account>,
    ) -> std::pin::Pin<Box<dyn std::future::Future<Output = Result<()>> + Send + '_>> {
        Box::pin(async move {
            if self.rate_limiter.should_skip().await {
                // NNW `52e78b29c` logs this skip to its Activity Log;
                // ours rides the process-global log's Sync event.
                tracing::info!("inoreader: skipping sync; rate-limit pause still in force");
                return Ok(());
            }
            let auth_token = self.get_auth_token().await?;

            // A 429 anywhere in the cycle pauses syncing instead of failing
            // the refresh, mirroring NNW's
            // `catch where rateLimiter.isRateLimitError(error)`.
            match self.refresh_all_inner(&account, &auth_token).await {
                Err(e) => match SyncRateLimiter::retry_after_of(&e) {
                    Some(retry_after_secs) => {
                        self.rate_limiter.note_rate_limited(retry_after_secs).await;
                        Ok(())
                    }
                    None => {
                        // NNW `49dbebf67`: the error body rides the
                        // message — `-- server response: …`, exactly
                        // upstream's `AccountError.message` append.
                        let server_response = match &e {
                            ViaductError::Network(n) => n
                                .server_response()
                                .map(|body| format!(" -- server response: {body}")),
                            _ => None,
                        };
                        crate::network::activity::ActivityLog::push_sync(format!(
                            "Sync failed: {e}{}",
                            server_response.unwrap_or_default()
                        ));
                        Err(e)
                    }
                },
                Ok(()) => Ok(()),
            }
        })
    }

    fn sync_article_status(
        &self,
        account: Arc<Account>,
    ) -> std::pin::Pin<Box<dyn std::future::Future<Output = Result<()>> + Send + '_>> {
        self.refresh_all(account)
    }

    fn server_add_feed(
        &self,
        _account: Arc<Account>,
        url: &str,
        folder: Option<&str>,
    ) -> std::pin::Pin<Box<dyn std::future::Future<Output = Result<Option<String>>> + Send + '_>>
    {
        let url = url.to_string();
        let folder = folder.map(str::to_string);
        Box::pin(async move {
            let token = self.get_auth_token().await?;
            let subscription = self.caller.create_subscription(&token, &url).await?;
            if let Some(folder) = &folder {
                self.caller
                    .create_tagging(&token, &subscription.feed_id, folder)
                    .await?;
            }
            Ok(Some(subscription.feed_id))
        })
    }

    fn server_delete_feed(
        &self,
        _account: Arc<Account>,
        feed_id: &str,
    ) -> std::pin::Pin<Box<dyn std::future::Future<Output = Result<()>> + Send + '_>> {
        let feed_id = feed_id.to_string();
        Box::pin(async move {
            let token = self.get_auth_token().await?;
            self.caller.delete_subscription(&token, &feed_id).await
        })
    }

    fn server_rename_feed(
        &self,
        _account: Arc<Account>,
        feed_id: &str,
        new_name: &str,
    ) -> std::pin::Pin<Box<dyn std::future::Future<Output = Result<()>> + Send + '_>> {
        let feed_id = feed_id.to_string();
        let new_name = new_name.to_string();
        Box::pin(async move {
            let token = self.get_auth_token().await?;
            self.caller
                .rename_subscription(&token, &feed_id, &new_name)
                .await
        })
    }

    fn server_move_feed(
        &self,
        _account: Arc<Account>,
        feed_id: &str,
        source_folder: Option<&str>,
        dest_folder: Option<&str>,
    ) -> std::pin::Pin<Box<dyn std::future::Future<Output = Result<()>> + Send + '_>> {
        let feed_id = feed_id.to_string();
        let source = source_folder.map(str::to_string);
        let dest = dest_folder.map(str::to_string);
        Box::pin(async move {
            let token = self.get_auth_token().await?;
            match (source, dest) {
                (Some(source), Some(dest)) => {
                    self.caller
                        .move_subscription(&token, &feed_id, &source, &dest)
                        .await
                }
                (None, Some(dest)) => self.caller.create_tagging(&token, &feed_id, &dest).await,
                (Some(source), None) => self.caller.delete_tagging(&token, &feed_id, &source).await,
                (None, None) => Ok(()),
            }
        })
    }

    fn import_opml(
        &self,
        account: Arc<Account>,
        path: &std::path::Path,
    ) -> std::pin::Pin<
        Box<dyn std::future::Future<Output = Result<Vec<crate::models::Feed>>> + Send + '_>,
    > {
        let path = path.to_path_buf();
        Box::pin(async move {
            // Import locally first, upload best-effort: being offline
            // (or keyring-less) must not lose the user's import. Known
            // residue: the next server-authoritative reconcile drops
            // subscriptions the upload never delivered, so an offline
            // import needs a re-run once online.
            let feeds = account.import_opml_internal(&path).await?;
            match self.get_auth_token().await {
                Ok(token) => match tokio::fs::read(&path).await {
                    Ok(xml) => {
                        if let Err(e) = self.caller.import_opml(&token, &xml).await {
                            tracing::warn!(
                                ?e,
                                "inoreader: OPML upload failed; re-run the import once online or the subscriptions will be dropped at the next reconcile"
                            );
                        }
                    }
                    Err(e) => {
                        tracing::warn!(?e, "inoreader: could not re-read OPML for upload")
                    }
                },
                Err(e) => {
                    tracing::warn!(
                        ?e,
                        "inoreader: OPML upload skipped (no auth); subscriptions are local-only until an upload succeeds"
                    );
                }
            }
            Ok(feeds)
        })
    }
}

// --- Miniflux delegate ---
//
// Port of NNW `MinifluxAccountDelegate.swift` (PR #5405, base
// `ba63d5871`, hardening through `7eb61fc88`), sized to our
// single-account `AccountDelegate` shape. Identity contract: Miniflux
// article ids ARE the entry ids (`article.article_id =
// entry_id.to_string()`, feed ids likewise), matching upstream's
// `syncServiceID` contract — every status send, the missing-article
// backfill, and the server-deletion flow parse them back as integers.
// Articles are fetched server-side (changed_after windows); the
// per-feed HTTP refresher never runs for a Miniflux account
// (`Account::is_miniflux_account`).

const MINIFLUX_ENDPOINT_KEY: &str = "miniflux-endpoint";
const MINIFLUX_DETECTED_VERSION_KEY: &str = "miniflux-detected-version";
/// `changed_after` is compared against the server's clock, so back it
/// up to cover a device clock that runs ahead (upstream
/// `changedAfterClockSkewMargin`).
const CHANGED_AFTER_CLOCK_SKEW_MARGIN_SECS: i64 = 5 * 60;
/// How far back to fetch articles when there's no changed_after date,
/// as on the first sync or right after an OPML import (upstream
/// `articleHistoryMonths`).
const ARTICLE_HISTORY_MONTHS: i64 = 3;
/// Missing articles are fetched one request per entry, so each refresh
/// fetches at most this many (upstream `missingArticlesFetchLimit`).
const MISSING_ARTICLES_FETCH_LIMIT: usize = 250;
/// Fetched entries are saved, and deleted statuses removed, after each
/// chunk of this many (upstream `missingArticlesChunkSize`).
const MISSING_ARTICLES_CHUNK_SIZE: usize = 50;

/// Forget what the account learned from its previous Miniflux server,
/// for when the server address changes: the last-fetch stamp, the
/// completed-reconcile flag and the detected version, so the next sync
/// starts as a first sync against the new server, and the queued status
/// changes, whose entry ids belong to the old server and would toggle
/// unrelated entries on the new one. Called from the account dialog.
pub async fn forget_miniflux_server_state(account: &Account) -> Result<()> {
    for key in [
        "miniflux-last-article-fetch",
        MINIFLUX_FULL_STATUS_RECONCILED_KEY,
        MINIFLUX_DETECTED_VERSION_KEY,
    ] {
        account.db_info_set(key, "").await?;
    }
    account.wipe_sync_statuses().await?;
    Ok(())
}

pub struct MinifluxAccountDelegate {
    caller: crate::network::miniflux::MinifluxAPICaller,
    rate_limiter: SyncRateLimiter,
    /// Overlapping sends would select the same rows, and the starred
    /// fallback toggles, so two sends would undo each other (upstream
    /// `isSendingArticleStatus`).
    sending_lock: tokio::sync::Mutex<()>,
}

impl Default for MinifluxAccountDelegate {
    fn default() -> Self {
        Self::new()
    }
}

impl MinifluxAccountDelegate {
    pub fn new() -> Self {
        Self {
            caller: crate::network::miniflux::MinifluxAPICaller::new(),
            rate_limiter: SyncRateLimiter::new(),
            sending_lock: tokio::sync::Mutex::new(()),
        }
    }

    /// The account endpoint from `db_info`. The Add-Account dialog
    /// stores it after validation; a delegate without one cannot sync.
    async fn endpoint(&self, account: &Account) -> Result<url::Url> {
        let raw = account
            .db_info_get(MINIFLUX_ENDPOINT_KEY)
            .await?
            .filter(|s| !s.is_empty())
            .ok_or_else(|| {
                ViaductError::Network(NetworkError::Auth(
                    "no Miniflux endpoint stored; add the account again".to_string(),
                ))
            })?;
        crate::network::miniflux::normalized_endpoint_url(&raw).ok_or_else(|| {
            ViaductError::Network(NetworkError::Auth(format!(
                "stored Miniflux endpoint does not parse: {raw}"
            )))
        })
    }

    /// API-token credentials first, then Basic (upstream
    /// `retrieveCredentials(type: .minifluxAPIToken) ?? .minifluxBasic`).
    async fn credentials(&self) -> Result<crate::network::miniflux::MinifluxCredentials> {
        use crate::network::miniflux::MinifluxCredentials;
        let no_creds = || {
            ViaductError::Network(NetworkError::Auth(
                "no Miniflux credentials in the keyring".to_string(),
            ))
        };
        if let Some(creds) = fetch_credentials("miniflux").await? {
            let token = creds.password.ok_or_else(|| {
                ViaductError::Network(NetworkError::Auth(
                    "stored Miniflux API-token credentials carry no token".to_string(),
                ))
            })?;
            return Ok(MinifluxCredentials::ApiToken {
                username: creds.username,
                token,
            });
        }
        if let Some(creds) = fetch_credentials("miniflux-basic").await? {
            let password = creds.password.ok_or_else(|| {
                ViaductError::Network(NetworkError::Auth(
                    "stored Miniflux Basic credentials carry no password".to_string(),
                ))
            })?;
            return Ok(MinifluxCredentials::Basic {
                username: creds.username,
                password,
            });
        }
        Err(no_creds())
    }

    /// False until a detected server version (2.3.2+) says otherwise:
    /// the fallback paths work on every supported server, the ids
    /// endpoint and batch starred updates only on new ones (upstream
    /// `supportsEntryIDsEndpoint` reads the same "unknown means false").
    async fn supports_entry_ids(&self, account: &Account) -> bool {
        account
            .db_info_get(MINIFLUX_DETECTED_VERSION_KEY)
            .await
            .ok()
            .flatten()
            .and_then(|v| crate::network::miniflux::MinifluxVersion::parse(&v))
            .map(|v| v.at_least(&crate::network::miniflux::entry_ids_minimum_version()))
            .unwrap_or(false)
    }

    /// Maps fetched entries onto `Article` rows. Identity:
    /// `article_id = entry_id`, `feed_id = feed_id` (both integers as
    /// strings — see the module contract comment).
    fn entries_to_articles(
        entries: &[crate::network::miniflux::MinifluxEntry],
    ) -> Vec<crate::models::Article> {
        use crate::network::miniflux::MinifluxEntry;
        entries
            .iter()
            .map(|entry: &MinifluxEntry| crate::models::Article {
                article_id: entry.entry_id.to_string(),
                feed_id: entry.feed_id.to_string(),
                title: entry.title.clone(),
                content_html: entry.content_html.clone(),
                content_text: None,
                url: entry.url.clone(),
                external_url: None,
                summary: None,
                image_url: entry.image_url().map(str::to_string),
                date_published: entry.parsed_date_published(),
                date_modified: None,
                authors: entry
                    .author
                    .clone()
                    .map(|name| {
                        vec![crate::models::Author {
                            name: Some(name),
                            url: None,
                            avatar_url: None,
                            email: None,
                        }]
                    })
                    .unwrap_or_default(),
                attachments: entry
                    .enclosures
                    .as_ref()
                    .map(|encs| {
                        encs.iter()
                            .filter_map(|e| {
                                e.url.clone().map(|url| crate::models::Attachment {
                                    url,
                                    mime_type: e.mime_type.clone(),
                                    title: None,
                                    size_in_bytes: e.size.filter(|s| *s > 0),
                                    duration_in_seconds: None,
                                })
                            })
                            .collect()
                    })
                    .unwrap_or_default(),
            })
            .collect()
    }

    /// Saves the entries and applies their server statuses, minus
    /// pending local changes, which win (upstream `processEntries` +
    /// `applyEntryStatuses`). Returns the number of statuses changed.
    async fn process_entries(
        &self,
        account: &Account,
        entries: &[crate::network::miniflux::MinifluxEntry],
    ) -> Result<usize> {
        if entries.is_empty() {
            return Ok(0);
        }
        let articles = Self::entries_to_articles(entries);
        account.upsert_synced_articles(articles, true).await?;
        self.apply_entry_statuses(account, entries).await
    }

    /// Applies statuses from the entries fetch, except pending local
    /// changes (upstream `applyEntryStatuses`). Returns the number of
    /// statuses changed.
    async fn apply_entry_statuses(
        &self,
        account: &Account,
        entries: &[crate::network::miniflux::MinifluxEntry],
    ) -> Result<usize> {
        let pending_read = account.select_pending_sync_ids_by_key("read").await?;
        let pending_starred = account.select_pending_sync_ids_by_key("starred").await?;

        let mut unread_ids = Vec::new();
        let mut read_ids = Vec::new();
        let mut starred_ids = Vec::new();
        let mut unstarred_ids = Vec::new();
        for entry in entries {
            let article_id = entry.entry_id.to_string();
            match entry.status {
                Some(status)
                    if status != crate::network::miniflux::MinifluxEntryStatus::Removed
                        && !pending_read.contains(&article_id) =>
                {
                    if status == crate::network::miniflux::MinifluxEntryStatus::Read {
                        read_ids.push(article_id.clone());
                    } else {
                        unread_ids.push(article_id.clone());
                    }
                }
                _ => {}
            }
            match entry.starred {
                Some(starred) if !pending_starred.contains(&article_id) => {
                    if starred {
                        starred_ids.push(article_id.clone());
                    } else {
                        unstarred_ids.push(article_id);
                    }
                }
                _ => {}
            }
        }

        let mut changed = 0;
        let quadrants = [(unread_ids, false), (read_ids, true)];
        for (ids, read) in quadrants {
            if ids.is_empty() {
                continue;
            }
            changed += ids.len();
            account.update_statuses_read(ids, read).await?;
        }
        let star_quadrants = [(starred_ids, true), (unstarred_ids, false)];
        for (ids, starred) in star_quadrants {
            if ids.is_empty() {
                continue;
            }
            changed += ids.len();
            account.update_statuses_starred(ids, starred).await?;
        }
        Ok(changed)
    }

    /// Sends queued local status changes upstream, one chunk per
    /// (key, flag) quadrant, deleting landed rows key-scoped and
    /// resetting failed chunks key-scoped (upstream
    /// `sendArticleStatusReturningCount` + `sendEntryStatuses`).
    /// Returns the count successfully sent.
    async fn send_article_status_inner(&self, account: &Account) -> Result<usize> {
        // Overlapping sends would select the same rows, and the starred
        // fallback toggles, so two sends would undo each other.
        let _guard = self.sending_lock.lock().await;

        let sync_statuses = account.select_sync_statuses_for_processing(None).await?;
        if sync_statuses.is_empty() {
            return Ok(0);
        }
        let endpoint = self.endpoint(account).await?;
        let credentials = self.credentials().await?;
        let supports_batch_starred = self.supports_entry_ids(account).await;

        let quadrants: [(&str, bool); 4] = [
            ("read", true),
            ("read", false),
            ("starred", true),
            ("starred", false),
        ];
        let mut sent_count = 0usize;
        let mut saved_error: Option<ViaductError> = None;

        for (key, flag) in quadrants {
            let entry_ids: Vec<i64> = sync_statuses
                .iter()
                .filter(|s| s.key == key && s.flag == flag)
                .filter_map(|s| s.article_id.parse::<i64>().ok())
                .collect();
            for chunk in entry_ids.chunks(crate::network::miniflux::STATUS_CHUNK_SIZE) {
                let result = if key == "read" {
                    self.caller
                        .update_entries_read(&endpoint, &credentials, chunk, flag)
                        .await
                        .map(|()| Vec::new())
                } else {
                    self.caller
                        .update_entries_starred(
                            &endpoint,
                            &credentials,
                            chunk,
                            flag,
                            supports_batch_starred,
                        )
                        .await
                };
                match result {
                    Ok(unconfirmed) => {
                        // Entries whose state the server didn't report stay
                        // queued for the next sync.
                        if !unconfirmed.is_empty() {
                            let retry: Vec<(String, String)> = unconfirmed
                                .iter()
                                .map(|id| (id.to_string(), key.to_string()))
                                .collect();
                            if let Err(e) = account
                                .reset_sync_statuses_selected_for_processing(retry)
                                .await
                            {
                                tracing::warn!(
                                    ?e,
                                    key,
                                    "unconfirmed status rows could not be un-selected; reset-all at cycle end re-arms them"
                                );
                            }
                        }
                        let pairs: Vec<(String, String)> = chunk
                            .iter()
                            .filter(|id| !unconfirmed.contains(id))
                            .map(|id| (id.to_string(), key.to_string()))
                            .collect();
                        if let Err(e) = account
                            .delete_sync_statuses_selected_for_processing(pairs)
                            .await
                        {
                            tracing::warn!(
                                ?e,
                                key,
                                "landed status rows could not be cleared; a later cycle re-arms them"
                            );
                        }
                        sent_count += chunk.len() - unconfirmed.len();
                    }
                    Err(e) => {
                        saved_error = Some(e);
                        let pairs: Vec<(String, String)> = chunk
                            .iter()
                            .map(|id| (id.to_string(), key.to_string()))
                            .collect();
                        if let Err(reset_err) = account
                            .reset_sync_statuses_selected_for_processing(pairs)
                            .await
                        {
                            tracing::warn!(
                                ?reset_err,
                                key,
                                "failed status chunk could not be un-selected; reset-all at cycle end re-arms it"
                            );
                        }
                    }
                }
            }
        }

        match saved_error {
            Some(e) => Err(e),
            None => Ok(sent_count),
        }
    }

    /// Page-by-page changed_after (or initial-history) article fetch
    /// (upstream `refreshArticles` + `refreshArticlePages`). Returns
    /// the number of statuses changed. The fetch-start stamp commits
    /// only after every page succeeded, so a failed cycle re-fetches
    /// the whole window rather than skipping content it never stored
    /// (the v3.4.0 conditional-GET ordering rule, article-shaped).
    async fn refresh_articles(&self, account: &Account) -> Result<usize> {
        let endpoint = self.endpoint(account).await?;
        let credentials = self.credentials().await?;

        let fetch_start = chrono::Utc::now().timestamp();
        let last_fetch = account
            .db_info_get("miniflux-last-article-fetch")
            .await?
            .and_then(|v| v.parse::<i64>().ok());
        let changed_after = last_fetch.map(|ts| ts - CHANGED_AFTER_CLOCK_SKEW_MARGIN_SECS);
        let published_after = if changed_after.is_none() {
            Some(fetch_start - ARTICLE_HISTORY_MONTHS * 30 * 24 * 60 * 60)
        } else {
            None
        };

        let mut offset = 0usize;
        let mut changed = 0usize;
        loop {
            let response = self
                .caller
                .retrieve_entries_page(
                    &endpoint,
                    &credentials,
                    offset,
                    changed_after,
                    published_after,
                )
                .await?;
            changed += self.process_entries(account, &response.entries).await?;
            offset += response.entries.len();
            if response.entries.is_empty() || response.total <= 0 || offset as i64 >= response.total
            {
                break;
            }
        }

        account
            .db_info_set("miniflux-last-article-fetch", &fetch_start.to_string())
            .await?;
        Ok(changed)
    }

    /// The initial-sync reconcile: full unread and starred ID sets
    /// applied both ways-in-one (upstream `reconcileAllArticleStatuses`
    /// + `syncArticleState`).
    ///
    /// The published_after window misses older unread and starred
    /// entries, so on the first sync this runs before the
    /// missing-article backfill downloads them.
    async fn reconcile_all_article_statuses(&self, account: &Account) -> Result<()> {
        let endpoint = self.endpoint(account).await?;
        let credentials = self.credentials().await?;
        let supports_entry_ids = self.supports_entry_ids(account).await;

        let pending_read = account.select_pending_sync_ids_by_key("read").await?;
        let pending_starred = account.select_pending_sync_ids_by_key("starred").await?;

        let remote_unread = self
            .caller
            .retrieve_unread_entry_ids(&endpoint, &credentials, supports_entry_ids)
            .await?;
        let remote_starred = self
            .caller
            .retrieve_starred_entry_ids(&endpoint, &credentials, supports_entry_ids)
            .await?;
        // Reset selections so a later failure can re-process them (our
        // Inoreader step does the same at this point in the cycle).
        account
            .reset_all_sync_statuses_selected_for_processing()
            .await?;

        let local_unread = account.fetch_unread_article_ids().await?;
        let local_starred = account.fetch_starred_article_ids().await?;

        // Upstream `syncArticleState`: the updatable set is the server
        // set minus pending local changes; on = server-minus-local,
        // off = local-minus-server.
        let updatable_unread: std::collections::HashSet<String> = remote_unread
            .iter()
            .map(|id| id.to_string())
            .filter(|id| !pending_read.contains(id))
            .collect();
        let mark_unread: Vec<String> = updatable_unread
            .iter()
            .filter(|id| !local_unread.contains(*id))
            .cloned()
            .collect();
        let mark_read: Vec<String> = local_unread
            .iter()
            .filter(|id| !updatable_unread.contains(*id) && !pending_read.contains(*id))
            .cloned()
            .collect();

        let updatable_starred: std::collections::HashSet<String> = remote_starred
            .iter()
            .map(|id| id.to_string())
            .filter(|id| !pending_starred.contains(id))
            .collect();
        let mark_star: Vec<String> = updatable_starred
            .iter()
            .filter(|id| !local_starred.contains(*id))
            .cloned()
            .collect();
        let mark_unstar: Vec<String> = local_starred
            .iter()
            .filter(|id| !updatable_starred.contains(*id) && !pending_starred.contains(*id))
            .cloned()
            .collect();

        if !mark_read.is_empty() {
            account.update_statuses_read(mark_read, true).await?;
        }
        if !mark_unread.is_empty() {
            account.update_statuses_read(mark_unread, false).await?;
        }
        if !mark_star.is_empty() {
            account.update_statuses_starred(mark_star, true).await?;
        }
        if !mark_unstar.is_empty() {
            account.update_statuses_starred(mark_unstar, false).await?;
        }
        Ok(())
    }

    /// Fetches bodies for statuses whose article row is missing,
    /// newest first, capped per refresh. A 404 means the entry is gone
    /// server-side: its statuses are deleted so it stops being
    /// re-requested forever (upstream `refreshMissingArticles` +
    /// `retrieveMissingEntries` + `Account.deleteStatuses`).
    async fn refresh_missing_articles(&self, account: &Account) -> Result<()> {
        let endpoint = self.endpoint(account).await?;
        let credentials = self.credentials().await?;

        let missing_ids = account.fetch_missing_article_ids().await?;
        let mut entry_ids: Vec<i64> = missing_ids
            .iter()
            .filter_map(|id| id.parse::<i64>().ok())
            .collect();
        entry_ids.sort_unstable_by_key(|id| std::cmp::Reverse(*id));
        entry_ids.truncate(MISSING_ARTICLES_FETCH_LIMIT);

        for chunk in entry_ids.chunks(MISSING_ARTICLES_CHUNK_SIZE) {
            let mut fetched = Vec::new();
            let mut server_deleted = Vec::new();
            for entry_id in chunk {
                match self
                    .caller
                    .retrieve_entry(&endpoint, &credentials, *entry_id)
                    .await
                {
                    Ok(Some(entry)) => fetched.push(entry),
                    Ok(None) => server_deleted.push(entry_id.to_string()),
                    // An HTTP error is about this entry, so skip it
                    // without failing the refresh. Anything else, such
                    // as no connection, fails the whole backfill.
                    Err(ViaductError::Network(NetworkError::HttpStatus { .. })) => continue,
                    Err(ViaductError::Miniflux(_)) => continue,
                    Err(e) => return Err(e),
                }
            }
            if !fetched.is_empty() {
                self.process_entries(account, &fetched).await?;
            }
            if !server_deleted.is_empty() {
                tracing::info!(
                    count = server_deleted.len(),
                    "miniflux: deleting statuses for entries removed on the server"
                );
                account.delete_statuses(server_deleted).await?;
            }
        }
        Ok(())
    }

    /// The sync body (upstream `refreshAll` → `refreshAccount` +
    /// `refreshArticlesAndStatuses`). A failed status send must not
    /// block fetching new articles: sends run try?.
    async fn refresh_all_inner(&self, account: &Arc<Account>) -> Result<()> {
        let endpoint = self.endpoint(account).await?;
        let credentials = self.credentials().await?;

        // Detect the server version every cycle so an upgrade is
        // noticed; on failure the previous detection stays authoritative.
        if let Some(version) = self
            .caller
            .detect_server_version(&endpoint, &credentials)
            .await
        {
            account
                .db_info_set(MINIFLUX_DETECTED_VERSION_KEY, &version.to_string())
                .await?;
        }

        // 1. Reconcile categories + feeds into the OPML tree.
        let categories = self
            .caller
            .retrieve_categories(&endpoint, &credentials)
            .await?;
        let feeds = self.caller.retrieve_feeds(&endpoint, &credentials).await?;
        account
            .update_opml(|opml| {
                *opml = crate::database::opml::sync_miniflux_account(opml, &categories, &feeds);
                (true, ())
            })
            .await?;

        // The full unread/starred reconcile runs on the initial sync and
        // again on every sync until one completes. Keying it on the
        // last-fetch stamp alone (which step 3 commits before step 4 runs)
        // meant a first sync that failed in step 4 never retried it.
        let is_initial_sync = account
            .db_info_get("miniflux-last-article-fetch")
            .await?
            .is_none_or(|v| v.is_empty())
            || account
                .db_info_get(MINIFLUX_FULL_STATUS_RECONCILED_KEY)
                .await?
                .is_none_or(|v| v.is_empty());

        // 2. Send article status (local -> remote). A failed send must
        // not block the article fetch.
        // <https://discourse.netnewswire.com/t/no-feed-updates/336>
        if let Err(e) = self.send_article_status_inner(account).await {
            tracing::warn!(
                ?e,
                "miniflux: status send failed; the article fetch continues"
            );
        }

        // 3. Fetch changed articles (statuses ride along).
        self.refresh_articles(account).await?;

        // 4. Initial sync: reconcile the full unread/starred sets
        // first so the missing-article backfill downloads the older
        // entries those sets reference.
        if is_initial_sync {
            self.reconcile_all_article_statuses(account).await?;
            account
                .db_info_set(MINIFLUX_FULL_STATUS_RECONCILED_KEY, "1")
                .await?;
        }

        // 5. Missing-article backfill.
        self.refresh_missing_articles(account).await?;
        Ok(())
    }
}

impl AccountDelegate for MinifluxAccountDelegate {
    fn refresh_all(
        &self,
        account: Arc<Account>,
    ) -> std::pin::Pin<Box<dyn std::future::Future<Output = Result<()>> + Send + '_>> {
        Box::pin(async move {
            if self.rate_limiter.should_skip().await {
                tracing::info!("miniflux: skipping sync; rate-limit pause still in force");
                return Ok(());
            }
            // A 429 anywhere in the cycle pauses syncing instead of
            // failing the refresh, mirroring the Inoreader delegate.
            match self.refresh_all_inner(&account).await {
                Err(e) => match SyncRateLimiter::retry_after_of(&e) {
                    Some(retry_after_secs) => {
                        self.rate_limiter.note_rate_limited(retry_after_secs).await;
                        Ok(())
                    }
                    None => {
                        let server_response = match &e {
                            ViaductError::Network(n) => n
                                .server_response()
                                .map(|body| format!(" -- server response: {body}")),
                            _ => None,
                        };
                        crate::network::activity::ActivityLog::push_sync(format!(
                            "Sync failed: {e}{}",
                            server_response.unwrap_or_default()
                        ));
                        Err(e)
                    }
                },
                Ok(()) => Ok(()),
            }
        })
    }

    /// Statuses ride the changed_after entries fetch, so the status
    /// half is the same sync (upstream `refreshArticleStatus`).
    fn sync_article_status(
        &self,
        account: Arc<Account>,
    ) -> std::pin::Pin<Box<dyn std::future::Future<Output = Result<()>> + Send + '_>> {
        self.refresh_all(account)
    }

    fn import_opml(
        &self,
        account: Arc<Account>,
        path: &std::path::Path,
    ) -> std::pin::Pin<
        Box<dyn std::future::Future<Output = Result<Vec<crate::models::Feed>>> + Send + '_>,
    > {
        let path = path.to_path_buf();
        Box::pin(async move {
            // Import locally first, upload best-effort (the Inoreader
            // pattern): being offline must not lose the user's import.
            // Known residue: Miniflux applies the upload server-side and
            // the next reconcile adopts it; an upload that failed needs
            // a re-run once online.
            let feeds = account.import_opml_internal(&path).await?;
            match (self.endpoint(&account).await, self.credentials().await) {
                (Ok(endpoint), Ok(credentials)) => match tokio::fs::read(&path).await {
                    Ok(bytes) => {
                        let xml = String::from_utf8_lossy(&bytes).into_owned();
                        if let Err(e) = self.caller.import_opml(&endpoint, &credentials, &xml).await
                        {
                            tracing::warn!(
                                ?e,
                                "miniflux: OPML upload failed; re-run the import once online"
                            );
                        }
                    }
                    Err(e) => tracing::warn!(?e, "miniflux: could not re-read OPML for upload"),
                },
                (Err(e), _) | (_, Err(e)) => {
                    tracing::warn!(
                        ?e,
                        "miniflux: OPML upload skipped (no endpoint or credentials)"
                    );
                }
            }
            Ok(feeds)
        })
    }

    fn server_add_feed(
        &self,
        account: Arc<Account>,
        url: &str,
        folder: Option<&str>,
    ) -> std::pin::Pin<Box<dyn std::future::Future<Output = Result<Option<String>>> + Send + '_>>
    {
        let url = url.to_string();
        let folder = folder.map(str::to_string);
        Box::pin(async move {
            let endpoint = self.endpoint(&account).await?;
            let credentials = self.credentials().await?;
            // The Add Feed dialog already discovered the feed URL; the
            // category is the destination folder's, or the lowest-id
            // category when the feed lands top-level (Miniflux requires
            // a category for every feed; upstream's `categoryID(for:)`
            // fallback). Upstream's .disallowFeedInRootFolder maps to
            // this recorded divergence: a viaduct "top-level" Miniflux
            // feed really lives in the lowest category server-side, and
            // the next reconcile files it under that folder locally.
            let category_id = match &folder {
                Some(name) => {
                    let opml = account.load_opml().await?;
                    let external = opml
                        .folders
                        .iter()
                        .find(|f| &f.name == name)
                        .and_then(|f| f.external_id.clone())
                        .and_then(|id| id.parse::<i64>().ok());
                    match external {
                        Some(id) => id,
                        None => {
                            // The folder has no server category yet
                            // (locally created): create it now.
                            let category = self
                                .caller
                                .create_category(&endpoint, &credentials, name)
                                .await?;
                            // Stamp the folder's external id so this
                            // and future feeds land in the same one.
                            let category_id = category.category_id.to_string();
                            account
                                .update_opml(|opml| {
                                    match opml.folders.iter_mut().find(|f| &f.name == name) {
                                        Some(existing) => {
                                            existing.external_id = Some(category_id);
                                            (true, ())
                                        }
                                        None => (false, ()),
                                    }
                                })
                                .await?;
                            category.category_id
                        }
                    }
                }
                None => {
                    let categories = self
                        .caller
                        .retrieve_categories(&endpoint, &credentials)
                        .await?;
                    categories
                        .iter()
                        .map(|c| c.category_id)
                        .min()
                        .ok_or_else(|| {
                            ViaductError::Miniflux(crate::network::miniflux::MinifluxError::Server(
                                "the server reports no categories".to_string(),
                            ))
                        })?
                }
            };
            let feed_id = self
                .caller
                .create_feed(&endpoint, &credentials, &url, category_id)
                .await?;
            Ok(Some(feed_id.to_string()))
        })
    }

    fn server_delete_feed(
        &self,
        account: Arc<Account>,
        feed_id: &str,
    ) -> std::pin::Pin<Box<dyn std::future::Future<Output = Result<()>> + Send + '_>> {
        let account = account.clone();
        let feed_id = feed_id.to_string();
        Box::pin(async move {
            let endpoint = self.endpoint(&account).await?;
            let credentials = self.credentials().await?;
            let feed_id: i64 = feed_id.parse().map_err(|_| {
                ViaductError::Miniflux(crate::network::miniflux::MinifluxError::Server(format!(
                    "feed id {feed_id} is not a Miniflux integer id"
                )))
            })?;
            self.caller
                .delete_feed(&endpoint, &credentials, feed_id)
                .await
        })
    }

    fn server_rename_feed(
        &self,
        account: Arc<Account>,
        feed_id: &str,
        new_name: &str,
    ) -> std::pin::Pin<Box<dyn std::future::Future<Output = Result<()>> + Send + '_>> {
        let account = account.clone();
        let feed_id = feed_id.to_string();
        let new_name = new_name.to_string();
        Box::pin(async move {
            let endpoint = self.endpoint(&account).await?;
            let credentials = self.credentials().await?;
            let feed_id: i64 = feed_id.parse().map_err(|_| {
                ViaductError::Miniflux(crate::network::miniflux::MinifluxError::Server(format!(
                    "feed id {feed_id} is not a Miniflux integer id"
                )))
            })?;
            self.caller
                .rename_feed(&endpoint, &credentials, feed_id, &new_name)
                .await
        })
    }

    fn server_move_feed(
        &self,
        account: Arc<Account>,
        feed_id: &str,
        _source_folder: Option<&str>,
        dest_folder: Option<&str>,
    ) -> std::pin::Pin<Box<dyn std::future::Future<Output = Result<()>> + Send + '_>> {
        let account = account.clone();
        let feed_id = feed_id.to_string();
        let dest = dest_folder.map(str::to_string);
        Box::pin(async move {
            let endpoint = self.endpoint(&account).await?;
            let credentials = self.credentials().await?;
            let feed_id: i64 = feed_id.parse().map_err(|_| {
                ViaductError::Miniflux(crate::network::miniflux::MinifluxError::Server(format!(
                    "feed id {feed_id} is not a Miniflux integer id"
                )))
            })?;
            let category_id = match &dest {
                Some(name) => {
                    let opml = account.load_opml().await?;
                    opml.folders
                        .iter()
                        .find(|f| f.name == *name)
                        .and_then(|f| f.external_id.clone())
                        .and_then(|id| id.parse::<i64>().ok())
                }
                None => None,
            };
            let category_id = match category_id {
                Some(id) => id,
                // Top-level destination (or an un-stamped folder): the
                // lowest category, the same fallback as add.
                None => {
                    let categories = self
                        .caller
                        .retrieve_categories(&endpoint, &credentials)
                        .await?;
                    categories
                        .iter()
                        .map(|c| c.category_id)
                        .min()
                        .ok_or_else(|| {
                            ViaductError::Miniflux(crate::network::miniflux::MinifluxError::Server(
                                "the server reports no categories".to_string(),
                            ))
                        })?
                }
            };
            self.caller
                .move_feed(&endpoint, &credentials, feed_id, category_id)
                .await
        })
    }

    fn server_create_folder(
        &self,
        account: Arc<Account>,
        name: &str,
    ) -> std::pin::Pin<Box<dyn std::future::Future<Output = Result<Option<String>>> + Send + '_>>
    {
        let account = account.clone();
        let name = name.to_string();
        Box::pin(async move {
            let endpoint = self.endpoint(&account).await?;
            let credentials = self.credentials().await?;
            let category = self
                .caller
                .create_category(&endpoint, &credentials, &name)
                .await?;
            Ok(Some(category.category_id.to_string()))
        })
    }

    fn is_miniflux(&self) -> bool {
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Port of NNW's SyncRateLimiter semantics: nothing pauses until a
    /// 429 lands; the pause blocks; expiry clears itself.
    #[tokio::test]
    async fn rate_limiter_blocks_until_resume_time_passes() {
        let limiter = SyncRateLimiter::new();
        assert!(
            !limiter.should_skip().await,
            "no pause before the first 429"
        );

        limiter
            .note_rate_limited(crate::network::inoreader::SYNC_DEFAULT_RETRY_AFTER_SECS as u64)
            .await;
        assert!(
            limiter.should_skip().await,
            "pause in force blocks the cycle"
        );

        // Force the pause into the past: an expired pause clears itself
        // and lets the next cycle through (NNW clears resumeDate too).
        *limiter.resume_at.write().await = Some(chrono::Utc::now() - chrono::Duration::seconds(1));
        assert!(!limiter.should_skip().await);
        assert!(
            limiter.resume_at.read().await.is_none(),
            "expired pause is cleared"
        );
    }

    /// retry_after_secs: 0 is the placeholder convention, never a pause.
    /// A broken keyring surfaces as RateLimited { 0 } from
    /// `get_auth_token` and must not stall syncing for an hour.
    #[tokio::test]
    async fn placeholder_rate_limited_zero_never_pauses() {
        assert_eq!(
            SyncRateLimiter::retry_after_of(&ViaductError::Network(NetworkError::RateLimited {
                retry_after_secs: 0
            })),
            None
        );
        assert_eq!(
            SyncRateLimiter::retry_after_of(&ViaductError::Network(NetworkError::RateLimited {
                retry_after_secs: 600
            })),
            Some(600)
        );
        assert_eq!(
            SyncRateLimiter::retry_after_of(&ViaductError::Network(NetworkError::HttpStatus {
                status: 500,
                response_body: None
            })),
            None
        );

        let limiter = SyncRateLimiter::new();
        limiter.note_rate_limited(0).await;
        assert!(
            !limiter.should_skip().await,
            "a zero-second pause is no pause"
        );
    }

    /// NNW `zone1UsageThreshold` boundary: downloads stop at 90 percent
    /// of the reported limit, and a degenerate limit never trips.
    #[test]
    fn zone1_threshold_boundary() {
        assert!(!zone1_usage_near_limit(899, 1000));
        assert!(zone1_usage_near_limit(900, 1000));
        assert!(zone1_usage_near_limit(1000, 1000));
        assert!(zone1_usage_near_limit(1001, 1000), "over the limit trips");
        assert!(!zone1_usage_near_limit(5, 0), "zero limit never trips");
        assert!(
            !zone1_usage_near_limit(-1, 100),
            "negative usage never trips"
        );
    }
}
