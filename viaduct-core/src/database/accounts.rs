// Copyright (c) 2002-2026 Brent Simmons, Ranchero Software
// Copyright (c) 2026 Brandon LaRocque
// Licensed under the MIT License. See LICENSE in the project root for details.

use std::collections::{HashMap, HashSet};
use std::path::Path;
use tokio::sync::{mpsc, oneshot};

use crate::database::articles::{ArticlesDbOp, DEFAULT_RETENTION_DAYS, SmartFeedCounts};
use crate::database::opml::{
    OpmlFile, OpmlWriter, merge_opml, normalize_opml, parse_opml, serialize_account_opml,
};
use crate::database::settings::SettingsDbOp;
use crate::database::worker::DbOp;
use crate::error::{DatabaseError, Result, ViaductError};
use crate::models::{
    Article, ArticleChanges, ArticleStatus, Feed, FeedSettings, Folder, ParsedItem,
};
use crate::paths::{AccountKind, account_opml_path, opml_path};

use crate::database::delegate::{AccountDelegate, LocalAccountDelegate};
use crate::database::sync::SyncDbOp;
use chrono::Utc;
use crossbeam_channel as cbc;
use std::sync::Arc;

/// Minimum days between full `VACUUM`s. Port of NNW `4c85c907f`'s
/// `vacuumIfNeeded(daysBetweenVacuums:)`. We keep our v2.8.0 prune gate too,
/// so a VACUUM runs only when rows were actually removed AND this many days
/// have passed since the last one — strictly less often than either rule
/// alone, never more.
const VACUUM_INTERVAL_DAYS: i64 = 13;

pub struct Account {
    db_tx: mpsc::Sender<DbOp>,
    /// v2.8.0: read-only connection pool channel. When `Some`, articles READ
    /// ops route here so they run concurrently with the writer instead of
    /// queuing behind writes. `None` (tests, headless harness) falls back to
    /// the single writer, preserving the pre-pool behavior.
    read_tx: Option<cbc::Sender<ArticlesDbOp>>,
    sync_tx: mpsc::Sender<SyncDbOp>,
    opml_writer: OpmlWriter,
    /// In-memory copy of the subscription list and the lock every edit
    /// holds from read to queued save. Edits used to read `local.opml`
    /// from disk while the previous edit's save was still waiting out the
    /// writer's 500 ms debounce, so of two quick changes only the later
    /// one reached the file (both reported success).
    opml: tokio::sync::Mutex<Option<OpmlFile>>,
    /// This account's subscription file (see `paths::account_opml_path`).
    opml_path: std::path::PathBuf,
    /// Per-feed counts of articles a sync stored for the first time,
    /// collected by `upsert_synced_articles` until the refresh cycle takes
    /// them for its new-article notifications.
    synced_new_counts: std::sync::Mutex<HashMap<String, usize>>,
    /// Held by `set_status_flag` from reading the stored statuses to
    /// writing the new ones, so a read change and a star change made at
    /// the same time can't each write back the other's old flag.
    status_flag_lock: tokio::sync::Mutex<()>,
    delegate: Arc<dyn AccountDelegate>,
}

impl Account {
    pub async fn new(
        db_tx: mpsc::Sender<DbOp>,
        read_tx: Option<cbc::Sender<ArticlesDbOp>>,
        sync_tx: mpsc::Sender<SyncDbOp>,
    ) -> Result<Self> {
        // A Secret Service that cannot be reached at all is not a fatal
        // condition, it just means there are no stored Inoreader credentials
        // to find. Propagating the error here made `Account::new` fail on any
        // system without a running keyring daemon (a bare Wayland session, a
        // container, CI), which took the whole app down at startup rather
        // than degrading to the local account it would have used anyway.
        let creds = match crate::network::credentials::fetch_credentials("inoreader").await {
            Ok(creds) => creds,
            Err(e) => {
                tracing::warn!(?e, "Secret Service unavailable; using a local account");
                None
            }
        };

        let delegate: Arc<dyn AccountDelegate> = if creds.is_some() {
            Arc::new(crate::database::delegate::InoreaderAccountDelegate::new())
        } else {
            // Miniflux is the second backend sniff, in order: Inoreader
            // credentials win when both are stored (single-account app;
            // the active backend is whichever credentials were stored,
            // and Inoreader predates Miniflux). Either credential case
            // activates the backend: "miniflux" holds an API token,
            // "miniflux-basic" a username/password pair.
            let token = crate::network::credentials::fetch_credentials("miniflux").await;
            let basic = crate::network::credentials::fetch_credentials("miniflux-basic").await;
            for probe in [&token, &basic] {
                if let Err(e) = probe {
                    tracing::warn!(?e, "Secret Service unavailable for Miniflux; local account");
                }
            }
            let has_miniflux_creds = matches!(&token, Ok(Some(_))) || matches!(&basic, Ok(Some(_)));
            if has_miniflux_creds {
                Arc::new(crate::database::delegate::MinifluxAccountDelegate::new())
            } else {
                Arc::new(LocalAccountDelegate)
            }
        };

        Self::new_with_delegate(db_tx, read_tx, sync_tx, delegate).await
    }

    /// `Account::new` with the backend pinned by the caller instead of
    /// derived from the session keyring. Tests use this to stay
    /// hermetic: on a machine that has stored viaduct Inoreader
    /// credentials, the keyring-derived choice flips every
    /// `Account::new`-built account onto the Inoreader delegate
    /// mid-test, and a sync assertion then makes a real network call
    /// (surfaced by issue #1 verification; CI's keyring-less container
    /// never saw it).
    pub async fn new_with_delegate(
        db_tx: mpsc::Sender<DbOp>,
        read_tx: Option<cbc::Sender<ArticlesDbOp>>,
        sync_tx: mpsc::Sender<SyncDbOp>,
        delegate: Arc<dyn AccountDelegate>,
    ) -> Result<Self> {
        let kind = if delegate.is_local() {
            AccountKind::Local
        } else if delegate.is_miniflux() {
            AccountKind::Miniflux
        } else {
            AccountKind::Inoreader
        };
        let opml_file_path = account_opml_path(kind)?;
        let opml_writer = OpmlWriter::spawn(opml_file_path.clone());

        let account = Self {
            db_tx,
            read_tx,
            sync_tx,
            opml_writer,
            opml: tokio::sync::Mutex::new(None),
            opml_path: opml_file_path,
            synced_new_counts: std::sync::Mutex::new(HashMap::new()),
            status_flag_lock: tokio::sync::Mutex::new(()),
            delegate,
        };
        account.adopt_shared_opml(kind).await;

        // Port of NNW `Account.init` startup cleanup chain
        // (`Account.swift:335-340`): prune settings for unsubscribed feeds,
        // drop articles for those same feeds, sweep stale status orphans,
        // then vacuum both databases. Runs on the worker thread so the GTK
        // main loop never blocks. Errors are logged but non-fatal —
        // cleanup is best-effort.
        if let Err(e) = account.cleanup_at_startup(DEFAULT_RETENTION_DAYS).await {
            tracing::warn!(?e, "startup cleanup failed");
        }

        Ok(account)
    }

    /// The current subscription list: the latest edit, even while its save
    /// is still pending.
    pub async fn load_opml(&self) -> Result<OpmlFile> {
        let mut cached = self.opml.lock().await;
        Ok(Self::cached_opml(&mut cached, &self.opml_path)
            .await?
            .clone())
    }

    /// One-time move to per-account subscription files. Before them every
    /// account shared `local.opml`; a sync account that has already synced
    /// with that file starts from a copy of it, so its folders, edited
    /// names and conditional-GET markers stay consistent. A sync account
    /// that never synced starts empty and fills from the server, leaving
    /// the local account's `local.opml` untouched.
    async fn adopt_shared_opml(&self, kind: AccountKind) {
        if kind == AccountKind::Local || self.opml_path.exists() {
            return;
        }
        let Ok(shared) = opml_path() else {
            return;
        };
        if !shared.exists() {
            return;
        }
        let synced_before = match kind {
            AccountKind::Miniflux => {
                matches!(
                    self.db_info_get("miniflux-last-article-fetch").await,
                    Ok(Some(v)) if !v.is_empty()
                )
            }
            AccountKind::Inoreader => {
                let mut any = false;
                for key in [
                    "sync-cget-subscriptions-etag",
                    "sync-cget-subscriptions-last-modified",
                ] {
                    any |= matches!(self.db_info_get(key).await, Ok(Some(v)) if !v.is_empty());
                }
                any
            }
            AccountKind::Local => false,
        };
        if synced_before && let Err(e) = tokio::fs::copy(&shared, &self.opml_path).await {
            tracing::warn!(?e, "could not copy local.opml for the sync account");
        }
    }

    /// Replace the whole subscription list. Prefer [`Account::update_opml`]
    /// for edits, which can't lose a concurrent change.
    pub async fn save_opml(&self, file: OpmlFile) -> Result<()> {
        let mut cached = self.opml.lock().await;
        let pending = self.opml_writer.queue(file.clone()).await?;
        OpmlWriter::wait(pending).await?;
        *cached = Some(file);
        Ok(())
    }

