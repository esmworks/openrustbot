-- A routine's runs write in the bot's main chat, so the person reads their bot in one place; what a routine kept of
-- an ask to run apart is cleared.
UPDATE routines SET settings = json_set(settings, '$.runIn', 'chat')
 WHERE json_valid(settings) AND json_extract(settings, '$.runIn') IN ('own', 'each');
