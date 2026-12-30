//! The keys that open the server as its owner without a device session: the access key, which people type and which
//! the owner can change, and the key for programs on this machine.
//!
//! The second is written anew into `<data>/local-key` at every start and is never shown, so it opens the server only to
//! what can read the data folder, which has all the server keeps anyway. The desktop app and the server's own commands
//! use it: they go on when the access key changes or a second factor is asked with it, and an owner who lost their
//! phone turns that off from the server's machine. A request's address would not tell those programs from others: behind
//! a proxy or the relay every request comes from this machine.

use crate::api::same;
use rand::RngCore;
use std::path::Path;
use std::sync::{PoisonError, RwLock};

/// The key people type.
pub const ACCESS_FILE: &str = "access-key";
/// The key for programs on this machine.
pub const LOCAL_FILE: &str = protocol::LOCAL_KEY_FILE;

/// What a caller showed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Via {
    /// The token of their device's session.
    Session,
    /// The access key, as it was after this many changes.
    AccessKey(u64),
    /// The key in the data folder, or nothing, as the server itself.
    Here,
}

struct Access {
    key: String,
    changes: u64,
}

pub struct Keys {
    access: RwLock<Access>,
    here: String,
    /// The access key was given to the server at its start, so it is not the server's to change.
    given: bool,
}

fn new_key() -> String {
    let mut bytes = [0u8; 32];
    rand::rng().fill_bytes(&mut bytes);
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// Whether a key read from the file can open the server: long enough not to be guessed, and only characters a request's
/// header carries. A power loss can leave the file at its length but filled with zeros, which no client can send. The
/// shape [`new_key`] gives is not asked for, so a key the owner wrote there themselves goes on working.
fn usable(key: &str) -> bool {
    key.len() >= 32 && key.bytes().all(|b| matches!(b, b' '..=b'~'))
}

/// Writes a key's file whole or not at all, so a crash in between leaves the one before.
fn write(data_dir: &Path, name: &str, key: &str) -> std::io::Result<()> {
    let temp = data_dir.join(format!(".{name}.new"));
    match std::fs::remove_file(&temp) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(e),
        _ => {}
    }
    let mut file = engine::platform::create_private(&temp)?;
    std::io::Write::write_all(&mut file, key.as_bytes())?;
    file.sync_all()?;
    std::fs::rename(&temp, data_dir.join(name))
}

impl Keys {
    /// The access key given, or the one kept in the data folder, made on the first start.
    pub fn open(data_dir: &Path, given: Option<&str>) -> anyhow::Result<Keys> {
        let key = match given {
            Some(key) => key.to_owned(),
            None => {
                let path = data_dir.join(ACCESS_FILE);
                match std::fs::read_to_string(&path) {
                    Ok(key) => {
                        let key = key.trim().to_owned();
                        anyhow::ensure!(
                            usable(&key),
                            "{} holds no usable access key (it is empty, cut short or damaged); restore the file from a backup, or delete it and the server makes a new key, which devices that sign in with the old one then need",
                            path.display()
                        );
                        key
                    }
                    Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                        let key = new_key();
                        write(data_dir, ACCESS_FILE, &key)?;
                        key
                    }
                    Err(e) => return Err(anyhow::Error::from(e).context(format!("cannot read {}", path.display()))),
                }
            }
        };
        Ok(Keys { access: RwLock::new(Access { key, changes: 0 }), here: new_key(), given: given.is_some() })
    }

    /// Puts the key for programs on this machine where they read it. A server that cannot is served without: they fall
    /// back to the access key.
    pub fn write_here(&self, data_dir: &Path) {
        if let Err(e) = write(data_dir, LOCAL_FILE, &self.here) {
            tracing::warn!("cannot write {}: {e}", data_dir.join(LOCAL_FILE).display());
        }
    }

    pub fn access_key(&self) -> String {
        self.access.read().unwrap_or_else(PoisonError::into_inner).key.clone()
    }

    /// Which of the keys `given` is.
    pub fn via(&self, given: &str) -> Option<Via> {
        if same(given.as_bytes(), self.here.as_bytes()) {
            return Some(Via::Here);
        }
        let access = self.access.read().unwrap_or_else(PoisonError::into_inner);
        same(given.as_bytes(), access.key.as_bytes()).then_some(Via::AccessKey(access.changes))
    }

    /// Whether the access key is still the one of `changes`.
    pub fn stands(&self, changes: u64) -> bool {
        self.access.read().unwrap_or_else(PoisonError::into_inner).changes == changes
    }

    pub fn changeable(&self) -> bool {
        !self.given
    }

    /// Makes another access key; the one before opens nothing from here on.
    pub fn change(&self, data_dir: &Path) -> std::io::Result<String> {
        let mut access = self.access.write().unwrap_or_else(PoisonError::into_inner);
        let key = new_key();
        write(data_dir, ACCESS_FILE, &key)?;
        *access = Access { key: key.clone(), changes: access.changes + 1 };
        Ok(key)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_changed_key_is_the_one_a_restart_reads_and_the_old_one_is_gone() {
        let dir = tempfile::tempdir().unwrap();
        let keys = Keys::open(dir.path(), None).unwrap();
        let old = keys.access_key();
        assert_eq!(keys.via(&old), Some(Via::AccessKey(0)));
        let new = keys.change(dir.path()).unwrap();
        assert_eq!((keys.via(&old), keys.via(&new)), (None, Some(Via::AccessKey(1))));
        assert!(!keys.stands(0) && keys.stands(1));
        assert_eq!(Keys::open(dir.path(), None).unwrap().access_key(), new);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(dir.path().join(ACCESS_FILE)).unwrap().permissions().mode();
            assert_eq!(mode & 0o777, 0o600);
        }
    }

    #[test]
    fn a_damaged_key_file_is_refused_and_kept_while_a_key_the_owner_wrote_opens() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(ACCESS_FILE);
        let half_zeros = [[b'a'; 32], [0; 32]].concat();
        for damaged in [&[][..], &[0; 64], &half_zeros, b"0123456789abcdef"] {
            std::fs::write(&path, damaged).unwrap();
            let said = format!("{:#}", Keys::open(dir.path(), None).err().unwrap());
            assert!(said.contains(&path.display().to_string()) && said.contains("no usable access key"), "{said}");
            assert_eq!(std::fs::read(&path).unwrap(), damaged, "the file is left as it was found");
        }
        let own = "a key the owner chose, longer than 32";
        std::fs::write(&path, format!("{own}\n")).unwrap();
        assert_eq!(Keys::open(dir.path(), None).unwrap().access_key(), own);
    }

    #[test]
    fn the_machines_own_key_is_new_at_every_start() {
        let dir = tempfile::tempdir().unwrap();
        let first = Keys::open(dir.path(), Some("0123456789abcdef0123456789abcdef")).unwrap();
        first.write_here(dir.path());
        let read = || std::fs::read_to_string(dir.path().join(LOCAL_FILE)).unwrap();
        let old = read();
        assert_eq!(first.via(&old), Some(Via::Here));
        assert!(!first.changeable(), "a key given at the start is not the server's to change");
        let next = Keys::open(dir.path(), None).unwrap();
        next.write_here(dir.path());
        assert_eq!((next.via(&old), next.via(&read())), (None, Some(Via::Here)));
    }
}
