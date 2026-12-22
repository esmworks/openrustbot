//! A bot's library: the files and pages of this person's chats with it, and a workbook of theirs changed by hand.

use crate::Api;

impl Api {
    /// The files and pages of this person's chats with the bot, newest first.
    pub async fn library(&self, bot: &str) -> anyhow::Result<protocol::Library> {
        self.call(self.http.get(self.url(&format!("/api/bots/{bot}/library")))).await
    }

    /// One change to this person's folders of the bot's library; the answer is the library again.
    pub async fn library_folders(&self, bot: &str, change: &protocol::LibraryFolderChange) -> anyhow::Result<protocol::Library> {
        self.call(self.http.post(self.url(&format!("/api/bots/{bot}/library/folders"))).json(change)).await
    }

    /// A file of the bot's folder that its library lists, by its path there.
    pub async fn library_file(&self, bot: &str, path: &str) -> anyhow::Result<Vec<u8>> {
        let path = escaped(path);
        let res = self.checked(self.http.get(self.url(&format!("/api/bots/{bot}/library/file?path={path}")))).await?;
        Ok(res.bytes().await?.to_vec())
    }

    /// A file a bot named in its reply in `chat`, by the path it wrote; `None` when it is larger than `most` bytes,
    /// so a picture drawn without a press never brings a large file down.
    pub async fn chat_file(&self, chat: &str, path: &str, most: u64) -> anyhow::Result<Option<Vec<u8>>> {
        let path = escaped(path);
        let res = self.checked(self.http.get(self.url(&format!("/api/chats/{chat}/file?path={path}")))).await?;
        if res.content_length().is_some_and(|n| n > most) {
            return Ok(None);
        }
        let bytes = res.bytes().await?;
        Ok((bytes.len() as u64 <= most).then(|| bytes.to_vec()))
    }

    /// The workbook `file` with some of its cells changed, as a new file.
    pub async fn change_cells(&self, file: &str, edit: &protocol::SheetEdit) -> anyhow::Result<protocol::FileInfo> {
        self.call(self.http.post(self.url(&format!("/api/files/{file}/cells"))).json(edit)).await
    }
}

/// A path written out byte by byte, so a name's spaces, `&` or `#` stay in it.
fn escaped(path: &str) -> String {
    path.bytes().map(|b| if b.is_ascii_alphanumeric() || b"-._~/".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") }).collect()
}
