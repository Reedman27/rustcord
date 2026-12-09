#!/usr/bin/env python3
# SPDX-License-Identifier: LGPL-3.0-or-later
"""Voice bridge, end to end: Rustcord's page script (page/voice.js) in headless Chromium,
reading stand-in Discord voice stores, reports to Rustcord's real bridge; a client on
Rustcord's discord-ipc socket then sees the channel and live events, as WMDiscord would.

Usage: verify_voice_bridge.py [--hold SECONDS]
  --hold keeps the page (and the bridge) running so an overlay can be tested against it;
  the runtime directory is printed as `ipc-dir <path>`.
"""
import json, os, pathlib, socket, struct, subprocess, sys, tempfile, time
from playwright.sync_api import sync_playwright

root = pathlib.Path(__file__).resolve().parent.parent

MOCK = r"""
window.__mock = (function () {
  const listeners = [];
  const store = (name, impl) => Object.assign(impl, { getName: () => name, addChangeListener: f => listeners.push(f) });
  const state = { channel: "100", speaking: {}, selfMute: false, extra: false };
  const users = {
    "1": { id: "1", username: "me", globalName: "Me" },
    "2": { id: "2", username: "pal", avatar: "0123abcd" },
    "3": { id: "3", username: "newcomer" },
  };
  const modules = {
    a: { exports: { Z: store("SelectedChannelStore", { getVoiceChannelId: () => state.channel }) } },
    b: { exports: { ZP: store("VoiceStateStore", { getVoiceStatesForChannel: id => {
      if (id !== "100") return {};
      const s = { "1": { userId: "1", selfMute: state.selfMute }, "2": { userId: "2" } };
      if (state.extra) s["3"] = { userId: "3", selfDeaf: true };
      return s;
    } }) } },
    c: { exports: store("UserStore", { getCurrentUser: () => users["1"], getUser: id => users[id] }) },
    d: { exports: { default: store("ChannelStore", { getChannel: id => ({ id, name: "Squad Voice", guild_id: "9" }) }) } },
    e: { exports: { Z: store("SpeakingStore", { isSpeaking: id => !!state.speaking[id] }) } },
    f: { exports: { Z: store("GuildMemberStore", { getNick: (g, id) => (id === "2" ? "Pally" : null) }) } },
    g: { exports: { Z: store("MediaEngineStore", { isSelfMute: () => state.selfMute, isSelfDeaf: () => false }) } },
    h: { exports: { get boom() { throw new Error("lazy export"); } } },
    i: { exports: null },
  };
  const req = { c: modules };
  window.webpackChunkdiscord_app = { push(chunk) { chunk[2](req); return 1; }, pop() {} };
  return { state, emit() { listeners.forEach(f => f()); } };
})();
"""


def frame(op, obj):
    body = json.dumps(obj).encode()
    return struct.pack("<II", op, len(body)) + body


def read(sock):
    head = b""
    while len(head) < 8:
        chunk = sock.recv(8 - len(head))
        if not chunk:
            raise EOFError
        head += chunk
    op, n = struct.unpack("<II", head)
    body = b""
    while len(body) < n:
        body += sock.recv(n - len(body))
    return op, json.loads(body)


class Client:
    def __init__(self, path):
        self.s = socket.socket(socket.AF_UNIX)
        self.s.settimeout(5)
        self.s.connect(path)
        self.s.sendall(frame(0, {"v": 1, "client_id": "207646673902501888"}))
        self.ready = read(self.s)[1]
        self.events = []
        self.n = 0

    def cmd(self, cmd, args=None, evt=None):
        self.n += 1
        nonce = f"t{self.n}"
        msg = {"cmd": cmd, "nonce": nonce, "args": args or {}}
        if evt:
            msg["evt"] = evt
        self.s.sendall(frame(1, msg))
        while True:
            _, v = read(self.s)
            if v.get("nonce") == nonce:
                return v
            self.events.append(v)

    def wait_event(self, evt, timeout=5):
        end = time.time() + timeout
        while time.time() < end:
            for e in self.events:
                if e.get("evt") == evt:
                    self.events.remove(e)
                    return e
            try:
                self.events.append(read(self.s)[1])
            except socket.timeout:
                pass
        raise AssertionError(f"no {evt} event")


def check(cond, what):
    print(("ok   " if cond else "FAIL ") + what)
    if not cond:
        raise SystemExit(1)


