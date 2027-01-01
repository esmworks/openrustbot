//! Bringing data over from other apps: a backup of the earlier Leaf Bot app, and another bot app's export. Only the
//! server's owner does either.

use std::path::Path;

impl crate::Api {
    /// Sends a file as the body of a request, read from disk as it goes.
    async fn send_file(&self, path: &Path, to: &str) -> anyhow::Result<reqwest::RequestBuilder> {
        let file = tokio::fs::File::open(path).await?;
        let size = file.metadata().await?.len();
        Ok(self
            .http
            .put(self.url(to))
            .header(reqwest::header::CONTENT_TYPE, "application/octet-stream")
            .header(reqwest::header::CONTENT_LENGTH, size)
            .body(reqwest::Body::from(file)))
    }

    /// Sends a backup of the earlier Leaf Bot app to the server, for an import to name.
    pub async fn upload_leafbot_backup(&self, path: &Path) -> anyhow::Result<protocol::LeafbotUpload> {
        self.call(self.send_file(path, "/api/import/leafbot/file").await?).await
    }

    /// Imports the backup sent before, opened with its password; [`Api::leafbot_import`](crate::Api::leafbot_import)
    /// follows it.
    pub async fn start_leafbot_import(&self, start: &protocol::StartLeafbotImport) -> anyhow::Result<()> {
        self.call_empty(self.http.post(self.url("/api/import/leafbot")).json(start)).await
    }

    pub async fn leafbot_import(&self) -> anyhow::Result<protocol::LeafbotImport> {
        self.call(self.http.get(self.url("/api/import/leafbot"))).await
    }

    /// Sends another bot app's export to the server, which says what it would bring and brings nothing yet.
    pub async fn upload_transfer(&self, path: &Path) -> anyhow::Result<protocol::TransferPreview> {
        self.call(self.send_file(path, "/api/import/transfer/file").await?).await
    }

    /// Imports the export sent before; [`Api::transfer_import`](crate::Api::transfer_import) follows it.
    pub async fn start_transfer_import(&self, start: &protocol::StartTransferImport) -> anyhow::Result<()> {
        self.call_empty(self.http.post(self.url("/api/import/transfer")).json(start)).await
    }

    pub async fn transfer_import(&self) -> anyhow::Result<protocol::LeafbotImport> {
        self.call(self.http.get(self.url("/api/import/transfer"))).await
    }
}
