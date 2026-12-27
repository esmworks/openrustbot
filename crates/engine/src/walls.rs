//! Keeps an agent process, and every command it starts, out of folders it must not open: the server's data, which
//! holds every person's chats, the owner's access key and the other chats' folders. Folders inside those that are the
//! chat's own are opened again. Everything outside the hidden folders stays as the server's user has it.
//!
//! The walls are put up by the operating system around the process before the agent's program runs, so neither its
//! own file tools nor a script it writes can step around them, and they need no privilege: on Linux Landlock (the
//! kernel's own, which a container's default limits allow), on macOS the system's sandbox (`sandbox-exec`). Where
//! neither can be had the process is not started: an agent that runs without walls reads the whole data folder.
//!
//! Landlock opens what is allowed rather than closing what is not, so on Linux everything beside the path down to a
//! hidden folder is opened: the whole system but that folder. A folder that is a link is left out; the place it
//! leads to is opened or hidden by itself. What is found beside that path when the process starts is all it gets:
//! a file made at the root later is not opened.

use std::io;
use std::path::{Path, PathBuf};

/// What an agent process is kept from, and what inside that it may still use.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Walls {
    /// Folders the process may neither read nor write.
    pub hidden: Vec<PathBuf>,
    /// Folders inside those it reads and writes all the same: the chat's own.
    pub open: Vec<PathBuf>,
    /// Folders inside those it may read and run programs from, but not change: where its own program is.
    pub readable: Vec<PathBuf>,
}

impl Walls {
    /// The walls with every path as the system names it once links are followed, which is what both sandboxes
    /// compare against. A folder that is not there is dropped from `open` and `readable`; a hidden one that is not
    /// there yet is kept as written, so it is hidden when it comes. A folder with a hidden one in it is dropped too:
    /// opened, it would open that one, and the rest of it is open as it is.
    fn real(&self) -> Walls {
        let hidden: Vec<PathBuf> = self.hidden.iter().map(|p| std::fs::canonicalize(p).unwrap_or_else(|_| std::path::absolute(p).unwrap_or_else(|_| p.clone()))).collect();
        let real = |paths: &[PathBuf]| paths.iter().filter_map(|p| std::fs::canonicalize(p).ok()).filter(|p| !hidden.iter().any(|h| h.starts_with(p))).collect();
        Walls { open: real(&self.open), readable: real(&self.readable), hidden }
    }
}

/// Whether this system can put walls around a process at all.
pub const SUPPORTED: bool = cfg!(any(target_os = "linux", target_os = "macos"));

/// Whether walls can be put up here and now: a kernel may lack what [`SUPPORTED`] says its system has.
pub fn available() -> io::Result<()> {
    imp::available()
}

/// A command that starts `bin` inside `walls`. It fails when the walls cannot be put up, rather than start the
/// program without them.
pub fn command(bin: &Path, walls: &Walls) -> io::Result<tokio::process::Command> {
    let walls = walls.real();
    imp::command(bin, &walls)
}

/// The home a walled process gets in place of `home` when that is inside a hidden folder: one in the chat's private
/// folder, which the process alone uses.
pub(crate) fn moved_home(hidden: &[PathBuf], home: Option<&Path>, private: &Path) -> Option<PathBuf> {
    hides(hidden, home?).then(|| private.join("home"))
}

/// Whether `path` is in one of the `hidden` folders, with links followed as far as the paths exist.
pub(crate) fn hides(hidden: &[PathBuf], path: &Path) -> bool {
    let real = |p: &Path| std::fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf());
    let path = real(path);
    hidden.iter().any(|h| path.starts_with(real(h)))
}

/// The program `bin` names: itself when it is a path, else the first program of that name on the `PATH`, as the
/// system finds it, with links followed.
pub fn program(bin: &Path) -> Option<PathBuf> {
    if bin.components().count() > 1 {
        return std::fs::canonicalize(bin).ok();
    }
    let path = std::env::var_os("PATH")?;
    std::env::split_paths(&path)
        .flat_map(|dir| crate::platform::program_files(&dir, bin.as_os_str()))
        .find(|p| crate::platform::runs(p))
        .and_then(|p| std::fs::canonicalize(p).ok())
}

#[cfg(target_os = "macos")]
mod imp {
    use super::Walls;
    use std::io;
    use std::path::Path;

    /// The system's sandbox program; a path of its own so a `PATH` cannot put another in its place.
    const SANDBOX_EXEC: &str = "/usr/bin/sandbox-exec";

