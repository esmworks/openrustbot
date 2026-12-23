//! Fetching the file of a message. WhatsApp keeps a file for a while only, so the address in a message that waited (the
//! server was off, the phone was) may lead nowhere; the phone still has the file and puts it up again when asked, as it
//! does for WhatsApp's own apps.
//!
//! Messages are taken one after the other, each with its file, and a phone that is off lets every such question run out:
//! after one it did not answer it is left alone for [`LEFT_ALONE`], so the messages behind are not held up by the files.

use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};
use whatsapp_rust::Client;
use whatsapp_rust::download::{ClientDownloadError, DownloadParams, Downloadable};
use whatsapp_rust::features::{MediaRetryResult, MediaReuploadError, MediaReuploadRequest};
use whatsapp_rust::types::message::MessageInfo;
use whatsapp_rust::MessageRef;

/// How long a phone that did not answer is not asked again.
const LEFT_ALONE: Duration = Duration::from_secs(5 * 60);

/// Whether a link's phone answers: until when it is left alone after it did not.
#[derive(Default)]
pub(super) struct Phone(Mutex<Option<Instant>>);

impl Phone {
    fn may_ask(&self, now: Instant) -> bool {
        self.0.lock().unwrap_or_else(PoisonError::into_inner).is_none_or(|until| until <= now)
    }

    fn silent(&self, now: Instant) {
        *self.0.lock().unwrap_or_else(PoisonError::into_inner) = Some(now + LEFT_ALONE);
    }
}

/// The bytes of `file`, which came with the message `info` tells of.
pub(super) async fn fetch(client: &Arc<Client>, file: &dyn Downloadable, info: &MessageInfo, phone: &Phone) -> anyhow::Result<Vec<u8>> {
    let gone = match client.download(file, Default::default()).await {
        Err(e @ ClientDownloadError::ReferenceRejected(_)) => e,
        fetched => return fetched.map_err(|e| anyhow::anyhow!("cannot fetch the file: {e}")),
    };
    let again = put_up_again(client, file, info, phone).await.map_err(|why| anyhow::anyhow!("cannot fetch the file: {gone}; asked the phone for it: {why:#}"))?;
    client.download(&again, Default::default()).await.map_err(|e| anyhow::anyhow!("cannot fetch the file the phone put up again: {e}"))
}

/// Asks the phone to put the file up again, and gives where it is then.
async fn put_up_again(client: &Arc<Client>, file: &dyn Downloadable, info: &MessageInfo, phone: &Phone) -> anyhow::Result<DownloadParams> {
    anyhow::ensure!(phone.may_ask(Instant::now()), "it did not answer a moment ago");
    let key = file.media_key().ok_or_else(|| anyhow::anyhow!("the message has no key for it"))?;
    let request = MediaReuploadRequest { target: MessageRef::from_info(info)?, media_key: key.try_into()? };
    let answer = client.media_reupload().request(&request).await.inspect_err(|e| {
        if matches!(e, MediaReuploadError::Timeout { .. }) {
            phone.silent(Instant::now());
        }
    })?;
    let path = path_of(answer)?;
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
    fn a_phone_that_did_not_answer_does_not_hold_up_the_next_messages() {
        let (phone, now) = (Phone::default(), Instant::now());
        assert!(phone.may_ask(now));
        phone.silent(now);
        assert!(!phone.may_ask(now + Duration::from_secs(60)));
        assert!(phone.may_ask(now + LEFT_ALONE), "it may be on again");
    }

    #[test]
    fn a_file_the_phone_lost_says_so() {
        let there = MediaRetryResult::Success { direct_path: "/v/new".into(), message_secret: None };
        assert_eq!(path_of(there).unwrap(), "/v/new");
        assert!(path_of(MediaRetryResult::NotFound).unwrap_err().to_string().contains("not on the phone"));
        assert!(path_of(MediaRetryResult::GeneralError).is_err());
    }
}
