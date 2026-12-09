# Themes

Rustcord applies CSS themes to the Discord web app, in both builds (Qt and CEF). Themes
written for **BetterDiscord** or **Vencord / Equicord** (`*.theme.css`) work unchanged. You do
not need a client mod for themes.

Everything on this page can be done from **Settings → Themes** (Qt build: tray menu,
`Ctrl+,`, or `rustcord-qt --settings`) or from the command line.

![The Themes page](screenshots/settings-themes.png)

## Where themes live

| Path | What it is |
|---|---|
| `~/.config/rustcord/themes/<name>.css` | One theme per file. Turn it on by name. |
| `~/.config/rustcord/themes/sources.json` | Where downloaded themes came from, so **Update** can fetch them again. |
| `~/.config/rustcord/quick.css` | Your own CSS, always applied last. |
| `"online_themes"` in `settings.json` | Links loaded live on every start, like Vencord's "Online Themes". |

## Ways to add a theme

| In the settings window | Command line | What happens |
|---|---|---|
| **Install from link…** | `rustcord themes install <link>` | Downloads the CSS once and turns it on. A GitHub file page link (`github.com/…/blob/…`) is rewritten to the raw file. |
| **Import file…** | `rustcord themes import <file.css>` | Copies a file in. Named after its `@name` header. Never overwrites: a clash gets `-2`. |
| **New theme** | | Creates a commented template and opens it in the editor. |
| **Add starter themes** | `rustcord themes starters` | Adds *OLED Black* and *Accent Everywhere*. |
| *Online themes* box | `rustcord config set online_themes <link>` | Loads the link live each start, so it always follows the author's latest version. |

Only `https://` links are accepted. Downloads are capped at 2 MB and refused if they turn out
to be an HTML page (the usual result of copying a GitHub page link instead of the raw file).

## Turning themes on, order and live apply

Tick a theme to turn it on. Enabled themes apply **from top to bottom**, so the lowest one
wins where two set the same thing; use **Move up / Move down** to change that. `quick.css`
always comes last.

Theme changes apply to the open window right away: ticking a theme, reordering, saving in
the editor, changing the accent colour or colour scheme. Nothing needs a restart, with one
exception: if the Qt build was started without anything that needs remote assets, the
first theme that loads fonts or images from another site needs one restart so the CSP bypass
(below) can start.

## The header

Rustcord reads the same header as BetterDiscord and Vencord and shows it in the list:

```css
/**
 * @name Midnight
 * @author you
 * @description A darker Discord.
 * @version 1.2.0
 * @source https://github.com/you/midnight
 */
```

The legacy BetterDiscord `//META{...}*//` line is read as well.

## Your accent colour

**Settings → Appearance → Accent color** sets `--rustcord-accent` on the page. Use it in any
theme or in quick.css:

```css
:root { --brand-500: var(--rustcord-accent, #5865f2); }
```

The *Accent Everywhere* starter theme does exactly that for Discord's brand colour, links and
mentions.

## `@import` and online assets

Most published themes are a short file with `@import url(https://…/theme.css)`. Two things
make those work in Rustcord:

1. **Import hoisting.** CSS ignores an `@import` that comes after any other rule. Because
   Rustcord combines your accent colour, every enabled theme and quick.css into one
   stylesheet, it moves every top-level `@import` to the very top (strings, comments and
   imports nested in `@media` are left alone). Without this, a theme's import silently stops
   working as soon as you set an accent colour or enable a second theme.
2. **CSP bypass.** Discord's Content-Security-Policy blocks stylesheets, fonts and images from
   other sites. When an enabled theme, an online theme link or quick.css loads anything
   remote, Rustcord bypasses the CSP for Discord's page: in-process in the CEF build, and
   through a loopback DevTools connection in the Qt build (Settings → Advanced → "Let online
   themes and mods load assets" turns that off).

## Why the theme wins

The theme `<style>` element is placed at the end of `<html>`, after everything Discord puts
in `<head>`. Discord loads stylesheets lazily while you use it; a theme in `<head>` would lose
to them on equal specificity. A small observer that watches only the direct children of
`<html>` (not the whole page) puts the element back at the end if Discord removes it or adds
something after it.

## Editing

**Edit…** opens the built-in editor (monospace, `Ctrl+S` saves, unsaved changes are never
dropped without asking). **Save and apply** writes the file atomically and applies it to the
open window. **Edit Quick CSS…** is also in the tray menu.

## Discord's CSS variables

Discord styles itself through CSS custom properties. Since the 2025 visual refresh there are
two generations of names (`--background-primary` and friends, and `--background-base-low`,
`--background-surface-high`, …). The starter themes set both; whichever the running client
uses takes effect. Discord can rename them at any time, which is the main reason any theme,
in any client, breaks. The OLED starter was checked against the live discord.com login page.