    /// What the hidden folders keep: what a file holds and what a folder lists, and every change. Names and
    /// attributes stay visible, so a path down to an open folder can be followed.
    const KEPT_READS: &str = "file-read-data file-read-xattr";

    /// A later rule wins over an earlier one only for the operations it names: a wider name (`file-read*`) does not
    /// undo a narrower one denied before it, so the folders opened again name the same reads.
    pub(super) fn profile(walls: &Walls) -> String {
        let list = |prefix: &str, n: usize| (0..n).map(|i| format!(" (subpath (param \"{prefix}{i}\"))")).collect::<String>();
        let mut p = String::from("(version 1)\n(allow default)\n");
        if !walls.hidden.is_empty() {
            p += &format!("(deny {KEPT_READS} file-write*{})\n", list("HIDDEN_", walls.hidden.len()));
            // The rules match a path as it is when it is used: a folder above a hidden one that was moved or removed
            // would carry it out from under its rule, so those folders themselves stay as they are.
            let above = crate::seatbelt::above(&walls.hidden).len();
            if above > 0 {
                p += &format!("(deny file-write*{})\n", (0..above).map(|i| format!(" (literal (param \"ABOVE_{i}\"))")).collect::<String>());
            }
        }
        if !walls.readable.is_empty() {
            p += &format!("(allow file-read* {KEPT_READS}{})\n", list("READABLE_", walls.readable.len()));
        }
        if !walls.open.is_empty() {
            p += &format!("(allow file-read* {KEPT_READS} file-write*{})\n", list("OPEN_", walls.open.len()));
        }
        p
    }

    pub(super) fn available() -> io::Result<()> {
        std::fs::metadata(SANDBOX_EXEC).map(drop)
    }

    pub(super) fn command(bin: &Path, walls: &Walls) -> io::Result<tokio::process::Command> {
        let program = super::program(bin).ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, format!("{} was not found", bin.display())))?;
        let mut cmd = tokio::process::Command::new(SANDBOX_EXEC);
        cmd.arg("-p").arg(profile(walls));
        // Given as parameters rather than written into the profile, so no path needs quoting there.
        let above = crate::seatbelt::above(&walls.hidden);
        let params = [("HIDDEN_", &walls.hidden), ("ABOVE_", &above), ("READABLE_", &walls.readable), ("OPEN_", &walls.open)];
        for (prefix, paths) in params {
            for (i, p) in paths.iter().enumerate() {
                let mut d = std::ffi::OsString::from(format!("-D{prefix}{i}="));
                d.push(p);
                cmd.arg(d);
            }
        }
        cmd.arg("--").arg(program);
        Ok(cmd)
    }
}

#[cfg(target_os = "linux")]
mod imp {
    use super::Walls;
    use std::collections::HashSet;
    use std::io;
    use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
    use std::os::unix::ffi::OsStrExt;
    use std::path::{Path, PathBuf};

    // From the kernel's `linux/landlock.h`.
    const CREATE_RULESET_VERSION: u32 = 1;
    const RULE_PATH_BENEATH: libc::c_int = 1;
    const EXECUTE: u64 = 1 << 0;
    const WRITE_FILE: u64 = 1 << 1;
    const READ_FILE: u64 = 1 << 2;
    const READ_DIR: u64 = 1 << 3;
    /// Every right of the first version, from running a program to making a link.
    const ABI_1: u64 = (1 << 13) - 1;
    /// Moving or linking a file into another folder (version 2). Without it handled, Landlock refuses every such move.
    const REFER: u64 = 1 << 13;
    /// Cutting a file short (version 3).
    const TRUNCATE: u64 = 1 << 14;
    /// The rights a rule on a file rather than a folder may hold.
    const FILE_RIGHTS: u64 = EXECUTE | WRITE_FILE | READ_FILE | TRUNCATE;

    #[repr(C)]
    struct RulesetAttr {
        handled_access_fs: u64,
        handled_access_net: u64,
        scoped: u64,
    }

    #[repr(C, packed)]
    struct PathBeneathAttr {
        allowed_access: u64,
        parent_fd: i32,
    }

