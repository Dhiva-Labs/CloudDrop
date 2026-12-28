//! What CloudDrop promises about local files and settings, and the commands the apps run.

mod common;
#[path = "../gui/src/fsops.rs"]
#[allow(dead_code)]
mod fsops;

use clouddrop::actions;
#[cfg(unix)]
use clouddrop::config::Config;
use clouddrop::db::{Db, State};
use common::{Harness, read};
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::Duration;

async fn freed(name: &str, content: &str) -> Harness {
    let mut h = Harness::new().await;
    h.write(name, content);
    h.start();
    h.settle().await;
    h.free(&[name]).await.unwrap();
    h.wait("cloud-only", |h| h.state(name) == Some(State::CloudOnly)).await;
    h
}

async fn new_file_while_restoring(daemon: bool) {
    let mut h = freed("report.txt", "old text from the cloud").await;
    if !daemon {
        h.stop().await;
    }
    h.mock.lock().unwrap().media_delay_ms = 1500;
    let (ctx, remote) = (h.ctx(), h.remote());
    let job = tokio::spawn(async move { actions::restore(&ctx, &remote, &["report.txt".into()]).await });
    tokio::time::sleep(Duration::from_millis(500)).await;
    h.write("report.txt", "MY NEW WORK");
    let report = job.await.unwrap();
    println!("restore said: {report:?}");
    if daemon {
        tokio::time::sleep(Duration::from_secs(4)).await;
        h.settle().await;
        h.stop().await;
    }
    println!("local now: {:?}; cloud: {:?}", read(&h.path("report.txt")), h.cloud_tree());
    assert_eq!(read(&h.path("report.txt")), "MY NEW WORK", "a file saved during the download was overwritten");
}

#[tokio::test(flavor = "multi_thread")]
async fn restore_keeps_a_file_saved_during_the_download() {
    new_file_while_restoring(false).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn restore_keeps_a_file_saved_during_the_download_with_the_daemon() {
    new_file_while_restoring(true).await;
}

/// ~/CloudDrop/Photos moved to another place, a link left behind.
#[cfg(unix)]
async fn moved_and_linked(tweak: impl FnOnce(&mut Config)) -> (Harness, std::path::PathBuf) {
    let mut h = Harness::with(tweak).await;
    h.write("Photos/a.jpg", "photo");
    h.start();
    h.settle().await;
    h.stop().await;
    let outside = h.tmp.path().join("BigDisk");
    std::fs::rename(h.path("Photos"), &outside).unwrap();
    std::os::unix::fs::symlink(&outside, h.path("Photos")).unwrap();
    (h, outside.join("a.jpg"))
}

#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn free_never_deletes_outside_the_folder_through_a_link() {
    let (h, outside) = moved_and_linked(|_| {}).await;
    let r = h.free(&["Photos"]).await;
    println!("{r:?}");
    assert!(outside.exists(), "free deleted a file outside the sync folder, through a symlink");
}

#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn auto_free_never_deletes_outside_the_folder_through_a_link() {
    let (mut h, outside) = moved_and_linked(|_| {}).await;
    h.cfg.auto_free_days = Some(0);
    h.start();
    tokio::time::sleep(Duration::from_secs(5)).await;
    h.stop().await;
    println!("{:?}", h.state("Photos/a.jpg"));
    assert!(outside.exists(), "auto-free deleted a file outside the sync folder, through a symlink");
}

#[test]
fn two_drops_of_the_same_name_keep_both_files() {
    let tmp = tempfile::tempdir().unwrap();
    let dest = tmp.path().join("CloudDrop");
    let mut jobs = Vec::new();
    let start = std::sync::Arc::new(std::sync::Barrier::new(2));
    for (dir, byte) in [("one", 1u8), ("two", 2u8)] {
        let src = tmp.path().join(dir).join("video.bin");
        std::fs::create_dir_all(src.parent().unwrap()).unwrap();
        std::fs::write(&src, vec![byte; 64 << 20]).unwrap();
        let (dest, start) = (dest.clone(), start.clone());
        jobs.push(std::thread::spawn(move || {
            start.wait();
            fsops::copy_into(&dest, &[src], &|_| false)
        }));
    }
    let reports: Vec<_> = jobs.into_iter().map(|j| j.join().unwrap()).collect();
    println!("{reports:?}");
    let mut got: Vec<(String, bool)> = std::fs::read_dir(&dest)
        .unwrap()
        .flatten()
        .map(|e| {
            let b = std::fs::read(e.path()).unwrap();
            (e.file_name().to_string_lossy().into_owned(), b.iter().all(|x| *x == b[0]))
        })
        .collect();
    got.sort();
    println!("in the folder (name, content is one source's): {got:?}");
    assert_eq!(got.len(), 2, "one of the two files is missing");
    assert!(got.iter().all(|g| g.1), "a copy mixes both sources");
}

