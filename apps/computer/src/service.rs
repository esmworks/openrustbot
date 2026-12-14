//! The computer service: it takes the docker commands the server gives through `orb-docker`, on a Unix socket, and
//! answers them with one sandbox per bot (see `sandbox`). A computer the server made is remembered on disk (its image,
//! volume and environment), so it is started again after this service restarts; its files are its volume's folder.

use crate::args::{self, Command, ExecArgs, RunArgs};
use crate::exit;
use crate::sandbox::{self, Sandbox};
use crate::wire;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::Arc;
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::net::{UnixListener, UnixStream};
use tokio::sync::{Mutex, mpsc};

/// How many computers may run at once unless `ORB_COMPUTER_MAX` says otherwise: they share this container's memory.
pub const DEFAULT_MAX: usize = 4;

/// A computer the server made: what `run` was given.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
struct Made {
    image: String,
    volume: String,
    env: Vec<(String, String)>,
    command: Vec<String>,
}

pub struct Service {
    data: PathBuf,
    max: usize,
    /// Whether sandboxes can start here (see `sandbox::self_check`).
    ready: Result<(), String>,
    running: Mutex<HashMap<String, Sandbox>>,
    /// Where the server is asked whether a computer's browser connection goes through its owner's computer.
    server_door: Option<PathBuf>,
    /// The desktop's file system when it is not this service's own `/` (see `sandbox::bwrap_args`).
    root: Option<PathBuf>,
}

/// What a command answers: its output, its errors and its exit code.
struct Answer {
    out: String,
    err: String,
    code: i32,
}

impl Answer {
    fn ok(out: impl Into<String>) -> Answer {
        Answer { out: out.into(), err: String::new(), code: 0 }
    }
    fn fail(err: impl Into<String>, code: i32) -> Answer {
        let mut err = err.into();
        if !err.ends_with('\n') {
            err.push('\n');
        }
        Answer { out: String::new(), err, code }
    }
    fn no_container(name: &str) -> Answer {
        Answer::fail(format!("Error response from daemon: No such container: {name}"), 1)
    }
}

impl Service {
    pub fn new(data: PathBuf, max: usize, ready: Result<(), String>) -> Service {
        Service { data, max, ready, running: Mutex::new(HashMap::new()), server_door: None, root: None }
    }

    /// Runs the computers over the desktop's file system in `root`, on a machine without Docker.
    pub fn with_root(mut self, root: Option<PathBuf>) -> Service {
        self.root = root;
        self
    }

    /// Asks the server at `door` about each of the computers' browser connections (see `exit`).
    pub fn with_server_door(mut self, door: PathBuf) -> Service {
        self.server_door = Some(door);
        self
    }

    fn made_path(&self, name: &str) -> PathBuf {
        self.data.join("computers").join(format!("{name}.json"))
    }

    fn made(&self, name: &str) -> Option<Made> {
        serde_json::from_slice(&std::fs::read(self.made_path(name)).ok()?).ok()
    }

    fn remember(&self, name: &str, made: &Made) -> std::io::Result<()> {
        std::fs::create_dir_all(self.data.join("computers"))?;
        let path = self.made_path(name);
        let tmp = path.with_extension("tmp");
        std::fs::write(&tmp, serde_json::to_vec(made)?)?;
        std::fs::rename(tmp, path)
    }

    async fn is_running(&self, name: &str) -> bool {
        let mut running = self.running.lock().await;
        let alive = running.get_mut(name).is_some_and(Sandbox::running);
        if !alive {
            running.remove(name);
        }
        alive
    }