    /// The file rights this kernel's Landlock knows, or why there is none.
    fn handled() -> io::Result<u64> {
        // SAFETY: the version query reads no memory.
        let abi = unsafe { libc::syscall(libc::SYS_landlock_create_ruleset, std::ptr::null::<RulesetAttr>(), 0usize, CREATE_RULESET_VERSION) };
        if abi < 1 {
            let e = io::Error::last_os_error();
            return Err(io::Error::new(e.kind(), format!("Landlock is not available on this system ({e}); an agent the walls are for is not started without it")));
        }
        Ok(match abi {
            1 => ABI_1,
            2 => ABI_1 | REFER,
            _ => ABI_1 | REFER | TRUNCATE,
        })
    }

    fn create(handled: u64) -> io::Result<OwnedFd> {
        // Only the first field is given: the kernel takes the size and treats the rest as not handled.
        let attr = RulesetAttr { handled_access_fs: handled, handled_access_net: 0, scoped: 0 };
        let size = std::mem::size_of::<u64>();
        // SAFETY: `attr` outlives the call and `size` does not pass its end.
        let fd = unsafe { libc::syscall(libc::SYS_landlock_create_ruleset, &attr as *const RulesetAttr, size, 0u32) };
        if fd < 0 {
            return Err(io::Error::last_os_error());
        }
        // SAFETY: the kernel just gave this descriptor, close-on-exec, and nothing else owns it.
        Ok(unsafe { OwnedFd::from_raw_fd(fd as i32) })
    }

    /// Lets the process under `ruleset` use `path` and what is beneath it with `rights`, those a file may have when
    /// it is not a folder. A path that is gone by now is passed over.
    fn allow(ruleset: &OwnedFd, path: &Path, rights: u64) -> io::Result<()> {
        let c = std::ffi::CString::new(path.as_os_str().as_bytes()).map_err(|e| io::Error::new(io::ErrorKind::InvalidInput, e))?;
        // SAFETY: `c` is a valid C string for the call.
        let fd = unsafe { libc::open(c.as_ptr(), libc::O_PATH | libc::O_CLOEXEC) };
        if fd < 0 {
            let e = io::Error::last_os_error();
            return if e.kind() == io::ErrorKind::NotFound { Ok(()) } else { Err(e) };
        }
        // SAFETY: just opened, owned here.
        let fd = unsafe { OwnedFd::from_raw_fd(fd) };
        let rights = if path.is_dir() { rights } else { rights & FILE_RIGHTS };
        let attr = PathBeneathAttr { allowed_access: rights, parent_fd: fd.as_raw_fd() };
        // SAFETY: `attr` outlives the call.
        let r = unsafe { libc::syscall(libc::SYS_landlock_add_rule, ruleset.as_raw_fd(), RULE_PATH_BENEATH, &attr as *const PathBeneathAttr, 0u32) };
        if r != 0 {
            return Err(io::Error::other(format!("cannot open {} to the agent: {}", path.display(), io::Error::last_os_error())));
        }
        Ok(())
    }

    /// Everything beside the paths from the root down to the hidden folders: the whole system but those folders.
    pub(super) fn around(hidden: &[PathBuf]) -> Vec<PathBuf> {
        let hidden: HashSet<&Path> = hidden.iter().map(PathBuf::as_path).collect();
        let above: HashSet<&Path> = hidden.iter().flat_map(|h| h.ancestors().skip(1)).collect();
        let mut out = vec![];
        for dir in &above {
            let Ok(entries) = std::fs::read_dir(dir) else { continue };
            for entry in entries.flatten() {
                let p = entry.path();
                if above.contains(p.as_path()) || hidden.contains(p.as_path()) {
                    continue;
                }
                // A link is followed when it is opened, and could lead into a hidden folder.
                if entry.file_type().is_ok_and(|t| t.is_symlink()) {
                    continue;
                }
                out.push(p);
            }
        }
        out.sort();
        out
    }

    pub(super) fn available() -> io::Result<()> {
        handled().map(drop)
    }

