//! The engine when things go wrong around it: a missing folder, links, a wrong clock, a full disk,
//! folders deleted in the cloud, files that are kept or can't be checked.

mod common;

use clouddrop::actions;
#[cfg(unix)]
use clouddrop::control::{Phase, read_status};
use clouddrop::db::State;
use clouddrop::remote::Capabilities;
use common::{Harness, drive_caps, read};
use std::time::{Duration, SystemTime};

#[cfg(unix)]
fn phase(h: &Harness) -> Option<Phase> {
    read_status(&h.data).map(|s| s.phase)
}

#[cfg(unix)]
fn states(h: &Harness) -> Vec<(String, State)> {
    h.db.subtree("").unwrap().into_iter().map(|e| (e.path, e.state)).collect()
}

// ---------- the folder itself ----------

// Windows can't rename a folder that is being watched (and there the engine starts anew).
#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn a_missing_folder_is_waited_for_not_read_as_emptied() {
    let mut h = Harness::new().await;
    h.write("Photos/a.jpg", "photo");
    h.write("b.txt", "text");
    h.start();
    h.settle().await;
    let before = states(&h);

    // The drive goes away while it runs, …
    let away = h.tmp.path().join("unplugged");
    std::fs::rename(&h.root, &away).unwrap();
    h.db.retry("").unwrap();
    std::fs::write(away.join("late.txt"), "written elsewhere").unwrap();
    h.wait_for("the missing folder noticed", Duration::from_secs(60), |h| phase(h) == Some(Phase::FolderMissing)).await;
    assert_eq!(states(&h), before, "nothing counts as deleted");
    h.stop().await;

    // … is still away when it starts again, …
    h.start();
    h.wait("still missing", |h| phase(h) == Some(Phase::FolderMissing)).await;
    assert!(!h.root.exists(), "no empty folder in its place");
    assert_eq!(states(&h), before);

    // … and comes back.
    std::fs::rename(&away, &h.root).unwrap();
    h.wait("the new file", |h| h.state("late.txt") == Some(State::Synced)).await;
    h.write("Photos/new.jpg", "watched again");
    h.settle().await;
    assert_eq!(h.cloud("Photos/new.jpg").unwrap().content, b"watched again");
    assert_eq!(h.stats().0, 4, "nothing uploaded twice");
    h.stop().await;
}

#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn a_folder_that_cannot_be_read_is_not_read_as_deleted() {
    use std::os::unix::fs::PermissionsExt;
    let mut h = Harness::new().await;
    h.write("Locked/a.txt", "a");
    h.start();
    h.settle().await;
    h.stop().await;
    let mode = |m| std::fs::set_permissions(h.path("Locked"), std::fs::Permissions::from_mode(m)).unwrap();
    mode(0o000);
    if std::fs::read_dir(h.path("Locked")).is_ok() {
        mode(0o755);
        return; // root can read everything
    }
    h.write("b.txt", "b");
    h.start();
    h.wait("b uploaded", |h| h.state("b.txt") == Some(State::Synced)).await;
    let state = h.state("Locked/a.txt");
    std::fs::set_permissions(h.path("Locked"), std::fs::Permissions::from_mode(0o755)).unwrap();
    h.stop().await;
    assert_eq!(state, Some(State::Synced));
}

// ---------- symbolic links ----------

#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn nothing_behind_a_link_is_uploaded() {
    let mut h = Harness::new().await;
    let outside = h.tmp.path().join("Private");
    std::fs::create_dir_all(outside.join("deep")).unwrap();
    std::fs::write(outside.join("old.txt"), "old").unwrap();
    std::os::unix::fs::symlink(&outside, h.path("link")).unwrap();
    h.write("mine.txt", "mine");
    h.start();
    h.settle().await;
    // Changes behind the link while it runs.
    std::fs::write(outside.join("secret.txt"), "not in the folder").unwrap();
    std::fs::write(outside.join("deep/secret.txt"), "not in the folder").unwrap();
    std::os::unix::fs::symlink(&outside, h.path("second")).unwrap();
    tokio::time::sleep(Duration::from_secs(3)).await;
    h.settle().await;
    h.stop().await;
    assert_eq!(h.cloud_tree(), [("mine.txt".to_string(), "mine".to_string())]);
}

