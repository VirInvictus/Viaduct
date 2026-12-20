//! A read change and a star change made at the same time must both stick.
//!
//! Each call read the stored pair of flags and wrote both back, so of two
//! simultaneous calls on one article the later write restored the other
//! call's old flag.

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
    let base = std::env::temp_dir().join(format!("viaduct-flags-{}-{}", std::process::id(), ts));
    // SAFETY: this binary holds exactly one test, so no other thread is
    // reading the environment at this point.
    unsafe {
        std::env::set_var("XDG_DATA_HOME", base.join("data"));
        std::env::set_var("XDG_CACHE_HOME", base.join("cache"));
    }
    viaduct_core::paths::ensure_dirs().expect("Failed to create XDG dirs");
}

#[tokio::test]
async fn simultaneous_read_and_star_both_stick() {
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
    for i in 0..32 {
        let id = format!("item{i}");
        let (read, star) = tokio::join!(
            account.set_articles_read(vec![id.clone()], true),
            account.set_articles_starred(vec![id.clone()], true)
        );
        read.unwrap();
        star.unwrap();
        let flags = account
            .fetch_statuses_by_ids(vec![id.clone()])
            .await
            .unwrap();
        assert_eq!(flags.get(&id), Some(&(true, true)), "{id} lost a flag");
    }
}
