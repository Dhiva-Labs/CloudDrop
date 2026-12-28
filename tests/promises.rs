//! What CloudDrop promises about the cloud, against each provider's fake server: nothing there is
//! overwritten or deleted unasked, and nothing counts as uploaded that is not.

mod common;

use bytes::Bytes;
use clouddrop::config::Config;
use clouddrop::credentials;
use clouddrop::db::State;
use clouddrop::mega::MegaConfig;
use clouddrop::onedrive::OneDrive;
use clouddrop::proton::Proton;
use clouddrop::remote::{Provider, Remote, RemoteMeta, RemoteResult, TokenSource, UploadStatus};
use clouddrop::s3::{S3, S3Config};
#[cfg(unix)]
use clouddrop::sftp::{Secrets, Sftp};
use clouddrop::webdav::{self, WebDav, WebDavConfig};
use common::{Harness, mega_mock, onedrive_mock, s3_mock, webdav_mock};
use futures_util::future::BoxFuture;
use serde_json::json;
use std::path::Path;
use std::sync::Arc;
use tokio::io::{AsyncReadExt, AsyncWriteExt};

struct Fixed(String);
impl TokenSource for Fixed {
    fn token(&self) -> BoxFuture<'_, RemoteResult<String>> {
        Box::pin(async { Ok(self.0.clone()) })
    }
    fn refresh(&self) -> BoxFuture<'_, RemoteResult<String>> {
        self.token()
    }
}

fn s3_client(m: &s3_mock::Shared) -> S3 {
    let cfg = S3Config {
        endpoint: m.lock().unwrap().base.clone(),
        region: s3_mock::REGION.into(),
        bucket: s3_mock::BUCKET.into(),
        prefix: "laptop".into(),
        access_key_id: s3_mock::ACCESS_KEY.into(),
        addressing: String::new(),
    };
    S3::new(clouddrop::drive::http_client(), &cfg, Some(s3_mock::SECRET.into()))
}

fn dav_client(m: &webdav_mock::Shared) -> WebDav {
    let st = m.lock().unwrap();
    let provider = if st.nextcloud { Provider::Nextcloud } else { Provider::WebDav };
    let cfg = WebDavConfig { url: st.url(), user: webdav_mock::USER.into(), folder: String::new(), server: None };
    let mut c = WebDav::new(webdav::http_client(), provider, cfg, Some(webdav_mock::PASSWORD.into()));
    c.set_min_chunk(1);
    c
}

async fn send(r: &Remote, session: &str, data: &[u8], mut at: u64, chunk: usize) -> RemoteResult<RemoteMeta> {
    loop {
        let end = (at as usize + chunk).min(data.len());
        match r.put_chunk(session, Bytes::copy_from_slice(&data[at as usize..end]), at, data.len() as u64).await? {
            UploadStatus::Done(m) => return Ok(m),
            UploadStatus::Next(n) => at = n,
        }
    }
}

async fn put(r: &Remote, existing: Option<&str>, name: &str, parent: &str, data: &[u8]) -> RemoteMeta {
    let s = r.start_upload(existing, name, (parent, Some(parent)), data.len() as u64, "text/plain").await.unwrap();
    send(r, &s, data, 0, 1 << 20).await.unwrap()
}

fn s3_holds(m: &s3_mock::Shared, what: &[u8]) -> bool {
    m.lock().unwrap().objects.values().any(|o| o.content == what)
}
fn s3_dump(m: &s3_mock::Shared) -> Vec<(String, String)> {
    m.lock().unwrap().objects.iter().map(|(k, o)| (k.clone(), String::from_utf8_lossy(&o.content).into_owned())).collect()
}
fn dav_holds(m: &webdav_mock::Shared, what: &[u8]) -> bool {
    m.lock().unwrap().nodes.values().any(|n| matches!(n, webdav_mock::Node::File { content, .. } if content == what))
}
#[cfg(unix)]
fn disk(dir: &Path) -> Vec<(String, String)> {
    let mut out = vec![];
    for e in std::fs::read_dir(dir).unwrap().flatten() {
        if e.path().is_dir() {
            out.extend(disk(&e.path()));
        } else {
            out.push((e.path().display().to_string(), String::from_utf8_lossy(&std::fs::read(e.path()).unwrap()).into_owned()));
        }
    }
    out
}

