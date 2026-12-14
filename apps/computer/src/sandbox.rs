//! One bot's computer: a bubblewrap sandbox where the bot is root over a read-only copy of this image (or, on a
//! machine without Docker, of the desktop's file system unpacked in `ORB_COMPUTER_ROOT`), with its own
//! `/root` (its volume), `/tmp`, `/run`, processes, host name and network. The network is given from outside by pasta,
//! attached to the sandbox once it exists, with no port of the sandbox reachable from anywhere and no way to this
//! container's own ports: another bot cannot reach this one's browser on its `127.0.0.1`. Commands are run in it with
//! nsenter, as `docker exec` would.
//!
//! bubblewrap is started first and pasta attached after it, not pasta first: bubblewrap does not start inside the user
//! namespace pasta makes.

use anyhow::{Context, bail};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;
use tokio::process::{Child, Command};

use crate::exit::Door;

/// What a computer's processes see, whatever the service's own environment holds.
const BASE_ENV: &[(&str, &str)] = &[
    ("PATH", "/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin"),
    ("HOME", "/root"),
    ("USER", "root"),
    ("TERM", "xterm-256color"),
    ("DISPLAY", ":1"),
    ("XDG_RUNTIME_DIR", "/run/orb/xdg"),
    ("LANG", "en_US.UTF-8"),
    ("ORB_GEOMETRY", "1280x800"),
];

/// The name server a sandbox asks: pasta takes what goes to it to this container's own. That one is often Docker's
/// at 127.0.0.11, which inside a sandbox would be the sandbox's own loopback.
pub const DNS: &str = "169.254.1.53";

/// How long the sandbox waits for its network before its desktop starts anyway.
const NETWORK_WAIT_TENTHS: u32 = 100;

/// The environment of a computer: the base, then what the server gave when it made it (language, time zone).
pub fn environment(given: &[(String, String)]) -> Vec<(String, String)> {
    let mut env: Vec<(String, String)> = BASE_ENV.iter().map(|(k, v)| ((*k).to_owned(), (*v).to_owned())).collect();
    for (k, v) in given {
        match env.iter_mut().find(|(have, _)| have == k) {
            Some(slot) => slot.1 = v.clone(),
            None => env.push((k.clone(), v.clone())),
        }
    }
    env
}

/// bubblewrap's arguments. The sandbox's `/` is `root` when one is given, else this service's own `/`, the image.
/// Over the image, `/data`, this service's own folder with every bot's files, is hidden under an empty one; a root of
/// its own does not hold it. Only this bot's home is bound, at `/root`.
pub fn bwrap_args(home: &Path, data: &Path, root: Option<&Path>, resolv: &Path, env: &[(String, String)], command: &[String]) -> Vec<String> {
    let mut args: Vec<String> = [
        "--unshare-user", "--uid", "0", "--gid", "0", "--unshare-pid", "--unshare-ipc", "--unshare-net", "--unshare-uts",
        "--hostname", "computer", "--die-with-parent", "--new-session", "--clearenv",
    ]
    .iter()
    .map(|s| (*s).to_owned())
    .collect();
    args.extend(["--ro-bind".into(), root.map_or_else(|| "/".to_owned(), |r| r.display().to_string()), "/".into()]);
    args.extend(
        ["--dev", "/dev", "--proc", "/proc", "--tmpfs", "/tmp", "--tmpfs", "/run", "--tmpfs", "/home"].iter().map(|s| (*s).to_owned()),
    );
    if root.is_none() {
        args.extend(["--tmpfs".into(), data.display().to_string()]);
    }
    args.extend(["--bind".into(), home.display().to_string(), "/root".into()]);
    args.extend(["--ro-bind".into(), resolv.display().to_string(), "/etc/resolv.conf".into()]);
    for (k, v) in env {
        args.extend(["--setenv".into(), k.clone(), v.clone()]);
    }
    args.extend(["--info-fd".into(), "3".into(), "--chdir".into(), "/root".into(), "--".into()]);
    // The desktop waits for the network pasta brings, a little, so its browser does not start without one.
    args.extend(["/bin/sh".into(), "-c".into(), WAIT_THEN_RUN.replace("TENTHS", &NETWORK_WAIT_TENTHS.to_string()), "sh".into()]);
    args.extend(command.iter().cloned());
    args
}

