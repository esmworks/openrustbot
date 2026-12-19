//! The local server's process as the desktop app sees it: whether it runs, which program it runs, and asking it to
//! stop or ending it. Unix answers through `ps` and `kill`. Windows answers through its process calls, as a program
//! run from a windowed app would open a console window for each look.

use std::process::Command;

/// Whether `pid` runs (a zombie, ended but not yet read by its parent, does not).
#[cfg(unix)]
pub fn alive(pid: u32) -> bool {
    let Ok(out) = Command::new("ps").args(["-o", "stat=", "-p", &pid.to_string()]).output() else { return false };
    let stat = String::from_utf8_lossy(&out.stdout);
    !stat.trim().is_empty() && !stat.trim_start().starts_with('Z')
}

/// The file name of the program `pid` runs, without `.exe`. Linux cuts the command name `ps` shows to 15
/// characters, too short for the server's, so there it is read from the program file the process runs.
#[cfg(target_os = "linux")]
pub fn program_name(pid: u32) -> Option<String> {
    let exe = std::fs::read_link(format!("/proc/{pid}/exe")).ok()?;
    let name = exe.file_name()?.to_str()?;
    // A program file replaced while it runs, as by an update, is shown with this suffix; the process still runs it.
    Some(name.strip_suffix(" (deleted)").unwrap_or(name).to_owned())
}

#[cfg(all(unix, not(target_os = "linux")))]
pub fn program_name(pid: u32) -> Option<String> {
    let out = Command::new("ps").args(["-o", "comm=", "-p", &pid.to_string()]).output().ok()?;
    let name = String::from_utf8_lossy(&out.stdout);
    Some(std::path::Path::new(name.trim()).file_name()?.to_string_lossy().into_owned())
}

/// Asks the server `pid` to stop, as Ctrl-C would: it closes its agents and saves running turns.
#[cfg(unix)]
pub fn stop(pid: u32) {
    let _ = Command::new("kill").arg("-TERM").arg(pid.to_string()).status();
}

/// Ends `pid` at once.
#[cfg(unix)]
pub fn kill(pid: u32) {
    let _ = Command::new("kill").arg("-KILL").arg(pid.to_string()).status();
}

/// Ends the browsers a killed server left running with their profiles in `browsers` (`<data>/browsers`). The server
/// starts each in a process group of its own and ends it as it stops; killed, it cannot, and a browser left running
/// holds its profile, so the next server could not open that bot's browser again.
#[cfg(unix)]
pub fn end_browsers(browsers: &std::path::Path) {
    let Ok(out) = Command::new("ps").args(["-ww", "-A", "-o", "pid=,args="]).output() else { return };
    for pid in browsers_in(&String::from_utf8_lossy(&out.stdout), browsers) {
        kill(pid);
    }
}

/// The pids in `ps` lines of programs run on a profile in `browsers`.
#[cfg(unix)]
fn browsers_in(ps: &str, browsers: &std::path::Path) -> Vec<u32> {
    // With the separator, so a folder that only starts with the same name is not taken for it.
    let flag = format!("--user-data-dir={}{}", browsers.display(), std::path::MAIN_SEPARATOR);
    ps.lines().filter(|line| line.contains(&flag)).filter_map(|line| line.split_whitespace().next()?.parse().ok()).collect()
}

/// Lets `command` run on after this app, and on Windows without a console window of its own.
pub fn detach(command: &mut Command) {
    #[cfg(unix)]
    std::os::unix::process::CommandExt::process_group(command, 0);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        use windows_sys::Win32::System::Threading::{CREATE_NEW_PROCESS_GROUP, CREATE_NO_WINDOW};
        command.creation_flags(CREATE_NO_WINDOW | CREATE_NEW_PROCESS_GROUP);
    }
}

#[cfg(windows)]
mod windows {
    use windows_sys::Win32::Foundation::{CloseHandle, HANDLE, STILL_ACTIVE};
    use windows_sys::Win32::System::Threading::{
        GetExitCodeProcess, OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_TERMINATE,
        QueryFullProcessImageNameW, TerminateProcess,
    };

    /// A process opened with some rights, closed when dropped.
    struct Process(HANDLE);

    impl Process {
        fn open(pid: u32, rights: u32) -> Option<Process> {
            let handle = unsafe { OpenProcess(rights, 0, pid) };
            (!handle.is_null()).then_some(Process(handle))
        }
    }

    impl Drop for Process {
        fn drop(&mut self) {
            unsafe { CloseHandle(self.0) };
        }
    }

    pub fn alive(pid: u32) -> bool {
        let Some(process) = Process::open(pid, PROCESS_QUERY_LIMITED_INFORMATION) else { return false };
        let mut code = 0u32;
        unsafe { GetExitCodeProcess(process.0, &mut code) != 0 && code == STILL_ACTIVE as u32 }
    }

    pub fn program_name(pid: u32) -> Option<String> {
        let process = Process::open(pid, PROCESS_QUERY_LIMITED_INFORMATION)?;
        let mut buf = vec![0u16; 1024];
        let mut len = buf.len() as u32;
        if unsafe { QueryFullProcessImageNameW(process.0, PROCESS_NAME_WIN32, buf.as_mut_ptr(), &mut len) } == 0 {
            return None;
        }
        let path = std::path::PathBuf::from(String::from_utf16_lossy(&buf[..len as usize]));
        Some(path.file_stem()?.to_string_lossy().into_owned())
    }

    pub fn stop(pid: u32) {
        let _ = std::fs::write(protocol::stop_request_file(pid), b"");
    }

    pub fn kill(pid: u32) {
        if let Some(process) = Process::open(pid, PROCESS_TERMINATE) {
            unsafe { TerminateProcess(process.0, 1) };
        }
    }

    /// Windows shows no other process's arguments to a plain call, so the browsers are not found here.
    pub fn end_browsers(_browsers: &std::path::Path) {}
}

#[cfg(windows)]
pub use windows::{alive, end_browsers, kill, program_name, stop};

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    #[test]
    fn the_browsers_of_the_folder_are_found_by_their_profile() {
        let browsers = std::path::Path::new("/data/x/browsers");
        let ps = "  101 /opt/chrome --headless --user-data-dir=/data/x/browsers/bot1 about:blank\n\
                  102 /opt/chrome --type=renderer --user-data-dir=/data/x/browsers/look-9\n\
                  103 /opt/chrome --user-data-dir=/data/x/browsers2/bot1\n\
                  104 /usr/bin/vim notes.txt\n";
        assert_eq!(browsers_in(ps, browsers), vec![101, 102]);
    }
}
