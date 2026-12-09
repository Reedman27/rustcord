#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-2.0-only
"""A stand-in for the Discord desktop client's local RPC, for the end-to-end test.

Serves, with only the Python standard library:
  * a decoy on ws port BASE that answers like Rustcord's Rich Presence server
    (READY user id 1045800378228281345, every command acknowledged with null),
  * the "real" client on ws port BASE+1 (Origin must be http://localhost:3000,
    client_id must be StreamKit's) and on the IPC socket $XDG_RUNTIME_DIR/discord-ipc-0,
  * a StreamKit-style token endpoint on http://127.0.0.1:TOKEN_PORT/overlay/token.

After authentication it plays a short script of voice events.  Every command
it receives is appended to the log file given with --log, one JSON per line.
"""
import argparse
import base64
import hashlib
import json
import os
import socket
import struct
import threading
import time
from http.server import BaseHTTPRequestHandler, HTTPServer

STREAMKIT = "207646673902501888"
TOKEN = "fake-access-token"
CODE = "fake-auth-code"
LOCK = threading.Lock()
LOG = None
DECLINE = False


def log(entry):
    with LOCK:
        with open(LOG, "a", encoding="utf-8") as handle:
            handle.write(json.dumps(entry) + "\n")


def user(uid, name, avatar=None):
    return {"id": uid, "username": name, "global_name": name, "discriminator": "0", "avatar": avatar, "bot": False}


MEMBERS = [
    ("100000000000000001", "Reed"), ("100000000000000002", "Nova"),
    ("100000000000000003", "月の騎士"), ("100000000000000004", "Kat"),
]


def voice_state(uid, name, mute=False, deaf=False):
    return {"nick": name, "mute": False, "volume": 100, "pan": {"left": 1, "right": 1},
            "voice_state": {"mute": False, "deaf": False, "self_mute": mute, "self_deaf": deaf, "suppress": False},
            "user": user(uid, name)}


def channel():
    return {"id": "555", "guild_id": "777", "name": "Squad Voice", "type": 2,
            "voice_states": [voice_state(uid, name, mute=(name == "Kat")) for uid, name in MEMBERS]}


class Session:
    """Protocol logic shared by both transports. send(obj) writes one message."""

    def __init__(self, send, decoy):
        self.send = send
        self.decoy = decoy
        self.authed = False
        self.subscribed = set()

    def ready(self):
        if self.decoy:
            uid, name = "1045800378228281345", "rustcord"
        else:
            uid, name = "100000000000000001", "Reed"
        self.send({"cmd": "DISPATCH", "evt": "READY", "nonce": None,
                   "data": {"v": 1, "config": {}, "user": user(uid, name)}})

    def reply(self, msg, data, evt=None):
        self.send({"cmd": msg.get("cmd"), "evt": evt, "nonce": msg.get("nonce"), "data": data})

    def handle(self, msg):
        log({"decoy": self.decoy, "cmd": msg.get("cmd"), "evt": msg.get("evt"), "args": msg.get("args")})
        cmd = msg.get("cmd")
        if self.decoy:
            self.reply(msg, None)
            return
        if cmd == "AUTHORIZE":
            time.sleep(0.5)  # the user clicks "Authorize" (or "Cancel")
            if DECLINE:
                self.reply(msg, {"code": 5000, "message": "OAuth2 Error: access_denied"}, evt="ERROR")
            else:
                self.reply(msg, {"code": CODE})
        elif cmd == "AUTHENTICATE":
            if msg.get("args", {}).get("access_token") == TOKEN:
                self.authed = True
                self.reply(msg, {"user": user("100000000000000001", "Reed"),
                                 "scopes": ["rpc", "messages.read", "rpc.notifications.read"],
                                 "application": {"id": STREAMKIT}})
            else:
                self.reply(msg, {"code": 4009, "message": "Invalid access token"}, evt="ERROR")
        elif not self.authed:
            self.reply(msg, {"code": 4006, "message": "Not authenticated"}, evt="ERROR")
        elif cmd == "SUBSCRIBE":
            self.subscribed.add(msg.get("evt"))
            self.reply(msg, {"evt": msg.get("evt")})
        elif cmd == "UNSUBSCRIBE":
            self.reply(msg, {"evt": msg.get("evt")})
        elif cmd == "GET_VOICE_SETTINGS":
            self.reply(msg, {"mute": False, "deaf": False})
        elif cmd == "GET_SELECTED_VOICE_CHANNEL":
            self.reply(msg, channel())
            if not getattr(self, "scripted", False):
                self.scripted = True
                threading.Thread(target=self.script, daemon=True).start()
        else:
            self.reply(msg, None)

    def dispatch(self, evt, data):
        self.send({"cmd": "DISPATCH", "evt": evt, "nonce": None, "data": data})

    def script(self):
        time.sleep(1.0)
        self.dispatch("SPEAKING_START", {"user_id": "100000000000000002", "channel_id": "555"})
        self.dispatch("SPEAKING_START", {"user_id": "999", "channel_id": "555"})  # unknown user: ignored
        time.sleep(0.5)
        self.dispatch("VOICE_STATE_CREATE", voice_state("100000000000000005", "Late Joiner"))
        self.dispatch("VOICE_SETTINGS_UPDATE", {"mute": True, "deaf": False})
        time.sleep(0.5)
        self.dispatch("VOICE_STATE_DELETE", {"user": user("100000000000000004", "Kat")})