#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn a_folder_replaced_by_a_link_is_cloud_only() {
    let mut h = Harness::new().await;
    h.write("Photos/a.jpg", "photo");
    h.start();
    h.settle().await;
    let outside = h.tmp.path().join("BigDisk");
    std::fs::rename(h.path("Photos"), &outside).unwrap();
    std::os::unix::fs::symlink(&outside, h.path("Photos")).unwrap();
    h.wait("cloud-only", |h| h.state("Photos/a.jpg") == Some(State::CloudOnly)).await;
    h.stop().await;
    assert_eq!(read(&outside.join("a.jpg")), "photo");
    assert_eq!(h.cloud("Photos/a.jpg").unwrap().content, b"photo");
}

#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn the_folder_itself_may_be_a_link() {
    let mut h = Harness::new().await;
    let real = h.tmp.path().join("real");
    std::fs::rename(&h.root, &real).unwrap();
    std::os::unix::fs::symlink(&real, &h.root).unwrap();
    h.start();
    h.settle().await;
    h.write("top.txt", "top");
    h.write("sub/deep.txt", "deep");
    h.settle().await;
    h.write("sub/later.txt", "later");
    h.settle().await;
    h.stop().await;
    assert_eq!(h.cloud("top.txt").unwrap().content, b"top");
    assert_eq!(h.cloud("sub/later.txt").unwrap().content, b"later");
}

// ---------- clocks ----------

