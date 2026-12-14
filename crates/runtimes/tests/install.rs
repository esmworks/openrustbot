//! Installs from a server on this machine; nothing is downloaded from the internet.
// A test crate: a panic here is a failed test, which is what it should be.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use base64::Engine;
use runtimes::{Artifact, Limits, Package, Pinned};
use sha2::{Digest, Sha256, Sha512};
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

const CLI: &[u8] = b"#!/bin/sh\necho 1.0.0\n";

struct Served {
    url: String,
    hits: Arc<AtomicUsize>,
}

async fn serve(body: Vec<u8>) -> Served {
    serve_as("cli.tar.gz", body).await
}

async fn serve_as(name: &str, body: Vec<u8>) -> Served {
    let hits = Arc::new(AtomicUsize::new(0));
    let counted = hits.clone();
    let app = axum::Router::new().route(
        &format!("/{name}"),
        axum::routing::get(move || {
            counted.fetch_add(1, Ordering::SeqCst);
            let body = body.clone();
            async move { body }
        }),
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}/{name}", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    Served { url, hits }
}

/// A gzipped tar with these files (path, body, mode).
fn archive(files: &[(&str, &[u8], u32)]) -> Vec<u8> {
    let mut tar = tar::Builder::new(flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast()));
    for (path, body, mode) in files {
        let mut h = tar::Header::new_gnu();
        h.set_size(body.len() as u64);
        h.set_mode(*mode);
        h.set_cksum();
        tar.append_data(&mut h, path, *body).unwrap();
    }
    tar.into_inner().unwrap().finish().unwrap()
}

fn pinned(data: &Path, url: &str, body: &[u8]) -> Pinned {
    Pinned {
        name: "cli".into(),
        version: "1.0.0".into(),
        platform: "test".into(),
        artifact: Artifact {
            url: url.into(),
            sha256: Some(Sha256::digest(body).iter().map(|b| format!("{b:02x}")).collect()),
            sha512: None,
            root: "cli".into(),
            executable: "cli/bin/cli".into(),
            package: None,
        },
        dir: data.join("runtimes/cli/1.0.0-test"),
    }
}

fn left_in(dir: &Path) -> Vec<String> {
    std::fs::read_dir(dir).map(|d| d.flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect()).unwrap_or_default()
}

#[tokio::test]
async fn a_checked_archive_installs_once_and_again_when_changed() {
    let data = tempfile::tempdir().unwrap();
    // GNU tar starts with a pax global header, which names no file.
    let mut tar = tar::Builder::new(flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast()));
    let pax = b"51 comment=a global header that is not a file here\n";
    let mut h = tar::Header::new_ustar();
    h.set_entry_type(tar::EntryType::XGlobalHeader);
    h.set_path("pax_global_header").unwrap();
    h.set_size(pax.len() as u64);
    h.set_cksum();
    tar.append(&h, &pax[..]).unwrap();
    for (path, body) in [("cli/bin/cli", CLI), ("cli/docs/README.md", b"docs".as_slice())] {
        let mut h = tar::Header::new_gnu();
        h.set_size(body.len() as u64);
        h.set_mode(0o644);
        h.set_cksum();
        tar.append_data(&mut h, path, body).unwrap();
    }
    let body = tar.into_inner().unwrap().finish().unwrap();
    let s = serve(body.clone()).await;
    let p = pinned(data.path(), &s.url, &body);
    // What a stopped install left behind, and a folder without the marker a whole install has.
    std::fs::create_dir_all(data.path().join("runtimes/cli/.staging-0123")).unwrap();
    std::fs::create_dir_all(data.path().join("runtimes/cli/1.0.0-test/cli")).unwrap();

    let client = reqwest::Client::new();
    let exe = runtimes::ensure(&client, &p, Limits::default()).await.unwrap();
    assert_eq!(exe, data.path().join("runtimes/cli/1.0.0-test/cli/bin/cli"));
    assert_eq!(std::fs::read(&exe).unwrap(), CLI);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(std::fs::metadata(&exe).unwrap().permissions().mode() & 0o777, 0o755);
    }
    assert_eq!(left_in(&data.path().join("runtimes/cli")), ["1.0.0-test"], "staging is cleared");

    runtimes::ensure(&client, &p, Limits::default()).await.unwrap();
    assert_eq!(s.hits.load(Ordering::SeqCst), 1, "a whole install is not downloaded again");

    std::fs::write(&exe, b"changed").unwrap();
    runtimes::ensure(&client, &p, Limits::default()).await.unwrap();
    assert_eq!(s.hits.load(Ordering::SeqCst), 2, "a changed install is installed again");
    assert_eq!(std::fs::read(&exe).unwrap(), CLI);
}