fn cli(home: &Path) -> Command {
    let mut c = Command::new(env!("CARGO_BIN_EXE_clouddrop"));
    c.env("HOME", home)
        .env("XDG_CONFIG_HOME", home.join("cfg"))
        .env("XDG_DATA_HOME", home.join("share"))
        .env("CLOUDDROP_CONFIG", home.join("config.toml"))
        .env("CLOUDDROP_DATA_DIR", home.join("data"));
    c
}

fn run(c: &mut Command) -> (bool, String) {
    let o = c.stdin(Stdio::null()).output().unwrap();
    (o.status.success(), format!("{}{}", String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&o.stderr)))
}

#[test]
fn setup_does_not_replace_a_config_it_cannot_read() {
    let t = tempfile::tempdir().unwrap();
    let cfg = t.path().join("config.toml");
    let folder = t.path().join("CloudDrop");
    std::fs::write(
        &cfg,
        format!("sync_dir = {:?}\nkeep_local = [\"Work\"]\nignore = [\"private-*\"]\nsettle_secs = \n", folder),
    )
    .unwrap();
    let out = run(cli(t.path()).args(["setup", "--no-login", "--no-bookmark", "--provider=webdav"]).args([
        "--set", "url=https://dav.example.com", "--set", "user=me", "--secret", "password=x",
    ]).arg(format!("--folder={}", folder.display())));
    println!("{out:?}");
    let now: String = std::fs::read_dir(t.path())
        .unwrap()
        .flatten()
        .filter_map(|e| std::fs::read_to_string(e.path()).ok())
        .collect(); // in the config, or in a copy kept beside it
    assert!(now.contains("private-*") && now.contains("Work"), "the user's settings are gone:\n{now}");
}

#[test]
fn a_provider_without_a_client_leaves_the_working_setup_alone() {
    let t = tempfile::tempdir().unwrap();
    let cfg = t.path().join("config.toml");
    let folder = t.path().join("CloudDrop");
    let args = |id: &str| [format!("--provider={id}"), format!("--folder={}", folder.display())];
    let first = run(cli(t.path()).args(["setup", "--no-login", "--no-bookmark", "--client-id", "1.apps.googleusercontent.com", "--client-secret", "s"]).args(args("gdrive")));
    assert!(first.0, "{first:?}");
    let setup = run(cli(t.path()).args(["setup", "--no-login", "--no-bookmark"]).args(args("onedrive")));
    let login = if setup.0 { run(cli(t.path()).args(["login", "--no-browser"])) } else { (false, "not tried".into()) };
    println!("setup: {setup:?}\nlogin: {login:?}");
    let now = std::fs::read_to_string(&cfg).unwrap();
    assert!(!now.contains("onedrive"), "switched to a cloud this build can't sign in to:\n{now}");
}

#[test]
fn a_newer_database_is_not_marked_as_older() {
    let t = tempfile::tempdir().unwrap();
    let p = t.path().join("state.db");
    Db::open(&p).unwrap().meta_set("schema_version", "4").unwrap();
    let r = Db::open(&p);
    let v = r.as_ref().ok().and_then(|d| d.meta_get("schema_version").unwrap());
    assert!(r.is_err() || v.as_deref() == Some("4"), "opened, and stamped as version {v:?}");
}

#[test]
fn an_engine_that_cannot_start_says_why() {
    let t = tempfile::tempdir().unwrap();
    let folder = t.path().join("CloudDrop");
    let args = [format!("--folder={}", folder.display())];
    let ok = run(cli(t.path()).args(["setup", "--no-login", "--no-bookmark", "--provider=webdav", "--set", "url=https://127.0.0.1:9", "--set", "user=me", "--secret", "password=x"]).args(&args));
    assert!(ok.0, "{ok:?}");
    // Bound to the old cloud: the assistant was closed between the sign-in and reset-cloud.
    Db::open(&t.path().join("data/state.db")).unwrap().meta_set("provider", "gdrive").unwrap();
    let mut daemon = cli(t.path()).arg("run").stdin(Stdio::null()).stderr(Stdio::piped()).spawn().unwrap();
    std::thread::sleep(Duration::from_secs(4));
    let status = run(cli(t.path()).arg("status"));
    let json = run(cli(t.path()).args(["status", "--json"]));
    let _ = daemon.kill();
    let log = daemon.wait_with_output().unwrap();
    println!("status:\n{}\ndaemon log:\n{}", status.1, String::from_utf8_lossy(&log.stderr));
    assert!(json.1.contains("reset-cloud") || status.1.contains("reset-cloud"), "only the daemon's log says why nothing uploads");
}

// ---- Windows placeholders, simulated as tests/e2e.rs does ----