// ---------- a name taken by someone else's file ----------

#[tokio::test]
async fn s3_new_file_never_destroys_an_object_already_there() {
    let m = s3_mock::start().await;
    m.lock().unwrap().put("laptop/CloudDrop/notes.txt", b"THEIRS, from another computer");
    let mut h = Harness::new().await;
    h.use_client(Arc::new(Remote::S3(Box::new(s3_client(&m)))));
    h.write("notes.txt", "mine");
    h.start();
    h.wait("upload", |h| h.state("notes.txt") == Some(State::Synced)).await;
    h.stop().await;
    assert!(s3_holds(&m, b"THEIRS, from another computer"), "destroyed; the bucket has {:?}", s3_dump(&m));
}

#[tokio::test]
async fn s3_rename_with_an_edit_never_destroys_an_object_already_there() {
    let m = s3_mock::start().await;
    let r = Remote::S3(Box::new(s3_client(&m)));
    let top = r.create_folder("CloudDrop", "").await.unwrap().id;
    let a = put(&r, None, "a.txt", &top, b"a1").await;
    m.lock().unwrap().put("laptop/CloudDrop/b.txt", b"THEIRS");
    put(&r, Some(&a.id), "b.txt", &top, b"a2").await;
    assert!(s3_holds(&m, b"THEIRS"), "destroyed; the bucket has {:?}", s3_dump(&m));
}

async fn dav_late_foreign_file(nextcloud: bool) {
    let m = webdav_mock::start(nextcloud).await;
    let r = Remote::WebDav(Box::new(dav_client(&m)));
    let top = r.create_folder("CloudDrop", "/").await.unwrap().id;
    let data = vec![7u8; 3 << 20];
    let s = r.start_upload(None, "x.bin", (&top, None), data.len() as u64, "").await.unwrap();
    // Offline for a day; meanwhile someone saves another x.bin there. Then the session resumes.
    let root = if m.lock().unwrap().file("/CloudDrop/x.bin").is_none() { "/CloudDrop/x.bin" } else { unreachable!() };
    m.lock().unwrap().seed(root, b"THEIRS");
    let UploadStatus::Next(at) = r.query_upload(&s, data.len() as u64).await.unwrap() else { panic!() };
    let done = send(&r, &s, &data, at, 1 << 20).await;
    assert!(dav_holds(&m, b"THEIRS"), "destroyed (nextcloud: {nextcloud}); upload said {done:?}");
}

#[tokio::test]
async fn webdav_resumed_new_upload_never_destroys_a_file_that_appeared() {
    dav_late_foreign_file(false).await;
}

#[tokio::test]
async fn nextcloud_resumed_new_upload_never_destroys_a_file_that_appeared() {
    dav_late_foreign_file(true).await;
}

#[tokio::test]
async fn proton_new_file_never_becomes_a_revision_of_someone_elses() {
    let fake = common::proton_fake::FakeProton::new();
    let tmp = tempfile::tempdir().unwrap();
    let r = Remote::Proton(Proton::new(&fake.config(), tmp.path()));
    let root = r.top_parent().await.unwrap();
    let theirs = put(&r, None, "notes.txt", &root, b"THEIRS").await;
    let mine = put(&r, None, "notes.txt", &root, b"mine").await;
    assert_ne!(theirs.id, mine.id, "a new file replaced the content of an existing one");
}

#[tokio::test]
async fn proton_rename_with_an_edit_ends_under_the_new_name() {
    let fake = common::proton_fake::FakeProton::new();
    let tmp = tempfile::tempdir().unwrap();
    let r = Remote::Proton(Proton::new(&fake.config(), tmp.path()));
    let root = r.top_parent().await.unwrap();
    let a = put(&r, None, "old.txt", &root, b"one").await;
    let b = put(&r, Some(&a.id), "new.txt", &root, b"two").await;
    assert_eq!(b.name, "new.txt", "the engine records new.txt as its cloud name");
}

// ---------- edited in the cloud, then edited here ----------