#[tokio::test(flavor = "multi_thread")]
async fn a_file_dated_in_the_future_is_uploaded() {
    let mut h = Harness::new().await;
    h.write("camera.jpg", "taken in 2040");
    let when = SystemTime::now() + Duration::from_secs(14 * 365 * 86400);
    std::fs::File::options().write(true).open(h.path("camera.jpg")).unwrap().set_modified(when).unwrap();
    h.start();
    h.wait("uploaded", |h| h.state("camera.jpg") == Some(State::Synced)).await;
    h.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_retry_planned_with_a_wrong_clock_does_not_wait_for_years() {
    let mut h = Harness::new().await;
    h.write("a.txt", "a");
    let mut e = clouddrop::db::Entry::new(
        "a.txt",
        clouddrop::db::Kind::File,
        Some(clouddrop::util::LocalMeta::read(&h.path("a.txt")).unwrap()),
    );
    e.retry_at = Some(clouddrop::util::now_ms() + 10 * 365 * 86_400_000);
    h.db.put(&e).unwrap();
    h.start();
    h.wait("uploaded", |h| h.state("a.txt") == Some(State::Synced)).await;
    h.stop().await;
}

// ---------- the database can't be written (a full disk) ----------

#[tokio::test(flavor = "multi_thread")]
async fn nothing_is_sent_while_results_cannot_be_recorded() {
    let mut h = Harness::new().await;
    h.write("a.txt", "one");
    h.start();
    h.settle().await;
    let sent = h.stats().0;
    let raw = rusqlite::Connection::open(h.data.join("state.db")).unwrap();
    raw.busy_timeout(Duration::from_secs(10)).unwrap();
    raw.execute_batch("CREATE TRIGGER full BEFORE INSERT ON entries WHEN NEW.state <> 'pending' BEGIN SELECT RAISE(FAIL, 'disk full'); END").unwrap();
    h.write("a.txt", "two, longer");
    tokio::time::sleep(Duration::from_secs(6)).await;
    let now = h.stats().0;
    raw.execute_batch("DROP TRIGGER full").unwrap();
    assert!(now <= sent + 1, "{} uploads of one edit", now - sent);
    h.wait_for("uploaded in the end", Duration::from_secs(90), |h| {
        h.cloud("a.txt").is_some_and(|i| i.content == b"two, longer")
    })
    .await;
    h.stop().await;
}

// ---------- folders deleted in the cloud ----------

#[tokio::test(flavor = "multi_thread")]
async fn new_files_reach_a_folder_deleted_in_the_cloud() {
    let mut h = Harness::new().await;
    h.write("Work/2026/a.txt", "a");
    h.start();
    h.settle().await;
    {
        let ids = [h.cloud("Work").unwrap().id, h.cloud("Work/2026").unwrap().id, h.cloud("Work/2026/a.txt").unwrap().id];
        let mut m = h.mock.lock().unwrap();
        m.items.retain(|id, _| !ids.contains(id));
        m.check_parents = true;
    }
    h.write("Work/2026/b.txt", "b");
    h.wait_for("b uploaded", Duration::from_secs(60), |h| h.state("Work/2026/b.txt") == Some(State::Synced)).await;
    h.stop().await;
    assert_eq!(h.cloud("Work/2026/b.txt").unwrap().content, b"b");
}

#[tokio::test(flavor = "multi_thread")]
async fn new_files_are_not_uploaded_into_the_trash() {
    let mut h = Harness::new().await;
    h.write("Work/2026/a.txt", "a");
    h.start();
    h.settle().await;
    let id = h.cloud("Work").unwrap().id;
    h.mock.lock().unwrap().items.get_mut(&id).unwrap().trashed = true;
    h.write("Work/2026/b.txt", "b");
    h.wait_for("b uploaded", Duration::from_secs(60), |h| {
        h.state("Work/2026/b.txt") == Some(State::Synced) && h.cloud("Work/2026/b.txt").is_some()
    })
    .await;
    h.stop().await;
    assert!(h.mock.lock().unwrap().items[&id].trashed, "what was trashed stays trashed");
}

// ---------- names used again ----------

#[tokio::test(flavor = "multi_thread")]
async fn a_reused_name_never_takes_over_the_renamed_item() {
    for folder in [true, false] {
        let mut h = Harness::new().await;
        let (old, new) = if folder { ("X/a.txt", "Y/a.txt") } else { ("a.txt", "b.txt") };
        h.write(old, "same");
        h.start();
        h.settle().await;
        // Renamed, and the same content put under the old name before the cloud has the rename.
        if folder {
            std::fs::rename(h.path("X"), h.path("Y")).unwrap();
        } else {
            std::fs::rename(h.path(old), h.path(new)).unwrap();
        }
        h.write(old, "same");
        h.settle().await;
        h.stop().await;
        let id = |p: &str| h.entry(p).unwrap().drive_id.unwrap();
        assert_ne!(id(old), id(new), "two files, one cloud copy: an edit of one would change the other");
        if folder {
            assert_ne!(id("X"), id("Y"));
        }
        assert_eq!(h.cloud(old).unwrap().content, b"same");
        assert_eq!(h.cloud(new).unwrap().content, b"same");
    }
}

// ---------- kept versions ----------

#[tokio::test(flavor = "multi_thread")]
async fn a_cloud_edit_of_the_same_size_is_kept_where_there_are_no_hashes() {
    let mut h = Harness::with_caps(Capabilities { hash: None, ..drive_caps() }, |_| {}).await;
    h.mock.lock().unwrap().no_hashes = true;
    h.write("a.txt", "11111");
    h.start();
    h.settle().await;
    let id = h.cloud("a.txt").unwrap_or_else(|| panic!("{:?} {:?}", h.db.subtree("").unwrap(), h.cloud_tree())).id;
    {
        let mut m = h.mock.lock().unwrap();
        let item = m.items.get_mut(&id).unwrap();
        item.content = b"22222".to_vec();
        let rev = item.revisions.last().unwrap().clone();
        item.revisions.push(common::Rev { id: "THEIRS".into(), ..rev });
    }
    h.write("a.txt", "33333, longer");
    h.settle().await;
    h.stop().await;
    let item = h.cloud("a.txt").unwrap();
    assert_eq!(item.content, b"33333, longer");
    assert!(item.revisions.iter().any(|r| r.id == "THEIRS" && r.keep_forever), "their edit is kept");
}

// ---------- automatic space saving ----------

#[tokio::test(flavor = "multi_thread")]
async fn kept_files_do_not_stop_others_from_being_freed() {
    let mut h = Harness::with(|c| c.keep_local = vec!["Keep".into()]).await;
    for i in 0..300 {
        h.write(&format!("Keep/{i}.txt"), &format!("{i}"));
    }
    h.start();
    h.settle().await;
    h.write("zz.txt", "free me");
    h.settle().await;
    h.stop().await;
    h.cfg.auto_free_days = Some(0);
    h.start();
    h.wait("zz.txt freed", |h| h.state("zz.txt") == Some(State::CloudOnly)).await;
    assert!(h.path("Keep/0.txt").exists());
    h.stop().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn content_changed_under_the_same_size_and_time_is_uploaded_not_freed() {
    let mut h = Harness::new().await;
    h.write("a.txt", "11111");
    h.start();
    h.settle().await;
    h.stop().await;
    let when = std::fs::metadata(h.path("a.txt")).unwrap().modified().unwrap();
    h.write("a.txt", "22222");
    std::fs::File::options().write(true).open(h.path("a.txt")).unwrap().set_modified(when).unwrap();
    h.cfg.auto_free_days = Some(0);
    h.start();
    h.wait("the new content", |h| h.cloud("a.txt").is_some_and(|i| i.content == b"22222")).await;
    h.stop().await;
}

// ---------- CloudDrop's own files ----------

#[tokio::test(flavor = "multi_thread")]
async fn the_sign_in_is_never_uploaded() {
    let mut h = Harness::new().await;
    // An installation set up long ago with a folder that holds the data directory.
    h.cfg.sync_dir = h.tmp.path().to_path_buf();
    h.root = h.tmp.path().to_path_buf();
    h.write("a.txt", "a");
    h.start();
    h.wait("a uploaded", |h| h.state("a.txt") == Some(State::Synced)).await;
    tokio::time::sleep(Duration::from_secs(3)).await;
    h.stop().await;
    let names: Vec<String> = h.cloud_tree().into_iter().map(|t| t.0).collect();
    assert!(!names.iter().any(|n| n.starts_with("data")), "{names:?}");
}

// ---------- the browser sign-in ----------

#[tokio::test(flavor = "multi_thread")]
async fn a_silent_connection_does_not_hold_up_the_sign_in() {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let h = Harness::new().await;
    let (tx, rx) = tokio::sync::oneshot::channel();
    let (cfg, file) = (h.cfg.clone(), h.data.join("token.json"));
    let login = tokio::spawn(async move {
        clouddrop::auth::login(&cfg, &file, |url| {
            let _ = tx.send(url.to_string());
        })
        .await
    });
    let url = url::Url::parse(&rx.await.unwrap()).unwrap();
    let q: std::collections::HashMap<_, _> = url.query_pairs().into_owned().collect();
    let addr = q["redirect_uri"].trim_start_matches("http://").to_string();
    // Browsers open a spare connection first and send nothing on it.
    let _spare = tokio::net::TcpStream::connect(&addr).await.unwrap();
    tokio::time::sleep(Duration::from_millis(200)).await;
    let mut real = tokio::net::TcpStream::connect(&addr).await.unwrap();
    real.write_all(format!("GET /?state={}&code=x HTTP/1.1\r\nHost: x\r\n\r\n", q["state"]).as_bytes()).await.unwrap();
    let mut page = String::new();
    tokio::time::timeout(Duration::from_secs(10), real.read_to_string(&mut page)).await.expect("an answer").unwrap();
    assert!(page.contains("signed in"), "{page}");
    login.abort();
}

// ---------- restore ----------

#[tokio::test(flavor = "multi_thread")]
async fn restore_says_which_files_it_skipped() {
    let mut h = Harness::new().await;
    h.write("a.txt", "old");
    h.start();
    h.settle().await;
    h.stop().await;
    h.free(&["a.txt"]).await.unwrap();
    h.write("a.txt", "new");
    let r = actions::restore(&h.ctx(), &h.remote(), &["a.txt".into()]).await.unwrap();
    assert_eq!(r.blocked, ["a.txt"]);
    assert_eq!(read(&h.path("a.txt")), "new");
}