    /// Read-modify-write the subscription list as one step: `edit` runs on
    /// a copy of the latest list under the edit lock, which is held until
    /// the save is on disk, so concurrent edits apply one after the other.
    /// `edit` returns whether it changed anything (plus
    /// any value for the caller); nothing is saved when it didn't.
    pub async fn update_opml<R>(&self, edit: impl FnOnce(&mut OpmlFile) -> (bool, R)) -> Result<R> {
        let mut cached = self.opml.lock().await;
        let mut draft = Self::cached_opml(&mut cached, &self.opml_path)
            .await?
            .clone();
        let (changed, value) = edit(&mut draft);
        if !changed {
            return Ok(value);
        }
        // The edit reaches the cache only once it is on disk. A failed save
        // used to leave it in memory, and the next successful save wrote it
        // out after all, though the caller had been told it failed.
        let pending = self.opml_writer.queue(draft.clone()).await?;
        OpmlWriter::wait(pending).await?;
        *cached = Some(draft);
        Ok(value)
    }

    async fn cached_opml<'a>(
        cached: &'a mut Option<OpmlFile>,
        path: &Path,
    ) -> Result<&'a mut OpmlFile> {
        if cached.is_none() {
            let file = if path.exists() {
                let xml = tokio::fs::read_to_string(&path).await?;
                crate::database::opml::parse_opml(&xml)?
            } else {
                OpmlFile {
                    folders: Vec::new(),
                    standalone_feeds: Vec::new(),
                }
            };
            *cached = Some(file);
        }
        Ok(cached.as_mut().expect("filled above"))
    }

    // --- ArticlesDatabase API ---

    pub async fn batch_insert_articles(&self, articles: Vec<Article>) -> Result<()> {
        let (tx, rx) = oneshot::channel();
        self.db_tx
            .send(DbOp::Articles(ArticlesDbOp::BatchInsert(articles, tx)))
            .await
            .map_err(|_| ViaductError::Database(DatabaseError::WriterGone))?;
        rx.await
            .unwrap_or_else(|_| Err(ViaductError::Database(DatabaseError::WriterGone)))
    }

    /// The one funnel for user-initiated status writes (timeline
    /// toggles, auto-mark-read, mark-feed/folder-read). Applies the
    /// rows, then — on a remote account — queues every *changed* field
    /// as a `syncStatus` intent row so the next sync sends it to the
    /// server. Without the queue the sync's remote→local reconcile
    /// reads a locally-read article as a remote delta and flips it
    /// right back to unread (the v3.9.0 write-half bug). The
    /// delegate's own remote→local apply path does NOT go through
    /// here (it uses `update_statuses_read` / `_starred`), so applied
    /// server deltas can't loop back as fake intent.
    pub async fn upsert_statuses(&self, statuses: Vec<ArticleStatus>) -> Result<()> {
        // Snapshot the pre-write state so the intent rows reflect what
        // this upsert actually changed (a missing row reads as
        // `(false, false)` — never touched).
        let local = self.is_local_account();
        let previous = if local {
            std::collections::HashMap::new()
        } else {
            let ids: Vec<String> = statuses.iter().map(|s| s.article_id.clone()).collect();
            self.fetch_statuses_by_ids(ids).await.unwrap_or_default()
        };
        let intent = if local {
            Vec::new()
        } else {
            sync_intent_rows(statuses.clone(), &previous)
        };

        // Queue the intent before applying the status. The two live in
        // different databases behind different workers, so a crash can land
        // between them. Applied-but-not-queued let the next sync's reconcile
        // revert the change; queued-but-not-applied sends it to the server,
        // and the reconcile then brings it back locally.
        if !intent.is_empty() {
            tracing::debug!(count = intent.len(), "queueing status changes for sync");
            self.insert_sync_statuses(intent).await?;
        }

        let (tx, rx) = oneshot::channel();
        self.db_tx
            .send(DbOp::Articles(ArticlesDbOp::UpsertStatuses(statuses, tx)))
            .await
            .map_err(|_| ViaductError::Database(DatabaseError::WriterGone))?;
        rx.await
            .unwrap_or_else(|_| Err(ViaductError::Database(DatabaseError::WriterGone)))
    }

    /// Set the read flag on `ids` without touching their stars, and return
    /// the ids whose status actually changed.
    ///
    /// The star comes from the stored status, never from a timeline row:
    /// a row's flags are placeholders until its status fetch lands, and
    /// writing a placeholder `starred: false` back through
    /// `upsert_statuses` (which overwrites both columns) unstarred the
    /// article, making it eligible for pruning.
    pub async fn set_articles_read(&self, ids: Vec<String>, read: bool) -> Result<Vec<String>> {
        self.set_status_flag(ids, StatusFlag::Read, read).await
    }

    /// Star twin of [`Account::set_articles_read`]: changes only the star.
    pub async fn set_articles_starred(
        &self,
        ids: Vec<String>,
        starred: bool,
    ) -> Result<Vec<String>> {
        self.set_status_flag(ids, StatusFlag::Starred, starred)
            .await
    }

    async fn set_status_flag(
        &self,
        ids: Vec<String>,
        flag: StatusFlag,
        value: bool,
    ) -> Result<Vec<String>> {
        if ids.is_empty() {
            return Ok(Vec::new());
        }
        let _guard = self.status_flag_lock.lock().await;
        let current = self.fetch_statuses_by_ids(ids.clone()).await?;
        let statuses = status_flag_rows(ids, &current, flag, value);
        let changed: Vec<String> = statuses.iter().map(|s| s.article_id.clone()).collect();
        if !statuses.is_empty() {
            self.upsert_statuses(statuses).await?;
        }
        Ok(changed)
    }

    /// v2.8.0: route an articles READ op. When the read pool is wired
    /// (production), the op goes to a read-only connection so it runs
    /// concurrently with the writer; otherwise it falls back to the single
    /// writer, preserving the pre-pool behavior for tests / headless use.
    /// Caller awaits the op's own oneshot for the result.
    async fn dispatch_read(&self, op: ArticlesDbOp) -> Result<()> {
        if let Some(read_tx) = &self.read_tx {
            read_tx
                .send(op)
                .map_err(|_| ViaductError::Database(DatabaseError::WriterGone))
        } else {
            self.db_tx
                .send(DbOp::Articles(op))
                .await
                .map_err(|_| ViaductError::Database(DatabaseError::WriterGone))
        }
    }

    /// `limit` caps the result rows (see `TIMELINE_FETCH_LIMIT`);
    /// `0` fetches everything (the mark-read callers need every article).
    pub async fn fetch_articles_by_feed(
        &self,
        feed_id: String,
        sort: crate::database::articles::SortOrder,
        limit: i64,
    ) -> Result<Vec<Article>> {
        let (tx, rx) = oneshot::channel();
        self.dispatch_read(ArticlesDbOp::FetchByFeed(feed_id, sort, limit, tx))
            .await?;
        rx.await
            .unwrap_or_else(|_| Err(ViaductError::Database(DatabaseError::WriterGone)))
    }

    /// Timeline variant of [`Self::fetch_articles_by_feed`] for the
    /// "Show read articles" toggle: `include_read = false` hides articles
    /// whose status row marks them read (missing status rows are unread,
    /// per NNW). The mark-read callers must keep using the unfiltered
    /// method — they need every article regardless of state.
    pub async fn fetch_articles_by_feed_filtered(
        &self,
        feed_id: String,
        sort: crate::database::articles::SortOrder,
        limit: i64,
        include_read: bool,
    ) -> Result<Vec<Article>> {
        let (tx, rx) = oneshot::channel();
        self.dispatch_read(ArticlesDbOp::FetchByFeedFiltered(
            feed_id,
            sort,
            limit,
            include_read,
            tx,
        ))
        .await?;
        rx.await
            .unwrap_or_else(|_| Err(ViaductError::Database(DatabaseError::WriterGone)))
    }

    /// Bulk fetch articles for many feeds at once. One SQL query (with
    /// an `IN (?, ?, …)` clause, chunked at 500 IDs to stay under
    /// SQLite's parameter limit) instead of N round-trips. Used by the
    /// folder-aggregate view (`fetch_folder_articles`); previously that
    /// fanned out N sequential single-feed queries. `limit` caps the
    /// merged result (see `TIMELINE_FETCH_LIMIT`); `0` fetches everything.
    pub async fn fetch_articles_by_feeds(
        &self,
        feed_ids: Vec<String>,
        sort: crate::database::articles::SortOrder,
        limit: i64,
    ) -> Result<Vec<Article>> {
        let (tx, rx) = oneshot::channel();
        self.dispatch_read(ArticlesDbOp::FetchByFeeds(feed_ids, sort, limit, tx))
            .await?;
        rx.await
            .unwrap_or_else(|_| Err(ViaductError::Database(DatabaseError::WriterGone)))
    }

    /// Read-filtered bulk variant; see
    /// [`Self::fetch_articles_by_feed_filtered`].
    pub async fn fetch_articles_by_feeds_filtered(
        &self,
        feed_ids: Vec<String>,
        sort: crate::database::articles::SortOrder,
        limit: i64,
        include_read: bool,
    ) -> Result<Vec<Article>> {
        let (tx, rx) = oneshot::channel();
        self.dispatch_read(ArticlesDbOp::FetchByFeedsFiltered(
            feed_ids,
            sort,
            limit,
            include_read,
            tx,
        ))
        .await?;
        rx.await
            .unwrap_or_else(|_| Err(ViaductError::Database(DatabaseError::WriterGone)))
    }

    pub async fn fetch_unread_articles(
        &self,
        sort: crate::database::articles::SortOrder,
        limit: i64,
    ) -> Result<Vec<Article>> {
        let (tx, rx) = oneshot::channel();
        self.dispatch_read(ArticlesDbOp::FetchUnread(sort, limit, tx))
            .await?;
        rx.await
            .unwrap_or_else(|_| Err(ViaductError::Database(DatabaseError::WriterGone)))
    }

    pub async fn fetch_starred_articles(
        &self,
        sort: crate::database::articles::SortOrder,
        limit: i64,
    ) -> Result<Vec<Article>> {
        let (tx, rx) = oneshot::channel();
        self.dispatch_read(ArticlesDbOp::FetchStarred(sort, limit, tx))
            .await?;
        rx.await
            .unwrap_or_else(|_| Err(ViaductError::Database(DatabaseError::WriterGone)))
    }

    pub async fn fetch_unread_article_ids(&self) -> Result<HashSet<String>> {
        let (tx, rx) = oneshot::channel();
        self.dispatch_read(ArticlesDbOp::FetchUnreadArticleIds(tx))
            .await?;
        rx.await
            .unwrap_or_else(|_| Err(ViaductError::Database(DatabaseError::WriterGone)))
    }

    pub async fn fetch_starred_article_ids(&self) -> Result<HashSet<String>> {
        let (tx, rx) = oneshot::channel();
        self.dispatch_read(ArticlesDbOp::FetchStarredArticleIds(tx))
            .await?;
        rx.await
            .unwrap_or_else(|_| Err(ViaductError::Database(DatabaseError::WriterGone)))
    }

    pub async fn update_statuses_read(&self, ids: Vec<String>, read: bool) -> Result<()> {
        let (tx, rx) = oneshot::channel();
        self.db_tx
            .send(DbOp::Articles(ArticlesDbOp::UpdateStatusesRead(
                ids, read, tx,
            )))
            .await
            .map_err(|_| ViaductError::Database(DatabaseError::WriterGone))?;
        rx.await
            .unwrap_or_else(|_| Err(ViaductError::Database(DatabaseError::WriterGone)))
    }

    pub async fn update_statuses_starred(&self, ids: Vec<String>, starred: bool) -> Result<()> {
        let (tx, rx) = oneshot::channel();
        self.db_tx
            .send(DbOp::Articles(ArticlesDbOp::UpdateStatusesStarred(
                ids, starred, tx,
            )))
            .await
            .map_err(|_| ViaductError::Database(DatabaseError::WriterGone))?;
        rx.await
            .unwrap_or_else(|_| Err(ViaductError::Database(DatabaseError::WriterGone)))
    }

    pub async fn fetch_missing_article_ids(&self) -> Result<Vec<String>> {
        let (tx, rx) = oneshot::channel();
        self.dispatch_read(ArticlesDbOp::FetchMissingArticleIds(tx))
            .await?;
        rx.await
            .unwrap_or_else(|_| Err(ViaductError::Database(DatabaseError::WriterGone)))
    }

    pub async fn fetch_today_articles(
        &self,
        sort: crate::database::articles::SortOrder,
        limit: i64,
    ) -> Result<Vec<Article>> {
        let (tx, rx) = oneshot::channel();
        self.dispatch_read(ArticlesDbOp::FetchToday(sort, limit, tx))
            .await?;
        rx.await
            .unwrap_or_else(|_| Err(ViaductError::Database(DatabaseError::WriterGone)))
    }

    /// v2.7.0 — run a Smart Feed's rules against the article store.
    pub async fn fetch_smart_feed_articles(
        &self,
        rules: crate::smart_feeds::SmartFeedRules,
        sort: crate::database::articles::SortOrder,
    ) -> Result<Vec<Article>> {
        let (tx, rx) = oneshot::channel();
        self.dispatch_read(ArticlesDbOp::FetchSmartFeed(rules, sort, tx))
            .await?;
        rx.await
            .unwrap_or_else(|_| Err(ViaductError::Database(DatabaseError::WriterGone)))
    }

    /// Unread articles matching a user-defined Smart Feed, for its badge.
    pub async fn smart_feed_unread_count(
        &self,
        rules: crate::smart_feeds::SmartFeedRules,
    ) -> Result<i64> {
        let (tx, rx) = oneshot::channel();
        self.dispatch_read(ArticlesDbOp::CountSmartFeedUnread(rules, tx))
            .await?;
        rx.await
            .unwrap_or_else(|_| Err(ViaductError::Database(DatabaseError::WriterGone)))
    }

    /// v2.7.0 — list all user-defined Smart Feeds. Reads
    /// `$XDG_DATA_HOME/viaduct/smart-feeds.json` on the tokio
    /// blocking pool. Missing file → empty list.
    pub async fn list_smart_feeds(&self) -> Result<Vec<crate::smart_feeds::SmartFeed>> {
        let path = crate::paths::smart_feeds_path()?;
        tokio::task::spawn_blocking(move || crate::smart_feeds::load(&path).map(|f| f.feeds))
            .await
            .map_err(|_| ViaductError::Database(DatabaseError::WriterGone))?
    }

    /// v2.7.0 — append a Smart Feed and persist. ID-collision is the
    /// caller's problem (UI uses `uuid v4`). Returns the persisted feed.
    pub async fn add_smart_feed(
        &self,
        feed: crate::smart_feeds::SmartFeed,
    ) -> Result<crate::smart_feeds::SmartFeed> {
        let path = crate::paths::smart_feeds_path()?;
        tokio::task::spawn_blocking(move || -> Result<crate::smart_feeds::SmartFeed> {
            let mut file = crate::smart_feeds::load(&path)?;
            file.feeds.push(feed.clone());
            crate::smart_feeds::save(&path, &file)?;
            Ok(feed)
        })
        .await
        .map_err(|_| ViaductError::Database(DatabaseError::WriterGone))?
    }

    /// v2.7.0 — drop a Smart Feed by id. No-op if id isn't present.
    /// Returns `true` if a feed was actually removed.
    pub async fn delete_smart_feed(&self, id: String) -> Result<bool> {
        let path = crate::paths::smart_feeds_path()?;
        tokio::task::spawn_blocking(move || -> Result<bool> {
            let mut file = crate::smart_feeds::load(&path)?;
            let len_before = file.feeds.len();
            file.feeds.retain(|f| f.id != id);
            let removed = file.feeds.len() != len_before;
            if removed {
                crate::smart_feeds::save(&path, &file)?;
            }
            Ok(removed)
        })
        .await
        .map_err(|_| ViaductError::Database(DatabaseError::WriterGone))?
    }

    pub async fn search_articles(&self, query: String) -> Result<Vec<Article>> {
        let (tx, rx) = oneshot::channel();
        self.dispatch_read(ArticlesDbOp::Search(query, tx)).await?;
        rx.await
            .unwrap_or_else(|_| Err(ViaductError::Database(DatabaseError::WriterGone)))
    }

    pub async fn fetch_statuses_by_ids(
        &self,
        ids: Vec<String>,
    ) -> Result<HashMap<String, (bool, bool)>> {
        let (tx, rx) = oneshot::channel();
        self.dispatch_read(ArticlesDbOp::FetchStatusesByIds(ids, tx))
            .await?;
        rx.await
            .unwrap_or_else(|_| Err(ViaductError::Database(DatabaseError::WriterGone)))
    }

    /// Per-feed unread totals for sidebar badges. Feeds with zero unread
    /// articles are absent from the result map.
    pub async fn unread_counts_by_feed(&self) -> Result<HashMap<String, i64>> {
        let (tx, rx) = oneshot::channel();
        self.dispatch_read(ArticlesDbOp::UnreadCountsByFeed(tx))
            .await?;
        rx.await
            .unwrap_or_else(|_| Err(ViaductError::Database(DatabaseError::WriterGone)))
    }

    /// Counts for the three Smart Feed sidebar rows.
    pub async fn smart_feed_counts(&self) -> Result<SmartFeedCounts> {
        let (tx, rx) = oneshot::channel();
        self.dispatch_read(ArticlesDbOp::SmartFeedCounts(tx))
            .await?;
        rx.await
            .unwrap_or_else(|_| Err(ViaductError::Database(DatabaseError::WriterGone)))
    }

    /// Search that returns a FTS5 `snippet()` fragment alongside each match.
    /// `feed_filter` is `Some(feed_id)` to scope to a single feed, `None` for
    /// the global index.
    pub async fn search_articles_with_snippets(
        &self,
        query: String,
        feed_filter: Option<String>,
    ) -> Result<Vec<(Article, String)>> {
        let (tx, rx) = oneshot::channel();
        self.dispatch_read(ArticlesDbOp::SearchWithSnippets(query, feed_filter, tx))
            .await?;
        rx.await
            .unwrap_or_else(|_| Err(ViaductError::Database(DatabaseError::WriterGone)))
    }

    /// Update a feed with freshly parsed items. Diffs against DB state and returns
    /// new/updated/deleted deltas for UI coalescing (port of NNW `updateAsync`).
    /// `retention_days` controls the orphaned-article sweep when `delete_older`
    /// is true; pass `DEFAULT_RETENTION_DAYS` for NNW's hardcoded 30-day window.
    pub async fn update_feed(
        &self,
        feed_id: String,
        items: Vec<ParsedItem>,
        delete_older: bool,
        retention_days: i64,
    ) -> Result<ArticleChanges> {
        let (reply, rx) = oneshot::channel();
        self.db_tx
            .send(DbOp::Articles(ArticlesDbOp::UpdateFeed {
                feed_id,
                items,
                delete_older,
                retention_days,
                reply,
            }))
            .await
            .map_err(|_| ViaductError::Database(DatabaseError::WriterGone))?;
        rx.await
            .unwrap_or_else(|_| Err(ViaductError::Database(DatabaseError::WriterGone)))
    }

    // --- FeedSettingsDatabase API ---

    pub async fn fetch_feed_settings(&self, feed_id: String) -> Result<Option<FeedSettings>> {
        let (tx, rx) = oneshot::channel();
        self.db_tx
            .send(DbOp::Settings(Box::new(SettingsDbOp::Fetch(feed_id, tx))))
            .await
            .map_err(|_| ViaductError::Database(DatabaseError::WriterGone))?;
        rx.await
            .unwrap_or_else(|_| Err(ViaductError::Database(DatabaseError::WriterGone)))
    }

    /// The newest `last_check_date` across all feeds (Unix seconds), or
    /// `None` when nothing has ever been checked. Backs the status bar's
    /// "Last refreshed" line at startup; the running value after each
    /// cycle is simply the wall clock at completion.
    pub async fn last_check_date(&self) -> Result<Option<i64>> {
        let (tx, rx) = oneshot::channel();
        self.db_tx
            .send(DbOp::Settings(Box::new(SettingsDbOp::LastCheckDate(tx))))
            .await
            .map_err(|_| ViaductError::Database(DatabaseError::WriterGone))?;
        rx.await
            .unwrap_or_else(|_| Err(ViaductError::Database(DatabaseError::WriterGone)))
    }

    /// Bulk `fetch_feed_settings`: one worker round-trip for N ids.
    /// Feeds with no stored row are absent from the map.
    pub async fn fetch_feed_settings_many(
        &self,
        feed_ids: Vec<String>,
    ) -> Result<HashMap<String, FeedSettings>> {
        let (tx, rx) = oneshot::channel();
        self.db_tx
            .send(DbOp::Settings(Box::new(SettingsDbOp::FetchMany(
                feed_ids, tx,
            ))))
            .await
            .map_err(|_| ViaductError::Database(DatabaseError::WriterGone))?;
        rx.await
            .unwrap_or_else(|_| Err(ViaductError::Database(DatabaseError::WriterGone)))
    }

    pub async fn upsert_feed_settings(&self, settings: FeedSettings) -> Result<()> {
        let (tx, rx) = oneshot::channel();
        self.db_tx
            .send(DbOp::Settings(Box::new(SettingsDbOp::Upsert(
                Box::new(settings),
                tx,
            ))))
            .await
            .map_err(|_| ViaductError::Database(DatabaseError::WriterGone))?;
        rx.await
            .unwrap_or_else(|_| Err(ViaductError::Database(DatabaseError::WriterGone)))
    }

    /// Import an OPML file from disk, merging into the current `local.opml`.
    /// Port of NNW `AccountDelegate.importOPML` + `Account.addOPMLItems`:
    ///
    /// 1. Read and parse the user-supplied file.
    /// 2. Normalize (strip nameless wrappers, flatten nested folders, dedup
    ///    by xmlUrl) — `OPMLNormalizer.normalize`.
    /// 3. Merge into the existing `OpmlFile`: union by xmlUrl, fold matching
    ///    folder names, never overwrite existing feeds.
    /// 4. Persist the merged file via the debounced `OpmlWriter`.
    /// 5. Return the list of newly-added feeds so the UI can kick a refresh
    ///    against just those.
    pub async fn import_opml(
        self: &std::sync::Arc<Self>,
        path: impl AsRef<Path>,
    ) -> Result<Vec<Feed>> {
        self.delegate
            .clone()
            .import_opml(self.clone(), path.as_ref())
            .await
    }

    pub async fn import_opml_internal(&self, path: impl AsRef<Path>) -> Result<Vec<Feed>> {
        let xml = tokio::fs::read_to_string(path.as_ref()).await?;
        let parsed = parse_opml(&xml)?;
        let normalized = normalize_opml(parsed);
        self.update_opml(|opml| {
            let (merged, added) = merge_opml(opml, normalized);
            // The gate keys on whether the merged tree differs, not on the
            // new-feed count: a folder-only import (every url already
            // subscribed) moves feeds into their imported folders and must
            // save, or the import is parsed and then silently discarded.
            let changed = merged != *opml;
            *opml = merged;
            (changed, added)
        })
        .await
    }

    /// Export the current `OpmlFile` to a user-chosen path. Port of NNW
    /// `OPMLExporter.OPMLString` + the `ExportOPMLWindowController` write
    /// step. Uses the byte-shape-faithful `serialize_account_opml` writer
    /// rather than the serde-driven `serialize_opml` so the output matches
    /// NetNewsWire's formatting (attribute order, tab indent, version="RSS").
    pub async fn export_opml(&self, path: impl AsRef<Path>, title: &str) -> Result<()> {
        let opml = self.load_opml().await?;
        let body = serialize_account_opml(title, &opml);
        tokio::fs::write(path.as_ref(), body).await?;
        Ok(())
    }

    /// Add a single feed to the OPML hierarchy and persist. If
    /// `folder_name` is `Some`, place under that folder (creating it if
    /// it doesn't exist); else place as a standalone feed. Dedupes by
    /// `feed_url` — adding a feed that already exists at the same URL
    /// returns the existing entry rather than creating a duplicate row.
    /// Returns the `Feed` for immediate refresh by the caller.
    ///
    /// On a remote account the delegate subscribes server-side first
    /// (and tags the folder), so the server-authoritative reconcile
    /// keeps what the user added; the local id becomes the server's
    /// canonical stream id.
    pub async fn add_feed(
        self: &std::sync::Arc<Self>,
        feed_url: String,
        feed_name: Option<String>,
        home_page_url: Option<String>,
        folder_name: Option<String>,
    ) -> Result<Feed> {
        let server_id = self
            .delegate
            .server_add_feed(self.clone(), &feed_url, folder_name.as_deref())
            .await?;
        let feed = Feed {
            id: server_id.unwrap_or_else(|| feed_url.clone()),
            url: feed_url,
            name: feed_name,
            edited_name: None,
            home_page_url,
        };

        self.update_opml(|opml| place_feed(opml, feed, folder_name))
            .await
    }

    /// Remove a feed from the OPML hierarchy by URL. Sweeps both the
    /// standalone list and every folder. Empty folders left behind by
    /// the removal are preserved (NNW behaviour — folders are user-
    /// curated, not auto-pruned). Saves the OPML. Returns true if a
    /// feed was actually removed.
    ///
    /// Article rows for the removed feed are pruned by the next
    /// `cleanup_at_startup` cycle via `delete_articles_not_in_feeds`,
    /// or immediately if the caller fires that op manually.
    pub async fn remove_feed(self: &std::sync::Arc<Self>, feed_url: &str) -> Result<bool> {
        let opml = self.load_opml().await?;
        // Unsubscribe server-side first: the reconcile is
        // server-authoritative for existence, so a local-only removal
        // would be resurrected at the next sync.
        let feed = opml
            .standalone_feeds
            .iter()
            .find(|f| f.url == feed_url)
            .or_else(|| {
                opml.folders
                    .iter()
                    .flat_map(|folder| folder.feeds.iter())
                    .find(|f| f.url == feed_url)
            });
        let Some(feed) = feed else {
            return Ok(false);
        };
        let feed_id = feed.id.clone();
        self.delegate
            .server_delete_feed(self.clone(), &feed_id)
            .await?;

        let feed_url = feed_url.to_string();
        self.update_opml(|opml| {
            let removed = remove_feed_entries(opml, &feed_url);
            (removed, removed)
        })
        .await
    }

    /// v2.1.0: set the user-visible display name for a feed. Stored as
    /// `edited_name` on the OPML entry. The sidebar's display-name
    /// resolver uses the existing fallback chain `edited_name → name →
    /// URL host → raw URL`, so an empty `new_name` reverts to whatever
    /// the parsed feed reported. Saves the OPML; returns true if a feed
    /// was found and updated. A non-empty name is also pushed to the
    /// server on a remote account (NNW renames the subscription
    /// server-side); an empty one only clears the local override.
    pub async fn rename_feed(
        self: &std::sync::Arc<Self>,
        feed_url: &str,
        new_name: String,
    ) -> Result<bool> {
        let opml = self.load_opml().await?;
        let trimmed = new_name.trim().to_string();
        let edited = if trimmed.is_empty() {
            None
        } else {
            Some(trimmed.clone())
        };

        if let Some(id) = opml
            .standalone_feeds
            .iter()
            .chain(opml.folders.iter().flat_map(|f| f.feeds.iter()))
            .find(|f| f.url == feed_url)
            .map(|f| f.id.clone())
            && !trimmed.is_empty()
        {
            self.delegate
                .server_rename_feed(self.clone(), &id, &trimmed)
                .await?;
        }

        let feed_url = feed_url.to_string();
        self.update_opml(|opml| {
            let mut changed = false;
            for feed in opml
                .standalone_feeds
                .iter_mut()
                .chain(opml.folders.iter_mut().flat_map(|f| f.feeds.iter_mut()))
            {
                if feed.url == feed_url {
                    feed.edited_name = edited.clone();
                    changed = true;
                }
            }
            (changed, changed)
        })
        .await
    }

    /// v2.1.0: create an empty folder. No-ops + returns false when a
    /// folder with the same name already exists. Empty `name` (after
    /// trim) is rejected. Saves the OPML. The delegate's server half
    /// runs first (a Miniflux category is created and its id stamps
    /// the folder's `external_id`, so the reconcile matches it
    /// forever); local and Inoreader delegates return `None` and the
    /// folder stays local-only, exactly as before.
    pub async fn create_folder(self: &std::sync::Arc<Self>, name: String) -> Result<bool> {
        let trimmed = name.trim().to_string();
        if trimmed.is_empty() {
            return Ok(false);
        }
        let opml = self.load_opml().await?;
        if opml.folders.iter().any(|f| f.name == trimmed) {
            return Ok(false);
        }
        let external_id = self
            .delegate
            .server_create_folder(self.clone(), &trimmed)
            .await?;
        self.update_opml(|opml| {
            if opml.folders.iter().any(|f| f.name == trimmed) {
                return (false, false);
            }
            opml.folders.push(Folder {
                name: trimmed,
                external_id,
                feeds: Vec::new(),
            });
            (true, true)
        })
        .await
    }

    /// v2.1.0: relocate a feed between standalone-list and folders.
    /// `target_folder = None` moves to the standalone list; `Some(name)`
    /// moves into that folder, creating it if it doesn't exist. Sweeps
    /// every existing location for the feed first so the move is
    /// destination-only (no duplicates). Saves the OPML; returns true
    /// when the feed was found and the move actually changed something.
    pub async fn move_feed_to_folder(
        self: &std::sync::Arc<Self>,
        feed_url: &str,
        target_folder: Option<String>,
    ) -> Result<bool> {
        let opml = self.load_opml().await?;

        // Locate the feed's current home.
        let located = opml
            .standalone_feeds
            .iter()
            .find(|f| f.url == feed_url)
            .map(|f| (f.clone(), None))
            .or_else(|| {
                opml.folders.iter().find_map(|folder| {
                    folder
                        .feeds
                        .iter()
                        .find(|f| f.url == feed_url)
                        .map(|f| (f.clone(), Some(folder.name.clone())))
                })
            });
        let Some((feed, current_folder)) = located else {
            return Ok(false);
        };
        if current_folder == target_folder {
            return Ok(false);
        }

        // Re-tag server-side before mutating the local tree, so the
        // reconcile sees the grouping the user asked for.
        self.delegate
            .server_move_feed(
                self.clone(),
                &feed.id,
                current_folder.as_deref(),
                target_folder.as_deref(),
            )
            .await?;

        // Apply to the latest list: sweep every location for the feed, then
        // insert it at the destination (creating the folder if needed).
        let feed_url = feed_url.to_string();
        self.update_opml(|opml| {
            let feed = opml
                .standalone_feeds
                .iter()
                .chain(opml.folders.iter().flat_map(|f| f.feeds.iter()))
                .find(|f| f.url == feed_url)
                .cloned()
                .unwrap_or(feed);
            remove_feed_entries(opml, &feed_url);
            match target_folder {
                None => opml.standalone_feeds.push(feed),
                Some(target) => {
                    if let Some(folder) = opml.folders.iter_mut().find(|f| f.name == target) {
                        folder.feeds.push(feed);
                    } else {
                        opml.folders.push(Folder {
                            name: target,
                            external_id: None,
                            feeds: vec![feed],
                        });
                    }
                }
            }
            (true, true)
        })
        .await
    }

    pub async fn cleanup_orphaned_settings(&self) -> Result<()> {
        let opml = self.load_opml().await?;
        let valid_urls: Vec<String> = opml_feed_urls(&opml);

        let removed = self.delete_settings_for_feeds_not_in(valid_urls).await?;
        if removed > 0 {
            tracing::info!("Cleaned up {} orphaned feed settings", removed);
        }
        Ok(())
    }

    /// Phase 14 startup cleanup. Mirrors NNW
    /// `ArticlesDatabase.cleanupDatabaseAtStartup` plus the
    /// `FeedSettingsDatabase` vacuum: prune settings + articles for feeds
    /// the user no longer subscribes to, sweep stale orphan statuses, then
    /// VACUUM both databases. All four ops are independent and non-fatal —
    /// each logs its own failure rather than aborting the chain.
    ///
    /// **v2.6.5** extends the chain with disk-cache sweeps (favicons /
    /// images / video-thumbs in `$XDG_CACHE_HOME/viaduct/`) and a
    /// local-only `syncStatus` wipe. The disk-cache sweeps are the only
    /// fix for the long-tail growth of `~/.cache/viaduct/` across many
    /// months of use; favicons use a targeted sweep against the live
    /// `feed_settings` URL set, images and video-thumbs use age-based
    /// pruning since neither has a clean live-set definition.
    pub async fn cleanup_at_startup(&self, retention_days: i64) -> Result<()> {
        let opml = self.load_opml().await?;
        let valid_urls = opml_feed_urls(&opml);
        let valid_ids = opml_feed_ids(&opml);

        let removed_settings = self
            .delete_settings_for_feeds_not_in(valid_urls)
            .await
            .unwrap_or_else(|e| {
                tracing::warn!(?e, "delete_settings_for_feeds_not_in failed");
                0
            });
        if removed_settings > 0 {
            tracing::info!("Cleaned up {} orphaned feed settings", removed_settings);
        }

        let removed_articles = self
            .delete_articles_not_in_feeds(valid_ids)
            .await
            .unwrap_or_else(|e| {
                tracing::warn!(?e, "delete_articles_not_in_feeds failed");
                0
            });
        if removed_articles > 0 {
            tracing::info!(
                "Cleaned up {} articles for unsubscribed feeds",
                removed_articles
            );
        }

        let removed_statuses = self
            .delete_old_statuses(retention_days)
            .await
            .unwrap_or_else(|e| {
                tracing::warn!(?e, "delete_old_statuses failed");
                0
            });
        if removed_statuses > 0 {
            tracing::info!("Cleaned up {} orphan status rows", removed_statuses);
        }

        let removed_authors = self.delete_orphaned_authors().await.unwrap_or_else(|e| {
            tracing::warn!(?e, "delete_orphaned_authors failed");
            0
        });
        if removed_authors > 0 {
            tracing::info!("Cleaned up {} orphan author rows", removed_authors);
        }

        // v2.6.5: disk-cache sweep. Targeted for favicons (we have the
        // live URL set in `feed_settings`); age-based for images +
        // video-thumbs (no clean live-set definition; rely on article
        // retention as a proxy — anything older than the retention
        // window is for a pruned article).
        let removed_caches = self.sweep_disk_caches(retention_days).await;
        if removed_caches > 0 {
            tracing::info!("Cleaned up {} orphan cache files", removed_caches);
        }

        // v2.6.5: when running in local-only mode (no Inoreader
        // credentials), every row in `syncStatus` is leftover ghost
        // from a previous remote session. Wipe wholesale. When
        // Inoreader is active, the rows are live state — leave alone.
        let mut sync_wiped = 0;
        if self.is_local_account() {
            match self.wipe_sync_statuses().await {
                Ok(n) => {
                    if n > 0 {
                        tracing::info!("Cleaned up {} orphan syncStatus rows", n);
                    }
                    sync_wiped = n;
                }
                Err(e) => tracing::warn!(?e, "wipe_sync_statuses failed"),
            }
        }

        // Always truncate the WAL (cheap, bounds it even when nothing was
        // pruned, and reclaims any oversized WAL a pre-v2.6.11 build left).
        if let Err(e) = self.checkpoint_databases().await {
            tracing::warn!(?e, "checkpoint_databases failed");
        }

        // v2.8.0: only run the expensive full VACUUM when this startup
        // actually removed rows from the databases. VACUUM rewrites the whole
        // file, and it runs synchronously during `Account::new` before the
        // window opens, so paying it on every launch made cold start scale
        // with library size for no benefit on a steady-state DB. Disk-cache
        // file removals don't create DB free pages, so they don't count here.
        //
        // v2.8.x (NNW 4c85c907f port): additionally throttle to at most one
        // VACUUM per `VACUUM_INTERVAL_DAYS`, so a user who prunes a few rows
        // every launch doesn't rewrite the whole file each time. Free pages
        // from skipped vacuums are reused by SQLite in the meantime.
        let db_rows_pruned =
            removed_settings + removed_articles + removed_statuses + removed_authors + sync_wiped;
        if db_rows_pruned > 0 {
            let due = match self.last_vacuum_date().await {
                Ok(Some(last)) => Utc::now().timestamp() - last >= VACUUM_INTERVAL_DAYS * 86_400,
                Ok(None) => true, // never vacuumed (or pre-db_info DB)
                Err(e) => {
                    tracing::warn!(?e, "last_vacuum_date failed; vacuuming");
                    true
                }
            };
            if due && let Err(e) = self.vacuum_databases().await {
                tracing::warn!(?e, "vacuum_databases failed");
            }
        }

        Ok(())
    }

    /// v2.6.5: walk the three `~/.cache/viaduct/` subdirs and prune
    /// ghost files. Favicons use the `feed_settings`-derived live set
    /// (exact, no false positives). Images + video-thumbs use mtime
    /// against the article retention window — anything older is for
    /// an article that's been pruned out, so by definition orphan.
    /// Image threshold is `retention_days × 2` to give a buffer for
    /// re-bound articles; video-thumbs reuse `retention_days` directly
    /// (NNW's video-thumbnail TTL is the same).
    ///
    /// Returns the total number of files deleted across all three
    /// dirs. Errors per-file warn and continue; whole-dir errors warn
    /// and contribute zero to the sum.
    async fn sweep_disk_caches(&self, retention_days: i64) -> usize {
        let live_urls = self.collect_favicon_urls().await.unwrap_or_else(|e| {
            tracing::warn!(?e, "collect_favicon_urls failed; skipping favicon sweep");
            Vec::new()
        });
        let favicon_dir = match crate::paths::favicon_cache_dir() {
            Ok(p) => p,
            Err(e) => {
                tracing::warn!(?e, "favicon_cache_dir resolution failed");
                return 0;
            }
        };
        let image_dir = match crate::paths::image_cache_dir() {
            Ok(p) => p,
            Err(e) => {
                tracing::warn!(?e, "image_cache_dir resolution failed");
                return 0;
            }
        };
        let video_thumb_dir = match crate::paths::video_thumb_cache_dir() {
            Ok(p) => p,
            Err(e) => {
                tracing::warn!(?e, "video_thumb_cache_dir resolution failed");
                return 0;
            }
        };

        // I/O happens on a blocking task — std::fs::read_dir +
        // remove_file are sync, and we don't want to stall the worker.
        let retention = retention_days.max(1) as u64;
        tokio::task::spawn_blocking(move || {
            use crate::network::cache_sweep::{live_filenames_for, sweep_by_age, sweep_targeted};
            let live_set = live_filenames_for(&live_urls);
            let removed_favicons = if live_set.is_empty() {
                // Empty live set means no settings exist yet (fresh
                // install) or we failed to collect. Don't sweep
                // wholesale — that would nuke favicons we just fetched
                // for feeds whose settings haven't persisted yet.
                0
            } else {
                sweep_targeted(&favicon_dir, &live_set)
            };
            let removed_images = sweep_by_age(&image_dir, retention.saturating_mul(2));
            let removed_thumbs = sweep_by_age(&video_thumb_dir, retention);
            removed_favicons + removed_images + removed_thumbs
        })
        .await
        .unwrap_or_else(|e| {
            tracing::warn!(?e, "sweep_disk_caches join failed");
            0
        })
    }

    async fn delete_settings_for_feeds_not_in(&self, feed_urls: Vec<String>) -> Result<usize> {
        let (tx, rx) = oneshot::channel();
        self.db_tx
            .send(DbOp::Settings(Box::new(
                SettingsDbOp::DeleteSettingsForFeedsNotIn(feed_urls, tx),
            )))
            .await
            .map_err(|_| ViaductError::Database(DatabaseError::WriterGone))?;
        rx.await
            .unwrap_or_else(|_| Err(ViaductError::Database(DatabaseError::WriterGone)))
    }

    async fn delete_articles_not_in_feeds(&self, feed_ids: Vec<String>) -> Result<usize> {
        let (tx, rx) = oneshot::channel();
        self.db_tx
            .send(DbOp::Articles(ArticlesDbOp::DeleteArticlesNotInFeeds(
                feed_ids, tx,
            )))
            .await
            .map_err(|_| ViaductError::Database(DatabaseError::WriterGone))?;
        rx.await
            .unwrap_or_else(|_| Err(ViaductError::Database(DatabaseError::WriterGone)))
    }

    async fn delete_old_statuses(&self, retention_days: i64) -> Result<usize> {
        let (reply, rx) = oneshot::channel();
        self.db_tx
            .send(DbOp::Articles(ArticlesDbOp::DeleteOldStatuses {
                retention_days,
                reply,
            }))
            .await
            .map_err(|_| ViaductError::Database(DatabaseError::WriterGone))?;
        rx.await
            .unwrap_or_else(|_| Err(ViaductError::Database(DatabaseError::WriterGone)))
    }

    async fn delete_orphaned_authors(&self) -> Result<usize> {
        let (tx, rx) = oneshot::channel();
        self.db_tx
            .send(DbOp::Articles(ArticlesDbOp::DeleteOrphanedAuthors(tx)))
            .await
            .map_err(|_| ViaductError::Database(DatabaseError::WriterGone))?;
        rx.await
            .unwrap_or_else(|_| Err(ViaductError::Database(DatabaseError::WriterGone)))
    }

    /// VACUUM both SQLite files. The two ops fire serially through the same
    /// worker channel, so they don't contend with each other or with any
    /// other write.
    pub async fn vacuum_databases(&self) -> Result<()> {
        let (tx, rx) = oneshot::channel();
        self.db_tx
            .send(DbOp::Articles(ArticlesDbOp::Vacuum(tx)))
            .await
            .map_err(|_| ViaductError::Database(DatabaseError::WriterGone))?;
        rx.await
            .unwrap_or_else(|_| Err(ViaductError::Database(DatabaseError::WriterGone)))?;

        let (tx, rx) = oneshot::channel();
        self.db_tx
            .send(DbOp::Settings(Box::new(SettingsDbOp::Vacuum(tx))))
            .await
            .map_err(|_| ViaductError::Database(DatabaseError::WriterGone))?;
        rx.await
            .unwrap_or_else(|_| Err(ViaductError::Database(DatabaseError::WriterGone)))
    }

    /// Read the articles DB's `last_vacuum_date` (unix seconds), `None` if
    /// never vacuumed. The articles DB is the costly one to VACUUM and both
    /// files are vacuumed together, so its stamp gates the whole pair.
    pub async fn last_vacuum_date(&self) -> Result<Option<i64>> {
        let (tx, rx) = oneshot::channel();
        self.db_tx
            .send(DbOp::Articles(ArticlesDbOp::LastVacuumDate(tx)))
            .await
            .map_err(|_| ViaductError::Database(DatabaseError::WriterGone))?;
        rx.await
            .unwrap_or_else(|_| Err(ViaductError::Database(DatabaseError::WriterGone)))
    }

    /// Drive the account delegate's sync: the Phase 15 Inoreader engine
    /// (reconcile subscription/tag lists, send queued statuses, pull
    /// status deltas, fetch missing-article bodies). No-op for the local
    /// delegate. v3.6.0 wires this into the refresh pipeline — before
    /// that the engine existed but nothing called it.
    pub async fn sync_with_remote(self: &std::sync::Arc<Self>) -> Result<()> {
        self.delegate.clone().refresh_all(self.clone()).await
    }

    /// Read a generic `db_info` value from the articles DB. Account-level
    /// bookkeeping with no per-feed home; currently the Inoreader sync
    /// conditional-GET markers stored under `sync-cget-*` keys.
    pub async fn db_info_get(&self, key: &str) -> Result<Option<String>> {
        let (tx, rx) = oneshot::channel();
        self.db_tx
            .send(DbOp::Articles(ArticlesDbOp::GetDbInfo {
                key: key.to_string(),
                reply: tx,
            }))
            .await
            .map_err(|_| ViaductError::Database(DatabaseError::WriterGone))?;
        rx.await
            .unwrap_or_else(|_| Err(ViaductError::Database(DatabaseError::WriterGone)))
    }

    /// Upsert a generic `db_info` value in the articles DB. An empty
    /// string is the "absent" encoding for the sync conditional-GET
    /// markers.
    pub async fn db_info_set(&self, key: &str, value: &str) -> Result<()> {
        let (tx, rx) = oneshot::channel();
        self.db_tx
            .send(DbOp::Articles(ArticlesDbOp::SetDbInfo {
                key: key.to_string(),
                value: value.to_string(),
                reply: tx,
            }))
            .await
            .map_err(|_| ViaductError::Database(DatabaseError::WriterGone))?;
        rx.await
            .unwrap_or_else(|_| Err(ViaductError::Database(DatabaseError::WriterGone)))
    }

    /// `PRAGMA wal_checkpoint(TRUNCATE)` on both SQLite files. Cheap relative
    /// to `vacuum_databases` (no file rewrite); run every startup so the WAL
    /// stays bounded even when nothing was pruned.
    pub async fn checkpoint_databases(&self) -> Result<()> {
        let (tx, rx) = oneshot::channel();
        self.db_tx
            .send(DbOp::Articles(ArticlesDbOp::Checkpoint(tx)))
            .await
            .map_err(|_| ViaductError::Database(DatabaseError::WriterGone))?;
        rx.await
            .unwrap_or_else(|_| Err(ViaductError::Database(DatabaseError::WriterGone)))?;

        let (tx, rx) = oneshot::channel();
        self.db_tx
            .send(DbOp::Settings(Box::new(SettingsDbOp::Checkpoint(tx))))
            .await
            .map_err(|_| ViaductError::Database(DatabaseError::WriterGone))?;
        rx.await
            .unwrap_or_else(|_| Err(ViaductError::Database(DatabaseError::WriterGone)))
    }

    // --- SyncDatabase API ---

    pub async fn insert_sync_statuses(
        &self,
        statuses: Vec<crate::database::sync::SyncStatus>,
    ) -> Result<()> {
        let (tx, rx) = oneshot::channel();
        self.sync_tx
            .send(SyncDbOp::InsertStatuses(statuses, tx))
            .await
            .map_err(|_| ViaductError::Database(DatabaseError::WriterGone))?;
        rx.await
            .unwrap_or_else(|_| Err(ViaductError::Database(DatabaseError::WriterGone)))
    }

    pub async fn select_sync_statuses_for_processing(
        &self,
        limit: Option<usize>,
    ) -> Result<Vec<crate::database::sync::SyncStatus>> {
        let (tx, rx) = oneshot::channel();
        self.sync_tx
            .send(SyncDbOp::SelectForProcessing(limit, tx))
            .await
            .map_err(|_| ViaductError::Database(DatabaseError::WriterGone))?;
        rx.await
            .unwrap_or_else(|_| Err(ViaductError::Database(DatabaseError::WriterGone)))
    }

    /// Key-scoped delete of landed status rows (NNW `e5171cbb0`): the
    /// caller passes the (articleID, key) pairs whose batch succeeded,
    /// so clearing a read row can never drop the same article's queued
    /// starred row.
    pub async fn delete_sync_statuses_selected_for_processing(
        &self,
        pairs: Vec<(String, String)>,
    ) -> Result<()> {
        let (tx, rx) = oneshot::channel();
        self.sync_tx
            .send(SyncDbOp::DeleteSelectedForProcessing(pairs, tx))
            .await
            .map_err(|_| ViaductError::Database(DatabaseError::WriterGone))?;
        rx.await
            .unwrap_or_else(|_| Err(ViaductError::Database(DatabaseError::WriterGone)))
    }

    pub async fn reset_all_sync_statuses_selected_for_processing(&self) -> Result<()> {
        let (tx, rx) = oneshot::channel();
        self.sync_tx
            .send(SyncDbOp::ResetAllSelectedForProcessing(tx))
            .await
            .map_err(|_| ViaductError::Database(DatabaseError::WriterGone))?;
        rx.await
            .unwrap_or_else(|_| Err(ViaductError::Database(DatabaseError::WriterGone)))
    }

    /// v2.6.5: returns true when the active delegate is the
    /// local-only one (no Inoreader credentials at construction time).
    /// Used by `cleanup_at_startup` to gate the syncStatus wipe.
    pub fn is_local_account(&self) -> bool {
        self.delegate.is_local()
    }

    /// v2.6.5 favicon-sweep helper: returns every non-blank
    /// `favicon_url` + `icon_url` value from `feed_settings` so the
    /// cache sweep can compute the live md5 set.
    pub async fn collect_favicon_urls(&self) -> Result<Vec<String>> {
        let (tx, rx) = oneshot::channel();
        self.db_tx
            .send(DbOp::Settings(Box::new(SettingsDbOp::CollectFaviconUrls(
                tx,
            ))))
            .await
            .map_err(|_| ViaductError::Database(DatabaseError::WriterGone))?;
        rx.await
            .unwrap_or_else(|_| Err(ViaductError::Database(DatabaseError::WriterGone)))
    }

    /// v2.6.5 sync-sweep helper: drop every row from `syncStatus`.
    /// Only safe to call from `cleanup_at_startup` when the active
    /// delegate is the local-only one; otherwise the rows are
    /// in-flight remote-sync state that the Inoreader delegate
    /// expects to consume.
    pub async fn wipe_sync_statuses(&self) -> Result<usize> {
        let (tx, rx) = oneshot::channel();
        self.sync_tx
            .send(SyncDbOp::WipeAll(tx))
            .await
            .map_err(|_| ViaductError::Database(DatabaseError::WriterGone))?;
        rx.await
            .unwrap_or_else(|_| Err(ViaductError::Database(DatabaseError::WriterGone)))
    }

    /// Remote-sync article upsert (NNW `updateAsync(feedIDsAndItems:
    /// defaultRead:)`, the Miniflux ingest path): upserts the rows,
    /// inserts default status rows so server status can reconcile over
    /// them, and reports how many articles per feed were genuinely new.
    pub async fn upsert_synced_articles(
        &self,
        articles: Vec<crate::models::Article>,
        default_read: bool,
    ) -> Result<std::collections::HashMap<String, usize>> {
        let (tx, rx) = oneshot::channel();
        self.db_tx
            .send(DbOp::Articles(ArticlesDbOp::UpsertSyncedArticles {
                articles,
                default_read,
                reply: tx,
            }))
            .await
            .map_err(|_| ViaductError::Database(DatabaseError::WriterGone))?;
        let per_feed_new = rx
            .await
            .unwrap_or_else(|_| Err(ViaductError::Database(DatabaseError::WriterGone)))?;
        if let Ok(mut collected) = self.synced_new_counts.lock() {
            for (feed_id, count) in &per_feed_new {
                *collected.entry(feed_id.clone()).or_insert(0) += count;
            }
        }
        Ok(per_feed_new)
    }

    /// Take the per-feed new-article counts the sync has stored since the
    /// last call. The per-feed refresher counts what it fetches itself; a
    /// sync account's articles arrive through the sync instead, so without
    /// these its refresh cycles never reported anything new and its
    /// new-article notifications never fired.
    pub fn take_synced_new_counts(&self) -> HashMap<String, usize> {
        self.synced_new_counts
            .lock()
            .map(|mut c| std::mem::take(&mut *c))
            .unwrap_or_default()
    }

    /// Server-affirmed article deletion (NNW `Account.deleteStatuses`,
    /// Miniflux 404 backfill): drops the status rows so server-deleted
    /// entries stop being re-requested forever. Empty input is a no-op.
    /// See `ArticlesDbOp::DeleteNonDecimalArticles`: drops unstarred
    /// articles stored under hashed ids in `feed_ids` (and their statuses).
    pub async fn delete_non_decimal_articles(&self, feed_ids: Vec<String>) -> Result<usize> {
        let (tx, rx) = oneshot::channel();
        self.db_tx
            .send(DbOp::Articles(ArticlesDbOp::DeleteNonDecimalArticles(
                feed_ids, tx,
            )))
            .await
            .map_err(|_| ViaductError::Database(DatabaseError::WriterGone))?;
        rx.await
            .unwrap_or_else(|_| Err(ViaductError::Database(DatabaseError::WriterGone)))
    }

    pub async fn delete_statuses(&self, article_ids: Vec<String>) -> Result<usize> {
        let (tx, rx) = oneshot::channel();
        self.db_tx
            .send(DbOp::Articles(ArticlesDbOp::DeleteStatuses(
                article_ids,
                tx,
            )))
            .await
            .map_err(|_| ViaductError::Database(DatabaseError::WriterGone))?;
        rx.await
            .unwrap_or_else(|_| Err(ViaductError::Database(DatabaseError::WriterGone)))
    }

    /// Key-scoped rollback of a failed status batch (NNW
    /// `resetSelectedForProcessing`): clears `selected` only for the
    /// given `(articleID, key)` pairs, so another key's in-flight
    /// selection is untouched.
    pub async fn reset_sync_statuses_selected_for_processing(
        &self,
        pairs: Vec<(String, String)>,
    ) -> Result<()> {
        let (tx, rx) = oneshot::channel();
        self.sync_tx
            .send(SyncDbOp::ResetSelectedForProcessing(pairs, tx))
            .await
            .map_err(|_| ViaductError::Database(DatabaseError::WriterGone))?;
        rx.await
            .unwrap_or_else(|_| Err(ViaductError::Database(DatabaseError::WriterGone)))
    }

    /// Pending (queued, unselected) `articleID`s for one key
    /// (`"read"` / `"starred"`), without mutating `selected`. The
    /// remote-to-local apply path subtracts these so a local change
    /// that hasn't sent yet can't be reverted by the server's stale
    /// echo (NNW `selectPendingReadStatusArticleIDs` /
    /// `selectPendingStarredStatusArticleIDs`).
    pub async fn select_pending_sync_ids_by_key(
        &self,
        key: &str,
    ) -> Result<std::collections::HashSet<String>> {
        let (tx, rx) = oneshot::channel();
        self.sync_tx
            .send(SyncDbOp::SelectPendingIdsByKey(key.to_string(), tx))
            .await
            .map_err(|_| ViaductError::Database(DatabaseError::WriterGone))?;
        rx.await
            .unwrap_or_else(|_| Err(ViaductError::Database(DatabaseError::WriterGone)))
    }

    /// True when the active delegate is the Miniflux one. Its feeds
    /// are fetched server-side, so the per-feed HTTP refresher must
    /// not also fetch them: that would key the same articles under two
    /// identity schemes (the entry-id id the sync uses vs the RSS-guid
    /// id a refresher fetch computes) and split every article in two.
    pub fn is_miniflux_account(&self) -> bool {
        self.delegate.is_miniflux()
    }
}

