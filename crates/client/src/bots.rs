//! Making a bot, changing it, saying whom it works with, and deleting an archived one for good.

impl crate::Api {
    /// Changes the fields given of a bot the person owns or may edit.
    pub async fn update_bot(&self, bot: &str, change: &protocol::UpdateBot) -> anyhow::Result<protocol::Bot> {
        self.call(self.http.patch(self.url(&format!("/api/bots/{bot}"))).json(change)).await
    }

    /// A new bot of the person's, with its first chat.
    pub async fn create_bot(&self, bot: &protocol::CreateBot) -> anyhow::Result<protocol::Created> {
        self.call(self.http.post(self.url("/api/bots")).json(bot)).await
    }

    /// The skills each new bot of the person's is given.
    pub async fn new_bot_skills(&self) -> anyhow::Result<Vec<protocol::NewBotSkill>> {
        self.call(self.http.get(self.url("/api/new-bot-skills"))).await
    }

    /// Gives the skill `name` of the person's bot `from` to each new bot of theirs; with none, no longer.
    pub async fn give_new_bots(&self, name: &str, from: Option<&str>) -> anyhow::Result<()> {
        let url = self.url(&format!("/api/new-bot-skills/{name}"));
        self.call_empty(match from {
            Some(bot) => self.http.put(url).json(&protocol::GiveNewBots { bot: bot.to_owned() }),
            None => self.http.delete(url),
        })
        .await
    }

    /// The skills every bot is given: the server's, and those of the person's own bots.
    pub async fn shared_skills(&self) -> anyhow::Result<Vec<protocol::SharedSkill>> {
        self.call(self.http.get(self.url("/api/shared-skills"))).await
    }

    /// Gives a skill to every bot of the layer, or changes its lock; with nothing to put, no longer gives it.
    pub async fn share_skill(&self, layer: protocol::SkillLayer, name: &str, put: Option<&protocol::PutSharedSkill>) -> anyhow::Result<()> {
        let layer = match layer {
            protocol::SkillLayer::Server => "server",
            protocol::SkillLayer::Person => "person",
        };
        let url = self.url(&format!("/api/shared-skills/{layer}/{name}"));
        self.call_empty(match put {
            Some(put) => self.http.put(url).json(put),
            None => self.http.delete(url),
        })
        .await
    }

    /// Turns a shared skill on again for one bot.
    pub async fn skill_on(&self, bot: &str, name: &str) -> anyhow::Result<()> {
        self.call_empty(self.http.post(self.url(&format!("/api/bots/{bot}/skills/{name}/on")))).await
    }

    /// Deletes an archived bot of the person's with its chats, routines, notes and files. Nothing brings it back.
    pub async fn delete_bot(&self, bot: &str) -> anyhow::Result<()> {
        self.call_empty(self.http.delete(self.url(&format!("/api/bots/{bot}")))).await
    }

    /// Where the bot's turn goes on when none of its accounts can answer.
    pub async fn fallbacks(&self, bot: &str) -> anyhow::Result<protocol::Fallbacks> {
        self.call(self.http.get(self.url(&format!("/api/bots/{bot}/fallbacks")))).await
    }

    /// Keeps the whole list, in place of the one before.
    pub async fn set_fallbacks(&self, bot: &str, list: &protocol::Fallbacks) -> anyhow::Result<protocol::Fallbacks> {
        self.call(self.http.put(self.url(&format!("/api/bots/{bot}/fallbacks"))).json(list)).await
    }

    /// What the bot may see and do of the server's own running.
    pub async fn bot_admin(&self, bot: &str) -> anyhow::Result<protocol::BotAdmin> {
        self.call(self.http.get(self.url(&format!("/api/bots/{bot}/server-admin")))).await
    }

    /// Keeps the whole grant, in place of the one before; no rights takes it back.
    pub async fn set_bot_admin(&self, bot: &str, set: &protocol::SetBotAdmin) -> anyhow::Result<protocol::BotAdmin> {
        self.call(self.http.put(self.url(&format!("/api/bots/{bot}/server-admin"))).json(set)).await
    }