#[tokio::test]
async fn s3_cloud_edit_survives_a_local_edit() {
    let m = s3_mock::start().await;
    let mut h = Harness::new().await;
    h.use_client(Arc::new(Remote::S3(Box::new(s3_client(&m)))));
    h.write("a.txt", "one");
    h.start();
    h.wait("upload", |h| h.state("a.txt") == Some(State::Synced)).await;
    m.lock().unwrap().put("laptop/CloudDrop/a.txt", b"THEIR EDIT");
    h.write("a.txt", "my edit");
    h.settle().await;
    h.stop().await;
    assert!(s3_holds(&m, b"my edit"));
    assert!(s3_holds(&m, b"THEIR EDIT"), "destroyed; the bucket has {:?}", s3_dump(&m));
}

#[tokio::test]
async fn webdav_cloud_edit_survives_a_local_edit() {
    let m = webdav_mock::start(false).await;
    let mut h = Harness::new().await;
    h.use_client(Arc::new(Remote::WebDav(Box::new(dav_client(&m)))));
    h.write("a.txt", "one");
    h.start();
    h.wait("upload", |h| h.state("a.txt") == Some(State::Synced)).await;
    m.lock().unwrap().seed("/CloudDrop/a.txt", b"THEIR EDIT");
    h.write("a.txt", "my edit");
    h.settle().await;
    h.stop().await;
    assert!(dav_holds(&m, b"my edit"));
    assert!(dav_holds(&m, b"THEIR EDIT"), "destroyed");
}

#[tokio::test]
async fn drive_cloud_edit_is_pinned_before_a_local_edit_replaces_it() {
    let mut h = Harness::new().await;
    h.write("a.txt", "one");
    h.start();
    h.wait("upload", |h| h.state("a.txt") == Some(State::Synced)).await;
    let id = h.cloud("a.txt").unwrap().id;
    // Someone edits it in Drive (a new head revision).
    put(&h.remote(), Some(&id), "a.txt", &h.cloud("").unwrap().id, b"THEIR EDIT").await;
    h.write("a.txt", "my edit");
    h.settle().await;
    let item = h.cloud("a.txt").unwrap();
    h.stop().await;
    let n = item.revisions.len();
    assert_eq!(n, 3);
    assert!(item.revisions[1].keep_forever, "their revision is not kept: Drive purges it after 30 days");
}

#[cfg(unix)]
#[tokio::test]
async fn sftp_cloud_edit_survives_a_local_edit() {
    let Some(sshd) = common::sftp_mock::Sshd::start() else {
        return; // it said why
    };
    let mut h = Harness::new().await;
    h.use_client(Arc::new(Remote::Sftp(Sftp::new(sshd.config(sshd.port), Secrets::default(), None))));
    h.write("a.txt", "one");
    h.start();
    h.wait("upload", |h| h.state("a.txt") == Some(State::Synced)).await;
    std::fs::write(sshd.file("CloudDrop/a.txt"), "THEIR EDIT").unwrap();
    h.write("a.txt", "my edit");
    h.settle().await;
    h.stop().await;
    let all = disk(&sshd.root);
    assert!(all.iter().any(|f| f.1 == "my edit"));
    assert!(all.iter().any(|f| f.1 == "THEIR EDIT"), "destroyed; the server has {all:?}");
}

// ---------- rename away, then a new item under the old name (ids are paths) ----------

/// X/a.txt is only in the cloud. X is renamed to Y, and a new X with a new a.txt is made.
async fn reuse_folder_name(h: &mut Harness) {
    h.write("X/a.txt", "PRECIOUS, only in the cloud");
    h.start();
    h.wait("upload", |h| h.state("X/a.txt") == Some(State::Synced)).await;
    h.settle().await;
    assert_eq!(h.free(&["X/a.txt"]).await.unwrap().freed_files, 1);
    // While CloudDrop runs: mv X Y; mkdir X; a new X/a.txt.
    std::fs::rename(h.path("X"), h.path("Y")).unwrap();
    h.write("X/a.txt", "a new file");
    h.settle().await;
    h.stop().await;
}

fn rows(h: &Harness) -> Vec<String> {
    h.db.subtree("").unwrap().iter().map(|e| format!("{} {:?} id={:?} {:?}", e.path, e.state, e.drive_id, e.error)).collect()
}

