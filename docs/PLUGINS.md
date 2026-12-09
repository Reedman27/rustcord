# Plugins

Rustcord has two kinds of plugins, and you can use both at once:

| | Vencord / Equicord | Rustcord plugins |
|---|---|---|
| What | A full client mod with hundreds of plugins and its own settings inside Discord | Your own small JavaScript files |
| Where to set up | Settings → Plugins → Client mod, or `rustcord mods …` | Settings → Plugins → Rustcord plugins, or `rustcord plugins …` |
| Default | Off | Off (each plugin is turned on by hand) |
| Builds | Qt and CEF | Qt and CEF |

![The Plugins page](screenshots/settings-plugins.png)

> **Read this first.** Plugins and client mods run inside Discord with the same access as
> Discord itself, including your login. Only run code you wrote, have read, or got from the
> project that publishes it. Never install something a stranger sends you to "unlock" a
> feature: that is the most common way Discord accounts get stolen. Discord's terms also
> forbid client modifications; using them is your choice and your risk.

## Vencord and Equicord

Rustcord runs the projects' own **userscript builds** unmodified at document start, so their
plugins, settings and themes behave as in the browser extension (settings are kept in the
Discord page's storage, in Rustcord's profile).

1. **Settings → Plugins → Vencord and Equicord builds → Install** (or
   `rustcord mods install equicord`). The download's SHA-256 is recorded.
2. Pick it under **Client mod** (or `rustcord mods enable equicord`) and restart.
3. Open Discord's settings: the Vencord / Equicord sections are there.

The bundle is checked against its recorded hash on every start and is not loaded if it
changed. Updating is manual (**Update** / `rustcord mods update equicord`), because the bundle
runs with full page access. To use your own build (with `userplugins`), choose it under
**Custom build** (or `rustcord mods path /abs/path/Equicord.user.js`).

Verified: the real Equicord build starts in Rustcord's Qt build with 376 plugins registered
(see `scripts/qt_e2e/run.sh`).

### Limits of the userscript builds

- Plugins that need Vesktop's native layer (`VencordNative`: file access, custom window
  controls, native updater) are unavailable.
- Cross-origin requests from plugins use `fetch`, so they only reach hosts that send CORS
  headers. Rustcord deliberately does **not** give the page a native, CORS-free request
  function: in the userscript build that function would sit in the page's main world, where
  any script on discord.com could use it to reach your local network.
- Equicloud settings sync is not implemented.

## Rustcord plugins

A Rustcord plugin is one JavaScript file in `~/.config/rustcord/plugins/<name>.js`. It runs on
Discord pages only, in the page itself, each in its own function and `try`, so a plugin that
throws does not stop the others.

```js
/**
 * @name Compact Mode
 * @author you
 * @description Tighter message spacing.
 * @version 1.0.0
 */
rustcord.addStyle("[class*=message_]{padding-block:1px}");
console.log("[" + rustcord.plugin + "] loaded");
```

Each plugin gets a small `rustcord` object:

| | |
|---|---|
| `rustcord.plugin` | This plugin's name. |
| `rustcord.addStyle(css)` | Adds a `<style>` element and returns it. |

### When it runs

By default a plugin runs once the document is ready. Add `@run-at document-start` to the
header (JSDoc or userscript style) to run before Discord's own scripts, for example to patch
webpack. Document-start plugins run after Vencord / Equicord, so they can use its API.

```js
// ==UserScript==
// @name    Early Bird
// @run-at  document-start
// ==/UserScript==
```

### Managing plugins

| Settings window | Command line |
|---|---|
| **New plugin** (template, opens the editor) | |
| **Import file…** | `rustcord plugins import <file.js>` |
| tick / untick | `rustcord plugins enable|disable <name>` |
| **Edit…** → **Save and reload Discord** | |
| **Delete** | `rustcord plugins remove <name>` |
| | `rustcord plugins list` |

Imported plugins always start **off**, and turning one on asks for confirmation. There is no
"install from link" for plugins, on purpose. Plugins take effect when Discord reloads
(`Ctrl+R`, or the **Reload Discord** button).
