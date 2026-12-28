-- That a device found no way to the server was guessed from its silence, and was mostly a phone put away while it
-- connected; the device now says it itself (`relay::host`). What was guessed goes.
DELETE FROM problems WHERE app = 'server' AND source = 'relay::host' AND kind LIKE 'a device found no way to this server%';
