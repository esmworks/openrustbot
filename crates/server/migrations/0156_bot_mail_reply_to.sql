-- Where a mail asks for its answers when that is not its sender: a site's form writes from an address nobody reads.
ALTER TABLE bot_mails ADD COLUMN reply_to TEXT NOT NULL DEFAULT '';
