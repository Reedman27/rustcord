# Changelog

## 0.4.0 (2026-12-09)

WMDiscord comes back from the archive and moves into the Rustcord repository as a separate
GPL-2.0-only program.

### Fixed
- **The overlay never actually got its X11 settings.** The window lookup matched GNUstep's
  invisible 1×1 group-leader window, which has the same title. The "above", "sticky" and
  click-through settings went to that window. Windows are now found by their real XID.
- **The overlay could not stay over fullscreen games.** EWMH puts fullscreen windows above
  "always on top" ones. The overlay is now unmanaged (override-redirect) and kept on top by a
  watcher thread.
- People who were not in the channel could appear as soon as a `SPEAKING_START` arrived for them.
- A roster refresh cleared everyone's speaking state.
- JSON `null` values (`nick`, `avatar`) crashed or showed "<null>".
- Switching channels kept the old channel's members.
- Server-suppressed users did not show as muted.
- Default avatars of users who still have a discriminator used the wrong bucket.
- Failed avatar downloads were not retried later. Corrupt cached files were not replaced.
- The token file was briefly world-readable between being written and `chmod`.
- The Flatpak and Snap Discord clients' sockets were never found. Sockets owned by other users
  were accepted.
- Discord's `PING` frames went unanswered, so Discord eventually dropped the connection.
- Cancelling Discord's Authorize dialog made it pop up again in a loop.
- The unit test expected the wrong count and had never passed. The scripts were not executable.

### Added
- Discord-style **game overlay** that appears automatically over games, with game detection by
  class, fullscreen state and monitor coverage, user allow and ignore lists, and a screen-locker
  rule. It is click-through, shaped, multi-monitor aware, and has a corner choice and an
  only-speakers mode.
- **StreamKit sign-in** (default): no Developer Portal app or client secret. The 0.3 own-app mode
  is kept as `--auth=app`.
- **Websocket transport** alongside IPC. WMDiscord skips Rustcord's Rich Presence server.
- **Window Maker integration:** a real titled panel, a live dock icon, an app menu,
  remote-control flags, single instance and an autostart installer.
- Global hotkeys (Ctrl+Alt+I/O/P), configurable through `defaults`.
- Your own mute and deafen state in the panel, the overlay and the dock icon.
- Unit tests for game detection and websocket framing. An end-to-end test with Xvfb, Window
  Maker, a stand-in Discord and a stand-in game.

- **Rustcord support:** WMDiscord uses Rustcord's voice bridge (its `discord-ipc` socket with
  `config.rustcord_voice`), so the overlay works with Rustcord and no official client. Rustcord
  starts it with its `overlay` setting.
- A background start (`--hide-panel`) while WMDiscord is already running does nothing, instead
  of toggling the running panel.

### Changed
- The channel roster is handed to the model *before* subscribing to the channel's events, so
  a `SPEAKING_START` that arrives straight away is not dropped.
- `WMOverlayView` became `WMPanelView` (no fake titlebar). `WMX11Hints` became `WMX11` and
  `WMX11Watcher`.
- Licensing and authorship are unchanged: GPL-2.0-only.

## 0.3.2 and earlier

Experimental snapshots from the standalone `wmdiscord` repository, which was archived at 0.3.2.
They used IPC only, required your own Discord application with approved `rpc.voice.read`, and
had a single floating window. The build was confirmed on EndeavourOS. The window was never
confirmed to appear correctly.