# ---- websocket ----

def ws_parse(buf):
    """Return (opcode, payload, consumed) for one complete client frame, or None."""
    if len(buf) < 2:
        return None
    length = buf[1] & 0x7F
    offset = 2
    if length == 126:
        if len(buf) < 4:
            return None
        length = struct.unpack(">H", bytes(buf[2:4]))[0]
        offset = 4
    elif length == 127:
        if len(buf) < 10:
            return None
        length = struct.unpack(">Q", bytes(buf[2:10]))[0]
        offset = 10
    if not buf[1] & 0x80:
        raise ValueError("client frame not masked")
    need = offset + 4 + length
    if len(buf) < need:
        return None
    mask = buf[offset:offset + 4]
    payload = bytes(b ^ mask[i % 4] for i, b in enumerate(buf[offset + 4:need]))
    return buf[0] & 0x0F, payload, need


def ws_recv(conn, buf):
    while True:
        frame = ws_parse(buf)
        if frame:
            opcode, payload, used = frame
            del buf[:used]
            return opcode, payload
        data = conn.recv(65536)
        if not data:
            return None, None
        buf.extend(data)


def ws_send(conn, obj):
    payload = json.dumps(obj).encode()
    header = bytearray([0x81])
    if len(payload) < 126:
        header.append(len(payload))
    elif len(payload) < 65536:
        header.append(126)
        header += struct.pack(">H", len(payload))
    else:
        header.append(127)
        header += struct.pack(">Q", len(payload))
    conn.sendall(bytes(header) + payload)


def serve_ws(port, decoy):
    server = socket.socket(socket.AF_INET, socket.SOCK_STREAM)
    server.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1)
    server.bind(("127.0.0.1", port))
    server.listen(4)

    def client(conn):
        head = b""
        while b"\r\n\r\n" not in head:
            data = conn.recv(4096)
            if not data:
                return
            head += data
        text, rest = head.split(b"\r\n\r\n", 1)
        lines = text.decode("latin-1").split("\r\n")
        headers = {k.strip().lower(): v.strip() for k, v in (l.split(":", 1) for l in lines[1:] if ":" in l)}
        origin_ok = decoy or headers.get("origin") == "http://localhost:3000"
        client_ok = decoy or ("client_id=" + STREAMKIT) in lines[0]
        log({"decoy": decoy, "handshake": lines[0], "origin": headers.get("origin")})
        if not (origin_ok and client_ok):
            conn.sendall(b"HTTP/1.1 403 Forbidden\r\nContent-Length: 0\r\n\r\n")
            conn.close()
            return
        accept = base64.b64encode(hashlib.sha1((headers["sec-websocket-key"] +
                 "258EAFA5-E914-47DA-95CA-C5AB0DC85B11").encode()).digest()).decode()
        conn.sendall(("HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\n"
                      "Sec-WebSocket-Accept: %s\r\n\r\n" % accept).encode())
        wlock = threading.Lock()

        def send(obj):
            with wlock:
                ws_send(conn, obj)

        session = Session(send, decoy)
        session.ready()
        buf = bytearray(rest)
        try:
            while True:
                opcode, payload = ws_recv(conn, buf)
                if opcode is None or opcode == 8:
                    break
                if opcode == 1:
                    session.handle(json.loads(payload))
        except (OSError, ValueError) as error:
            log({"decoy": decoy, "error": str(error)})
        conn.close()

    while True:
        conn, _ = server.accept()
        threading.Thread(target=client, args=(conn,), daemon=True).start()


