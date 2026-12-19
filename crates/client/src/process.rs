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
    ps.lines().filter(|line| on_profile_in(line, browsers)).filter_map(|line| line.split_whitespace().next()?.parse().ok()).collect()
}

/// Whether a program's command line runs it on a profile in `browsers`. The folder is matched with its separator, so
/// one that only starts with the same name is not taken for it, and on Windows without regard to case, as Windows
/// reads paths.
fn on_profile_in(command_line: &str, browsers: &std::path::Path) -> bool {
    let flag = format!("--user-data-dir={}{}", browsers.display(), std::path::MAIN_SEPARATOR);
    if cfg!(windows) { command_line.to_lowercase().contains(&flag.to_lowercase()) } else { command_line.contains(&flag) }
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
    use windows_sys::Wdk::System::Threading::{NtQueryInformationProcess, ProcessCommandLineInformation};
    use windows_sys::Win32::Foundation::{CloseHandle, HANDLE, INVALID_HANDLE_VALUE, STILL_ACTIVE, UNICODE_STRING};
    use windows_sys::Win32::System::Diagnostics::ToolHelp::{CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS};
    use windows_sys::Win32::System::Threading::{
        GetExitCodeProcess, OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_TERMINATE,
        QueryFullProcessImageNameW, TerminateProcess,
    };

    /// A process, or a snapshot of them all, opened with some rights, closed when dropped.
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
        let path = std::path::PathBuf::from(String::from_utf16_lossy(buf.get(..len as usize)?));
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

    /// As on Unix: every process whose command line runs it on a profile in `browsers` is ended.
    pub fn end_browsers(browsers: &std::path::Path) {
        for pid in processes() {
            if command_line(pid).is_some_and(|line| super::on_profile_in(&line, browsers)) {
                kill(pid);
            }
        }
    }

    /// The pids of every process that runs now.
    fn processes() -> Vec<u32> {
        let snapshot = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) };
        if snapshot.is_null() || snapshot == INVALID_HANDLE_VALUE {
            return vec![];
        }
        let snapshot = Process(snapshot);
        let mut entry: PROCESSENTRY32W = unsafe { std::mem::zeroed() };
        entry.dwSize = std::mem::size_of::<PROCESSENTRY32W>() as u32;
        let mut pids = vec![];
        let mut more = unsafe { Process32FirstW(snapshot.0, &mut entry) } != 0;
        while more {
            pids.push(entry.th32ProcessID);
            more = unsafe { Process32NextW(snapshot.0, &mut entry) } != 0;
        }
        pids
    }

    /// The command line `pid` was started with, as another process of the same user may read it (Windows 8.1 on).
    fn command_line(pid: u32) -> Option<String> {
        let process = Process::open(pid, PROCESS_QUERY_LIMITED_INFORMATION)?;
        // Asked first with no room, which tells the room it needs.
        let mut len = 0u32;
        unsafe { NtQueryInformationProcess(process.0, ProcessCommandLineInformation, std::ptr::null_mut(), 0, &mut len) };
        let room = len as usize;
        if room < std::mem::size_of::<UNICODE_STRING>() || room > 1 << 20 {
            return None;
        }
        // Of u64s, so the UNICODE_STRING at its start is aligned as its pointer needs.
        let mut buf = vec![0u64; room.div_ceil(8)];
        let status = unsafe { NtQueryInformationProcess(process.0, ProcessCommandLineInformation, buf.as_mut_ptr().cast(), len, &mut len) };
        if status < 0 {
            return None;
        }
        let text = unsafe { buf.as_ptr().cast::<UNICODE_STRING>().read() };
        // The text follows in the same buffer; it is read only when it lies wholly inside it.
        let start = text.Buffer as usize;
        let end = start.checked_add(usize::from(text.Length))?;
        let (base, base_end) = (buf.as_ptr() as usize, buf.as_ptr() as usize + buf.len() * 8);
        if text.Buffer.is_null() || start < base || end > base_end || !start.is_multiple_of(2) {
            return None;
        }
        let chars = unsafe { std::slice::from_raw_parts(text.Buffer.cast_const(), usize::from(text.Length) / 2) };
        Some(String::from_utf16_lossy(chars))
    }
}

#[cfg(windows)]
pub use windows::{alive, end_browsers, kill, program_name, stop};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_browser_is_known_by_its_profile_folder() {
        let data = std::path::Path::new("data");
        let browsers = data.join("browsers");
        let run_on = |profile: std::path::PathBuf| format!("chrome --headless \"--user-data-dir={}\" about:blank", profile.display());
        assert!(on_profile_in(&run_on(browsers.join("bot1")), &browsers));
        assert!(!on_profile_in(&run_on(data.join("browsers2").join("bot1")), &browsers));
        assert!(!on_profile_in("vim notes.txt", &browsers));
    }

    /// A program run on a profile of the folder is found among every process by its command line, and ended.
    #[cfg(windows)]
    #[test]
    fn a_left_browser_is_ended_on_windows() {
        use std::os::windows::process::CommandExt;
        let dir = std::env::temp_dir().join(format!("orb-browsers-{}", std::process::id()));
        let browsers = dir.join("browsers");
        let mut browser = Command::new("cmd")
            .raw_arg(format!("/c ping -n 30 127.0.0.1 >nul & rem --user-data-dir={}", browsers.join("bot1").display()))
            .spawn()
            .unwrap();
        assert!(alive(browser.id()));
        end_browsers(&browsers);
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        while alive(browser.id()) && std::time::Instant::now() < deadline {
            std::thread::sleep(std::time::Duration::from_millis(100));
        }
        assert!(!alive(browser.id()), "the browser it left ends");
        browser.wait().unwrap();
    }

    #[cfg(unix)]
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
