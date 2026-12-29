//! What differs between the operating systems the server runs on: file modes, links, the user's home, and ending a
//! process with the processes it started. On Unix these are the system's own. On Windows a file has no mode: a file
//! made private here takes the access its folder gives, so the data folder must be one only the server's user opens
//! (the user's profile is). A process tree there is ended by `taskkill`.

use std::fs::{File, Metadata};
use std::io;
use std::path::{Path, PathBuf};

/// The user's home: `HOME`, and on Windows `USERPROFILE` when `HOME` is not set (it seldom is there).
pub fn home() -> Option<PathBuf> {
    let var = |name: &str| std::env::var_os(name).filter(|v| !v.is_empty()).map(PathBuf::from);
    var("HOME").or_else(|| if cfg!(windows) { var("USERPROFILE") } else { None })
}

/// The name a program has on disk: `name.exe` on Windows.
pub fn program_name(name: &str) -> String {
    format!("{name}{}", std::env::consts::EXE_SUFFIX)
}

/// The files in `dir` a program called `name` may be: on Windows also with the extensions a program there has, as
/// the shims npm installs (`claude.cmd`) have.
pub fn program_files(dir: &Path, name: &std::ffi::OsStr) -> Vec<PathBuf> {
    let plain = dir.join(name);
    if !cfg!(windows) || Path::new(name).extension().is_some() {
        return vec![plain];
    }
    let with = |ext: &str| {
        let mut file = name.to_owned();
        file.push(ext);
        dir.join(file)
    };
    vec![with(".exe"), with(".cmd"), with(".bat"), plain]
}

/// A command that starts `bin`. On Windows a bare name is looked up on `PATH` with the extensions `program_files`
/// gives, as Windows itself finds only `name.exe` and an agent installed by npm is `name.cmd`.
pub fn command(bin: &Path) -> tokio::process::Command {
    tokio::process::Command::new(resolve(bin))
}

fn resolve(bin: &Path) -> PathBuf {
    if !cfg!(windows) || bin.components().count() != 1 {
        return bin.to_owned();
    }
    let path = std::env::var_os("PATH").unwrap_or_default();
    std::env::split_paths(&path)
        .flat_map(|dir| program_files(&dir, bin.as_os_str()))
        .find(|p| runs(p))
        .unwrap_or_else(|| bin.to_owned())
}

/// Whether the path is a program that can be started: a file with an execute bit on Unix, a file on Windows.
pub fn runs(p: &Path) -> bool {
    std::fs::metadata(p).is_ok_and(|m| m.is_file() && is_executable(&m))
}

#[cfg(unix)]
fn is_executable(m: &Metadata) -> bool {
    use std::os::unix::fs::PermissionsExt;
    m.permissions().mode() & 0o111 != 0
}

#[cfg(not(unix))]
fn is_executable(_: &Metadata) -> bool {
    true
}

/// Makes a new file only the server's user reads (0600). It fails when the file is there.
pub fn create_private(path: &Path) -> io::Result<File> {
    let mut options = std::fs::OpenOptions::new();
    options.create_new(true).write(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    let file = options.open(path)?;
    set_mode(path, 0o600)?;
    Ok(file)
}

/// Writes `text` as a new file only the server's user reads (0600), whole or not at all: it goes into a temporary
/// file beside the target, is flushed to disk and then renamed into place, so a crash leaves either no file or all of
/// `text`. It fails when `path` is already there.
pub fn write_private_new(path: &Path, text: &str) -> io::Result<()> {
    if path.exists() {
        return Err(io::Error::new(io::ErrorKind::AlreadyExists, format!("{} already exists", path.display())));
    }
    let dir = path.parent().filter(|p| !p.as_os_str().is_empty()).unwrap_or_else(|| Path::new("."));
    std::fs::create_dir_all(dir)?;
    let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("file");
    let temp = dir.join(format!(".{name}.{}.tmp", uuid::Uuid::new_v4()));
    let mut options = std::fs::OpenOptions::new();
    options.create_new(true).write(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    let written = options.open(&temp).and_then(|mut f| {
        io::Write::write_all(&mut f, text.as_bytes())?;
        f.sync_all()
    });
    if let Err(e) = written {
        let _ = std::fs::remove_file(&temp);
        return Err(e);
    }
    let placed = set_mode(&temp, 0o600).and_then(|()| std::fs::rename(&temp, path));
    if let Err(e) = placed {
        let _ = std::fs::remove_file(&temp);
        return Err(e);
    }
    Ok(())
}

/// Writes a file only the server's user reads (0600), in a folder only it opens (0700).
pub fn write_private(path: &Path, text: &str) -> io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
        set_mode(dir, 0o700)?;
    }
    let mut options = std::fs::OpenOptions::new();
    options.create(true).write(true).truncate(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    let mut f = options.open(path)?;
    io::Write::write_all(&mut f, text.as_bytes())
}

/// Writes `text` to `path` as [`write_private`] does, in a folder something else can write to: whatever is at the
/// path is taken away first (a link itself, not what it points to) and the file is made anew, so a link put there
/// is never written through, and one put back in between makes the write fail rather than follow it.
pub fn replace_private(path: &Path, text: &str) -> io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
        set_mode(dir, 0o700)?;
    }
    match std::fs::remove_file(path) {
        Err(e) if e.kind() != io::ErrorKind::NotFound => return Err(e),
        _ => {}
    }
    let mut options = std::fs::OpenOptions::new();
    options.create_new(true).write(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    let mut f = options.open(path)?;
    io::Write::write_all(&mut f, text.as_bytes())
}