#[tokio::test]
async fn s3_reusing_a_renamed_folders_name_keeps_cloud_only_files() {
    let m = s3_mock::start().await;
    let mut h = Harness::new().await;
    h.use_client(Arc::new(Remote::S3(Box::new(s3_client(&m)))));
    reuse_folder_name(&mut h).await;
    assert!(s3_holds(&m, b"PRECIOUS, only in the cloud"), "destroyed; {:?}\n{:#?}", s3_dump(&m), rows(&h));
    h.restore(&["Y/a.txt"]).await.unwrap();
    assert_eq!(common::read(&h.path("Y/a.txt")), "PRECIOUS, only in the cloud");
}

#[cfg(unix)]
#[tokio::test]
async fn sftp_reusing_a_renamed_folders_name_keeps_cloud_only_files() {
    let Some(sshd) = common::sftp_mock::Sshd::start() else {
        return; // it said why
    };
    let mut h = Harness::new().await;
    h.use_client(Arc::new(Remote::Sftp(Sftp::new(sshd.config(sshd.port), Secrets::default(), None))));
    reuse_folder_name(&mut h).await;
    let all = disk(&sshd.root);
    assert!(all.iter().any(|f| f.1.starts_with("PRECIOUS")), "destroyed; {all:?}\n{:#?}", rows(&h));
    h.restore(&["Y/a.txt"]).await.unwrap_or_else(|e| panic!("{e}; {all:?}\n{:#?}", rows(&h)));
    assert_eq!(common::read(&h.path("Y/a.txt")), "PRECIOUS, only in the cloud", "{all:?}\n{:#?}", rows(&h));
}

#[tokio::test]
async fn webdav_reusing_a_renamed_folders_name_keeps_cloud_only_files() {
    let m = webdav_mock::start(false).await;
    let mut h = Harness::new().await;
    h.use_client(Arc::new(Remote::WebDav(Box::new(dav_client(&m)))));
    reuse_folder_name(&mut h).await;
    assert!(dav_holds(&m, b"PRECIOUS, only in the cloud"), "destroyed\n{:#?}", rows(&h));
    h.restore(&["Y/a.txt"]).await.unwrap();
    assert_eq!(common::read(&h.path("Y/a.txt")), "PRECIOUS, only in the cloud");
}

#[tokio::test]
async fn s3_rename_then_new_file_under_the_old_name() {
    let m = s3_mock::start().await;
    let mut h = Harness::new().await;
    h.use_client(Arc::new(Remote::S3(Box::new(s3_client(&m)))));
    h.write("a.txt", "OLD CONTENT");
    h.start();
    h.wait("upload", |h| h.state("a.txt") == Some(State::Synced)).await;
    h.settle().await;
    std::fs::rename(h.path("a.txt"), h.path("b.txt")).unwrap();
    h.write("a.txt", "new file");
    h.settle().await;
    h.stop().await;
    let b = m.lock().unwrap().content("laptop/CloudDrop/b.txt").unwrap_or_default();
    assert_eq!(String::from_utf8_lossy(&b), "OLD CONTENT", "b.txt is {:?}: {:?}\n{:#?}", h.state("b.txt"), s3_dump(&m), rows(&h));
}

#[cfg(unix)]
#[tokio::test]
async fn sftp_rename_then_new_file_under_the_old_name() {
    let Some(sshd) = common::sftp_mock::Sshd::start() else {
        return; // it said why
    };
    let mut h = Harness::new().await;
    h.use_client(Arc::new(Remote::Sftp(Sftp::new(sshd.config(sshd.port), Secrets::default(), None))));
    h.write("a.txt", "OLD CONTENT");
    h.start();
    h.wait("upload", |h| h.state("a.txt") == Some(State::Synced)).await;
    h.settle().await;
    std::fs::rename(h.path("a.txt"), h.path("b.txt")).unwrap();
    h.write("a.txt", "new file");
    h.settle().await;
    h.stop().await;
    let b = std::fs::read_to_string(sshd.file("CloudDrop/b.txt")).unwrap_or_default();
    assert_eq!(b, "OLD CONTENT", "b.txt is {:?}: {:?}\n{:#?}", h.state("b.txt"), disk(&sshd.root), rows(&h));
}

