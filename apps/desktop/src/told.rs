//! What the server says has changed without sending it: the lists read beside the feed (the skills bots proposed, the
//! connections, the person's profile, who is on the server) are read again when it says so, so none of them waits for
//! the app to be opened again.

use crate::Host;
use crate::inbox::Incoming;

/// Which count of the store's "changed" events each list was last read at.
#[derive(Default)]
pub(crate) struct Told {
    /// None before the first read.
    suggestions: Option<u64>,
    connections: u64,
    profile: u64,
    people: u64,
}

impl Host {
    /// Reads again each list the server said has changed since it was last read.
    pub(crate) fn read_what_changed(&mut self) {
        let version = self.store.skill_suggestions_changes();
        if self.told.suggestions != Some(version) {
            self.told.suggestions = Some(version);
            self.load_suggestions();
        }
        // A sign-in finishes in the browser, where the app does not hear it: the server says so, and a list that is
        // shown is read again. One never read is read when its page opens.
        let version = self.store.connections_changes();
        if self.told.connections != version {
            self.told.connections = version;
            if self.settings.connect.list.is_some() {
                self.load_connections();
            }
        }
        // The person changed their name or picture on another device: the account menu and the profile page follow.
        let version = self.store.profile_changes();
        if self.told.profile != version {
            self.told.profile = version;
            self.profile_changed_elsewhere();
        }
        // Someone joined or left the server: without them here, a bot could not be shared with them and the list's
        // team side would stay away until the app is opened again. A read that fails says nothing, as the person asked
        // for nothing; the next connection reads them again.
        let version = self.store.people_changes();
        if self.told.people != version {
            self.told.people = version;
            let api = self.api.clone();
            self.spawn(async move { api.people().await.ok().map(Incoming::People) });
        }
    }
}