/// Gives the path these permission bits. Windows keeps no such bits: there it does nothing.
pub fn set_mode(path: &Path, mode: u32) -> io::Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode))
    }
    #[cfg(not(unix))]
    {
        let _ = (path, mode);
        Ok(())
    }
}

/// The permission bits of a file as Unix gives them; on Windows those a Unix system would give it.
pub fn mode(meta: &Metadata) -> u32 {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        meta.mode() & 0o7777
    }
    #[cfg(not(unix))]
    {
        match (meta.is_dir(), meta.permissions().readonly()) {
            (true, _) => 0o755,
            (false, true) => 0o444,
            (false, false) => 0o644,
        }
    }
}

/// When the file was last changed, in seconds since 1970.
pub fn mtime(meta: &Metadata) -> i64 {
    meta.modified()
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map_or(0, |d| d.as_secs() as i64)
}

/// Makes a link at `link` to `target`. Windows lets only an administrator or a computer in developer mode make one.
pub fn symlink(target: &Path, link: &Path) -> io::Result<()> {
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(target, link)
    }
    #[cfg(windows)]
    {
        std::os::windows::fs::symlink_file(target, link)
    }
}

/// Makes the program lead a process group of its own, so `end_group` reaches the processes it starts too.
pub fn own_group(command: &mut tokio::process::Command) -> &mut tokio::process::Command {
    #[cfg(unix)]
    command.process_group(0);
    command
}

/// Starts an agent's program so that it does not outlive the server. A server that ends in order closes its agents; one
/// that is killed or crashes cannot, and an agent with work in the background goes on without it, on the person's
/// plan and in their files, with nobody to read it. On Linux the kernel then asks the program to end; elsewhere
/// nothing does, and it ends when it notices its input is closed.
///
/// The kernel sends that signal when the *thread* that started the program ends, not the process, and an async
/// runtime ends threads it has no use for. So one thread, which lives as long as the server, starts them all.
#[cfg(target_os = "linux")]
pub(crate) fn spawn_tied(command: &mut tokio::process::Command) -> io::Result<tokio::process::Child> {
    use std::sync::{OnceLock, mpsc};
    type Job = Box<dyn FnOnce() + Send>;
    static STARTER: OnceLock<Option<mpsc::Sender<Job>>> = OnceLock::new();
    let starter = STARTER.get_or_init(|| {
        let (tx, rx) = mpsc::channel::<Job>();
        let run = move || rx.into_iter().for_each(|job| job());
        std::thread::Builder::new().name("agent-starter".into()).spawn(run).ok().map(|_| tx)
    });
    let Some(starter) = starter else { return command.spawn() };
    let server = std::process::id() as libc::pid_t;
    let mut taken = std::mem::replace(command, tokio::process::Command::new(""));
    // SAFETY: between fork and exec only `prctl` and `getppid` run; neither allocates nor locks.
    unsafe {
        taken.pre_exec(move || {
            if libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGTERM, 0, 0, 0) != 0 {
                return Err(io::Error::last_os_error());
            }
            // The server ended before the kernel was asked: no signal would come.
            if libc::getppid() != server {
                return Err(io::Error::from_raw_os_error(libc::ESRCH));
            }
            Ok(())
        });
    }
    let runtime = tokio::runtime::Handle::current();
    let (tx, rx) = mpsc::channel();
    let job = move || {
        let _in_runtime = runtime.enter();
        let started = taken.spawn();
        let _ = tx.send((taken, started));
    };
    let gone = || io::Error::other("the thread that starts agents ended");
    starter.send(Box::new(job)).map_err(|_| gone())?;
    let (taken, started) = rx.recv().map_err(|_| gone())?;
    *command = taken;
    started
}

#[cfg(not(target_os = "linux"))]
pub(crate) fn spawn_tied(command: &mut tokio::process::Command) -> io::Result<tokio::process::Child> {
    command.spawn()
}

/// Gives the program `command` starts each of `fds` at the number paired with it, open across its start: as
/// `--remote-debugging-pipe` asks of a browser, which reads its DevTools on 3 and writes on 4. The descriptors are
/// the program's alone; the server's own copies close when `command` is dropped.
#[cfg(unix)]
pub fn pass_fds<const N: usize>(command: &mut tokio::process::Command, fds: [(std::os::fd::OwnedFd, i32); N]) -> &mut tokio::process::Command {
    use std::os::fd::AsRawFd;
    // SAFETY: between fork and exec only `fcntl` and `dup2` run, on descriptors the closure owns; neither allocates
    // nor locks.
    unsafe {
        command.pre_exec(move || {
            // Each is first moved above the numbers asked for, so putting one in place cannot close another.
            let mut high = [-1; N];
            for (h, (fd, _)) in high.iter_mut().zip(fds.iter()) {
                *h = libc::fcntl(fd.as_raw_fd(), libc::F_DUPFD_CLOEXEC, 10);
                if *h < 0 {
                    return Err(io::Error::last_os_error());
                }
            }
            for (h, (_, at)) in high.iter().zip(fds.iter()) {
                if libc::dup2(*h, *at) < 0 {
                    return Err(io::Error::last_os_error());
                }
            }
            Ok(())
        })
    }
}

