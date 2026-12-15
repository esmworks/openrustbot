# Backups

The server binary writes the whole data folder (the access key and CLI logins included) to one archive sealed with a
password of at least 12 characters. It can run while the server runs.

```sh
OPENRUSTBOT_BACKUP_PASSWORD=… openrustbot-server backup --data-dir data --out ~/backups/openrustbot.orb
OPENRUSTBOT_BACKUP_PASSWORD=… openrustbot-server verify ~/backups/openrustbot.orb
OPENRUSTBOT_BACKUP_PASSWORD=… openrustbot-server restore ~/backups/openrustbot.orb --data-dir new-data
```

- **Where to keep it:** the archive must be written outside the data folder; keep it somewhere else too.
- **The secret key:** when it is given with `OPENRUSTBOT_SECRET_KEY` it is not in the archive. Keep it as well, or set
  the provider keys again after a restore.
- **Restoring:** `restore` needs a missing or empty data folder and refuses a backup from a newer server.
- **In Docker:** write the backup to `/tmp` in the container, copy it out with `docker cp`, and restore it into a new
  volume with a one-off container.