// ---------- answers that are not a success ----------

#[tokio::test]
async fn webdav_multistatus_copy_failure_is_not_a_kept_version() {
    let m = webdav_mock::start(false).await;
    let r = Remote::WebDav(Box::new(dav_client(&m)));
    let top = r.create_folder("CloudDrop", "/").await.unwrap().id;
    let f = put(&r, None, "a.txt", &top, b"old").await;
    // RFC 4918 9.8.5: 207 reports what could not be copied.
    m.lock().unwrap().fail.push_back(webdav_mock::Fail::new("COPY", "a.txt", 207));
    let kept = r.keep_version(&f.id).await;
    let files = m.lock().unwrap().nodes.len();
    assert!(kept.is_err(), "keep_version said {kept:?} but nothing was copied ({files} nodes)");
}

/// A server that dies in the middle of a download without a length: the client can't tell.
#[tokio::test]
async fn a_download_cut_short_is_not_restored() {
    let mut h = Harness::new().await;
    h.write("a.txt", "the whole text");
    h.start();
    h.wait("upload", |h| h.state("a.txt") == Some(State::Synced)).await;
    h.stop().await;
    assert_eq!(h.free(&["a.txt"]).await.unwrap().freed_files, 1);
    let id = h.entry("a.txt").unwrap().drive_id.unwrap();
    {
        let mut m = h.mock.lock().unwrap();
        m.no_hashes = true;
        m.cut_downloads = Some(5);
        assert!(m.items.contains_key(&id));
    }
    let r = h.restore(&["a.txt"]).await;
    assert!(r.is_err(), "{r:?}");
    assert!(!h.path("a.txt").exists());
    assert_eq!(h.state("a.txt"), Some(State::CloudOnly));
}

// ---------- secrets in error texts ----------

fn creds(dir: &Path, m: serde_json::Value) {
    credentials::save_to(&dir.join("credentials.json"), "mega", m.as_object().unwrap().clone()).unwrap();
}

#[tokio::test]
async fn mega_network_errors_do_not_show_the_session() {
    let tmp = tempfile::tempdir().unwrap();
    creds(tmp.path(), json!({"sid": "SECRETSESSIONID", "master_key": "AAAAAAAAAAAAAAAAAAAAAA", "user": "u"}));
    let cfg = Config {
        provider: Provider::Mega,
        mega: MegaConfig { email: "a@b.c".into(), api_url: "http://127.0.0.1:9".into() },
        ..Config::default()
    };
    let e = clouddrop::remote_for(&cfg, tmp.path().join("token.json")).top_parent().await.unwrap_err();
    assert!(!e.to_string().contains("SECRETSESSIONID"), "shown to people and logged: {e}");
}

#[tokio::test]
async fn onedrive_network_errors_do_not_show_the_upload_url() {
    let r = Remote::OneDrive(OneDrive::new(clouddrop::drive::http_client(), "http://127.0.0.1:9", Arc::new(Fixed("t".into()))));
    let s = json!({"url": "http://127.0.0.1:9/up?tempauth=SECRETTOKEN", "parent": "P", "name": "a"}).to_string();
    let e = r.put_chunk(&s, Bytes::from_static(b"x"), 0, 1).await.unwrap_err();
    assert!(!e.to_string().contains("SECRETTOKEN"), "shown to people and logged: {e}");
}

// ---------- MEGA's tree ----------

async fn mega() -> (mega_mock::Shared, tempfile::TempDir, Arc<Remote>) {
    let m = mega_mock::start_mega_mock().await;
    let tmp = tempfile::tempdir().unwrap();
    creds(tmp.path(), json!({"password": mega_mock::PASSWORD}));
    let r = mega_again(&m, tmp.path());
    (m, tmp, r)
}
fn mega_again(m: &mega_mock::Shared, dir: &Path) -> Arc<Remote> {
    let cfg = Config {
        provider: Provider::Mega,
        mega: MegaConfig { email: mega_mock::EMAIL.into(), api_url: m.lock().unwrap().base.clone() },
        ..Config::default()
    };
    clouddrop::remote_for(&cfg, dir.join("token.json"))
}

