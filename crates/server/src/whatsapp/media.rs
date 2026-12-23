//! Fetching the file of a message. WhatsApp keeps a file for a while only, so the address in a message that waited (the
//! server was off, the phone was) may lead nowhere; the phone still has the file and puts it up again when asked, as it
//! does for WhatsApp's own apps.

use std::sync::Arc;
use whatsapp_rust::Client;
use whatsapp_rust::download::{ClientDownloadError, DownloadParams, Downloadable};
use whatsapp_rust::features::{MediaRetryResult, MediaReuploadRequest};
use whatsapp_rust::types::message::MessageInfo;
use whatsapp_rust::MessageRef;

/// The bytes of `file`, which came with the message `info` tells of.
pub(super) async fn fetch(client: &Arc<Client>, file: &dyn Downloadable, info: &MessageInfo) -> anyhow::Result<Vec<u8>> {
    let gone = match client.download(file, Default::default()).await {
        Err(e @ ClientDownloadError::ReferenceRejected(_)) => e,
        fetched => return fetched.map_err(|e| anyhow::anyhow!("cannot fetch the file: {e}")),
    };
    let again = put_up_again(client, file, info).await.map_err(|why| anyhow::anyhow!("cannot fetch the file: {gone}; asked the phone for it: {why:#}"))?;
    client.download(&again, Default::default()).await.map_err(|e| anyhow::anyhow!("cannot fetch the file the phone put up again: {e}"))
}

/// Asks the phone to put the file up again, and gives where it is then.
async fn put_up_again(client: &Arc<Client>, file: &dyn Downloadable, info: &MessageInfo) -> anyhow::Result<DownloadParams> {
    let key = file.media_key().ok_or_else(|| anyhow::anyhow!("the message has no key for it"))?;
    let request = MediaReuploadRequest { target: MessageRef::from_info(info)?, media_key: key.try_into()? };
    let path = path_of(client.media_reupload().request(&request).await?)?;
    Ok(DownloadParams::reupload(path, key, file.file_sha256().unwrap_or_default(), file.file_length().unwrap_or_default(), file.app_info())?)
}

fn path_of(answer: MediaRetryResult) -> anyhow::Result<String> {
    match answer {
        MediaRetryResult::Success { direct_path, .. } => Ok(direct_path),
        MediaRetryResult::NotFound => anyhow::bail!("it is not on the phone any more"),
        _ => anyhow::bail!("the phone could not put it up again"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_the_phone_lost_says_so() {
        let there = MediaRetryResult::Success { direct_path: "/v/new".into(), message_secret: None };
        assert_eq!(path_of(there).unwrap(), "/v/new");
        assert!(path_of(MediaRetryResult::NotFound).unwrap_err().to_string().contains("not on the phone"));
        assert!(path_of(MediaRetryResult::GeneralError).is_err());
    }
}
