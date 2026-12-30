//! The `computer_*` tools a bot with a computer is given: commands and files on any computer, and on one with the
//! desktop its screen, mouse and keyboard, and commands left running in the background.

use super::*;
use crate::mcp::{Caller, Tool};
use serde_json::{Value, json};

// ---- The tools ----------------------------------------------------------------------------------------------------

pub fn tools() -> Vec<Tool> {
    let path = |what: &str| json!({ "type": "string", "description": format!("{what} A path without a folder is in your home folder, /root, whose files stay between uses.") });
    vec![
        Tool {
            name: "computer_run",
            description: "Run a shell command on your computer, a Linux container of your own with a network connection. Returns the \
                          exit code, the output and the error output (only the last part when long). Your home folder /root keeps \
                          its files between uses; everything else may be lost. A command still running after timeout_s seconds goes on in the background, and you are told how to check it.",
            input_schema: json!({
                "type": "object",
                "properties": {
                    "command": { "type": "string", "description": "Run by sh -lc." },
                    "timeout_s": { "type": "integer", "minimum": 1, "maximum": RUN_MAX, "description": format!("Seconds to wait ({RUN_DEFAULT}).") },
                    "background": { "type": "boolean", "description": "Leave it running (a build, an install) and check it later with computer_job; only on a computer with the desktop (false)." }
                },
                "required": ["command"]
            }),
        },
        Tool {
            name: "computer_write_file",
            description: "Write a text file on your computer, replacing it and making its folders.",
            input_schema: json!({
                "type": "object",
                "properties": { "path": path("Where to write it."), "content": { "type": "string" } },
                "required": ["path", "content"]
            }),
        },
        Tool {
            name: "computer_read_file",
            description: "Read a text file on your computer (the first 200000 bytes).",
            input_schema: json!({ "type": "object", "properties": { "path": path("The file to read.") }, "required": ["path"] }),
        },
        Tool {
            name: "computer_send_file",
            description: "Send a file from your computer to the person in this chat (up to 25 MB), shown as a file in the chat. \
                          A PDF, Word, Excel or HTML document of your own words is made without the computer by \
                          document_create and spreadsheet_create; to convert or fill in a file here, LibreOffice \
                          (soffice --headless --convert-to pdf, docx or xlsx), python3 with python-docx and openpyxl \
                          are installed.",
            input_schema: json!({ "type": "object", "properties": { "path": path("The file to send.") }, "required": ["path"] }),
        },
    ]
}

/// The tools offered to the bot: the screen's and the background commands' only when its computer is made from the
/// server's desktop image.
pub async fn offered(app: &App, bot: &str) -> Vec<Tool> {
    let mut all = tools();
    if app.hub.bot(bot).await.ok().flatten().is_some_and(|(_, b)| super::screen_tools::desktop_wanted(&b)) {
        all.extend(super::screen_tools::tools());
    }
    all
}

pub fn is_tool(name: &str) -> bool {
    name.starts_with("computer_") && tools().iter().chain(super::screen_tools::tools().iter()).any(|t| t.name == name)
}

/// Whether the bot is offered its computer's tools: every bot is, on a server where computers can run. A call that
/// comes anyway reaches docker and says what is wrong with it.
pub async fn enabled(app: &App, bot: &str) -> bool {
    app.hub.bot(bot).await.ok().flatten().is_some_and(|(_, b)| b.computer == Some(true)) && app.computers.usable().await
}

pub async fn call(app: &App, caller: &Caller, name: &str, args: &Value) -> anyhow::Result<String> {
    let bot = caller.bot.as_str();
    let computers = &app.computers;
    match name {
        "computer_run" => {
            let command = args["command"].as_str().context("command is needed")?;
            if command.contains('\0') {
                bail!("A command cannot hold a NUL character.");
            }
            if args["background"].as_bool() == Some(true) {
                return super::screen_tools::start_job(app, bot, command).await;
            }
            let seconds = args["timeout_s"]
                .as_u64()
                .unwrap_or(RUN_DEFAULT)
                .clamp(1, RUN_MAX);
            let (text, ended_well) = computers.run_command(app, bot, command, seconds).await?;
            app.goals.ran_here(app, &caller.chat, command, ended_well);
            Ok(text)
        }
        "computer_write_file" => {
            let path = absolute(args["path"].as_str().context("path is needed")?)?;
            let content = args["content"]
                .as_str()
                .context("content is needed")?
                .to_owned();
            if content.len() > WRITE_MAX {
                bail!(
                    "The file is {} bytes; at most {WRITE_MAX} can be written at once. Write it in parts with computer_run.",
                    content.len()
                );
            }
            let size = content.len();
            let out = computers
                .in_container(app, bot, |bin, container| {
                    let mut run = Run::new(
                        bin,
                        &[
                            "exec",
                            "-i",
                            "-w",
                            "/root",
                            container,
                            "sh",
                            "-c",
                            r#"mkdir -p "$(dirname "$1")" && cat > "$1""#,
                            "sh",
                            &path,
                        ],
                        QUICK,
                    );
                    run.stdin = Some(content.clone().into_bytes());
                    run
                })
                .await?;
            if !out.ok() {
                bail!(
                    "The file could not be written: {}",
                    brief(&out.stderr.text())
                );
            }
            Ok(format!("Wrote {size} bytes to {path}."))
        }
        "computer_read_file" => {
            let path = absolute(args["path"].as_str().context("path is needed")?)?;
            let out = computers
                .in_container(app, bot, |bin, container| {
                    let mut run = Run::new(
                        bin,
                        &["exec", "-w", "/root", container, "cat", "--", &path],
                        QUICK,
                    );
                    run.out = Keep::Head(READ_MAX);
                    run
                })
                .await?;
            if !out.ok() {
                bail!("The file could not be read: {}", brief(&out.stderr.text()));
            }
            let mut text = out.stdout.text();
            if out.stdout.dropped > 0 {
                text.push_str(&format!(
                    "\n[cut: only the first {READ_MAX} bytes are shown]"
                ));
            }
            Ok(text)
        }
        "computer_job" => super::screen_tools::job_status(app, bot, args).await,
        "computer_send_file" => {
            let path = absolute(args["path"].as_str().context("path is needed")?)?;
            send_file(app, caller, &path).await
        }
        other => bail!("unknown tool {other}"),
    }
}

