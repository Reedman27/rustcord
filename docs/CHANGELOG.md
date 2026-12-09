# Changelog

## Unreleased

### Added
- **Settings window rebuilt** (Qt build) with a sidebar like Discord's: General, Appearance,
  Themes, Plugins, Notifications, Rich Presence, Advanced, About. Every setting is in it,
  including the mod client, notification rules, Chromium switches and browser-RPC origins.
  Colour picker, list editors, file pickers, and a **Restart now** button when needed.
- **Theme manager**: list with name, version, author and description from the theme header;
  enable, reorder, edit, update, delete; install from a link (GitHub page links work), import a
  file, new theme from a template, two starter themes (*OLED Black*, *Accent Everywhere*).
- **Live apply**: theme, accent colour, colour scheme and zoom changes apply to the open
  window without a restart.
- **Online themes**: https links loaded live on every start (like Vencord's Online Themes).
- **Built-in editor** for themes, quick.css and plugins.
- **Rustcord plugins**: your own JavaScript files, run at document start or ready, isolated
  from each other, off until enabled. CLI: `rustcord plugins list|enable|disable|import|remove`.
- **Vencord / Equicord installer** in the settings window (install, update, status).
- New settings: `zoom` (Ctrl+= / Ctrl+- / Ctrl+0), `spellcheck` and `spellcheck_languages`
  (Qt), `hardware_acceleration`, `devtools` (Ctrl+Shift+I / F12, off by default).
- Shortcuts: Ctrl+R / F5 reload, Ctrl+Shift+R reload without cache.
- Tray menu: Reload Discord, Themes…, Plugins…, Edit Quick CSS…, Restart.
- CLI: `themes install|update|import|starters|remove`, `config keys`, `help`.
- Docs: `docs/THEMES.md`, `docs/PLUGINS.md`, `AUDIT.md`, screenshots.

### Fixed
- Theme `@import` was ignored when an accent colour or colour scheme was set, or when the
  theme was not the first one enabled (see AUDIT.md #1).
- Discord's lazily loaded stylesheets could override the theme (AUDIT.md #2).
- The theme observer ran on every DOM change in the page (AUDIT.md #3).
- `config set` accepts values with spaces; `mod_script` is validated.