#[tokio::test]
async fn mega_a_file_just_trashed_is_not_proof() {
    let (m, _t, r) = mega().await;
    let top = r.top_parent().await.unwrap();
    let f = put(&r, None, "a.txt", &top, b"content").await;
    m.lock().unwrap().trash(&f.id);
    tokio::time::sleep(std::time::Duration::from_secs(6)).await;
    let got = r.get(&f.id).await;
    let mut out = tokio::fs::File::create(_t.path().join("dl")).await.unwrap();
    let dl = r.download(&f.id, &mut out).await;
    assert!(!matches!(&got, Ok(x) if !x.trashed) || dl.is_err(), "in the rubbish bin, but get says {got:?} and download {dl:?}");
}

#[tokio::test]
async fn mega_an_old_version_is_not_the_file() {
    let (m, t, r) = mega().await;
    let top = r.top_parent().await.unwrap();
    let f = put(&r, None, "a.txt", &top, b"content").await;
    // Someone replaces it in MEGA's app: ours becomes the previous version of theirs.
    let other = mega_again(&m, t.path());
    put(&other, Some(&f.id), "a.txt", &top, b"THEIR EDIT").await;
    let fresh = mega_again(&m, t.path());
    let got = fresh.get(&f.id).await;
    assert!(!matches!(&got, Ok(x) if !x.trashed), "an old version counts as the file: {got:?}");
}

#[tokio::test]
async fn mega_a_failed_lookup_is_not_nothing_there() {
    let (m, t, r) = mega().await;
    let top = r.top_parent().await.unwrap();
    r.create_folder("CloudDrop", &top).await.unwrap();
    let fresh = mega_again(&m, t.path());
    m.lock().unwrap().fail.insert("f".into(), vec![-18].into());
    let got = fresh.find_child("CloudDrop", &top, true).await;
    assert!(!matches!(&got, Ok(v) if v.is_empty()), "a busy MEGA reads as 'no such folder', so another is made: {got:?}");
}

// ---------- names ----------

#[cfg(unix)]
#[tokio::test]
async fn sftp_long_names_can_be_kept_aside() {
    let Some(sshd) = common::sftp_mock::Sshd::start() else {
        return; // it said why
    };
    let r = Remote::Sftp(Sftp::new(sshd.config(sshd.port), Secrets::default(), None));
    let top = r.create_folder("CloudDrop", "").await.unwrap().id;
    let f = put(&r, None, &format!("{}.txt", "n".repeat(240)), &top, b"old").await;
    let e = r.keep_version(&f.id).await;
    assert!(e.is_ok(), "{e:?}");
}

#[tokio::test]
async fn onedrive_a_taken_name_does_not_block_the_file_forever() {
    let m = onedrive_mock::start().await;
    let (base, tok) = { let mut s = m.lock().unwrap(); (s.graph_base(), s.issue_token()) };
    let client = Arc::new(Remote::OneDrive(OneDrive::new(clouddrop::drive::http_client(), base, Arc::new(Fixed(tok)))));
    let top = client.top_parent().await.unwrap();
    let dir = client.create_folder("CloudDrop", &top).await.unwrap().id;
    put(&client, None, "a.txt", &dir, b"THEIRS").await;
    let mut h = Harness::new().await;
    h.use_client(client);
    h.write("a.txt", "mine, different");
    h.start();
    h.wait("an outcome", |h| matches!(h.state("a.txt"), Some(State::Synced | State::Error))).await;
    h.stop().await;
    assert!(m.lock().unwrap().items.values().any(|i| i.content == b"THEIRS"), "destroyed");
    assert_eq!(h.state("a.txt"), Some(State::Synced), "{:#?}", rows(&h));
}