const WAIT_THEN_RUN: &str = r#"i=0
until ip -brief addr show eth0 2>/dev/null | grep -q '[0-9]\.'; do
  i=$((i + 1)); [ "$i" -gt TENTHS ] && { echo "the network did not come" >&2; break; }; sleep 0.1
done
exec "$@""#;

/// pasta, in the foreground, giving the sandbox whose first process is `pid` a network: no port forwarded into it, and
/// the gateway not mapped to this container, whose own services are no sandbox's business. Only `door`, the port of
/// this computer's own browser proxy (see `exit`), is carried out from the sandbox's loopback to this container's.
pub fn pasta_args(pid: u32, door: Option<u16>) -> Vec<String> {
    let out = door.map_or_else(|| "none".to_owned(), |p| p.to_string());
    ["--config-net", "--quiet", "--foreground", "-t", "none", "-u", "none", "-T", &out, "-U", "none", "--no-map-gw", "--dns-forward", DNS]
        .iter()
        .map(|s| (*s).to_owned())
        .chain([pid.to_string()])
        .collect()
}

/// nsenter's arguments for a command inside the sandbox: every namespace bubblewrap made, its root and folder, then
/// `env` with the computer's environment, the command's own variables and its folder.
pub fn exec_args(pid: u32, env: &[(String, String)], extra: &[(String, String)], dir: Option<&str>, command: &[String]) -> Vec<String> {
    let mut args: Vec<String> = ["--preserve-credentials", "-U", "-m", "-n", "-p", "-i", "-u", "-r", "-w", "-t"]
        .iter()
        .map(|s| (*s).to_owned())
        .collect();
    args.extend([pid.to_string(), "--".into(), "/usr/bin/env".into(), "-i".into()]);
    if let Some(dir) = dir {
        args.extend(["-C".into(), dir.to_owned()]);
    }
    for (k, v) in environment(&[env, extra].concat()) {
        args.push(format!("{k}={v}"));
    }
    // `env` would take a first word with `=` in it for one more variable.
    if command.first().is_some_and(|c| c.contains('=')) {
        args.extend(["/bin/sh".into(), "-c".into(), "exec \"$@\"".into(), "sh".into()]);
    }
    args.extend(command.iter().cloned());
    args
}

/// A running computer.
pub struct Sandbox {
    /// The sandbox's first process, as this service sees it: what nsenter and pasta are pointed at.
    pub pid: u32,
    pub env: Vec<(String, String)>,
    bwrap: Child,
    pasta: Child,
    /// The browser's proxy, open while the computer runs.
    _door: Option<Door>,
}

