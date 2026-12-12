-- A link to the openrustbot.com account was stored with the kind `leafbot`, the product's name when the link was made.
-- The server now reads and writes `openrustbot`, so a server linked before keeps its link.
UPDATE account_link SET kind = 'openrustbot' WHERE kind = 'leafbot';