/// A server on a slow line: it takes the body steadily, for over two minutes, then answers.
#[tokio::test(flavor = "multi_thread")]
async fn a_slow_but_moving_chunk_upload_is_not_cut_off() {
    let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", l.local_addr().unwrap());
    let len = 8usize << 20;
    tokio::spawn(async move {
        let (mut s, _) = l.accept().await.unwrap();
        let mut buf = vec![0u8; 60_000];
        let mut got = 0;
        // About 60 kB/s: 8 MiB takes 140 seconds.
        while got < len {
            match s.read(&mut buf).await {
                Ok(n) if n > 0 => got += n,
                _ => return,
            }
            tokio::time::sleep(std::time::Duration::from_secs(1)).await;
        }
        let body = r#"{"id":"C!1","name":"a","size":8388608,"file":{"hashes":{"quickXorHash":"SgAAAAAAAAAAAAAAAQAAAAAAAAA="}}}"#;
        let _ = s.write_all(format!("HTTP/1.1 201 Created\r\nContent-Length: {}\r\n\r\n{body}", body.len()).as_bytes()).await;
    });
    let r = Remote::OneDrive(OneDrive::new(clouddrop::drive::http_client(), &base, Arc::new(Fixed("t".into()))));
    let s = json!({"url": format!("{base}/up"), "parent": "P", "name": "a"}).to_string();
    let t = std::time::Instant::now();
    let got = r.put_chunk(&s, Bytes::from(vec![1u8; len]), 0, len as u64).await;
    assert!(got.is_ok(), "after {:?}: {got:?}", t.elapsed());
}

// ---------- a build without CloudDrop's own app registrations, then one with them ----------

/// Such a build must leave the sign-in alone, so the next one carries on without a new one.
#[tokio::test(flavor = "multi_thread")]
async fn a_sign_in_survives_a_build_that_cannot_use_it() {
    use clouddrop::auth::{Token, save_token};
    use clouddrop::oauth::{OAuthClient, TokenFile, app, client_id};
    use clouddrop::{control, daemon};
    let m = onedrive_mock::start().await;
    let (graph, base) = { let s = m.lock().unwrap(); (s.graph_base(), s.base.clone()) };
    let mut h = Harness::new().await;
    h.cfg.provider = Provider::OneDrive;
    if client_id(&h.cfg, Provider::OneDrive).is_some() {
        return; // these tests were built with the registrations
    }
    // Signed in weeks ago with a build that had them; the access token is long expired.
    let file = h.data.join("token-onedrive.json");
    save_token(&file, &Token { access_token: "old".into(), refresh_token: "good-refresh".into(), expires_at: 1 }).unwrap();
    let saved = std::fs::read(&file).unwrap();
    h.write("a.txt", "a");

    // The build without: it asks for a sign-in and changes nothing.
    h.use_client(clouddrop::remote_for(&h.cfg, h.token_path()));
    h.start();
    h.wait("sign-in needed", |h| control::read_status(&h.data).is_some_and(|s| s.phase == control::Phase::NeedsSignIn)).await;
    h.stop().await;
    assert_eq!(std::fs::read(&file).unwrap(), saved);
    assert!(control::signed_in(Provider::OneDrive, &h.data), "still signed in");

    // The next one has them.
    let mut client = OAuthClient::new(app(Provider::OneDrive).unwrap(), "built-in");
    client.token_url = format!("{base}/token");
    let http = clouddrop::drive::http_client();
    let tokens = Arc::new(TokenFile::new(http.clone(), &client, file));
    h.use_client(Arc::new(Remote::OneDrive(OneDrive::new(http, &graph, tokens))));
    let conn = clouddrop::connections::Connection { name: "default".into(), config: h.data.join("none"), data: h.data.clone() };
    assert!(daemon::ready(&conn, &h.cfg), "its engine starts by itself");
    h.start();
    h.wait("the upload, without a new sign-in", |h| h.state("a.txt") == Some(State::Synced)).await;
    h.stop().await;
}

/// Google's client is written to the config at sign-in, so it doesn't depend on the build.
#[tokio::test(flavor = "multi_thread")]
async fn a_google_sign_in_does_not_depend_on_the_build() {
    let mut h = Harness::new().await; // an expired token, the client in the config
    h.write("a.txt", "a");
    h.start();
    h.wait("upload", |h| h.state("a.txt") == Some(State::Synced)).await;
    h.stop().await;
    let forms = h.mock.lock().unwrap().token_forms.clone();
    assert!(forms.iter().all(|f| f["client_id"] == "cid" && f["client_secret"] == "secret"), "{forms:?}");
    assert_eq!(forms[0]["grant_type"], "refresh_token");
}
