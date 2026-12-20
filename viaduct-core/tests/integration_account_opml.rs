//! Each account kind keeps its own subscription file.
//!
//! Local, Inoreader and Miniflux all used `local.opml`, and a sync
//! account's reconcile replaces the list with the server's, so signing in
//! to a sync account silently dropped feeds that existed only locally.

use std::sync::Arc;
use tokio::sync::mpsc;
use viaduct_core::database::accounts::Account;
use viaduct_core::database::delegate::{
    AccountDelegate, LocalAccountDelegate, MinifluxAccountDelegate,
};
use viaduct_core::database::worker::{spawn_db_worker, spawn_sync_worker};
use viaduct_core::paths::{AccountKind, account_opml_path, opml_path};

fn redirect_xdg_to_tempdir() {
    let ts = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let base = std::env::temp_dir().join(format!("viaduct-acct-{}-{}", std::process::id(), ts));
    // SAFETY: this binary holds exactly one test, so no other thread is
    // reading the environment at this point.
    unsafe {
        std::env::set_var("XDG_DATA_HOME", base.join("data"));
        std::env::set_var("XDG_CACHE_HOME", base.join("cache"));
    }
    viaduct_core::paths::ensure_dirs().expect("Failed to create XDG dirs");
}

async fn account(delegate: Arc<dyn AccountDelegate>) -> Arc<Account> {
    let (db_tx, db_rx) = mpsc::channel(256);
    spawn_db_worker(db_rx).expect("db worker");
    let (sync_tx, sync_rx) = mpsc::channel(256);
    spawn_sync_worker(sync_rx).expect("sync worker");
    Arc::new(
        Account::new_with_delegate(db_tx, None, sync_tx, delegate)
            .await
            .expect("account"),
    )
}

#[tokio::test]
async fn sync_accounts_leave_local_subscriptions_alone() {
    redirect_xdg_to_tempdir();
    assert_eq!(
        account_opml_path(AccountKind::Local).unwrap(),
        opml_path().unwrap()
    );

    let local = account(Arc::new(LocalAccountDelegate)).await;
    local
        .add_feed("https://local.example/feed".into(), None, None, None)
        .await
        .unwrap();
    let local_xml = std::fs::read_to_string(opml_path().unwrap()).unwrap();

    // A Miniflux account that never synced starts with an empty list of
    // its own and doesn't touch local.opml.
    let miniflux = account(Arc::new(MinifluxAccountDelegate::new())).await;
    assert!(
        miniflux
            .load_opml()
            .await
            .unwrap()
            .standalone_feeds
            .is_empty()
    );
    assert_eq!(
        std::fs::read_to_string(opml_path().unwrap()).unwrap(),
        local_xml
    );
    assert!(!account_opml_path(AccountKind::Miniflux).unwrap().exists());

    // An Inoreader account that already synced against the shared file
    // (before per-account files) starts from a copy of it.
    local
        .db_info_set("sync-cget-subscriptions-etag", "\"abc\"")
        .await
        .unwrap();
    let inoreader = account(Arc::new(
        viaduct_core::database::delegate::InoreaderAccountDelegate::new(),
    ))
    .await;
    let feeds = inoreader.load_opml().await.unwrap().standalone_feeds;
    assert_eq!(feeds.len(), 1);
    assert_eq!(feeds[0].url, "https://local.example/feed");
    assert!(account_opml_path(AccountKind::Inoreader).unwrap().exists());
}
