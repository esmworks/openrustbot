//! What the desktop app and a server on the same computer agree on: the file that tells where the server listens, its
//! arguments and exit codes, and how the app asks it to stop.

use serde::{Deserialize, Serialize};

/// `<data-dir>/server.json`, written by a running server, so the desktop app joins it instead of starting a
/// second one. Not proof the server runs: the app checks the port answers with the access key.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub struct LocalServer {
    pub pid: u32,
    pub port: u16,
    /// The desktop app started it; quitting the app stops it.
    #[serde(default)]
    pub desktop: bool,
}

pub const LOCAL_SERVER_FILE: &str = "server.json";

/// The file in the data folder with the key for programs on the server's machine, new at every start.
pub const LOCAL_KEY_FILE: &str = "local-key";

/// Asks a server to stop as soon as it has opened its data when nothing there runs on its own: no routine, routine
/// run or follow-up waiting for its time, no chat app link, no openrustbot.com link. The desktop app starts its own
/// server this way while the window shows another server, so an idle one does not stay in memory for nothing.
pub const ONLY_WITH_WORK_ARG: &str = "--only-with-work";

/// The exit code of a server started with [`ONLY_WITH_WORK_ARG`] that found nothing to run.
pub const NOTHING_TO_RUN_EXIT: i32 = 3;

/// The exit code of a server whose database was written by a newer version, which it cannot open: the desktop app
/// then tells the person to update rather than showing the error.
pub const NEWER_DATA_EXIT: i32 = 4;

/// On Windows a server the desktop app started has no console, so no Ctrl+C reaches it: the app asks it to stop by
/// making this file in the temporary folder, named for the server's process, and the server watches for it.
pub fn stop_request_file(pid: u32) -> std::path::PathBuf {
    std::env::temp_dir().join(format!("openrustbot-stop-{pid}"))
}
