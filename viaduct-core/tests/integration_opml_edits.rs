//! Quick consecutive subscription edits must all reach `local.opml`.
//!
//! Each edit used to read the file from disk, change it and queue a save
//! that the writer debounces for 500 ms, so a second edit inside that
//! window read the stale file and its save overwrote the first edit. Both
//! calls reported success.

use std::sync::Arc;
use tokio::sync::mpsc;
use viaduct_core::database::accounts::Account;
use viaduct_core::database::delegate::{AccountDelegate, LocalAccountDelegate};
use viaduct_core::database::opml::parse_opml;
use viaduct_core::database::worker::{spawn_db_worker, spawn_sync_worker};

fn redirect_xdg_to_tempdir() {
    let ts = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let base = std::env::temp_dir().join(format!("viaduct-opml-{}-{}", std::process::id(), ts));
    // SAFETY: this binary holds exactly one test, so no other thread is
    // reading the environment at this point.
    unsafe {
        std::env::set_var("XDG_DATA_HOME", base.join("data"));
        std::env::set_var("XDG_CACHE_HOME", base.join("cache"));
    }
    viaduct_core::paths::ensure_dirs().expect("Failed to create XDG dirs");
}

fn urls_on_disk() -> Vec<String> {
    let xml = std::fs::read_to_string(viaduct_core::paths::opml_path().unwrap()).unwrap();
    let opml = parse_opml(&xml).unwrap();
    let mut urls: Vec<String> = opml
        .standalone_feeds
        .iter()
        .chain(opml.folders.iter().flat_map(|f| f.feeds.iter()))
        .map(|f| f.url.clone())
        .collect();
    urls.sort();
    urls
}

#[tokio::test]
async fn quick_consecutive_feed_edits_are_all_saved() {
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

    // Two adds at once (the welcome dialog's suggested feeds) and a third
    // right after, into a folder.
    let a = "https://a.example/feed".to_string();
    let b = "https://b.example/feed".to_string();
    let c = "https://c.example/feed".to_string();
    let (ra, rb) = tokio::join!(
        account.add_feed(a.clone(), None, None, None),
        account.add_feed(b.clone(), None, None, None),
    );
    ra.unwrap();
    rb.unwrap();
    account
        .add_feed(c.clone(), None, None, Some("Folder".into()))
        .await
        .unwrap();
    assert_eq!(urls_on_disk(), vec![a.clone(), b.clone(), c.clone()]);

    // Two deletes at once.
    let (da, dc) = tokio::join!(account.remove_feed(&a), account.remove_feed(&c));
    assert!(da.unwrap() && dc.unwrap());
    assert_eq!(urls_on_disk(), vec![b.clone()]);
    assert_eq!(
        account.load_opml().await.unwrap().standalone_feeds.len(),
        1,
        "the in-memory list agrees with the file"
    );
}
