-- How a person wants their bots to talk: '' as the bots do by default, 'simple' in everyday words without tool names,
-- paths or codes, 'technical' naming them plainly. The person sets it by asking a bot.
ALTER TABLE people ADD COLUMN talk_style TEXT NOT NULL DEFAULT '';