    pub(super) fn command(bin: &Path, walls: &Walls) -> io::Result<tokio::process::Command> {
        let handled = handled()?;
        let ruleset = create(handled)?;
        let outside = if walls.hidden.is_empty() { vec![PathBuf::from("/")] } else { around(&walls.hidden) };
        for p in &outside {
            // One that cannot be opened stays closed, which keeps the walls whole; the chat's own folders below must open.
            if let Err(e) = allow(&ruleset, p, handled) {
                tracing::debug!(path = %p.display(), "left closed to the agent: {e}");
            }
        }
        for p in &walls.readable {
            allow(&ruleset, p, handled & (EXECUTE | READ_FILE | READ_DIR))?;
        }
        for p in &walls.open {
            allow(&ruleset, p, handled)?;
        }
        let mut cmd = crate::platform::command(bin);
        // SAFETY: between fork and exec only `prctl` and the restricting call run; neither allocates nor locks.
        unsafe {
            cmd.pre_exec(move || {
                // No program run from here on gains a privilege (the kernel asks this before it lets walls go up).
                if libc::prctl(libc::PR_SET_NO_NEW_PRIVS, 1, 0, 0, 0) != 0 {
                    return Err(io::Error::last_os_error());
                }
                if libc::syscall(libc::SYS_landlock_restrict_self, ruleset.as_raw_fd(), 0u32) != 0 {
                    return Err(io::Error::last_os_error());
                }
                Ok(())
            });
        }
        Ok(cmd)
    }
}

#[cfg(not(any(target_os = "linux", target_os = "macos")))]
mod imp {
    use super::Walls;
    use std::io;
    use std::path::Path;

    pub(super) fn available() -> io::Result<()> {
        Err(io::Error::new(io::ErrorKind::Unsupported, "this system has no sandbox of its own for an agent"))
    }

    pub(super) fn command(_: &Path, _: &Walls) -> io::Result<tokio::process::Command> {
        Err(io::Error::new(io::ErrorKind::Unsupported, "this system has no sandbox to keep an agent out of the server's data"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_home_inside_the_hidden_data_is_one_of_the_chats_own() {
        let private = Path::new("/data/private/c");
        let hidden = [PathBuf::from("/data")];
        assert_eq!(moved_home(&hidden, Some("/data".as_ref()), private), Some(private.join("home")), "the container's home");
        assert_eq!(moved_home(&hidden, Some("/home/me".as_ref()), private), None);
        assert_eq!(moved_home(&[], Some("/data".as_ref()), private), None);
        assert!(hides(&hidden, Path::new("/data/.codex/auth.json")) && !hides(&hidden, Path::new("/home/me/.codex")));
    }

    #[test]
    fn a_folder_around_a_hidden_one_is_never_opened() {
        let dir = tempfile::tempdir().unwrap();
        let root = std::fs::canonicalize(dir.path()).unwrap();
        let (data, own) = (root.join("share/data"), root.join("share/data/own"));
        std::fs::create_dir_all(&own).unwrap();
        let walls = Walls { hidden: vec![data.clone()], open: vec![root.clone(), own.clone()], readable: vec![root.join("share"), data] }.real();
        assert_eq!((walls.open, walls.readable), (vec![own], vec![]));
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn on_linux_everything_but_the_hidden_folder_is_opened() {
        let dir = tempfile::tempdir().unwrap();
        let root = std::fs::canonicalize(dir.path()).unwrap();
        for d in ["data/private/chat", "beside", "data2"] {
            std::fs::create_dir_all(root.join(d)).unwrap();
        }
        std::os::unix::fs::symlink(root.join("data"), root.join("link")).unwrap();
        let around = imp::around(&[root.join("data")]);
        assert!(around.contains(&root.join("beside")) && around.contains(&root.join("data2")), "{around:?}");
        assert!(!around.iter().any(|p| p.starts_with(root.join("data"))), "{around:?}");
        assert!(!around.contains(&root.join("link")), "a link into the hidden folder is not opened");
        assert!(!around.contains(&root) && !around.iter().any(|p| root.starts_with(p)), "nothing above it is opened whole");
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn on_macos_the_open_folders_come_after_the_hidden_ones() {
        let walls = Walls { hidden: vec!["/a/d".into()], open: vec!["/a/d/w".into()], readable: vec!["/a/d/r".into()] };
        let p = imp::profile(&walls);
        let (hide, read, open) = (p.find("HIDDEN_0").unwrap(), p.find("READABLE_0").unwrap(), p.find("OPEN_0").unwrap());
        assert!(hide < read && read < open, "{p}");
        assert!(p.contains("(deny file-read-data file-read-xattr file-write*"), "{p}");
        assert!(p.contains("(deny file-write* (literal (param \"ABOVE_0\")))"), "the folder above the hidden one stays where it is: {p}");
    }

    #[test]
    fn a_program_is_found_on_the_path_with_links_followed() {
        if cfg!(unix) {
            assert_eq!(program(Path::new("sh")).map(|p| p.is_absolute()), Some(true));
        }
        assert_eq!(program(Path::new("/nonexistent/codezal")), None);
    }
}
