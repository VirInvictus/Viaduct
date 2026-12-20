//! Moving a Miniflux account to another server starts it over: the old
//! server's fetch stamp, reconcile flag, version and queued status
//! changes (whose entry ids mean other entries on the new server) go.

use std::sync::Arc;
use tokio::sync::mpsc;
use viaduct_core::database::accounts::Account;
use viaduct_core::database::delegate::{
    AccountDelegate, MinifluxAccountDelegate, forget_miniflux_server_state,
};
use viaduct_core::database::worker::{spawn_db_worker, spawn_sync_worker};

fn redirect_xdg_to_tempdir() {
    let ts = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let base =
        std::env::temp_dir().join(format!("viaduct-mfx-server-{}-{}", std::process::id(), ts));
    // SAFETY: this binary holds exactly one test, so no other thread is
    // reading the environment at this point.
    unsafe {
        std::env::set_var("XDG_DATA_HOME", base.join("data"));
        std::env::set_var("XDG_CACHE_HOME", base.join("cache"));
    }
    viaduct_core::paths::ensure_dirs().expect("Failed to create XDG dirs");
}

#[tokio::test]
async fn a_new_server_starts_from_a_first_sync() {
    redirect_xdg_to_tempdir();
    let (db_tx, db_rx) = mpsc::channel(256);
    spawn_db_worker(db_rx).expect("db worker");
    let (sync_tx, sync_rx) = mpsc::channel(256);
    spawn_sync_worker(sync_rx).expect("sync worker");
    let account = Arc::new(
        Account::new_with_delegate(
            db_tx,
            None,
            sync_tx,
            Arc::new(MinifluxAccountDelegate::new()) as Arc<dyn AccountDelegate>,
        )
        .await
        .expect("account"),
    );
    for (key, value) in [
        ("miniflux-last-article-fetch", "1700000000"),
        ("miniflux-full-status-reconciled", "1"),
        ("miniflux-detected-version", "2.2.0"),
    ] {
        account.db_info_set(key, value).await.unwrap();
    }
    account
        .set_articles_starred(vec!["42".into()], true)
        .await
        .unwrap();
    assert!(
        account
            .select_pending_sync_ids_by_key("starred")
            .await
            .unwrap()
            .contains("42")
    );

    forget_miniflux_server_state(&account).await.unwrap();

    for key in [
        "miniflux-last-article-fetch",
        "miniflux-full-status-reconciled",
        "miniflux-detected-version",
    ] {
        let value = account.db_info_get(key).await.unwrap().unwrap_or_default();
        assert!(value.is_empty(), "{key} kept {value}");
    }
    assert!(
        account
            .select_pending_sync_ids_by_key("starred")
            .await
            .unwrap()
            .is_empty()
    );
}
