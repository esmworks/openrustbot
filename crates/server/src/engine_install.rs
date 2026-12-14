//! The Chromium engine the desktop app runs for its bots' browser (`engine_link`), installed by this computer's own
//! server into the data folder the first time a bot needs a browser while the app is linked, once for every bot, and
//! checked again at each start. The bundle is signed and notarized, pinned by version and digest, and kept on a release
//! of this project, so the app itself stays small. Until the download is done, or where it failed, a bot browses in the
//! headless shell (`browser_shell`).

use crate::App;
use crate::browser_shell::ready_on;
use std::path::{Path, PathBuf};
use std::time::Duration;

const NAME: &str = "openrustbot-browser-engine";
const VERSION: &str = "0.1.0";
const BUNDLE: &str = "OpenRustBot Browser Engine.app";
/// By the platform as `runtimes` names it: the archive's SHA-256, taken from the file uploaded to the release.
const BUILDS: [(&str, &str); 1] = [("darwin-arm64", "d181e6953fb3745527a91f013891d3e1cd0fd978324366cc32135ff7a59e8a3c")];
/// How long a bot's first browser step waits for the download before it browses in the headless shell instead. The
/// download goes on after.
const WAIT: Duration = Duration::from_secs(90);

/// The engine pinned for this machine, and where it goes in the data folder; none where nothing is pinned.
pub(crate) fn pinned(data_dir: &Path) -> Option<runtimes::Pinned> {
    let platform = runtimes::platform()?;
    let (_, sha256) = BUILDS.iter().find(|(p, _)| *p == platform)?;
    let dir = std::path::absolute(data_dir).ok()?.join(runtimes::DIR).join(NAME).join(format!("{VERSION}-{platform}"));
    Some(runtimes::Pinned {
        name: NAME.to_owned(),
        version: VERSION.to_owned(),
        platform: platform.to_owned(),
        artifact: runtimes::Artifact {
            url: format!("https://github.com/esmworks/openrustbot/releases/download/browser-engine-{VERSION}/{NAME}-{VERSION}-{platform}.tar.gz"),
            sha256: Some((*sha256).to_owned()),
            sha512: None,
            root: BUNDLE.to_owned(),
            executable: format!("{BUNDLE}/Contents/MacOS/{NAME}"),
            package: None,
        },
        dir,
    })
}

fn bundle(pinned: &runtimes::Pinned) -> PathBuf {
    pinned.dir.join(BUNDLE)
}

/// On a new link: lends the engine installed earlier, once its install is checked again. Nothing is downloaded.
pub(crate) async fn lend_installed(app: &App) {
    let Some(pinned) = pinned(&app.config.data_dir) else { return };
    if pinned.dir.join(runtimes::MARKER).is_file() && ready_on(&app.engine_link.install, pinned.clone(), WAIT).await.is_some() {
        app.engine_link.use_engine(&bundle(&pinned));
    }
}

/// For a bot's browser about to start while the app is linked but has no engine to run: installs the engine, waiting a
/// while, and lends it once it is there. Says whether the app lends its engine now.
pub(crate) async fn lend(app: &App) -> bool {
    if app.engine_link.lends() {
        return true;
    }
    if !app.engine_link.linked() {
        return false;
    }
    let Some(pinned) = pinned(&app.config.data_dir) else { return false };
    if ready_on(&app.engine_link.install, pinned.clone(), WAIT).await.is_some() {
        app.engine_link.use_engine(&bundle(&pinned));
    }
    app.engine_link.lends()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_engine_is_pinned_for_apple_silicon_from_a_release_of_this_project() {
        for (platform, sha256) in BUILDS {
            assert!(platform.starts_with("darwin-"), "{platform}");
            assert_eq!(sha256.len(), 64);
            assert!(sha256.chars().all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase()), "{sha256}");
        }
        if let Some(p) = pinned(Path::new("/data")) {
            assert!(p.artifact.url.starts_with("https://github.com/esmworks/openrustbot/releases/download/browser-engine-"));
            assert!(p.artifact.url.ends_with(".tar.gz"));
            assert!(bundle(&p).starts_with("/data/runtimes/openrustbot-browser-engine/"));
            assert!(p.executable().starts_with(bundle(&p)));
        }
    }

    #[tokio::test]
    #[ignore = "downloads about 130 MB from this project's release"]
    async fn the_pinned_engine_downloads_checks_out_and_keeps_its_signature() {
        let data = tempfile::tempdir().unwrap();
        let Some(p) = pinned(data.path()) else { return };
        let exe = runtimes::ensure(&runtimes::client().unwrap(), &p, runtimes::Limits::default()).await.unwrap();
        assert!(exe.is_file());
        let verified = std::process::Command::new("codesign").args(["--verify", "--deep", "--strict"]).arg(bundle(&p)).status().unwrap();
        assert!(verified.success(), "the unpacked engine keeps its signature");
    }
}
