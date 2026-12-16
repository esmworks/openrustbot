//! Hands a web address or a file to the system, which opens it in the program the person chose for it, or shows a
//! file in its folder. macOS has `open`, Windows the Explorer, Linux `xdg-open`.

use std::io;
use std::path::Path;
use std::process::Command;

/// Opens a web address in the browser, or a file in its program.
pub(crate) fn open(target: impl AsRef<std::ffi::OsStr>) -> io::Result<()> {
    let program = if cfg!(target_os = "macos") {
        "open"
    } else if cfg!(windows) {
        "explorer"
    } else {
        "xdg-open"
    };
    started(Command::new(program).arg(target)).map(|_| ())
}

/// Starts the program and collects its end on a thread of its own: a child nobody waits for stays in the process
/// table as a zombie until the app quits, one for every link or file opened. Waiting does not hold the program up.
fn started(command: &mut Command) -> io::Result<u32> {
    let mut child = command.spawn()?;
    let pid = child.id();
    std::thread::spawn(move || {
        let _ = child.wait();
    });
    Ok(pid)
}

/// Opens a web or mail address the server or a bot gave: anything else (a file, an app's own scheme) is refused, as
/// the system would start whatever program it names.
pub(crate) fn open_link(url: &str) -> io::Result<()> {
    if !may_open_link(url) {
        return Err(io::Error::new(io::ErrorKind::InvalidInput, "not a web or mail address"));
    }
    open(url)
}

/// Shows the file selected in its folder. Linux has no common way to select it: the folder is opened.
pub(crate) fn reveal(path: &Path) -> io::Result<()> {
    #[cfg(target_os = "macos")]
    {
        started(Command::new("open").arg("-R").arg(path)).map(|_| ())
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        started(Command::new("explorer").raw_arg(format!("/select,\"{}\"", path.display()))).map(|_| ())
    }
    #[cfg(not(any(target_os = "macos", windows)))]
    {
        open(path.parent().unwrap_or(path))
    }
}

/// Opens a file a bot sent in its program, unless opening it would run a program: then the file is shown in its
/// folder instead and `false` comes back. A file the app wrote itself carries no quarantine mark, so the system
/// would run a script or an installer from it at once, with no warning.
pub(crate) fn open_file(path: &Path) -> io::Result<bool> {
    if runs_a_program(path) {
        reveal(path)?;
        return Ok(false);
    }
    open(path).map(|()| true)
}

/// Whether the system runs something when a file with this name is opened: scripts and programs, installers, disk
/// images, and files that point the system at another file or program.
pub(crate) fn runs_a_program(path: &Path) -> bool {
    const RUNS: &[&str] = &[
        "app", "command", "tool", "sh", "bash", "zsh", "csh", "tcsh", "ksh", "fish", "py", "pyw", "pl", "rb", "php", "jar",
        "pkg", "mpkg", "dmg", "iso", "scpt", "scptd", "applescript", "workflow", "action", "terminal", "fileloc", "webloc",
        "inetloc", "url", "prefpane", "saver", "osax", "kext", "plugin", "bundle", "dylib", "so", "exe", "msi", "bat", "cmd",
        "com", "ps1", "vbs", "js", "desktop", "appimage", "deb", "rpm", "run", "bin",
        // Windows runs these too: shortcuts, HTML applications, screen savers, registry files, script hosts' files,
        // control panel items and Java launch files.
        "lnk", "pif", "hta", "scr", "reg", "wsf", "wsh", "jse", "vbe", "msc", "cpl", "msp", "appx", "msix", "appref-ms",
        "jnlp", "gadget", "inf", "settingcontent-ms", "library-ms", "ws", "psm1", "psd1",
        // macOS: a configuration profile opens to be installed.
        "mobileconfig",
    ];
    let ext = path.extension().and_then(|e| e.to_str()).map(str::to_ascii_lowercase).unwrap_or_default();
    RUNS.contains(&ext.as_str())
}

/// Whether a link the person clicked in a message may be handed to the system: a web or mail address. A message's
/// link can name any program by its scheme, or a file on this computer, and a bot's reply is not trusted to open them.
pub(crate) fn may_open_link(url: &str) -> bool {
    let Some((scheme, rest)) = url.split_once(':') else { return false };
    let web = scheme.eq_ignore_ascii_case("http") || scheme.eq_ignore_ascii_case("https");
    let ok = if web { rest.starts_with("//") && rest.len() > 2 } else { scheme.eq_ignore_ascii_case("mailto") && !rest.is_empty() };
    ok && !url.chars().any(|c| c.is_whitespace() || c.is_control())
}

#[cfg(test)]
mod tests {
    use super::{may_open_link, open_link, runs_a_program, started};
    use std::path::Path;
    use std::process::Command;
    use std::time::{Duration, Instant};

    #[test]
    fn a_file_that_runs_a_program_is_told_apart_from_one_that_is_only_shown() {
        for name in ["setup.command", "Install.PKG", "tool.sh", "a/b/run.app", "disk.dmg", "go.terminal", "x.fileloc", "s.scpt", "app.jar", "invoice.lnk", "x.HTA", "a.scr", "fix.reg", "go.wsf", "p.mobileconfig"] {
            assert!(runs_a_program(Path::new(name)), "{name}");
        }
        for name in ["report.pdf", "notes.md", "photo.JPG", "table.csv", "page.html", "Makefile", "archive.zip", "command"] {
            assert!(!runs_a_program(Path::new(name)), "{name}");
        }
    }

    #[test]
    fn only_web_and_mail_addresses_are_handed_to_the_system() {
        for url in ["https://example.com/a?b=c", "http://example.com", "HTTPS://Example.com", "mailto:someone@example.com"] {
            assert!(may_open_link(url), "{url}");
        }
        for url in ["file:///etc/passwd", "javascript:alert(1)", "vscode://file/x", "ssh://host", "/Applications/Calculator.app", "https:", "https://", "mailto:", "https://a.com/\nb", "-https://a.com", ""] {
            assert!(!may_open_link(url), "{url:?}");
            assert!(open_link(url).is_err(), "{url:?}");
        }
    }

    #[cfg(unix)]
    #[test]
    fn a_program_handed_the_system_is_collected_once_it_ends() {
        let pid = started(&mut Command::new("/usr/bin/true")).unwrap().to_string();
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            let out = Command::new("ps").args(["-o", "stat=", "-p", &pid]).output().unwrap();
            if String::from_utf8_lossy(&out.stdout).trim().is_empty() {
                break;
            }
            assert!(Instant::now() < deadline, "the ended program stays in the process table");
            std::thread::sleep(Duration::from_millis(20));
        }
    }
}
