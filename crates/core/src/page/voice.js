// SPDX-License-Identifier: LGPL-3.0-or-later
// Rustcord voice bridge, page side. Reads the voice channel you are in from the Discord web
// app's own data stores and reports it to Rustcord over the loopback bridge websocket, so
// voice overlays (WMDiscord) work with Rustcord. Read-only: it never changes anything.
(function () {
  "use strict";
  var CFG = __RUSTCORD_VOICE_CONFIG__; // {"port": N, "token": "hex"}
  if (window.__rustcordVoice) return;
  window.__rustcordVoice = { stores: null, sent: 0 };

  var NAMES = ["SelectedChannelStore", "VoiceStateStore", "SpeakingStore", "UserStore",
    "ChannelStore", "GuildMemberStore", "MediaEngineStore"];
  var REQUIRED = ["SelectedChannelStore", "VoiceStateStore", "UserStore", "ChannelStore"];
  var S = null, ws = null, last = "", timer = 0, retry = 1000;

  function webpackRequire() {
    var chunks = window.webpackChunkdiscord_app;
    if (!chunks || typeof chunks.push !== "function") return null;
    var req = null;
    try {
      chunks.push([[Symbol("rustcord-voice")], {}, function (r) { req = r; }]);
      if (typeof chunks.pop === "function") chunks.pop();
    } catch (e) { return null; }
    return req && req.c ? req : null;
  }

  function isStore(v) {
    return v && (typeof v === "object" || typeof v === "function") &&
      typeof v.getName === "function" && typeof v.addChangeListener === "function";
  }

  function findStores() {
    var req = webpackRequire();
    if (!req) return null;
    var found = {};
    var ids = Object.keys(req.c);
    for (var i = 0; i < ids.length; i++) {
      var ex;
      try { ex = req.c[ids[i]].exports; } catch (e) { continue; }
      if (!ex || (typeof ex !== "object" && typeof ex !== "function")) continue;
      var candidates = [ex];
      try { for (var k in ex) candidates.push(ex[k]); } catch (e) { /* exotic export */ }
      for (var j = 0; j < candidates.length; j++) {
        var c = candidates[j], name;
        try { if (!isStore(c)) continue; name = c.getName(); } catch (e) { continue; }
        if (NAMES.indexOf(name) >= 0 && !found[name]) found[name] = c;
      }
    }
    for (var r = 0; r < REQUIRED.length; r++) if (!found[REQUIRED[r]]) return null;
    return found;
  }

  function call(store, method) {
    if (!store || typeof store[method] !== "function") return undefined;
    try { return store[method].apply(store, Array.prototype.slice.call(arguments, 2)); }
    catch (e) { return undefined; }
  }

  function user(u, id) {
    u = u || {};
    return {
      id: String(u.id || id || ""),
      username: String(u.username || ""),
      global_name: u.globalName || u.global_name || null,
      avatar: typeof u.avatar === "string" ? u.avatar : null,
      discriminator: u.discriminator && u.discriminator !== "0" ? String(u.discriminator) : null,
      bot: !!u.bot
    };
  }

  function snapshot() {
    var me = call(S.UserStore, "getCurrentUser");
    var out = {
      user: me ? user(me) : null,
      channel: null,
      self_mute: !!call(S.MediaEngineStore, "isSelfMute"),
      self_deaf: !!call(S.MediaEngineStore, "isSelfDeaf")
    };
    var id = call(S.SelectedChannelStore, "getVoiceChannelId");
    if (!id) return out;
    var ch = call(S.ChannelStore, "getChannel", id) || {};
    var guild = ch.guild_id || ch.guildId || null;
    var states = call(S.VoiceStateStore, "getVoiceStatesForChannel", id) || {};
    var members = [];
    var list = Array.isArray(states) ? states : Object.keys(states).map(function (k) { return states[k]; });
    list.forEach(function (st) {
      if (!st) return;
      var uid = String(st.userId || st.user_id || "");
      if (!uid) return;
      members.push({
        user: user(call(S.UserStore, "getUser", uid), uid),
        nick: guild ? call(S.GuildMemberStore, "getNick", guild, uid) || null : null,
        mute: !!st.mute,
        deaf: !!st.deaf,
        self_mute: !!(st.selfMute || st.self_mute),
        self_deaf: !!(st.selfDeaf || st.self_deaf),
        suppress: !!st.suppress,
        speaking: !!call(S.SpeakingStore, "isSpeaking", uid)
      });
    });
    out.channel = { id: String(id), name: String(ch.name || ""), guild_id: guild ? String(guild) : null, members: members };
    return out;
  }

  function send() {
    if (!ws || ws.readyState !== 1 || !last) return;
    ws.send('{"type":"rustcord-voice","token":' + JSON.stringify(CFG.token) + ',"state":' + last + "}");
    window.__rustcordVoice.sent++;
  }

  function report() {
    timer = 0;
    var state;
    try { state = JSON.stringify(snapshot()); } catch (e) { return; }
    if (state === last) return;
    last = state;
    send();
  }

  function schedule() {
    if (!timer) timer = setTimeout(report, 50);
  }

  function connect() {
    try { ws = new WebSocket("ws://127.0.0.1:" + CFG.port + "/"); }
    catch (e) { setTimeout(connect, retry); return; }
    ws.onopen = function () { retry = 1000; send(); };
    ws.onclose = function () {
      ws = null;
      setTimeout(connect, retry);
      retry = Math.min(retry * 2, 30000);
    };
    ws.onerror = function () { /* onclose follows */ };
  }

  var tries = 0;
  function start() {
    S = findStores();
    if (!S) {
      // Discord loads its stores lazily; keep looking for a few minutes.
      if (++tries < 150) setTimeout(start, 2000);
      return;
    }
    window.__rustcordVoice.stores = Object.keys(S);
    Object.keys(S).forEach(function (k) {
      try { S[k].addChangeListener(schedule); } catch (e) { /* ignore */ }
    });
    connect();
    schedule();
  }
  setTimeout(start, 1000);
})();
