# Security

## Reporting

Please don't open a public issue for a security problem. Use GitHub's
[private vulnerability reporting](https://github.com/Reedman27/rustcord/security/advisories/new)
on the Rustcord repository and put "WMDiscord" in the title.

## What WMDiscord touches

- **Network:** the local Discord client (127.0.0.1 websocket or a Unix socket owned by your
  UID), `streamkit.discord.com` for the one-time token exchange (or `discord.com` in app mode),
  and `cdn.discordapp.com` for avatars. Every HTTPS request verifies the peer and host name.
- **Files:** `${XDG_CONFIG_HOME:-~/.config}/wmdiscord/` holds `token-streamkit.json` or
  `token.json`. The directory is created `0700`. Each token is written to a temporary file
  created `0600` and then renamed over the old one, so it is never readable by others, even
  briefly. Avatars are cached under `~/.cache/wmdiscord/avatars/`.
  The pidfile is in `$XDG_RUNTIME_DIR`.
- **Discord:** read-only RPC commands. WMDiscord never sends mute, move, message or settings
  commands. It never reads Discord's own storage or account token.

## Things to know

- A saved token is a bearer credential for the scopes you approved. Don't share it.
  *Discord → Sign Out* or `wmdiscord --sign-out` deletes it.
- `WMDISCORD_CLIENT_SECRET` (app mode only) is read from the environment and never written to
  disk. Don't ship a build with a secret in it.
- `WMDISCORD_STREAMKIT_TOKEN_URL` only accepts `https://` or `http://` to a loopback address,
  so a stray environment variable cannot send your authorization code over plain HTTP to another
  machine.
- Remote control (`--toggle-overlay` and the others) only signals a process whose pidfile is
  yours and whose `/proc/<pid>/comm` is WMDiscord's.
- The X error handler only swallows errors on WMDiscord's own connections. Errors on other
  connections go to the previous handler.