    async fn start(&self, name: &str, made: &Made) -> Answer {
        if let Err(why) = &self.ready {
            return Answer::fail(format!("Error response from daemon: computers cannot start here: {why}"), 125);
        }
        let mut running = self.running.lock().await;
        running.retain(|_, s| s.running());
        if running.contains_key(name) {
            return Answer::ok("");
        }
        if running.len() >= self.max {
            return Answer::fail(
                format!(
                    "Error response from daemon: this server runs at most {} computers at once; another goes to sleep when it is left unused, then this one can start",
                    self.max
                ),
                125,
            );
        }
        let home = sandbox::home_of(&self.data, &made.volume);
        let mut env = sandbox::environment(&made.env);
        // The clock goes with the way out, which may have changed since the computer was made.
        if let Some(server) = &self.server_door
            && let Some(zone) = exit::zone(server, name).await
        {
            env.retain(|(k, _)| k != "TZ");
            env.push(("TZ".to_owned(), zone));
        }
        let door = exit::door(name, self.server_door.clone()).await;
        if let Some(door) = &door {
            env.push((exit::PROXY_ENV.to_owned(), door.address()));
        }
        let command = if made.command.is_empty() { vec!["/usr/local/bin/orb-session".to_owned()] } else { made.command.clone() };
        match Sandbox::start(&self.data, self.root.as_deref(), name, &home, env, &command, door).await {
            Ok(s) => {
                running.insert(name.to_owned(), s);
                Answer::ok("")
            }
            Err(e) => Answer::fail(format!("Error response from daemon: the computer did not start: {e:#}"), 125),
        }
    }

    async fn stop(&self, name: &str, grace: Duration) {
        let taken = self.running.lock().await.remove(name);
        if let Some(s) = taken {
            s.stop(grace).await;
        }
    }

    /// Every command but `exec`, which streams.
    async fn answer(&self, command: Command) -> Answer {
        match command {
            Command::Version => match &self.ready {
                Ok(()) => Answer::ok("orb-computer\n"),
                Err(why) => Answer::fail(format!("Cannot use the computer service: {why}"), 1),
            },
            Command::Build => Answer::fail("The computer service has its desktop built in; it builds no image.", 1),
            Command::ImageInspect { format, image } => {
                if !args::ours(&image) {
                    return Answer::fail(format!("Error response from daemon: No such image: {image}"), 1);
                }
                if format.contains(".Id") {
                    Answer::ok(format!("sha256:{}\n", args::IMAGE_NAME))
                } else if format.contains("openrustbot.desktop") {
                    Answer::ok("1\n")
                } else {
                    Answer::fail(format!("image inspect --format {format} is not answered here"), 1)
                }
            }
            Command::Inspect { format, name } => match self.made(&name) {
                Some(made) => Answer::ok(format!("{}\n", args::fill_container(&format, self.is_running(&name).await, &made.image))),
                None => Answer::no_container(&name),
            },
            Command::Run(run) => self.run(run).await,
            Command::Start { name } => match self.made(&name) {
                Some(made) => self.start(&name, &made).await,
                None => Answer::no_container(&name),
            },
            Command::Stop { name, seconds } => {
                if self.made(&name).is_none() {
                    return Answer::no_container(&name);
                }
                self.stop(&name, Duration::from_secs(seconds.min(30))).await;
                Answer::ok(format!("{name}\n"))
            }
            Command::Remove { name } => {
                if self.made(&name).is_none() {
                    return Answer::no_container(&name);
                }
                self.stop(&name, Duration::ZERO).await;
                let _ = std::fs::remove_file(self.made_path(&name));
                Answer::ok(format!("{name}\n"))
            }
            Command::VolumeRemove { volume } => {
                let home = sandbox::home_of(&self.data, &volume);
                match tokio::fs::remove_dir_all(&home).await {
                    Ok(()) => Answer::ok(format!("{volume}\n")),
                    Err(e) if e.kind() == std::io::ErrorKind::NotFound => Answer::ok(format!("{volume}\n")),
                    Err(e) => Answer::fail(format!("Error response from daemon: the volume could not be removed: {e}"), 1),
                }
            }
            Command::Exec(_) => Answer::fail("exec streams", 1),
        }
    }