/// Put `feed` into `folder` (created if missing) or the top level, unless
/// a feed with the same URL is already there. Returns whether the list
/// changed and the feed as placed (the existing entry when there was one).
fn place_feed(opml: &mut OpmlFile, feed: Feed, folder: Option<String>) -> (bool, Feed) {
    match folder {
        Some(folder) => {
            if let Some(existing_folder) = opml.folders.iter_mut().find(|f| f.name == folder) {
                if let Some(existing) = existing_folder.feeds.iter().find(|x| x.url == feed.url) {
                    (false, existing.clone())
                } else {
                    existing_folder.feeds.push(feed.clone());
                    (true, feed)
                }
            } else {
                opml.folders.push(Folder {
                    name: folder,
                    external_id: None,
                    feeds: vec![feed.clone()],
                });
                (true, feed)
            }
        }
        None => {
            if let Some(existing) = opml.standalone_feeds.iter().find(|x| x.url == feed.url) {
                (false, existing.clone())
            } else {
                opml.standalone_feeds.push(feed.clone());
                (true, feed)
            }
        }
    }
}

/// Drop every entry for `feed_url`, top level and folders. Empty folders
/// stay (NNW: folders are user-curated). Returns whether one was removed.
fn remove_feed_entries(opml: &mut OpmlFile, feed_url: &str) -> bool {
    let before =
        opml.standalone_feeds.len() + opml.folders.iter().map(|f| f.feeds.len()).sum::<usize>();
    opml.standalone_feeds.retain(|f| f.url != feed_url);
    for folder in opml.folders.iter_mut() {
        folder.feeds.retain(|f| f.url != feed_url);
    }
    let after =
        opml.standalone_feeds.len() + opml.folders.iter().map(|f| f.feeds.len()).sum::<usize>();
    after != before
}

