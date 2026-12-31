//! What the server says has changed without sending it: the lists read beside the feed (the skills bots proposed, the
//! connections, the person's profile, who is on the server, what the person hears of) are read again when it says so, so none of them waits for
//! the app to be opened again.

use crate::Host;
use crate::inbox::Incoming;

/// Which count of the store's "changed" events each list was last read at.
#[derive(Default)]
pub(crate) struct Told {
    /// None before the first read.
    suggestions: Option<u64>,
    suggested: Option<u64>,
    cases: u64,
    github: u64,
    lessons: Option<u64>,
    connections: u64,
    profile: u64,
    people: u64,
    notice_choices: u64,
}

impl Host {
    /// Reads again each list the server said has changed since it was last read.
    pub(crate) fn read_what_changed(&mut self) {
        let version = self.store.skill_suggestions_changes();
        if self.told.suggestions != Some(version) {
            self.told.suggestions = Some(version);
            self.load_suggestions();
        }
        let version = self.store.instruction_suggestions_changes();
        if self.told.suggested != Some(version) {
            self.told.suggested = Some(version);
            self.load_suggested();
        }
        let version = self.store.note_suggestions_changes();
        if self.told.lessons != Some(version) {
            self.told.lessons = Some(version);
            self.load_note_suggestions();
        }
        let version = self.store.github_repos_changes();
        if self.told.github != version {
            self.told.github = version;
            self.read_github();
        }
        let version = self.store.behaviour_cases_changes();
        if self.told.cases != version {
            self.told.cases = version;
            self.read_cases();
            // What was found of a text that waits for the person stands with it.
            self.load_suggestions();
            self.load_suggested();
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
        // What they hear of was chosen on a phone: this computer's notices go by it too, whichever page is open.
        let version = self.store.notice_choices_changes();
        if self.told.notice_choices != version {
            self.told.notice_choices = version;
            self.load_push();
        }
    }
}