    async fn run(&self, run: RunArgs) -> Answer {
        if !args::ours(&run.image) {
            return Answer::fail(
                format!("docker: Error response from daemon: this server's computers run only its own desktop, not {}.", run.image),
                125,
            );
        }
        if self.made(&run.name).is_some() {
            return Answer::fail(format!("docker: Error response from daemon: Conflict. The container name \"/{}\" is already in use.", run.name), 125);
        }
        let made = Made { image: run.image, volume: run.volume, env: run.env, command: run.command };
        if let Err(e) = self.remember(&run.name, &made) {
            return Answer::fail(format!("docker: Error response from daemon: {e}"), 125);
        }
        let started = self.start(&run.name, &made).await;
        if started.code == 0 { Answer::ok(format!("{}\n", run.name)) } else { started }
    }

    /// Runs a command in a running computer, passing its input, output and errors as they come. The command ends when
    /// the client goes away.
    async fn exec(&self, exec: ExecArgs, mut from: BufReader<tokio::net::unix::OwnedReadHalf>, to: mpsc::Sender<(u8, Vec<u8>)>) {
        let found = {
            let mut running = self.running.lock().await;
            match running.get_mut(&exec.name) {
                Some(s) => s.running().then(|| (s.pid, s.env.clone())),
                None => None,
            }
        };
        let Some((pid, env)) = found else {
            let said = if self.made(&exec.name).is_some() {
                format!("Error response from daemon: container {} is not running\n", exec.name)
            } else {
                format!("Error response from daemon: No such container: {}\n", exec.name)
            };
            let _ = to.send((wire::ERR, said.into_bytes())).await;
            let _ = to.send((wire::EXIT, 1i32.to_be_bytes().to_vec())).await;
            return;
        };
        let mut child = match tokio::process::Command::new("nsenter")
            .args(sandbox::exec_args(pid, &env, &exec.env, exec.dir.as_deref(), &exec.command))
            .env_clear()
            .stdin(if exec.input { Stdio::piped() } else { Stdio::null() })
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            // A group of its own: nsenter forks the command into the sandbox, and the client going away ends both.
            .process_group(0)
            .kill_on_drop(true)
            .spawn()
        {
            Ok(c) => c,
            Err(e) => {
                let _ = to.send((wire::ERR, format!("the command could not be started: {e}\n").into_bytes())).await;
                let _ = to.send((wire::EXIT, 126i32.to_be_bytes().to_vec())).await;
                return;
            }
        };
        let pump = |mut r: Box<dyn tokio::io::AsyncRead + Unpin + Send>, kind: u8, to: mpsc::Sender<(u8, Vec<u8>)>| {
            tokio::spawn(async move {
                let mut buf = vec![0u8; 32 * 1024];
                loop {
                    match r.read(&mut buf).await {
                        Ok(0) | Err(_) => break,
                        Ok(n) => {
                            let Some(chunk) = buf.get(..n) else { break };
                            if to.send((kind, chunk.to_vec())).await.is_err() {
                                break;
                            }
                        }
                    }
                }
            })
        };
        let (Some(child_out), Some(child_err)) = (child.stdout.take(), child.stderr.take()) else {
            let _ = to.send((wire::ERR, b"the command's output could not be read\n".to_vec())).await;
            let _ = to.send((wire::EXIT, 126i32.to_be_bytes().to_vec())).await;
            return;
        };
        let out = pump(Box::new(child_out), wire::OUT, to.clone());
        let err = pump(Box::new(child_err), wire::ERR, to.clone());
        let mut input = child.stdin.take();
        // The client's input goes to the command; the client going away ends it.
        let gone = tokio::spawn(async move {
            loop {
                match wire::read_frame(&mut from).await {
                    Ok(Some((wire::INPUT, data))) => {
                        if let Some(i) = input.as_mut()
                            && i.write_all(&data).await.is_err()
                        {
                            input = None;
                        }
                    }
                    Ok(Some((wire::INPUT_END, _))) => {
                        if let Some(mut i) = input.take() {
                            let _ = i.shutdown().await;
                        }
                    }
                    Ok(Some(_)) => {}
                    Ok(None) | Err(_) => return,
                }
            }
        });
        let status = tokio::select! {
            status = child.wait() => status.ok(),
            _ = wait_gone(gone) => {
                if let Some(group) = child.id() {
                    let _ = tokio::process::Command::new("kill").args(["-KILL", "--", &format!("-{group}")]).status().await;
                }
                let _ = child.kill().await;
                None
            }
        };
        let _ = out.await;
        let _ = err.await;
        let code = status.and_then(|s| s.code()).unwrap_or(137);
        let _ = to.send((wire::EXIT, code.to_be_bytes().to_vec())).await;
    }