fn opml_feed_urls(opml: &OpmlFile) -> Vec<String> {
    let mut out = Vec::new();
    for feed in &opml.standalone_feeds {
        out.push(feed.url.clone());
    }
    for folder in &opml.folders {
        for feed in &folder.feeds {
            out.push(feed.url.clone());
        }
    }
    out
}

pub(crate) fn opml_feed_ids(opml: &OpmlFile) -> Vec<String> {
    let mut out = Vec::new();
    for feed in &opml.standalone_feeds {
        out.push(feed.id.clone());
    }
    for folder in &opml.folders {
        for feed in &folder.feeds {
            out.push(feed.id.clone());
        }
    }
    out
}

/// The `syncStatus` intent rows a user-initiated status upsert implies:
/// one row per field whose value differs from the pre-write state (a
/// missing status row reads as un-read, un-starred). Only *changed*
/// fields queue: a mark-read that preserves the star must not send a
/// `starred=false` edit that could clobber a star another client made
/// after our last sync. Used by `Account::upsert_statuses`; pure so the
/// changed-field semantics are pinned by test.
fn sync_intent_rows(
    statuses: Vec<ArticleStatus>,
    previous: &std::collections::HashMap<String, (bool, bool)>,
) -> Vec<crate::database::sync::SyncStatus> {
    let mut out = Vec::new();
    for s in statuses {
        let (prev_read, prev_starred) = previous
            .get(&s.article_id)
            .copied()
            .unwrap_or((false, false));
        if s.read != prev_read {
            out.push(crate::database::sync::SyncStatus {
                article_id: s.article_id.clone(),
                key: "read".to_string(),
                flag: s.read,
                selected: false,
            });
        }
        if s.starred != prev_starred {
            out.push(crate::database::sync::SyncStatus {
                article_id: s.article_id,
                key: "starred".to_string(),
                flag: s.starred,
                selected: false,
            });
        }
    }
    out
}