    /// The commands the bot's work on a task has to pass; only one who runs the server gets an answer.
    pub async fn task_checks(&self, bot: &str) -> anyhow::Result<protocol::TaskChecksPage> {
        self.call(self.http.get(self.url(&format!("/api/bots/{bot}/checks")))).await
    }

    /// Keeps the whole rule, in place of the one before.
    pub async fn set_task_checks(&self, bot: &str, rule: &protocol::TaskChecks) -> anyhow::Result<protocol::TaskChecksPage> {
        self.call(self.http.put(self.url(&format!("/api/bots/{bot}/checks"))).json(rule)).await
    }

    /// Runs them again on the task's work, with its bot's tries counted anew.
    pub async fn run_task_checks(&self, task: &str) -> anyhow::Result<protocol::Task> {
        self.call(self.http.post(self.url(&format!("/api/tasks/{task}/checks")))).await
    }

    pub async fn stop_task_checks(&self, task: &str) -> anyhow::Result<()> {
        self.call_empty(self.http.delete(self.url(&format!("/api/tasks/{task}/checks")))).await
    }

    /// Whether each task the bot starts on gets a copy of the project of its own; only one who runs the server gets an answer.
    pub async fn bot_task_worktrees(&self, bot: &str) -> anyhow::Result<protocol::BotTaskWorktrees> {
        self.call(self.http.get(self.url(&format!("/api/bots/{bot}/task-worktrees")))).await
    }

    pub async fn set_bot_task_worktrees(&self, bot: &str, on: bool) -> anyhow::Result<protocol::BotTaskWorktrees> {
        self.call(self.http.put(self.url(&format!("/api/bots/{bot}/task-worktrees"))).json(&protocol::SetBotTaskWorktrees { on })).await
    }

    /// What the work on a task in its own copy changed.
    pub async fn task_changes(&self, task: &str) -> anyhow::Result<protocol::TaskChanges> {
        self.call(self.http.get(self.url(&format!("/api/tasks/{task}/worktree")))).await
    }

    /// Brings it into the project, as long as it still ends at the commit that was shown.
    pub async fn merge_task(&self, task: &str, merge: &protocol::MergeTask) -> anyhow::Result<protocol::Task> {
        self.call(self.http.post(self.url(&format!("/api/tasks/{task}/worktree/merge"))).json(merge)).await
    }

    /// Removes the copy without merging; the work stays on its branch.
    pub async fn remove_task_worktree(&self, task: &str) -> anyhow::Result<protocol::Task> {
        self.call(self.http.delete(self.url(&format!("/api/tasks/{task}/worktree")))).await
    }

    /// Whom the bot may give work to.
    pub async fn delegation(&self, bot: &str) -> anyhow::Result<protocol::DelegationPage> {
        self.call(self.http.get(self.url(&format!("/api/bots/{bot}/delegation")))).await
    }

    /// Keeps the whole rule, in place of the one before.
    pub async fn set_delegation(&self, bot: &str, rule: &protocol::Delegation) -> anyhow::Result<protocol::DelegationPage> {
        self.call(self.http.put(self.url(&format!("/api/bots/{bot}/delegation"))).json(rule)).await
    }

    /// What the bot did and might do at each change, the newest first; a server from before versions has no such address.
    pub async fn bot_versions(&self, bot: &str) -> anyhow::Result<protocol::BotVersions> {
        self.call(self.http.get(self.url(&format!("/api/bots/{bot}/versions")))).await
    }

    pub async fn bot_version(&self, bot: &str, id: &str) -> anyhow::Result<protocol::BotVersionWhole> {
        self.call(self.http.get(self.url(&format!("/api/bots/{bot}/versions/{id}")))).await
    }

    /// Brings a version back; `current` is the newest one the person saw.
    pub async fn restore_bot_version(&self, bot: &str, id: &str, current: String) -> anyhow::Result<protocol::Bot> {
        self.call(self.http.post(self.url(&format!("/api/bots/{bot}/versions/{id}/restore"))).json(&protocol::RestoreBotVersion { current })).await
    }

    /// The person's own bots here that are on another server too; a server from before links has no such address.
    pub async fn linked_bots(&self) -> anyhow::Result<protocol::LinkedBots> {
        self.call(self.http.get(self.url("/api/linked-bots"))).await
    }

