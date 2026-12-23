//! The person's day: what it shows, and what they close or turn down from it.

/// This computer's time zone by its IANA name, on every system; none when it cannot be told.
pub fn local_zone() -> Option<String> {
    jiff::tz::TimeZone::system().iana_name().map(str::to_owned)
}

impl crate::Api {
    /// The person's day from `since` (Unix milliseconds, the app's own midnight). `tz` is the time zone the person is in,
    /// which the server keeps and reminds them by: none when it is not known, or nobody is at the app.
    pub async fn today(&self, since: i64, tz: Option<&str>) -> anyhow::Result<protocol::Today> {
        // Escaped as a query value, so a zone's `+` does not read as a space.
        let mut url = reqwest::Url::parse_with_params(&self.url("/api/today"), &[("since", since.to_string())])?;
        if let Some(tz) = tz {
            url.query_pairs_mut().append_pair("tz", tz);
        }
        self.call(self.http.get(url)).await
    }

    /// The person does not want a routine for these words on this bot: the day stops offering it.
    pub async fn decline_routine_idea(&self, bot: &str, text: &str) -> anyhow::Result<()> {
        let body = protocol::DeclineRoutineIdea { bot: bot.to_owned(), text: text.to_owned() };
        self.call_empty(self.http.post(self.url("/api/today/routine-ideas/decline")).json(&body)).await
    }

    /// Closes an open alert a routine keeps: seen to, or `unwanted` when the person wants none like it.
    pub async fn close_alert(&self, routine: &str, key: &str, unwanted: bool) -> anyhow::Result<()> {
        let body = protocol::CloseAlert { key: key.to_owned(), unwanted };
        self.call_empty(self.http.post(self.url(&format!("/api/routines/{routine}/alerts/close"))).json(&body)).await
    }

    /// Puts an open alert a routine keeps off to the person's next morning.
    pub async fn put_off_alert(&self, routine: &str, key: &str) -> anyhow::Result<()> {
        let body = protocol::PutOffAlert { key: key.to_owned() };
        self.call_empty(self.http.post(self.url(&format!("/api/routines/{routine}/alerts/later"))).json(&body)).await
    }

    /// Closes one of the promises the person made someone else: kept.
    pub async fn promise_done(&self, promise: &str) -> anyhow::Result<()> {
        self.call_empty(self.http.post(self.url(&format!("/api/promises/{promise}/done")))).await
    }

    /// Closes one of the person's loose ends: seen to, or no longer standing.
    pub async fn loose_end_done(&self, id: &str) -> anyhow::Result<()> {
        self.call_empty(self.http.post(self.url(&format!("/api/loose-ends/{id}/done")))).await
    }

    /// Puts one of the person's loose ends off to their next morning.
    pub async fn put_off_loose_end(&self, id: &str) -> anyhow::Result<()> {
        self.call_empty(self.http.post(self.url(&format!("/api/loose-ends/{id}/later")))).await
    }
}
