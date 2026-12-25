//! Files a bot gives a page in the browser on its computer (`browser_upload`). That browser reads the computer's own
//! disk, and takes a path that is not there without a word: the page then gets an empty file it cannot read. So a file
//! in the bot's folders on the server is copied to the computer first, and any other path must be a file there.

use super::*;

/// Where the copies go, each in a folder of its own, so two files of one name do not meet and the page sees the name
/// the file has.
const FOLDER: &str = "/root/.orb-uploads";

/// Writes its input to `$1` and says how many bytes arrived. A page may read a file long after it was given, so a copy
/// stays for a day; older ones go.
const COPY: &str = r#"find /root/.orb-uploads -mindepth 1 -maxdepth 1 -mmin +1440 -exec rm -rf {} + 2>/dev/null
mkdir -p "$(dirname "$1")" && cat > "$1" && wc -c < "$1""#;

/// Copies the file `from` on the server to the bot's computer and gives its path there.
pub(crate) async fn copy_in(app: &App, bot: &str, from: &Path) -> anyhow::Result<String> {
    let name = from.file_name().context("The path names no file.")?.to_string_lossy();
    let to = format!("{FOLDER}/{}/{name}", crate::new_id());
    let bytes = tokio::fs::read(from).await.with_context(|| format!("{name} could not be read"))?;
    let out = app
        .computers
        .in_container(app, bot, |bin, container| {
            let mut run = Run::new(bin, &["exec", "-i", "-w", "/root", container, "sh", "-c", COPY, "sh", &to], CREATE);
            run.stdin = Some(bytes.clone());
            run
        })
        .await?;
    if !out.ok() {
        bail!("{name} could not be copied to your computer: {}", brief(&out.stderr.text()));
    }
    if out.stdout.text().trim().parse() != Ok(bytes.len()) {
        bail!("{name} did not reach your computer whole; try again.");
    }
    Ok(to)
}

/// Whether `path` is a file on the bot's computer.
pub(crate) async fn is_file(app: &App, bot: &str, path: &str) -> anyhow::Result<bool> {
    let out = app
        .computers
        .in_container(app, bot, |bin, container| Run::new(bin, &["exec", "-w", "/root", container, "sh", "-c", r#"[ -f "$1" ] || exit 3"#, "sh", path], QUICK))
        .await?;
    match out.code {
        Some(0) => Ok(true),
        Some(3) => Ok(false),
        _ => bail!("The file could not be looked at: {}", brief(&out.stderr.text())),
    }
}