    /// Makes the bot the one with `link` elsewhere, or with none gives it a link for another server to take.
    pub async fn link_bot(&self, bot: &str, link: Option<String>) -> anyhow::Result<protocol::LinkedBot> {
        self.call(self.http.put(self.url(&format!("/api/bots/{bot}/link"))).json(&protocol::LinkBot { link })).await
    }

    pub async fn unlink_bot(&self, bot: &str) -> anyhow::Result<()> {
        self.call_empty(self.http.delete(self.url(&format!("/api/bots/{bot}/link")))).await
    }

    /// The bot as another server can make it the same.
    pub async fn bot_definition(&self, bot: &str) -> anyhow::Result<protocol::ExportedTemplate> {
        self.call(self.http.get(self.url(&format!("/api/bots/{bot}/definition")))).await
    }

    /// What would change to make the bot as it is elsewhere, and with the `seen` of that answer, the change itself.
    pub async fn match_bot(&self, bot: &str, given: &protocol::MatchBot) -> anyhow::Result<protocol::BotChanges> {
        self.call(self.http.post(self.url(&format!("/api/bots/{bot}/match"))).json(given)).await
    }

    /// The person's own team files and the ready-made ones, in the app's language.
    pub async fn templates(&self) -> anyhow::Result<protocol::Templates> {
        self.call(self.http.get(self.url("/api/templates"))).await
    }

    /// Keeps a team file, given as its text: the server says what in it cannot be.
    pub async fn keep_template(&self, file: &serde_json::Value) -> anyhow::Result<protocol::TemplateEntry> {
        self.call(self.http.post(self.url("/api/templates")).json(file)).await
    }

    pub async fn forget_template(&self, id: &str) -> anyhow::Result<()> {
        self.call_empty(self.http.delete(self.url(&format!("/api/templates/{id}")))).await
    }

    /// Makes the team. Sent again with the same `run`, it goes on with the team that was begun.
    pub async fn use_template(&self, id: &str, given: &protocol::UseTemplate) -> anyhow::Result<protocol::TemplateMade> {
        self.call(self.http.post(self.url(&format!("/api/templates/{id}/instantiate"))).json(given)).await
    }

    /// Writes a team file from some of the person's bots.
    pub async fn export_template(&self, given: &protocol::ExportTemplate) -> anyhow::Result<protocol::ExportedTemplate> {
        self.call(self.http.post(self.url("/api/templates/export")).json(given)).await
    }

    /// The changes suggested to the person's bots' instructions, which wait for their answer.
    pub async fn instruction_suggestions(&self) -> anyhow::Result<Vec<protocol::InstructionSuggestion>> {
        self.call(self.http.get(self.url("/api/instruction-suggestions"))).await
    }

    /// Puts a suggested change into the bot's instructions, in the person's own words when they gave some.
    pub async fn accept_instruction_suggestion(&self, id: &str, edit: &protocol::AcceptInstructionSuggestion) -> anyhow::Result<protocol::Bot> {
        self.call(self.http.post(self.url(&format!("/api/instruction-suggestions/{id}/accept"))).json(edit)).await
    }

    pub async fn dismiss_instruction_suggestion(&self, id: &str) -> anyhow::Result<()> {
        self.call_empty(self.http.post(self.url(&format!("/api/instruction-suggestions/{id}/dismiss")))).await
    }

    /// Whether and how often a bot's finished work is gone over for what it taught.
    pub async fn run_lessons(&self, bot: &str) -> anyhow::Result<protocol::RunLessons> {
        self.call(self.http.get(self.url(&format!("/api/bots/{bot}/run-lessons")))).await
    }

    pub async fn set_run_lessons(&self, bot: &str, every: protocol::LessonsEvery) -> anyhow::Result<protocol::RunLessons> {
        self.call(self.http.put(self.url(&format!("/api/bots/{bot}/run-lessons"))).json(&protocol::SetRunLessons { every })).await
    }

    /// The notes suggested from the bots' finished work.
    pub async fn note_suggestions(&self) -> anyhow::Result<Vec<protocol::NoteSuggestion>> {
        self.call(self.http.get(self.url("/api/note-suggestions"))).await
    }