/// Ends a process and the processes it started at once: its process group on Unix, its process tree on Windows.
pub fn kill_group(pid: u32) {
    #[cfg(unix)]
    unsafe {
        libc::killpg(pid as i32, libc::SIGKILL);
    }
    #[cfg(windows)]
    end_tree(pid);
}

/// Closes a process that leads a process group of its own, once its input is closed: waits a moment for it to end,
/// then ends what it left running in its group (a tool server, a command in the background), which would outlive it
/// otherwise. One that does not end is ended outright.
pub async fn close_led(child: &mut tokio::process::Child) {
    use std::time::Duration;
    // Taken first: a process that has ended no longer gives its id.
    let pid = child.id();
    let ended = tokio::time::timeout(Duration::from_secs(3), child.wait()).await.is_ok();
    if let Some(pid) = pid {
        end_group(pid);
    }
    if !ended && tokio::time::timeout(Duration::from_secs(2), child.wait()).await.is_err() {
        let _ = child.kill().await;
    }
}

/// Asks a process and the processes it started to end: their process group on Unix, its process tree on Windows
/// (where nothing asks gently, so the tree is ended outright).
pub fn end_group(pid: u32) {
    #[cfg(unix)]
    unsafe {
        libc::killpg(pid as i32, libc::SIGTERM);
    }
    #[cfg(windows)]
    end_tree(pid);
}

#[cfg(windows)]
fn end_tree(pid: u32) {
    let _ = std::process::Command::new("taskkill")
        .args(["/PID", &pid.to_string(), "/T", "/F"])
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_private_file_written_new_is_whole_and_fails_when_it_is_there() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("secret-key");
        write_private_new(&path, "first\n").unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "first\n");
        assert!(!cfg!(unix) || mode(&std::fs::metadata(&path).unwrap()) == 0o600);
        let left: Vec<_> = std::fs::read_dir(dir.path()).unwrap().map(|e| e.unwrap().file_name()).collect();
        assert_eq!(left, [std::ffi::OsString::from("secret-key")], "no temporary file is left beside it");
        let refused = write_private_new(&path, "second").unwrap_err();
        assert_eq!(refused.kind(), io::ErrorKind::AlreadyExists);
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "first\n", "the file already there is kept");
    }

    #[cfg(unix)]
    #[test]
    fn a_link_put_where_a_private_file_is_replaced_is_not_written_through() {
        let dir = tempfile::tempdir().unwrap();
        let target = dir.path().join("database");
        std::fs::write(&target, "kept").unwrap();
        let file = dir.path().join("home").join("config.json");
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::os::unix::fs::symlink(&target, &file).unwrap();
        replace_private(&file, "{}").unwrap();
        assert_eq!(std::fs::read_to_string(&target).unwrap(), "kept");
        assert!(!std::fs::symlink_metadata(&file).unwrap().file_type().is_symlink());
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "{}");
        replace_private(&file, "again").unwrap();
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "again");
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn what_a_process_left_running_in_its_group_ends_with_it() {
        use tokio::io::AsyncBufReadExt;
        let mut cmd = tokio::process::Command::new("sh");
        cmd.args(["-c", "sleep 30 & echo $!; exec cat"]).stdin(std::process::Stdio::piped()).stdout(std::process::Stdio::piped());
        own_group(&mut cmd);
        let mut child = cmd.spawn().unwrap();
        let mut out = tokio::io::BufReader::new(child.stdout.take().unwrap()).lines();
        let helper: i32 = out.next_line().await.unwrap().unwrap().trim().parse().unwrap();
        let alive = |pid: i32| unsafe { libc::kill(pid, 0) == 0 };
        assert!(alive(helper));
        // The process ends on its own when its input closes; what it started in the background is ended after it.
        drop(child.stdin.take());
        close_led(&mut child).await;
        for _ in 0..100 {
            if !alive(helper) {
                return;
            }
            tokio::time::sleep(std::time::Duration::from_millis(20)).await;
        }
        panic!("the helper outlived its process");
    }

    #[test]
    fn a_bare_name_is_also_looked_for_with_the_extensions_of_windows_programs() {
        let dir = Path::new("bin");
        let files = program_files(dir, "codex".as_ref());
        if cfg!(windows) {
            assert_eq!(files, ["codex.exe", "codex.cmd", "codex.bat", "codex"].map(|f| dir.join(f)));
        } else {
            assert_eq!(files, [dir.join("codex")]);
        }
        assert_eq!(program_files(dir, "codex.js".as_ref()), [dir.join("codex.js")]);
        assert_eq!(resolve(Path::new("/opt/codex")), PathBuf::from("/opt/codex"));
    }
}
