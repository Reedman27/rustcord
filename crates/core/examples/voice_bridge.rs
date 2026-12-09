// SPDX-License-Identifier: LGPL-3.0-or-later
//! Dev helper for the overlay tests: Rustcord's Rich Presence socket and bridge with the
//! voice bridge on, without a browser.
//!   cargo run -q -p rustcord-core --example voice_bridge -- <runtime dir> <bridge port>
//! Prints `token <hex>`, `ipc <path>` and `bridge <port>`, then serves until killed.
use std::io::Write;
use std::path::Path;
use std::sync::Arc;

use rustcord_core::rpc;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let (Some(dir), Some(port)) = (args.first(), args.get(1).and_then(|p| p.parse().ok())) else {
        eprintln!("usage: voice_bridge <runtime dir> <bridge port>");
        std::process::exit(2);
    };
    let token = rpc::enable_voice();
    let hub = Arc::new(rpc::Hub::default());
    let ipc = rpc::serve_ipc(Path::new(dir), hub.clone()).expect("ipc socket");
    let bridge = rpc::serve_bridge(port, hub).expect("bridge port");
    let mut out = std::io::stdout().lock();
    writeln!(out, "token {token}\nipc {}\nbridge {bridge}", ipc.display()).unwrap();
    out.flush().unwrap();
    drop(out);
    loop {
        std::thread::park();
    }
}