impl Sandbox {
    /// Starts the bot's sandbox with its desktop, and gives it its network. `root` is the desktop's file system when
    /// it is not this service's own (see [`bwrap_args`]).
    pub async fn start(
        data: &Path,
        root: Option<&Path>,
        name: &str,
        home: &Path,
        env: Vec<(String, String)>,
        command: &[String],
        door: Option<Door>,
    ) -> anyhow::Result<Sandbox> {
        std::fs::create_dir_all(home).with_context(|| format!("{} cannot be made", home.display()))?;
        let run_dir = &data.join("run");
        std::fs::create_dir_all(run_dir)?;
        let info = run_dir.join(format!("{name}.info"));
        let log = run_dir.join(format!("{name}.log"));
        let _ = std::fs::remove_file(&info);
        let resolv = run_dir.join("resolv.conf");
        std::fs::write(&resolv, format!("nameserver {DNS}\n"))?;
        let args = bwrap_args(home, data, root, &resolv, &env, command);
        // bubblewrap writes the sandbox's first process to descriptor 3; the shell opens it on a file of this service's.
        let mut bwrap = Command::new("/bin/sh");
        bwrap
            .args(["-c", "exec bwrap \"$@\" 3>\"$INFO\"", "sh"])
            .args(&args)
            .env_clear()
            .env("INFO", &info)
            .env("PATH", "/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin")
            .stdin(Stdio::null())
            .stdout(std::fs::File::create(&log)?)
            .stderr(std::fs::File::options().append(true).open(&log)?)
            .kill_on_drop(true);
        let mut bwrap = bwrap.spawn().context("bubblewrap cannot be started")?;
        let pid = match wait_for_pid(&info, &mut bwrap).await {
            Ok(pid) => pid,
            Err(e) => {
                let _ = bwrap.kill().await;
                bail!("{e:#}: {}", tail(&log));
            }
        };
        let mut door = door;
        let pasta = match pasta(pid, door.as_ref().map(|d| d.port)).await {
            Ok(p) => Ok(p),
            // The proxy's port is the one thing more than before: without it the browser goes out directly, as it
            // did, rather than the computer not starting (its `orb-browser` uses the proxy only when it answers).
            Err(_) if door.is_some() => {
                door = None;
                pasta(pid, None).await
            }
            Err(e) => Err(e),
        };
        let pasta = match pasta {
            Ok(p) => p,
            Err(e) => {
                let _ = bwrap.kill().await;
                // pasta fails when the sandbox it was pointed at is gone: what ended it is in bubblewrap's log.
                bail!("{e} / {}", tail(&log));
            }
        };
        Ok(Sandbox { pid, env, bwrap, pasta, _door: door })
    }

    pub fn running(&mut self) -> bool {
        matches!(self.bwrap.try_wait(), Ok(None))
    }

    /// Asks the sandbox's processes to end, then ends them after `grace`.
    pub async fn stop(mut self, grace: Duration) {
        let _ = Command::new("kill").args(["-TERM", &self.pid.to_string()]).status().await;
        if tokio::time::timeout(grace, self.bwrap.wait()).await.is_err() {
            let _ = self.bwrap.kill().await;
        }
        let _ = self.pasta.kill().await;
    }
}

/// Starts pasta for the sandbox whose first process is `pid`; an error when it ends at once.
async fn pasta(pid: u32, door: Option<u16>) -> anyhow::Result<Child> {
    let mut pasta = Command::new("pasta");
    pasta.args(pasta_args(pid, door)).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::piped()).kill_on_drop(true);
    let mut pasta = pasta.spawn().map_err(|e| anyhow::anyhow!("pasta cannot be started: {e}"))?;
    // pasta that cannot reach the sandbox ends at once; one that stays is serving it.
    tokio::time::sleep(Duration::from_millis(300)).await;
    if let Ok(Some(status)) = pasta.try_wait() {
        let mut said = String::new();
        if let Some(mut err) = pasta.stderr.take() {
            use tokio::io::AsyncReadExt;
            let _ = err.read_to_string(&mut said).await;
        }
        bail!("the computer's network did not start ({status}): {}", said.trim());
    }
    Ok(pasta)
}