/// A freed file was edited in the cloud (longer now); File Explorer must not open it with the old
/// size: the cut-off copy would then be uploaded over the newer version.
#[tokio::test(flavor = "multi_thread")]
async fn a_freed_file_edited_in_the_cloud_is_not_opened_with_its_old_size() {
    let h = freed("doc.txt", "version one").await;
    let e = h.entry("doc.txt").unwrap();
    let (id, size) = (e.drive_id.clone().unwrap(), e.cloud_size.unwrap() as u64);
    let current = async || {
        clouddrop::jobs::placeholder_is_current(&h.remote().get(&id).await.unwrap(), e.content_hash().as_ref(), size)
    };
    assert!(current().await);
    h.mock.lock().unwrap().items.get_mut(&id).unwrap().content = b"VERSION TWO, much longer".to_vec();
    assert!(!current().await, "longer");
    h.mock.lock().unwrap().items.get_mut(&id).unwrap().content = b"version 1.1".to_vec();
    assert!(!current().await, "same size, other content");
    h.mock.lock().unwrap().items.get_mut(&id).unwrap().content = b"version one".to_vec();
    assert!(current().await);
    h.mock.lock().unwrap().items.get_mut(&id).unwrap().trashed = true;
    assert!(!current().await, "in the trash");
}

#[tokio::test(flavor = "multi_thread")]
async fn reset_cloud_leaves_no_file_that_cannot_be_opened() {
    use clouddrop::store::LocalStore;
    let store = std::sync::Arc::new(common::FakeStore::default());
    let mut h = Harness::new().await;
    h.write("doc.txt", "content");
    h.start_with_store(store.clone());
    h.settle().await;
    let mut e = h.entry("doc.txt").unwrap();
    store.free(&h.path("doc.txt"), e.drive_id.as_deref().unwrap()).unwrap();
    e.state = State::CloudOnly;
    h.db.put(&e).unwrap();
    h.stop().await;
    println!("{:?}", actions::reset_cloud_with(&h.ctx(), store.as_ref()).unwrap());
    let orphan = store.is_dehydrated(&h.path("doc.txt")) && h.entry("doc.txt").is_none();
    assert!(!orphan, "a placeholder is left in the folder that CloudDrop no longer knows");
}

#[test]
fn setup_refuses_a_folder_that_holds_the_sign_in() {
    let t = tempfile::tempdir().unwrap();
    for folder in [t.path().to_path_buf(), t.path().join("data"), t.path().join("data/inside")] {
        let out = run(cli(t.path())
            .args(["setup", "--no-login", "--no-bookmark", "--client-id", "1.apps.googleusercontent.com", "--client-secret", "s"])
            .arg(format!("--folder={}", folder.display())));
        assert!(!out.0 && out.1.contains("Pick another folder"), "{}: {out:?}", folder.display());
    }
}

#[test]
fn secrets_can_come_from_the_environment() {
    let t = tempfile::tempdir().unwrap();
    let setup = |secrets: &str| {
        run(cli(t.path())
            .env("CLOUDDROP_SECRETS", secrets)
            .args(["setup", "--no-login", "--no-bookmark", "--provider=webdav", "--set", "url=https://dav.example.com", "--set", "user=me"])
            .arg(format!("--folder={}", t.path().join("CloudDrop").display())))
    };
    assert!(!setup("not json").0);
    let out = setup(r#"{"password": "p=1"}"#);
    assert!(out.0, "{out:?}");
    let saved = std::fs::read_to_string(t.path().join("data/credentials.json")).unwrap();
    assert!(saved.contains("p=1"), "{saved}");
}

/// packaging/check-oauth-client.sh, which the snap build runs, with made-up client files.
#[cfg(unix)]
#[test]
fn a_store_build_without_its_clients_stops() {
    let t = tempfile::tempdir().unwrap();
    std::fs::create_dir(t.path().join("packaging")).unwrap();
    let script = concat!(env!("CARGO_MANIFEST_DIR"), "/packaging/check-oauth-client.sh");
    let env_file = t.path().join("packaging/oauth-client.env");
    let check = |on_purpose: &str| {
        run(Command::new("sh").arg(script).current_dir(t.path()).env("CLOUDDROP_WITHOUT_OAUTH_CLIENT", on_purpose))
    };
    let out = check("");
    assert!(!out.0 && out.1.contains("there is no packaging/oauth-client.env"), "{out:?}");
    assert!(check("1").0);
    std::fs::write(&env_file, "CLOUDDROP_CLIENT_ID=id-1\nCLOUDDROP_CLIENT_SECRET=hush\nCLOUDDROP_OAUTH_CLIENTS=dropbox=,onedrive=two\n").unwrap();
    let out = check("");
    assert!(!out.0 && out.1.contains("no client for: dropbox\n"), "{out:?}");
    assert!(!out.1.contains("hush") && !out.1.contains("id-1"), "{out:?}");
    std::fs::write(&env_file, "CLOUDDROP_CLIENT_ID=id-1\nCLOUDDROP_CLIENT_SECRET=hush\nCLOUDDROP_OAUTH_CLIENTS=dropbox=one,onedrive=two\n").unwrap();
    assert_eq!(check(""), (true, String::new()));
    std::fs::remove_file(&env_file).unwrap();
    std::fs::write(t.path().join("packaging/without-oauth-client"), "").unwrap();
    assert!(check("").0);
}
