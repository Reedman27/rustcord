// SPDX-FileCopyrightText: 2026 Reedman27
// SPDX-License-Identifier: LGPL-3.0-or-later
//! Command-line subcommands shared by both frontends (no browser engine involved):
//! `mods`, `config`, `themes`, `plugins`, `autostart`, `notify`, `rpc`. They go through
//! `rustcord_core::control`, the same validated code the settings window uses.

use std::io::Read;
use std::process::ExitCode;

use rustcord_core::control::{self, Ctx};
use rustcord_core::mods::{self, ModClient};
use rustcord_core::paths;
use rustcord_core::settings::{self, Settings};
use serde_json::{json, Value};

/// Download `url` over https, reading at most `limit` bytes.
pub fn fetch(url: &str, limit: usize) -> Result<Vec<u8>, String> {
    if !url.starts_with("https://") {
        return Err("only https downloads are allowed".into());
    }
    let resp = ureq::get(url)
        .header("User-Agent", "Rustcord")
        .call()
        .map_err(|e| e.to_string())?;
    let mut buf = Vec::new();
    resp.into_body()
        .into_reader()
        .take(limit as u64)
        .read_to_end(&mut buf)
        .map_err(|e| e.to_string())?;
    Ok(buf)
}

/// The control context for this user (XDG directories, this executable, real downloads).
pub fn ctx() -> Ctx<'static> {
    Ctx {
        config_dir: paths::config_dir(),
        data_dir: paths::data_dir(),
        exe: std::env::current_exe()
            .map(|p| p.to_string_lossy().into_owned())
            .unwrap_or_default(),
        fetch: &fetch,
    }
}

/// One control request; the reply on success, its error message otherwise.
fn call(req: Value) -> Result<Value, String> {
    let reply: Value = serde_json::from_str(&control::handle(&ctx(), &req.to_string()))
        .map_err(|e| e.to_string())?;
    if reply["ok"] == true {
        Ok(reply)
    } else {
        Err(reply["error"].as_str().unwrap_or("failed").to_string())
    }
}

const USAGE: &str = "usage:
  rustcord mods status
  rustcord mods install <vencord|equicord>   download and record the official userscript build
  rustcord mods update  <vencord|equicord>   same as install (replaces the bundle)
  rustcord mods enable  <vencord|equicord>   load it at startup (off by default)
  rustcord mods disable
  rustcord mods path <file.js|none>          use your own build (userplugins) instead of the installed one";

fn client_arg(args: &[String]) -> Option<ModClient> {
    args.get(1).and_then(|s| ModClient::parse(s))
}

pub fn run(args: &[String]) -> ExitCode {
    let data = paths::data_dir();
    let settings_path = paths::config_dir().join("settings.json");
    let mut s: Settings = settings::load_or_default(&settings_path);
    let save = |s: &Settings| {
        settings::save_atomic(&settings_path, s).map_err(|e| format!("cannot save settings: {e}"))
    };
    let result: Result<(), String> = match args.first().map(String::as_str) {
        Some("status") => {
            println!(
                "enabled: {}",
                s.mod_client.map(|c| c.name()).unwrap_or("no (off)")
            );
            if let Some(p) = &s.mod_script {
                println!("custom bundle: {p}");
            }
            for c in [ModClient::Vencord, ModClient::Equicord] {
                match mods::manifest(&data, c) {
                    Some(m) => println!(
                        "{}: installed, {} bytes, sha256 {}",
                        c.name(),
                        m.size,
                        m.sha256
                    ),
                    None => println!("{}: not installed", c.name()),
                }
            }
            Ok(())
        }
        Some("install") | Some("update") => match client_arg(args) {
            Some(c) => {
                println!("downloading {}", c.download_url());
                control::install_mod(&ctx(), c).map(|m| {
                    println!(
                        "installed {} ({} bytes, sha256 {})",
                        c.name(),
                        m.size,
                        m.sha256
                    )
                })
            }
            None => Err(USAGE.into()),
        },
        Some("enable") => match client_arg(args) {
            Some(c) => {
                s.mod_client = Some(c);
                save(&s).map(|_| {
                    println!("{} enabled; restart Rustcord", c.name());
                    if mods::manifest(&data, c).is_none() && s.mod_script.is_none() {
                        println!(
                            "note: not installed yet, run `rustcord mods install {}`",
                            c.name()
                        );
                    }
                })
            }
            None => Err(USAGE.into()),
        },
        Some("disable") => {
            s.mod_client = None;
            save(&s).map(|_| println!("mods disabled"))
        }
        Some("path") => match args.get(1) {
            Some(p) => {
                rustcord_core::edit::set_key(&mut s, "mod_script", p).and_then(|()| save(&s))
            }
            None => Err(USAGE.into()),
        },
        _ => Err(USAGE.into()),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("{e}");
            ExitCode::FAILURE
        }
    }
}

