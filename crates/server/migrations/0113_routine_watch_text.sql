-- What the watched page or tool read at the last look, so the next run is told what was taken out and added.
ALTER TABLE routines ADD COLUMN watch_text TEXT;