def main():
    hold = float(sys.argv[sys.argv.index("--hold") + 1]) if "--hold" in sys.argv else 0
    run = pathlib.Path(tempfile.mkdtemp(prefix="rustcord-voice-"))
    os.chmod(run, 0o700)
    port = 47500 + os.getpid() % 400
    bridge = subprocess.Popen(
        ["cargo", "run", "-q", "-p", "rustcord-core", "--example", "voice_bridge", "--", str(run), str(port)],
        cwd=root, stdout=subprocess.PIPE, text=True)
    try:
        info = dict(bridge.stdout.readline().split(" ", 1) for _ in range(3))
        info = {k: v.strip() for k, v in info.items()}
        script = subprocess.run(
            ["cargo", "run", "-q", "-p", "rustcord-core", "--example", "dump", "--", "page-script",
             str(run), info["bridge"], info["token"]],
            input=b"", capture_output=True, check=True, cwd=root).stdout.decode()
        with sync_playwright() as pw:
            exe = os.environ.get("CHROMIUM") or ("/opt/pw-browsers/chromium" if os.path.exists("/opt/pw-browsers/chromium") else None)
            browser = pw.chromium.launch(**({"executable_path": exe} if exe and os.path.isfile(exe) else {}))
            # Rustcord grants Discord's page the loopback permission (nav::grant_loopback);
            # here the browser context does the same.
            ctx = browser.new_context()
            try:
                ctx.grant_permissions(["local-network-access"], origin="https://discord.com")
            except Exception:
                ctx.close()
                browser.close()
                browser = pw.chromium.launch(args=["--disable-features=LocalNetworkAccessChecks"],
                                             **({"executable_path": exe} if exe and os.path.isfile(exe) else {}))
                ctx = browser.new_context()
            page = ctx.new_page()
            errs = []
            msgs = []
            page.on("pageerror", lambda e: errs.append(str(e)))
            page.on("console", lambda m: msgs.append(m.text))
            page.route("https://discord.com/**", lambda r: r.fulfill(
                content_type="text/html", body="<!doctype html><html><head></head><body></body></html>"))
            page.add_init_script(MOCK)
            page.add_init_script(script)
            page.goto("https://discord.com/channels/@me")

            c = Client(info["ipc"])
            check(c.ready["data"]["config"].get("rustcord_voice") is True, "READY advertises the voice bridge")
            c.cmd("SUBSCRIBE", evt="VOICE_CHANNEL_SELECT")
            try:
                c.wait_event("VOICE_CHANNEL_SELECT", timeout=10)
            except AssertionError:
                print("debug:", page.evaluate("JSON.stringify(window.__rustcordVoice)"), errs, msgs)
                raise
            check(not errs, f"page script ran without errors {errs[:2]}")
            stores = page.evaluate("window.__rustcordVoice.stores")
            check(len(stores) == 7, f"found Discord's voice stores {stores}")

            ch = c.cmd("GET_SELECTED_VOICE_CHANNEL")["data"]
            check(ch and ch["name"] == "Squad Voice" and ch["guild_id"] == "9", "selected channel reported")
            names = [v["nick"] for v in ch["voice_states"]]
            check(names == ["Me", "Pally"], f"members with display names and server nicks {names}")
            check(ch["voice_states"][1]["user"]["avatar"] == "0123abcd", "avatar hash passed through")
            me = c.cmd("AUTHENTICATE", {"access_token": "rustcord"})["data"]["user"]
            check(me["id"] == "1", "AUTHENTICATE returns the signed-in user")

            c.cmd("SUBSCRIBE", {"channel_id": "100"}, "SPEAKING_START")
            c.cmd("SUBSCRIBE", {"channel_id": "100"}, "VOICE_STATE_CREATE")
            c.cmd("SUBSCRIBE", evt="VOICE_SETTINGS_UPDATE")
            page.evaluate("__mock.state.speaking['2'] = true; __mock.emit()")
            e = c.wait_event("SPEAKING_START")
            check(e["data"] == {"user_id": "2", "channel_id": "100"}, "speaking is pushed live")
            page.evaluate("__mock.state.extra = true; __mock.emit()")
            e = c.wait_event("VOICE_STATE_CREATE")
            check(e["data"]["user"]["username"] == "newcomer" and e["data"]["voice_state"]["self_deaf"],
                  "someone joining is pushed live")
            page.evaluate("__mock.state.selfMute = true; __mock.emit()")
            e = c.wait_event("VOICE_SETTINGS_UPDATE")
            check(e["data"]["mute"] is True, "your own mute is pushed live")

            if hold:
                print("ipc-dir", run, flush=True)
                time.sleep(hold)

            page.close()
            e = c.wait_event("VOICE_CHANNEL_SELECT", timeout=10)
            check(e["data"]["channel_id"] is None, "closing the page clears the channel")

            # A page without the token cannot report.
            page = ctx.new_page()
            page.route("https://discord.com/**", lambda r: r.fulfill(content_type="text/html", body="<html></html>"))
            page.add_init_script(MOCK)
            page.add_init_script(script.replace(info["token"], "0" * 32))
            page.goto("https://discord.com/app")
            page.wait_for_timeout(2500)
            check(c.cmd("GET_SELECTED_VOICE_CHANNEL")["data"] is None, "a wrong token is ignored")
            browser.close()
        print("PASS: voice bridge")
    finally:
        bridge.kill()


if __name__ == "__main__":
    main()