    async fn handle(self: Arc<Self>, stream: UnixStream) -> std::io::Result<()> {
        let (read, mut write) = stream.into_split();
        let mut read = BufReader::new(read);
        let request = wire::read_request(&mut read).await?;
        // One writer for the frames of every part of the answer.
        let (to, mut frames) = mpsc::channel::<(u8, Vec<u8>)>(64);
        let writer = tokio::spawn(async move {
            while let Some((kind, data)) = frames.recv().await {
                if wire::write_frame(&mut write, kind, &data).await.is_err() {
                    break;
                }
                if kind == wire::EXIT {
                    break;
                }
            }
        });
        match args::parse(&request.args) {
            Ok(Command::Exec(exec)) => self.exec(exec, read, to).await,
            Ok(command) => {
                let a = self.answer(command).await;
                if !a.out.is_empty() {
                    let _ = to.send((wire::OUT, a.out.into_bytes())).await;
                }
                if !a.err.is_empty() {
                    let _ = to.send((wire::ERR, a.err.into_bytes())).await;
                }
                let _ = to.send((wire::EXIT, a.code.to_be_bytes().to_vec())).await;
            }
            Err(why) => {
                let _ = to.send((wire::ERR, format!("{why}\n").into_bytes())).await;
                let _ = to.send((wire::EXIT, 125i32.to_be_bytes().to_vec())).await;
            }
        }
        let _ = writer.await;
        Ok(())
    }

    /// Stops every computer, when the service stops.
    pub async fn stop_all(&self) {
        let all: Vec<Sandbox> = self.running.lock().await.drain().map(|(_, s)| s).collect();
        for s in all {
            s.stop(Duration::from_secs(3)).await;
        }
    }
}

async fn wait_gone(gone: tokio::task::JoinHandle<()>) {
    let _ = gone.await;
}

/// Listens on the socket until the container stops.
pub async fn serve(socket: &Path, data: PathBuf, root: Option<PathBuf>, max: usize) -> anyhow::Result<()> {
    std::fs::create_dir_all(data.join("volumes"))?;
    let ready = sandbox::self_check(&data, root.as_deref()).await;
    match &ready {
        Ok(()) => eprintln!("orb-computer: sandboxes can start here; at most {max} at once"),
        Err(why) => eprintln!("orb-computer: computers cannot start here: {why}"),
    }
    if let Some(dir) = socket.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let _ = std::fs::remove_file(socket);
    let listener = UnixListener::bind(socket)?;
    // The owner and its group: on a server without Docker the server runs as a user of its own in this service's
    // group; in the image both are one user.
    std::fs::set_permissions(socket, std::fs::Permissions::from_mode(0o660))?;
    let mut service = Service::new(data, max, ready).with_root(root);
    if let Some(dir) = socket.parent() {
        service = service.with_server_door(dir.join("egress"));
    }
    let service = Arc::new(service);
    let mut term = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())?;
    loop {
        tokio::select! {
            accepted = listener.accept() => {
                let (stream, _) = accepted?;
                let service = service.clone();
                tokio::spawn(async move {
                    if let Err(e) = service.handle(stream).await {
                        eprintln!("orb-computer: a request failed: {e}");
                    }
                });
            }
            _ = term.recv() => break,
        }
    }
    service.stop_all().await;
    let _ = std::fs::remove_file(socket);
    Ok(())
}
