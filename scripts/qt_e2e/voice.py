# SPDX-License-Identifier: LGPL-3.0-or-later
# What an overlay (WMDiscord) sees on Rustcord's socket: the page's voice channel.
import socket, struct, json, os
s = socket.socket(socket.AF_UNIX); s.settimeout(5)
s.connect(os.path.join(os.environ['XDG_RUNTIME_DIR'], 'discord-ipc-0'))
def send(op, o):
    b = json.dumps(o).encode(); s.sendall(struct.pack('<II', op, len(b)) + b)
def recv():
    h = b''
    while len(h) < 8: h += s.recv(8 - len(h))
    op, n = struct.unpack('<II', h); b = b''
    while len(b) < n: b += s.recv(n - len(b))
    return json.loads(b)
send(0, {'v': 1, 'client_id': '207646673902501888'})
print('ready voice=%s' % recv()['data']['config'].get('rustcord_voice'))
send(1, {'cmd': 'GET_SELECTED_VOICE_CHANNEL', 'nonce': 'v', 'args': {}})
c = recv()['data']
print('voice %s %s' % (c and c['name'], ','.join(v['user']['username'] for v in (c or {}).get('voice_states', []))))
