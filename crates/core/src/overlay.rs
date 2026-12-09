// SPDX-License-Identifier: LGPL-3.0-or-later
//! Game overlay: start the overlay program (WMDiscord by default) next to Rustcord while the
//! `overlay` setting is on, and stop it again when Rustcord quits. The overlay reads voice
//! state from Rustcord's Rich Presence socket (see `voice.rs`); it is a separate program, so
//! its own license (WMDiscord: GPL-2.0-only) is unaffected.

use std::process::{Child, Command, Stdio};

use crate::settings::Settings;

/// Program and arguments of `overlay_command` (split on whitespace, no shell involved).
pub fn parse_command(cmd: &str) -> Option<(String, Vec<String>)> {
    let mut parts = cmd.split_whitespace().map(str::to_string);
    let program = parts.next()?;
    Some((program, parts.collect()))
}

/// Stops the overlay program when dropped (that is, when Rustcord exits).
pub struct Guard(Option<Child>);

impl Drop for Guard {
    fn drop(&mut self) {
        if let Some(child) = &mut self.0 {
            if let Ok(None) = child.try_wait() {
                // SIGTERM first so the overlay can clean up, then make sure.
                let _ = Command::new("kill").arg(child.id().to_string()).status();
                for _ in 0..20 {
                    if !matches!(child.try_wait(), Ok(None)) {
                        return;
                    }
                    std::thread::sleep(std::time::Duration::from_millis(50));
                }
                let _ = child.kill();
            }
            let _ = child.wait();
        }
    }
}

/// Start the overlay program if the overlay is on. Never fails Rustcord: a missing program
/// is only reported.
pub fn start(settings: &Settings) -> Guard {
    if !settings.overlay || !settings.rpc {
        if settings.overlay {
            eprintln!("rustcord: the game overlay needs `rpc` on; overlay not started");
        }
        return Guard(None);
    }
    let Some((program, args)) = parse_command(&settings.overlay_command) else {
        return Guard(None);
    };
    match Command::new(&program)
        .args(&args)
        .stdin(Stdio::null())
        .spawn()
    {
        Ok(child) => {
            eprintln!("rustcord: started overlay `{}`", settings.overlay_command);
            Guard(Some(child))
        }
        Err(e) => {
            eprintln!(
                "rustcord: could not start overlay `{program}`: {e} \
                 (install WMDiscord with wmdiscord/scripts/install.sh, or set overlay_command)"
            );
            Guard(None)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn command_parsing() {
        assert_eq!(
            parse_command("  wmdiscord   --hide-panel "),
            Some(("wmdiscord".into(), vec!["--hide-panel".into()]))
        );
        assert_eq!(parse_command(""), None);
        assert_eq!(parse_command("   "), None);
    }

    #[test]
    fn off_or_missing_program_starts_nothing() {
        let mut s = Settings::default();
        assert!(start(&s).0.is_none());
        s.overlay = true;
        s.overlay_command = "/nonexistent/overlay-program".into();
        assert!(start(&s).0.is_none());
        s.rpc = false;
        s.overlay_command = "true".into();
        assert!(start(&s).0.is_none());
    }

    #[test]
    fn started_program_is_stopped_on_drop() {
        let s = Settings {
            overlay: true,
            overlay_command: "sleep 30".into(),
            ..Default::default()
        };
        let g = start(&s);
        let pid = g.0.as_ref().unwrap().id();
        assert!(std::path::Path::new(&format!("/proc/{pid}")).exists());
        let t = std::time::Instant::now();
        drop(g);
        assert!(t.elapsed() < std::time::Duration::from_secs(3));
        let gone = !std::path::Path::new(&format!("/proc/{pid}")).exists()
            || std::fs::read_to_string(format!("/proc/{pid}/stat"))
                .map_or(true, |st| st.contains(") Z"));
        assert!(gone);
    }
}
