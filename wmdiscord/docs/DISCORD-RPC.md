# Discord RPC

WMDiscord talks only to the **Discord desktop client running on your machine**, over the same
local RPC that Discord's own StreamKit overlay and the open-source Discover overlay use. It never
connects to Discord's Gateway and never reads Discord's files or account token.

## Sign-in modes

### StreamKit (default, `--auth=streamkit`)

The client ID is that of Discord's StreamKit overlay (`207646673902501888`), which Discord lets
any local tool use for voice-overlay data. No Developer Portal app and no client secret are needed.

1. Connect over the websocket transport, with `Origin: http://localhost:3000`.
2. `AUTHORIZE` with the scopes `rpc`, `messages.read` and `rpc.notifications.read` and
   `prompt: "none"`. Discord shows its **Authorize** dialog once.
3. POST `{"code": "..."}` to `https://streamkit.discord.com/overlay/token`. The response contains
   an `access_token`.
4. `AUTHENTICATE` with that token, and save it to `token-streamkit.json`.

On later runs, step 4 uses the saved token and no dialog appears. If the token is rejected,
WMDiscord deletes it and asks again once.

This is not a documented public API. Discord can change or restrict it at any time. If it stops
working, the app mode below still works for people with an approved application.

### Your own application (`--auth=app`)

This is the 0.3 behavior. It needs an application whose RPC access Discord has approved
(`rpc.voice.read` is restricted), or a tester account on it.

```sh
export WMDISCORD_CLIENT_ID=...
export WMDISCORD_CLIENT_SECRET=...           # never stored by WMDiscord
export WMDISCORD_REDIRECT_URI=http://127.0.0.1/callback   # registered in OAuth2 → Redirects
wmdiscord --auth=app
```

`AUTHORIZE` asks for `rpc`, `identify` and `rpc.voice.read`, *without* `redirect_uri` (Discord
rejects it in the IPC frame). The code is then exchanged at `https://discord.com/api/oauth2/token`,
with the redirect URI included. The token goes to `token.json`. If `WMDISCORD_CLIENT_ID` is set
and no auth mode was chosen, app mode is used.

## Transports

| Transport | Where | Notes |
|---|---|---|
| Websocket | `ws://127.0.0.1:6463` … `6472` | Needed by StreamKit (the token exchange checks the origin) |
| IPC | `discord-ipc-0` … `9` in `$XDG_RUNTIME_DIR`, its `app/com.discordapp.Discord/` (Flatpak) and `snap.discord/` subdirectories, `$TMPDIR`, `$TMP`, `$TEMP`, `/tmp` | Only sockets owned by your own UID are used |

`auto` tries the websocket first in StreamKit mode and IPC first in app mode, then the other one.
Both answer `PING`, handle `CLOSE`, and cap frames at 4 MiB.

**Rustcord's Rich Presence server** also listens on these sockets. WMDiscord recognises its
`READY` (user id `1045800378228281345`, username `rustcord`):

- With Rustcord's **voice bridge** on (`rustcord config set overlay on`), the `READY` carries
  `config.rustcord_voice: true`. WMDiscord then uses that socket like the real client's, but
  skips OAuth: it sends `AUTHENTICATE` with a placeholder token, and Rustcord returns the user
  who is signed in to the page. The voice data comes from Discord's web page inside Rustcord.
  Rustcord also sends `SPEAKING_START` straight away for anyone who is already talking when
  you subscribe.
- Without it, Rustcord only implements `SET_ACTIVITY`. WMDiscord closes that connection and
  tries the next endpoint.

If the official client is running too, its websocket is tried first and wins.

## Session

After authentication, WMDiscord:

1. Subscribes to `VOICE_CHANNEL_SELECT`, `VOICE_SETTINGS_UPDATE` and `VOICE_CONNECTION_STATUS`.
2. Reads `GET_VOICE_SETTINGS` (your own mute and deafen state) and `GET_SELECTED_VOICE_CHANNEL`.
3. For the current channel, subscribes to `VOICE_STATE_CREATE/UPDATE/DELETE` and
   `SPEAKING_START/STOP` with `channel_id`. When you switch channels, it unsubscribes from the
   old one.

It only sends read commands. It never mutes, moves or sends messages.

### Reconnecting

When Discord quits or the connection drops, WMDiscord retries with a backoff that grows to 15 s
while no endpoint answers and to 30 s after failures. If you **cancel** the Authorize dialog,
it stops and waits instead of asking again in a loop. Use *Discord → Reconnect* (or
`wmdiscord --reconnect`) when you are ready.

## Environment variables

| Variable | Use |
|---|---|
| `WMDISCORD_AUTH`, `WMDISCORD_TRANSPORT` | Same as `--auth=` and `--transport=` |
| `WMDISCORD_CLIENT_ID`, `WMDISCORD_CLIENT_SECRET`, `WMDISCORD_REDIRECT_URI` | App mode |
| `WMDISCORD_RPC_PORT` | First websocket port to try (tests use this) |
| `WMDISCORD_RPC_ORIGIN` | Origin header for the websocket |
| `WMDISCORD_STREAMKIT_TOKEN_URL` | Token-exchange URL. Only `https://` or loopback `http://` is accepted. |
