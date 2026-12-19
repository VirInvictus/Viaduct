//! A subscription change whose save fails must not reach the file later.
//!
//! The in-memory list took the edit before the save finished, so after a
//! failed save the next successful one wrote the failed edit out too.

use std::sync::Arc;
use tokio::sync::mpsc;
use viaduct_core::database::accounts::Account;
use viaduct_core::database::delegate::{AccountDelegate, LocalAccountDelegate};
use viaduct_core::database::worker::{spawn_db_worker, spawn_sync_worker};

fn redirect_xdg_to_tempdir() {
    let ts = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let base =
        std::env::temp_dir().join(format!("viaduct-opml-fail-{}-{}", std::process::id(), ts));
    // SAFETY: this binary holds exactly one test, so no other thread is
    // reading the environment at this point.
    unsafe {
        std::env::set_var("XDG_DATA_HOME", base.join("data"));
        std::env::set_var("XDG_CACHE_HOME", base.join("cache"));
    }
    viaduct_core::paths::ensure_dirs().expect("Failed to create XDG dirs");
}

#[tokio::test]
async fn failed_add_is_not_saved_by_the_next_edit() {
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
            Arc::new(LocalAccountDelegate) as Arc<dyn AccountDelegate>,
        )
        .await
        .expect("account"),
    );
    // A directory where the writer's temp file goes makes the save fail.
    let file = viaduct_core::paths::opml_path().unwrap();
    let temp = file.with_extension("opml.tmp");
    std::fs::create_dir(&temp).unwrap();
    let failed = "https://failed.example/rss";
    assert!(
        account
            .add_feed(failed.into(), None, None, None)
            .await
            .is_err()
    );
    let cached = account.load_opml().await.unwrap();
    assert!(!cached.standalone_feeds.iter().any(|f| f.url == failed));

    std::fs::remove_dir(&temp).unwrap();
    account
        .add_feed("https://other.example/rss".into(), None, None, None)
        .await
        .unwrap();
    let on_disk = std::fs::read_to_string(&file).unwrap();
    assert!(on_disk.contains("https://other.example/rss"));
    assert!(!on_disk.contains(failed));
}