const CONFIG_USAGE: &str = "usage:
  rustcord config show                 print settings.json
  rustcord config keys                 list every key `config set` accepts
  rustcord config set <key> <value>    e.g. accent_color '#5865f2', zoom 1.1, devtools on,
                                       online_themes 'https://.../theme.css' (one per line)
  rustcord themes list                 installed themes (* = enabled, in apply order)
  rustcord themes enable|disable <name>
  rustcord themes install <https-link> download a theme (GitHub page links work)
  rustcord themes update <name>        download it again from where it came from
  rustcord themes import <file.css>    copy a theme file in
  rustcord themes starters             add the bundled starter themes
  rustcord themes remove <name>
  rustcord plugins list                user plugins in <config>/plugins (* = enabled)
  rustcord plugins enable|disable <name>
  rustcord plugins import <file.js>    copy a plugin in (stays disabled until you enable it)
  rustcord plugins remove <name>
  rustcord autostart enable|disable    XDG autostart entry for this executable
  rustcord rpc update-games            download Discord's list of known games (for detection)
  rustcord notify show                 selective notifications (Qt build): which servers may notify
  rustcord notify mode off|allow|block
  rustcord notify add|remove <server name>
  rustcord notify dms on|off           whether DMs pass when mode is allow or block
  rustcord notify badge on|off         unread count on tray icon and launcher
  rustcord notify backend auto|daemon|portal";

/// Handle the non-GUI subcommands. Returns `None` when `argv` is a normal launch.
pub fn dispatch(argv: &[String]) -> Option<ExitCode> {
    let rest = &argv[1.min(argv.len())..];
    match argv.first().map(String::as_str)? {
        "mods" => Some(run(rest)),
        "config" | "themes" | "plugins" | "autostart" | "notify" | "rpc" => {
            let result = settings_command(argv[0].as_str(), rest);
            Some(match result {
                Ok(()) => ExitCode::SUCCESS,
                Err(e) => {
                    eprintln!("{e}");
                    ExitCode::FAILURE
                }
            })
        }
        "help" | "--help" | "-h" => {
            println!("{CONFIG_USAGE}\n\n{USAGE}\n\nrustcord --settings opens the settings window (Qt build).");
            Some(ExitCode::SUCCESS)
        }
        _ => None,
    }
}

fn print_list(items: &Value, kind: &str) {
    let list = items.as_array().cloned().unwrap_or_default();
    if list.is_empty() {
        println!("no {kind}s");
    }
    for t in list {
        let meta = &t["meta"];
        let mut line = format!(
            "{} {}",
            if t["enabled"] == true { "*" } else { " " },
            t["name"].as_str().unwrap_or("")
        );
        if let Some(v) = meta["version"].as_str().filter(|v| !v.is_empty()) {
            line.push_str(&format!(" v{v}"));
        }
        if let Some(a) = meta["author"].as_str().filter(|v| !v.is_empty()) {
            line.push_str(&format!(" by {a}"));
        }
        if t["remote"] == true {
            line.push_str("  [online assets]");
        }
        println!("{line}");
    }
}