    /// Keeps a suggested note, in the person's own words when they gave some.
    pub async fn accept_note_suggestion(&self, id: &str, edit: &protocol::AcceptNoteSuggestion) -> anyhow::Result<protocol::Note> {
        self.call(self.http.post(self.url(&format!("/api/note-suggestions/{id}/accept"))).json(edit)).await
    }

    pub async fn dismiss_note_suggestion(&self, id: &str) -> anyhow::Result<()> {
        self.call_empty(self.http.post(self.url(&format!("/api/note-suggestions/{id}/dismiss")))).await
    }

    /// A bot's cases, and how the person's last runs of them went.
    pub async fn behaviour_cases(&self, bot: &str) -> anyhow::Result<protocol::BehaviourCases> {
        self.call(self.http.get(self.url(&format!("/api/bots/{bot}/cases")))).await
    }

    /// Keeps a new case, or `id`'s new words; saving one the bot proposed says yes to it.
    pub async fn save_case(&self, bot: &str, id: Option<&str>, case: &protocol::SaveCase) -> anyhow::Result<protocol::BehaviourCase> {
        let asked = match id {
            Some(id) => self.http.put(self.url(&format!("/api/bots/{bot}/cases/{id}"))),
            None => self.http.post(self.url(&format!("/api/bots/{bot}/cases"))),
        };
        self.call(asked.json(case)).await
    }

    pub async fn delete_case(&self, bot: &str, id: &str) -> anyhow::Result<()> {
        self.call_empty(self.http.delete(self.url(&format!("/api/bots/{bot}/cases/{id}")))).await
    }

    /// Starts the cases; how they go is in [`Self::behaviour_cases`].
    pub async fn run_cases(&self, bot: &str, start: &protocol::StartCases) -> anyhow::Result<protocol::CaseRun> {
        self.call(self.http.post(self.url(&format!("/api/bots/{bot}/case-runs"))).json(start)).await
    }

    pub async fn stop_cases(&self, bot: &str, run: &str) -> anyhow::Result<()> {
        self.call_empty(self.http.delete(self.url(&format!("/api/bots/{bot}/case-runs/{run}")))).await
    }
}

/// The GitHub repositories whose issues become tasks of a bot.
impl crate::Api {
    pub async fn github_repos(&self, bot: &str) -> anyhow::Result<protocol::GithubRepos> {
        self.call(self.http.get(self.url(&format!("/api/bots/{bot}/github-repos")))).await
    }

    pub async fn add_github_repo(&self, bot: &str, new: &protocol::NewGithubRepo) -> anyhow::Result<protocol::GithubRepo> {
        self.call(self.http.post(self.url(&format!("/api/bots/{bot}/github-repos"))).json(new)).await
    }

    pub async fn edit_github_repo(&self, bot: &str, id: &str, change: &protocol::EditGithubRepo) -> anyhow::Result<protocol::GithubRepo> {
        self.call(self.http.patch(self.url(&format!("/api/bots/{bot}/github-repos/{id}"))).json(change)).await
    }

    /// Takes it off the board; its tasks stay.
    pub async fn remove_github_repo(&self, bot: &str, id: &str) -> anyhow::Result<()> {
        self.call_empty(self.http.delete(self.url(&format!("/api/bots/{bot}/github-repos/{id}")))).await
    }

    /// Has it read now.
    pub async fn look_at_github_repo(&self, bot: &str, id: &str) -> anyhow::Result<()> {
        self.call_empty(self.http.post(self.url(&format!("/api/bots/{bot}/github-repos/{id}/look")))).await
    }

    /// An address GitHub may call for it, with a new secret.
    pub async fn github_webhook(&self, bot: &str, id: &str) -> anyhow::Result<protocol::GithubWebhook> {
        self.call(self.http.post(self.url(&format!("/api/bots/{bot}/github-repos/{id}/webhook")))).await
    }

    pub async fn close_github_webhook(&self, bot: &str, id: &str) -> anyhow::Result<()> {
        self.call_empty(self.http.delete(self.url(&format!("/api/bots/{bot}/github-repos/{id}/webhook")))).await
    }
}