#[tokio::test]
async fn a_download_the_server_failed_for_a_moment_is_tried_again() {
    let data = tempfile::tempdir().unwrap();
    let body = archive(&[("cli/bin/cli", CLI, 0o755)]);
    let hits = Arc::new(AtomicUsize::new(0));
    let (counted, served) = (hits.clone(), body.clone());
    let app = axum::Router::new().route(
        "/cli.tar.gz",
        axum::routing::get(move || {
            let n = counted.fetch_add(1, Ordering::SeqCst);
            let body = served.clone();
            async move {
                use axum::response::IntoResponse;
                if n == 0 { axum::http::StatusCode::BAD_GATEWAY.into_response() } else { body.into_response() }
            }
        }),
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}/cli.tar.gz", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let p = pinned(data.path(), &url, &body);
    let fast = Limits { pause: std::time::Duration::from_millis(10), ..Limits::default() };
    runtimes::ensure(&reqwest::Client::new(), &p, fast).await.unwrap();
    assert_eq!(hits.load(Ordering::SeqCst), 2, "asked again after the failure");
}

#[tokio::test]
async fn a_download_that_is_not_there_is_not_tried_again() {
    let data = tempfile::tempdir().unwrap();
    let hits = Arc::new(AtomicUsize::new(0));
    let counted = hits.clone();
    let app = axum::Router::new().route(
        "/cli.tar.gz",
        axum::routing::get(move || {
            counted.fetch_add(1, Ordering::SeqCst);
            async { axum::http::StatusCode::NOT_FOUND }
        }),
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}/cli.tar.gz", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let p = pinned(data.path(), &url, b"");
    let fast = Limits { pause: std::time::Duration::from_millis(10), ..Limits::default() };
    let err = runtimes::ensure(&reqwest::Client::new(), &p, fast).await.unwrap_err();
    assert!(format!("{err:#}").contains("404"), "{err:#}");
    assert_eq!(hits.load(Ordering::SeqCst), 1, "asked once");
}

async fn refused(body: Vec<u8>, change: impl FnOnce(&mut Pinned), limits: Limits) -> String {
    let data = tempfile::tempdir().unwrap();
    let s = serve(body.clone()).await;
    let mut p = pinned(data.path(), &s.url, &body);
    change(&mut p);
    let err = runtimes::ensure(&reqwest::Client::new(), &p, limits).await.unwrap_err();
    assert!(!p.dir.exists(), "nothing is installed");
    assert!(left_in(&data.path().join("runtimes/cli")).is_empty(), "nothing is left");
    format!("{err:#}")
}

#[tokio::test]
async fn an_archive_that_is_not_the_pinned_one_is_refused() {
    let body = archive(&[("cli/bin/cli", CLI, 0o755)]);
    let why = refused(body.clone(), |p| p.artifact.sha256 = Some("0".repeat(64)), Limits::default()).await;
    assert!(why.contains("does not match the digest"), "{why}");

    // npm's digest form.
    let sha512 = base64::engine::general_purpose::STANDARD.encode(Sha512::digest(&body));
    let data = tempfile::tempdir().unwrap();
    let s = serve(body.clone()).await;
    let mut p = pinned(data.path(), &s.url, &body);
    (p.artifact.sha256, p.artifact.sha512) = (None, Some(sha512));
    runtimes::ensure(&reqwest::Client::new(), &p, Limits::default()).await.unwrap();

    let why = refused(body.clone(), |_| {}, Limits { download: 10, unpacked: 1 << 20, ..Limits::default() }).await;
    assert!(why.contains("larger than expected"), "{why}");
    let why = refused(body, |_| {}, Limits { download: 1 << 20, unpacked: 4, ..Limits::default() }).await;
    assert!(why.contains("unpacks larger"), "{why}");
}

