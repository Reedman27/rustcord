# SPDX-FileCopyrightText: 2026 Reedman27
# SPDX-License-Identifier: LGPL-3.0-or-later
import http.server, ssl, json, sys, threading
reports=[]
class H(http.server.BaseHTTPRequestHandler):
    def log_message(self,*a): pass
    def do_GET(self):
        css={'/ext.css':b'body{border-top:9px solid rgb(4,5,6)}',
             '/imp.css':b'body{border-bottom:5px solid rgb(7,8,9)}',
             '/online.css':b'body{border-left:6px solid rgb(10,11,12)}',
             '/late.css':b'#a{color:rgb(200,0,0)}'}
        if self.path in css:
            b=css[self.path]
            self.send_response(200); self.send_header('Content-Type','text/css'); self.send_header('Content-Length',str(len(b))); self.end_headers(); self.wfile.write(b); return
        body=b"""<!doctype html><html><head><title>stub</title></head><body><div id=a>hi</div><script>
const out={url:location.href,ua:navigator.userAgent};
function rep(k,v){fetch('/report',{method:'POST',body:JSON.stringify({k,v})})}
setTimeout(()=>{
 rep('mod',{vencord:typeof window.Vencord,plugins:Object.keys(window.Vencord?.Plugins?.plugins||{}).length,
  settingsKeys:Object.keys(localStorage).filter(k=>/Settings$/.test(k))});
 const l=document.createElement('link'); l.rel='stylesheet'; l.href='https://themes.test/ext.css'; document.head.appendChild(l);
 setTimeout(()=>rep('extcss',getComputedStyle(document.body).borderTopWidth),700);
 // A stylesheet Discord adds later must not override the theme (theme sets #a green).
 const late=document.createElement('style'); late.textContent='#a{color:rgb(200,0,0)}'; document.head.appendChild(late);
 setTimeout(()=>{const st=document.getElementById('rustcord-theme');
  rep('theme',{last:document.documentElement.lastElementChild===st,color:getComputedStyle(document.getElementById('a')).color,
   imported:getComputedStyle(document.body).borderBottomWidth,online:getComputedStyle(document.body).borderLeftWidth,
   accent:getComputedStyle(document.documentElement).getPropertyValue('--rustcord-accent').trim()});},900);
 rep('plugins',{early:window.__rcEarly,ready:document.body.dataset.rcPlugin||null,broken_isolated:window.__rcAfterBroken===1});
 rep('css',getComputedStyle(document.body).outlineWidth+' '+getComputedStyle(document.body).outlineColor);
 rep('ua',navigator.userAgent);
 rep('webrtc',typeof RTCPeerConnection+' '+typeof navigator.mediaDevices?.getUserMedia);
 Notification.requestPermission().then(p=>{rep('notif',p); setTimeout(()=>['Alice (#general, Allowed Guild)','Bob (#random, Blocked Guild)','Carol'].forEach(t=>new Notification(t,{body:'World'})),6000)});
 const ws=new WebSocket('ws://127.0.0.1:1337');
 ws.onopen=()=>rep('ws','open'); ws.onerror=()=>rep('ws','error');
 ws.onmessage=e=>rep('rpc',e.data);
},1500);
</script></body></html>"""
        self.send_response(200); self.send_header('Content-Type','text/html'); self.send_header('Content-Security-Policy',"default-src 'self' https://discord.com 'unsafe-inline' 'unsafe-eval'; connect-src *"); self.send_header('Content-Length',str(len(body))); self.end_headers(); self.wfile.write(body)
    def do_POST(self):
        n=int(self.headers['Content-Length']); d=json.loads(self.rfile.read(n)); reports.append(d); print('REPORT',json.dumps(d),flush=True)
        self.send_response(200); self.end_headers()
ctx=ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER); ctx.load_cert_chain('c.pem','k.pem')
s=http.server.ThreadingHTTPServer(('127.0.0.1',8443),H); s.socket=ctx.wrap_socket(s.socket,server_side=True)
s.serve_forever()