async fn wait_for_pid(info: &Path, bwrap: &mut Child) -> anyhow::Result<u32> {
    for _ in 0..100 {
        if let Ok(text) = std::fs::read_to_string(info)
            && let Some(pid) = child_pid(&text)
        {
            return Ok(pid);
        }
        if let Ok(Some(status)) = bwrap.try_wait() {
            bail!("the sandbox ended at once ({status})");
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    bail!("the sandbox did not start in 5 seconds")
}

/// The first process's id in bubblewrap's `--info-fd` JSON.
pub fn child_pid(info: &str) -> Option<u32> {
    let v: serde_json::Value = serde_json::from_str(info.trim()).ok()?;
    v.get("child-pid")?.as_u64().and_then(|p| u32::try_from(p).ok())
}

fn tail(log: &Path) -> String {
    let text = std::fs::read_to_string(log).unwrap_or_default();
    let lines: Vec<&str> = text.lines().rev().take(5).collect();
    lines.into_iter().rev().collect::<Vec<_>>().join(" / ")
}

/// Whether sandboxes can start here, found by starting one the way a computer starts, with its own network, and
/// running a command in it: a host may let bubblewrap make a user namespace and still refuse a step after it (a host
/// name, joining the namespaces). Asked once, at start; the answer is what `version` gives, so a server reads a host
/// where they cannot start as one without computers.
pub async fn self_check(data: &Path, root: Option<&Path>) -> Result<(), String> {
    if !Path::new("/dev/net/tun").exists() {
        return Err("/dev/net/tun is not in the computer service's container".into());
    }
    if let Some(root) = root {
        root_problem(root)?;
    }
    // A name no container can have, so the trial cannot meet a bot's computer.
    let home = data.join(".self-check-home");
    let result = try_a_sandbox(data, root, &home).await;
    let _ = std::fs::remove_dir_all(&home);
    result
}

/// What keeps `root` from being a computer's file system. The name server's file is bound over its
/// `/etc/resolv.conf`, which a read-only root must already hold: an image gets it from Docker as it runs, an unpacked
/// one from the installer.
fn root_problem(root: &Path) -> Result<(), String> {
    if !root.join("usr/local/bin/orb-session").is_file() {
        return Err(format!("{} (ORB_COMPUTER_ROOT) holds no desktop's file system", root.display()));
    }
    if !root.join("etc/resolv.conf").is_file() {
        return Err(format!("{} (ORB_COMPUTER_ROOT) has no etc/resolv.conf for the name server's file to cover", root.display()));
    }
    Ok(())
}

async fn try_a_sandbox(data: &Path, root: Option<&Path>, home: &Path) -> Result<(), String> {
    let sandbox = Sandbox::start(data, root, ".self-check", home, environment(&[]), &["sleep".into(), "60".into()], None)
        .await
        .map_err(|e| format!("a sandbox cannot start here (is the container's AppArmor profile one that allows user namespaces, and its seccomp profile the one beside the compose file?): {e:#}"))?;
    let command = ["/bin/sh".to_owned(), "-c".into(), "hostname; i=0; until ip -brief addr show eth0 | grep -q '[0-9]\\.' || [ $i -gt 30 ]; do i=$((i + 1)); sleep 0.1; done; ip -brief addr show eth0".into()];
    let out = Command::new("nsenter")
        .args(exec_args(sandbox.pid, &sandbox.env, &[], None, &command))
        .stdin(Stdio::null())
        .output()
        .await;
    sandbox.stop(Duration::from_secs(1)).await;
    let out = out.map_err(|e| format!("nsenter cannot be started: {e}"))?;
    let said = String::from_utf8_lossy(&out.stdout);
    if !out.status.success() || said.lines().next() != Some("computer") {
        return Err(format!("a command cannot run in a sandbox here: {}{}", said.trim(), String::from_utf8_lossy(&out.stderr).trim()));
    }
    if !said.contains("eth0") {
        return Err("a sandbox gets no network here: pasta did not give it one".into());
    }
    Ok(())
}

pub fn home_of(data: &Path, volume: &str) -> PathBuf {
    data.join("volumes").join(volume)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_sandbox_hides_every_other_bots_files_and_has_its_own_of_everything() {
        let env = environment(&[("LANG".into(), "tr_TR.UTF-8".into()), ("TZ".into(), "Europe/Istanbul".into())]);
        let args = bwrap_args(Path::new("/data/volumes/v"), Path::new("/data"), None, Path::new("/data/run/resolv.conf"), &env, &["/usr/local/bin/orb-session".into()]);
        let line = args.join(" ");
        for part in [
            "--unshare-user --uid 0 --gid 0",
            "--unshare-net",
            "--unshare-pid",
            "--unshare-ipc",
            "--hostname computer",
            "--clearenv",
            "--ro-bind / /",
            "--tmpfs /data --bind /data/volumes/v /root",
            "--ro-bind /data/run/resolv.conf /etc/resolv.conf",
            "--tmpfs /run",
            "--setenv LANG tr_TR.UTF-8",
            "--setenv TZ Europe/Istanbul",
            "sh /usr/local/bin/orb-session",
        ] {
            assert!(line.contains(part), "{part} in {line}");
        }
        assert!(!line.contains("en_US.UTF-8"), "the language given replaces the default");
        let data_hidden = args.iter().position(|a| a == "/data").unwrap();
        let home_bound = args.iter().position(|a| a == "/data/volumes/v").unwrap();
        assert!(data_hidden < home_bound, "the home is bound over the hidden folder, not hidden by it");
    }

    #[test]
    fn a_desktop_unpacked_on_a_machine_without_docker_is_the_sandboxs_root() {
        let data = Path::new("/var/lib/openrustbot-computer/data");
        let args = bwrap_args(&data.join("volumes/v"), data, Some(Path::new("/var/lib/openrustbot-computer/root")), &data.join("run/resolv.conf"), &[], &["true".into()]);
        let line = args.join(" ");
        assert!(line.contains("--ro-bind /var/lib/openrustbot-computer/root / --dev /dev"), "{line}");
        assert!(!line.contains("--ro-bind / /"), "the machine's own files are not the sandbox's: {line}");
        assert!(!line.contains("--tmpfs /var/lib/openrustbot-computer/data"), "the root of its own does not hold the data folder: {line}");
        assert!(line.contains("--bind /var/lib/openrustbot-computer/data/volumes/v /root"), "{line}");
    }

    #[test]
    fn a_root_is_used_only_when_it_holds_the_desktop_and_a_name_server_file() {
        let dir = std::env::temp_dir().join(format!("orb-root-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        assert!(root_problem(&dir).unwrap_err().contains("no desktop"));
        std::fs::create_dir_all(dir.join("usr/local/bin")).unwrap();
        std::fs::write(dir.join("usr/local/bin/orb-session"), "").unwrap();
        assert!(root_problem(&dir).unwrap_err().contains("etc/resolv.conf"));
        std::fs::create_dir_all(dir.join("etc")).unwrap();
        std::fs::write(dir.join("etc/resolv.conf"), "").unwrap();
        assert_eq!(root_problem(&dir), Ok(()));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_command_runs_with_the_computers_environment_its_own_and_its_folder() {
        let env = environment(&[("LANG".into(), "tr_TR.UTF-8".into())]);
        let args = exec_args(42, &env, &[("ORB_RUN".into(), "7".into())], Some("/root"), &["sh".into(), "-lc".into(), "echo hi".into()]);
        let line = args.join(" ");
        assert!(line.starts_with("--preserve-credentials -U -m -n -p -i -u -r -w -t 42 -- /usr/bin/env -i -C /root"), "{line}");
        assert!(line.contains("LANG=tr_TR.UTF-8") && line.contains("ORB_RUN=7") && line.contains("HOME=/root"), "{line}");
        assert!(line.ends_with("sh -lc echo hi"), "{line}");
        let odd = exec_args(1, &env, &[], None, &["A=b".into()]);
        assert_eq!(odd[odd.len() - 5..], ["/bin/sh", "-c", "exec \"$@\"", "sh", "A=b"]);
    }

    #[test]
    fn pasta_forwards_nothing_and_bubblewraps_answer_gives_the_first_process() {
        let args = pasta_args(9, None).join(" ");
        assert!(args.contains("-t none -u none -T none -U none --no-map-gw --dns-forward 169.254.1.53") && args.ends_with(" 9"), "{args}");
        let args = pasta_args(9, Some(40123)).join(" ");
        assert!(args.contains("-t none -u none -T 40123 -U none --no-map-gw"), "only the browser's proxy goes out: {args}");
        assert_eq!(child_pid("{\n \"child-pid\": 10,\n \"net-namespace\": 4026536671\n}"), Some(10));
        assert_eq!(child_pid(""), None);
    }
}