#[tokio::test]
async fn an_archive_reaching_outside_its_folder_or_holding_links_is_refused() {
    let why = refused(archive(&[("cli/bin/cli", CLI, 0o755), ("other/x", b"x", 0o644)]), |_| {}, Limits::default()).await;
    assert!(why.contains("outside cli"), "{why}");

    // `tar::Builder` will not write `..`, so the name goes into the header by hand.
    let mut tar = tar::Builder::new(flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast()));
    let mut h = tar::Header::new_old();
    h.as_old_mut().name[..12].copy_from_slice(b"cli/../../ev");
    h.set_size(1);
    h.set_mode(0o644);
    h.set_cksum();
    tar.append(&h, &b"x"[..]).unwrap();
    let why = refused(tar.into_inner().unwrap().finish().unwrap(), |_| {}, Limits::default()).await;
    assert!(why.contains("outside its folder"), "{why}");

    let mut tar = tar::Builder::new(flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast()));
    let mut h = tar::Header::new_gnu();
    h.set_entry_type(tar::EntryType::Symlink);
    h.set_size(0);
    h.set_cksum();
    tar.append_link(&mut h, "cli/bin/cli", "/etc/passwd").unwrap();
    let why = refused(tar.into_inner().unwrap().finish().unwrap(), |_| {}, Limits::default()).await;
    assert!(why.contains("not a plain file"), "{why}");
}

#[tokio::test]
async fn an_archive_without_the_cli_or_with_another_package_is_refused() {
    let why = refused(archive(&[("cli/README.md", b"x", 0o644)]), |_| {}, Limits::default()).await;
    assert!(why.contains("has no cli/bin/cli"), "{why}");

    let body = archive(&[("cli/bin/cli", CLI, 0o755), ("cli/package.json", br#"{"name":"other","version":"1.0.0"}"#, 0o644)]);
    let why = refused(body, |p| p.artifact.package = Some(Package { name: "cli".into(), version: "1.0.0".into() }), Limits::default()).await;
    assert!(why.contains("the package is not cli 1.0.0"), "{why}");
}

#[tokio::test]
async fn an_archive_with_its_files_at_its_top_installs_as_they_are() {
    let data = tempfile::tempdir().unwrap();
    let body = archive(&[("bin/cli", CLI, 0o755), ("cli-package.json", b"{}", 0o644), ("cli-path/rg", b"rg", 0o755)]);
    let s = serve(body.clone()).await;
    let mut p = pinned(data.path(), &s.url, &body);
    (p.artifact.root, p.artifact.executable) = (String::new(), "bin/cli".into());
    let exe = runtimes::ensure(&reqwest::Client::new(), &p, Limits::default()).await.unwrap();
    assert_eq!(exe, data.path().join("runtimes/cli/1.0.0-test/bin/cli"));
    assert!(data.path().join("runtimes/cli/1.0.0-test/cli-path/rg").is_file());
}

/// A zip with these files (path, body, mode), and links (path, target).
fn zipped(files: &[(&str, &[u8], u32)], links: &[(&str, &str)]) -> Vec<u8> {
    use std::io::Write;
    let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    for (path, body, mode) in files {
        let options = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated).unix_permissions(*mode);
        zip.start_file(*path, options).unwrap();
        zip.write_all(body).unwrap();
    }
    for (path, target) in links {
        zip.add_symlink(*path, *target, zip::write::SimpleFileOptions::default()).unwrap();
    }
    zip.finish().unwrap().into_inner()
}

async fn zip_install(body: Vec<u8>) -> (tempfile::TempDir, Pinned, anyhow::Result<std::path::PathBuf>) {
    let data = tempfile::tempdir().unwrap();
    let s = serve_as("cli.zip", body.clone()).await;
    let p = pinned(data.path(), &s.url, &body);
    let done = runtimes::ensure(&reqwest::Client::new(), &p, Limits::default()).await;
    (data, p, done)
}

#[tokio::test]
async fn a_zip_installs_with_its_modes_and_refuses_what_a_tar_would() {
    let (_data, p, done) = zip_install(zipped(&[("cli/bin/cli", CLI, 0o755), ("cli/lib/data.pak", b"pak", 0o644)], &[])).await;
    let exe = done.unwrap();
    assert_eq!(std::process::Command::new(&exe).output().unwrap().stdout, b"1.0.0\n", "it runs as it came");
    assert_eq!(std::fs::read(p.dir.join("cli/lib/data.pak")).unwrap(), b"pak");

    let (_data, p, done) = zip_install(zipped(&[("cli/bin/cli", CLI, 0o755), ("cli/../../ev", b"x", 0o644)], &[])).await;
    assert!(format!("{:#}", done.unwrap_err()).contains("outside its folder"));
    assert!(!p.dir.exists(), "nothing is installed");

    let (_data, p, done) = zip_install(zipped(&[("cli/bin/cli", CLI, 0o755)], &[("cli/bin/passwd", "/etc/passwd")])).await;
    assert!(format!("{:#}", done.unwrap_err()).contains("as a link"));
    assert!(!p.dir.exists(), "nothing is installed");
}