fn settings_command(cmd: &str, args: &[String]) -> Result<(), String> {
    use rustcord_core::edit;
    let dir = paths::config_dir();
    let path = dir.join("settings.json");
    let mut s: Settings = settings::load_or_default(&path);
    let save = |s: &Settings| {
        settings::save_atomic(&path, s).map_err(|e| format!("cannot save settings: {e}"))
    };
    let a = |i: usize| args.get(i).map(String::as_str);
    let restart = "(restart Rustcord, or use the settings window to apply live)";
    match (cmd, a(0)) {
        ("config", Some("show")) => {
            println!(
                "{}",
                serde_json::to_string_pretty(&s).map_err(|e| e.to_string())?
            );
            Ok(())
        }
        ("config", Some("keys")) => {
            for k in edit::KEYS {
                println!("{k}");
            }
            Ok(())
        }
        ("config", Some("set")) => match (a(1), args.get(2..).filter(|r| !r.is_empty())) {
            (Some(k), Some(v)) => {
                let v = v.join(" ");
                edit::set_key(&mut s, k, &v)?;
                save(&s)?;
                println!("{k} = {v}  {restart}");
                Ok(())
            }
            _ => Err(CONFIG_USAGE.into()),
        },
        ("themes", Some("list")) => {
            print_list(&call(json!({"op": "themes"}))?["themes"], "theme");
            Ok(())
        }
        ("themes", Some(op @ ("enable" | "disable"))) => match a(1) {
            Some(name) => {
                edit::set_theme(&mut s, &dir, name, op == "enable")?;
                save(&s)?;
                println!("theme {name} {op}d  {restart}");
                Ok(())
            }
            None => Err(CONFIG_USAGE.into()),
        },
        ("themes", Some(op @ ("install" | "update" | "import" | "remove"))) => {
            let arg = a(1).ok_or(CONFIG_USAGE)?;
            let r = match op {
                "install" => call(json!({"op": "theme_install_url", "url": arg}))?,
                "update" => call(json!({"op": "theme_update", "name": arg}))?,
                "import" => call(json!({"op": "theme_import_file", "path": arg}))?,
                _ => call(json!({"op": "theme_delete", "name": arg}))?,
            };
            match r["name"].as_str() {
                Some(n) => println!("installed as `{n}`; enable with `rustcord themes enable {n}`"),
                None if op == "update" => println!(
                    "{}",
                    if r["changed"] == true {
                        "updated"
                    } else {
                        "already up to date"
                    }
                ),
                None => println!("removed {arg}"),
            }
            Ok(())
        }
        ("themes", Some("starters")) => {
            let r = call(json!({"op": "theme_starters"}))?;
            println!("added: {}", r["written"]);
            Ok(())
        }
        ("plugins", Some("list")) => {
            print_list(&call(json!({"op": "plugins"}))?["plugins"], "plugin");
            Ok(())
        }
        ("plugins", Some(op @ ("enable" | "disable"))) => {
            let name = a(1).ok_or(CONFIG_USAGE)?;
            call(json!({"op": "plugin_enable", "name": name, "on": op == "enable"}))?;
            println!("plugin {name} {op}d  (reload Discord to apply)");
            Ok(())
        }
        ("plugins", Some("import")) => {
            let r = call(json!({"op": "plugin_import_file", "path": a(1).ok_or(CONFIG_USAGE)?}))?;
            let n = r["name"].as_str().unwrap_or("");
            println!("imported as `{n}` (disabled). Read it, then `rustcord plugins enable {n}`");
            Ok(())
        }
        ("plugins", Some("remove")) => {
            call(json!({"op": "plugin_delete", "name": a(1).ok_or(CONFIG_USAGE)?}))?;
            println!("removed");
            Ok(())
        }
        ("autostart", Some(op @ ("enable" | "disable"))) => {
            let exe = std::env::current_exe().map_err(|e| e.to_string())?;
            // config_dir is <xdg_config_home>/rustcord
            let xdg = dir.parent().ok_or("no config directory")?;
            edit::set_autostart(xdg, &exe.to_string_lossy(), op == "enable")?;
            println!("autostart {op}d");
            Ok(())
        }
        ("rpc", Some("update-games")) => {
            println!("downloading {}", control::GAMES_URL);
            let n = control::update_games(&ctx())?;
            println!("saved {n} known executables; enable with `config set rpc_detect_games on`");
            Ok(())
        }
        ("notify", Some("show")) => {
            println!(
                "{}",
                serde_json::to_string_pretty(&s.notifications).map_err(|e| e.to_string())?
            );
            Ok(())
        }
        ("notify", Some(op)) => {
            let rest = args[1..].join(" ");
            match op {
                "mode" => edit::set_key(&mut s, "notify_mode", &rest)?,
                "add" if !rest.is_empty() => s.notifications.add_server(&rest),
                "remove" if !rest.is_empty() => s.notifications.remove_server(&rest),
                "dms" => edit::set_key(&mut s, "notify_dms", &rest)?,
                "badge" => edit::set_key(&mut s, "notify_badge", &rest)?,
                "backend" => edit::set_key(&mut s, "notify_backend", &rest)?,
                _ => return Err(CONFIG_USAGE.into()),
            }
            save(&s)?;
            println!("ok  (restart Rustcord to apply)");
            Ok(())
        }
        _ => Err(CONFIG_USAGE.into()),
    }
}