/// Which status column [`status_flag_rows`] changes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum StatusFlag {
    Read,
    Starred,
}

/// Status rows that set `flag` to `value` on `ids`, carrying the other flag
/// over from `current` (a missing row reads as unread and unstarred). Ids
/// already at `value`, and repeated ids, produce no row. Pure so the
/// keep-the-other-flag rule is pinned by test.
fn status_flag_rows(
    ids: Vec<String>,
    current: &HashMap<String, (bool, bool)>,
    flag: StatusFlag,
    value: bool,
) -> Vec<ArticleStatus> {
    let now = Utc::now();
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for id in ids {
        if !seen.insert(id.clone()) {
            continue;
        }
        let (read, starred) = current.get(&id).copied().unwrap_or((false, false));
        let (new_read, new_starred) = match flag {
            StatusFlag::Read => (value, starred),
            StatusFlag::Starred => (read, value),
        };
        if (new_read, new_starred) == (read, starred) {
            continue;
        }
        out.push(ArticleStatus {
            article_id: id,
            read: new_read,
            starred: new_starred,
            date_arrived: now,
        });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Marking read keeps the stored star and changing a star keeps the
    /// stored read flag; unchanged and repeated ids write nothing.
    #[test]
    fn status_flag_rows_change_only_the_requested_flag() {
        let cur = previous(&[("starred", false, true), ("read", true, false)]);
        let ids = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();

        let rows = status_flag_rows(
            ids(&["starred", "read", "new", "new"]),
            &cur,
            StatusFlag::Read,
            true,
        );
        let got: Vec<_> = rows
            .iter()
            .map(|r| (r.article_id.as_str(), r.read, r.starred))
            .collect();
        assert_eq!(got, vec![("starred", true, true), ("new", true, false)]);

        let rows = status_flag_rows(ids(&["read"]), &cur, StatusFlag::Starred, true);
        assert_eq!(rows.len(), 1);
        assert!(rows[0].read, "starring keeps the stored read flag");
        assert!(rows[0].starred);

        assert!(status_flag_rows(ids(&["starred"]), &cur, StatusFlag::Starred, true).is_empty());
    }

    fn status(id: &str, read: bool, starred: bool) -> ArticleStatus {
        ArticleStatus {
            article_id: id.to_string(),
            read,
            starred,
            date_arrived: chrono::Utc::now(),
        }
    }

    fn previous(pairs: &[(&str, bool, bool)]) -> std::collections::HashMap<String, (bool, bool)> {
        pairs
            .iter()
            .map(|(id, r, s)| (id.to_string(), (*r, *s)))
            .collect()
    }

    /// The write-half of the sync driver: only fields the user actually
    /// changed queue as intent. A mark-read that preserves the star must
    /// NOT queue `starred=false` (it could clobber a star another client
    /// made after our last sync), and a star toggle must queue the star,
    /// not the untouched read state.
    #[test]
    fn sync_intent_rows_queue_only_changed_fields() {
        let prev = previous(&[("a", false, false), ("b", true, false), ("c", true, false)]);

        // a: read (unread→read, no star) — one "read" row only.
        // b: star toggle while already read — one "starred" row only.
        // c: already read+unstarred, re-marked read — NOTHING queues.
        let rows = sync_intent_rows(
            vec![
                status("a", true, false),
                status("b", true, true),
                status("c", true, false),
            ],
            &prev,
        );
        assert_eq!(rows.len(), 2, "only changed fields queue: {rows:?}");
        assert_eq!(rows[0].key, "read");
        assert!(rows[0].flag);
        assert_eq!(rows[1].key, "starred");
        assert!(rows[1].flag);

        // A missing previous row counts as (false, false): marking a
        // never-touched article read queues read=true, starred untouched.
        let rows = sync_intent_rows(vec![status("new", true, false)], &previous(&[]));
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].key, "read");

        // Un-reading (Shift+M) queues read=false so the server follows.
        let rows = sync_intent_rows(vec![status("c", false, false)], &prev);
        assert_eq!(rows.len(), 1);
        assert!(!rows[0].flag);
    }
}