async fn send_file(app: &App, caller: &Caller, path: &str) -> anyhow::Result<String> {
    let computers = &app.computers;
    let measured = computers
        .in_container(app, &caller.bot, |bin, container| {
            Run::new(
                bin,
                &[
                    "exec",
                    "-w",
                    "/root",
                    container,
                    "sh",
                    "-c",
                    r#"if [ -f "$1" ]; then wc -c < "$1"; else exit 3; fi"#,
                    "sh",
                    path,
                ],
                QUICK,
            )
        })
        .await?;
    if measured.code == Some(3) {
        bail!("{path} is not a file on your computer.");
    }
    if !measured.ok() {
        bail!(
            "The file could not be looked at: {}",
            brief(&measured.stderr.text())
        );
    }
    let size: u64 = measured
        .stdout
        .text()
        .trim()
        .parse()
        .context("the file's size is not known")?;
    if size > crate::files::MAX_BYTES {
        bail!(
            "The file is {size} bytes; at most {} can be sent.",
            crate::files::MAX_BYTES
        );
    }
    let name = Path::new(path)
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .filter(|n| !n.is_empty())
        .context("The path names no file.")?;
    // Streamed out by the container's own `cat`, so a link in the container resolves inside it. `docker cp` would
    // bring a link out as a link, and reading that here would follow it onto the server's own disk.
    let read = computers
        .in_container(app, &caller.bot, |bin, container| {
            let mut run = Run::new(bin, &["exec", "-w", "/root", container, "cat", "--", path], CREATE);
            run.out = Keep::Head(crate::files::MAX_BYTES as usize + 1);
            run
        })
        .await?;
    if !read.ok() {
        bail!("The file could not be copied out: {}", brief(&read.stderr.text()));
    }
    if read.stdout.dropped > 0 || read.stdout.bytes.len() as u64 > crate::files::MAX_BYTES {
        bail!("The file is too large to send.");
    }
    let bytes = read.stdout.bytes;
    let info = match crate::files::save(
        app,
        &caller.person,
        &name,
        None,
        axum::body::Body::from(bytes),
    )
    .await
    {
        Ok(i) => i,
        Err(crate::files::Refused::TooLarge) => bail!("The file is too large to send."),
        Err(crate::files::Refused::BadName) => bail!("The file's name cannot be used."),
        Err(crate::files::Refused::Empty) => bail!("The file is empty."),
        Err(crate::files::Refused::DayFull) => bail!("The person's files reached the {} GB kept in one day; try again tomorrow.", crate::files::DAY_BYTES >> 30),
        Err(crate::files::Refused::Other(e)) => return Err(e),
    };
    let (_, bot) = app
        .hub
        .bot(&caller.bot)
        .await?
        .context("this bot is gone")?;
    app.hub.add_bot_file(&caller.chat, &bot, &info).await?;
    Ok(format!(
        "Sent {} ({} bytes) to the chat.",
        info.name, info.size
    ))
}


/// Where the agent means a path: one without a folder is in the bot's home, which is the volume.
fn absolute(path: &str) -> anyhow::Result<String> {
    let path = path.trim();
    if path.is_empty() {
        bail!("path is needed");
    }
    if path.contains('\0') {
        bail!("A path cannot hold a NUL character.");
    }
    Ok(if path.starts_with('/') {
        path.to_owned()
    } else if let Some(rest) = path.strip_prefix("~/") {
        format!("/root/{rest}")
    } else if path == "~" {
        "/root".to_owned()
    } else {
        format!("/root/{path}")
    })
}


#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paths_are_in_the_home_folder_unless_absolute_and_never_hold_nul() {
        assert_eq!(absolute("a/b.txt").unwrap(), "/root/a/b.txt");
        assert_eq!(absolute("~/x").unwrap(), "/root/x");
        assert_eq!(absolute("/tmp/x").unwrap(), "/tmp/x");
        assert!(absolute("a\0b").is_err() && absolute("  ").is_err());
    }

}