# ---- IPC ----

def serve_ipc(path):
    if os.path.exists(path):
        os.unlink(path)
    server = socket.socket(socket.AF_UNIX, socket.SOCK_STREAM)
    server.bind(path)
    server.listen(4)

    def recv_exact(conn, n):
        data = b""
        while len(data) < n:
            chunk = conn.recv(n - len(data))
            if not chunk:
                return None
            data += chunk
        return data

    def client(conn):
        wlock = threading.Lock()

        def send(obj, op=1):
            body = json.dumps(obj).encode()
            with wlock:
                conn.sendall(struct.pack("<II", op, len(body)) + body)

        session = Session(send, False)
        head = recv_exact(conn, 8)
        if not head:
            return
        op, length = struct.unpack("<II", head)
        hello = json.loads(recv_exact(conn, length))
        log({"ipc_handshake": hello})
        if op != 0 or hello.get("client_id") != STREAMKIT:
            send({"code": 4000, "message": "bad handshake"}, op=2)
            conn.close()
            return
        session.ready()
        while True:
            head = recv_exact(conn, 8)
            if not head:
                break
            op, length = struct.unpack("<II", head)
            body = recv_exact(conn, length)
            if op == 1:
                session.handle(json.loads(body))
        conn.close()

    while True:
        conn, _ = server.accept()
        threading.Thread(target=client, args=(conn,), daemon=True).start()


# ---- token endpoint ----

class TokenHandler(BaseHTTPRequestHandler):
    def do_POST(self):
        body = json.loads(self.rfile.read(int(self.headers.get("Content-Length", 0))) or b"{}")
        log({"token_exchange": body, "content_type": self.headers.get("Content-Type")})
        ok = body.get("code") == CODE and self.path == "/overlay/token"
        payload = json.dumps({"access_token": TOKEN} if ok else {"message": "bad code"}).encode()
        self.send_response(200 if ok else 400)
        self.send_header("Content-Type", "application/json")
        self.send_header("Content-Length", str(len(payload)))
        self.end_headers()
        self.wfile.write(payload)

    def log_message(self, *args):
        pass


def main():
    global LOG, DECLINE
    parser = argparse.ArgumentParser()
    parser.add_argument("--ws-port", type=int, default=0, help="decoy on PORT, real client on PORT+1")
    parser.add_argument("--ipc", default="", help="serve the real client on this Unix socket path")
    parser.add_argument("--token-port", type=int, required=True)
    parser.add_argument("--log", required=True)
    parser.add_argument("--decline", action="store_true", help="the user cancels the approval prompt")
    args = parser.parse_args()
    LOG = args.log
    DECLINE = args.decline
    open(LOG, "w").close()
    if args.ws_port:
        threading.Thread(target=serve_ws, args=(args.ws_port, True), daemon=True).start()
        threading.Thread(target=serve_ws, args=(args.ws_port + 1, False), daemon=True).start()
    if args.ipc:
        threading.Thread(target=serve_ipc, args=(args.ipc,), daemon=True).start()
    HTTPServer(("127.0.0.1", args.token_port), TokenHandler).serve_forever()


if __name__ == "__main__":
    main()
