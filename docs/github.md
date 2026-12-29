# GitHub

Bots work with repositories, issues and pull requests through a GitHub connection. Each person connects their own
account; the bots then act as that person, within what the app or the token below may do.

## With a code

You make an app at GitHub once and enter a short code there from any device. The server needs no public address and
keeps no secret of the app.

1. Open <https://github.com/settings/applications/new>, give the app any name and homepage, and use the callback address
   the form in Discover > Connections > GitHub shows.
2. Tick "Enable Device Flow", save, and copy the client ID.
3. Give the client ID to the form, or run this on the server's machine (in a container,
   `docker exec -it <container> openrustbot-server github login`):

   ```
   openrustbot-server github login
   ```

4. Open the address it shows, enter the code, and choose the bots that use the connection.

An OAuth app reaches every repository you can. To give the bots only some of them, make a GitHub App instead: tick
"Enable Device Flow" there too, choose its permissions, install it on those repositories and use its client ID.

With the app's client secret you can also sign in through the browser. GitHub then sends the browser back to the
server's address, which has to be one your browser can open.

## With a token

A token you have already, such as the one the GitHub CLI keeps, can be handed over once:

```
gh auth token | openrustbot-server github login --with-token
```

It is read from the standard input, so it stays out of the shell's history, and kept encrypted. The server never reads
the CLI's own files. A token does not renew itself: when it is revoked or runs out, connect again. A
[fine-grained token](https://github.com/settings/personal-access-tokens/new) can be limited to some repositories.
