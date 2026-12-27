-- What the connection library logs while it tries every way to a device is no longer kept as a problem
-- (`problems/watch.rs`); what was kept of it goes.
DELETE FROM problems WHERE app = 'server' AND level <> 'crash' AND (source LIKE 'webrtc::%' OR source LIKE 'rtc::%' OR source LIKE 'rtc\_%' ESCAPE '\');
