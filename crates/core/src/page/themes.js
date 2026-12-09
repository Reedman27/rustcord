// SPDX-License-Identifier: LGPL-3.0-or-later
// Rustcord: a working Themes tab for the Vencord / Equicord userscript builds.
//
// The userscript builds ship a stub ("Themes are not supported on the Userscript") because a
// browser extension cannot load local files or bypass Discord's CSP. Rustcord can do both, so
// it patches that stub to call __rustcordThemesTab and fills in what the web build lacks:
//   - local themes: upload .css files (kept in the page's IndexedDB, as the web build already
//     does), plus every .css in Rustcord's own themes folder, all toggled from here;
//   - online themes: theme links, enabled one by one on Equicord;
//   - a QuickCSS editor (the web build only offers to open the Stylus web store);
//   - actually applying all of it: the web builds compile their theme / QuickCSS loader out,
//     so enabled themes and QuickCSS would otherwise never reach the page.
// This file is appended inside Rustcord's wrapper, right after the bundle, so `Vencord` is
// the bundle's own top-level variable.
var __rustcordThemesConfig = __RUSTCORD_THEMES_CONFIG__; // {"dir": "...", "folder": [{"file","css"}]}

function __rustcordThemesTab(h) {
  return h("div", {
    className: "rustcord-themes",
    ref: function (el) {
      if (el && !el.__rustcordBuilt) {
        el.__rustcordBuilt = true;
        __rustcordBuildThemes(el);
      }
    }
  });
}

function __rustcordThemeHeader(file, css) {
  var meta = {};
  var block = /\/\*\*([\s\S]*?)\*\//.exec(css || "");
  if (block) {
    block[1].split(/\r?\n/).forEach(function (line) {
      var m = /^\s*\*?\s*@(\w+)\s+(.+?)\s*$/.exec(line);
      if (m && !(m[1] in meta)) meta[m[1]] = m[2];
    });
  }
  return {
    fileName: file,
    name: meta.name || file.replace(/^rustcord:/, "").replace(/\.css$/i, ""),
    author: meta.author || "Unknown Author",
    description: meta.description || "Rustcord themes folder",
    version: meta.version, license: meta.license, source: meta.source,
    website: meta.website, invite: meta.invite
  };
}

// The native side the web build stubs out.
(function () {
  var N = window.VencordNative;
  if (!N || !N.themes || N.__rustcord) return;
  N.__rustcord = true;
  var folder = {};
  (__rustcordThemesConfig.folder || []).forEach(function (t) { folder[t.file] = t.css; });
  var list = N.themes.getThemesList, data = N.themes.getThemeData, del = N.themes.deleteTheme;
  N.themes.getThemesList = function () {
    var own = Object.keys(folder).map(function (f) { return __rustcordThemeHeader(f, folder[f]); });
    return Promise.resolve(list()).catch(function () { return []; }).then(function (stored) {
      return own.concat((stored || []).filter(function (t) { return !(t.fileName in folder); }));
    });
  };
  N.themes.getThemeData = function (f) {
    return f in folder ? Promise.resolve(folder[f]) : data(f);
  };
  N.themes.deleteTheme = function (f) {
    return f in folder ? Promise.reject("Remove it from Rustcord's themes folder instead.") : del(f);
  };
  N.themes.openFolder = function () {
    window.alert("Rustcord's themes folder:\n\n" + __rustcordThemesConfig.dir +
      "\n\nPut .css files there and restart Rustcord.");
    return Promise.resolve();
  };
  if (N.quickCss) N.quickCss.openEditor = function () { __rustcordQuickCssEditor(); return Promise.resolve(); };
})();

// Applying themes and QuickCSS (what the desktop builds do in their renderer).
var __rustcordBlobs = [], __rustcordAppliedKey = "";

function __rustcordStyles2() {
  var parent = document.head || document.documentElement;
  var themes = document.getElementById("rustcord-mod-themes");
  var quick = document.getElementById("rustcord-mod-quickcss");
  if (!themes || !quick || !themes.isConnected || !quick.isConnected) {
    // (Re)created together so QuickCSS always comes after the themes.
    if (themes) themes.remove();
    if (quick) quick.remove();
    themes = document.createElement("style"); themes.id = "rustcord-mod-themes";
    quick = document.createElement("style"); quick.id = "rustcord-mod-quickcss";
    parent.append(themes, quick);
    __rustcordAppliedKey = "";
  }
  return { themes: themes, quick: quick };
}

function __rustcordApplyThemes() {
  var S = Vencord.Settings, N = window.VencordNative;
  // A future userscript build that applies themes itself wins.
  var own = document.getElementById("vencord-themes");
  if (own && own.textContent) return;
  var styles = __rustcordStyles2();
  styles.quick.disabled = !S.useQuickCss;
  var light = document.documentElement.classList.contains("theme-light");
  var mode = light ? "light" : "dark";
  var equicord = Array.isArray(S.enabledThemeLinks);
  var links = (equicord ? S.enabledThemeLinks : S.themeLinks) || [];
  var modes = S.themeActivationModes || {};
  var themes = (S.enabledThemes || []).filter(function (f) {
    var m = modes[f] || "always";
    return m === "always" || m === mode;
  });
  var key = JSON.stringify([links, themes, mode]);
  if (key === __rustcordAppliedKey) return;
  __rustcordAppliedKey = key;
  var urls = links.map(function (l) {
    var m = /^@(light|dark) (.*)/.exec(l);
    return !m ? l : m[1] === mode ? m[2] : null;
  }).filter(Boolean);
  Promise.all(themes.map(function (f) {
    return Promise.resolve(N.themes.getThemeData(f)).catch(function () { return null; });
  })).then(function (datas) {
    if (key !== __rustcordAppliedKey) return; // superseded meanwhile
    __rustcordBlobs.forEach(function (u) { URL.revokeObjectURL(u); });
    __rustcordBlobs = datas.filter(Boolean).map(function (css) {
      return URL.createObjectURL(new Blob([css], { type: "text/css" }));
    });
    styles.themes.textContent = urls.concat(__rustcordBlobs).map(function (u) {
      return '@import url("' + String(u).replace(/["\\\n]/g, encodeURIComponent) + '");';
    }).join("\n");
  });
}

(function () {
  var N = window.VencordNative;
  if (!N || !N.quickCss || typeof Vencord === "undefined" || !Vencord.Settings) return;
  function start() {
    var styles = __rustcordStyles2();
    Promise.resolve(N.quickCss.get()).then(function (css) { __rustcordStyles2().quick.textContent = css || ""; });
    N.quickCss.addChangeListener(function (css) {
      var st = __rustcordStyles2();
      st.quick.textContent = css || "";
      st.quick.disabled = !Vencord.Settings.useQuickCss;
    });
    __rustcordApplyThemes();
    // Settings can also change elsewhere (cloud sync, the ThemeLibrary plugin), and Discord
    // can switch light/dark: check now and then; cheap when nothing changed.
    setInterval(function () {
      var quick = document.getElementById("rustcord-mod-quickcss");
      var css = quick ? quick.textContent : null;
      var st = __rustcordStyles2();
      if (css !== null && st.quick.textContent !== css) st.quick.textContent = css;
      if (!quick) Promise.resolve(N.quickCss.get()).then(function (c) { __rustcordStyles2().quick.textContent = c || ""; });
      __rustcordApplyThemes();
    }, 1500);
    void styles;
  }
  if (document.readyState === "loading") document.addEventListener("DOMContentLoaded", start, { once: true });
  else start();
})();

function __rustcordEl(tag, attrs, children) {
  var el = document.createElement(tag);
  Object.keys(attrs || {}).forEach(function (k) {
    if (k === "style") el.style.cssText = attrs[k];
    else if (k.slice(0, 2) === "on") el.addEventListener(k.slice(2), attrs[k]);
    else if (k === "text") el.textContent = attrs[k];
    else if (k in el && typeof el[k] !== "function") el[k] = attrs[k];
    else el.setAttribute(k, attrs[k]);
  });
  (children || []).forEach(function (c) { if (c) el.append(c); });
  return el;
}

var __rustcordCss =
  ".rustcord-themes{color:var(--text-default,var(--text-normal,#dbdee1));font-size:14px;line-height:1.4}" +
  ".rustcord-themes h2{font-size:16px;font-weight:600;margin:20px 0 8px;color:var(--header-primary,#f2f3f5)}" +
  ".rustcord-themes p{margin:4px 0;color:var(--text-muted,#949ba4)}" +
  ".rustcord-themes .rc-row{display:flex;align-items:center;gap:10px;padding:10px 12px;margin:6px 0;border-radius:8px;" +
  "background:var(--background-secondary,#2b2d31)}" +
  ".rustcord-themes .rc-row .rc-main{flex:1;min-width:0}" +
  ".rustcord-themes .rc-name{font-weight:600}" +
  ".rustcord-themes .rc-sub{font-size:12px;color:var(--text-muted,#949ba4);overflow:hidden;text-overflow:ellipsis;white-space:nowrap}" +
  ".rustcord-themes .rc-tag{font-size:11px;padding:1px 6px;border-radius:4px;background:var(--background-modifier-accent,#4e505880)}" +
  ".rustcord-themes button{cursor:pointer;border:0;border-radius:4px;padding:6px 12px;font:inherit;color:#fff;background:var(--brand-500,#5865f2)}" +
  ".rustcord-themes button.rc-secondary{background:var(--background-modifier-accent,#4e5058)}" +
  ".rustcord-themes button.rc-danger{background:var(--status-danger,#da373c)}" +
  ".rustcord-themes input[type=checkbox]{width:18px;height:18px;cursor:pointer}" +
  ".rustcord-themes textarea,.rustcord-qcss textarea{width:100%;box-sizing:border-box;font-family:monospace;font-size:13px;" +
  "border-radius:6px;border:1px solid var(--background-modifier-accent,#4e5058);padding:8px;" +
  "background:var(--background-tertiary,#1e1f22);color:var(--text-default,var(--text-normal,#dbdee1))}" +
  ".rustcord-themes .rc-bar{display:flex;gap:8px;flex-wrap:wrap;margin:8px 0}" +
  ".rustcord-themes code{font-family:monospace;font-size:12px}" +
  ".rustcord-qcss{position:fixed;inset:5%;z-index:100000;display:flex;flex-direction:column;gap:8px;padding:16px;border-radius:8px;" +
  "background:var(--background-primary,#313338);box-shadow:0 8px 40px #000a;color:var(--text-default,#dbdee1)}" +
  ".rustcord-qcss textarea{flex:1;resize:none}" +
  ".rustcord-qcss button{cursor:pointer;border:0;border-radius:4px;padding:6px 12px;color:#fff;background:var(--brand-500,#5865f2)}";

function __rustcordStyles() {
  if (document.getElementById("rustcord-themes-ui")) return;
  document.head.append(__rustcordEl("style", { id: "rustcord-themes-ui", text: __rustcordCss }));
}

function __rustcordQuickCssEditor() {
  var N = window.VencordNative;
  __rustcordStyles();
  var old = document.querySelector(".rustcord-qcss");
  if (old) { old.querySelector("textarea").focus(); return; }
  var save = 0, typed = false;
  var area = __rustcordEl("textarea", {
    spellcheck: false, placeholder: "/* Your CSS here. Changes apply as you type. */",
    oninput: function () {
      typed = true;
      clearTimeout(save);
      save = setTimeout(function () { N.quickCss.set(area.value); }, 300);
    }
  });
  function close() {
    clearTimeout(save);
    if (typed) N.quickCss.set(area.value);
    box.remove();
    document.removeEventListener("keydown", onKey, true);
  }
  function onKey(e) { if (e.key === "Escape") { e.stopPropagation(); close(); } }
  var box = __rustcordEl("div", { className: "rustcord-qcss" }, [
    __rustcordEl("div", { style: "display:flex;align-items:center;gap:8px" }, [
      __rustcordEl("strong", { text: "QuickCSS", style: "flex:1;font-size:16px" }),
      __rustcordEl("button", { text: "Done", onclick: close })
    ]),
    area
  ]);
  document.addEventListener("keydown", onKey, true);
  document.body.append(box);
  // Loading is asynchronous: never overwrite what was typed meanwhile.
  Promise.resolve(N.quickCss.get()).then(function (css) {
    if (!typed) area.value = css || "";
    area.focus();
  });
}

function __rustcordBuildThemes(root) {
  var N = window.VencordNative, S = Vencord.Settings;
  var equicord = Array.isArray(S.enabledThemeLinks);
  __rustcordStyles();
  root.classList.add("rustcord-themes");

  function arr(key) { return Array.isArray(S[key]) ? S[key].slice() : []; }
  function toggle(key, value, on) {
    var v = arr(key).filter(function (x) { return x !== value; });
    if (on) v.push(value);
    S[key] = v;
    __rustcordApplyThemes();
  }

  var localList = __rustcordEl("div");
  var linkList = __rustcordEl("div");
  var fileInput = __rustcordEl("input", {
    type: "file", accept: ".css,text/css", multiple: true, style: "display:none",
    onchange: function () {
      var files = Array.prototype.slice.call(fileInput.files || []);
      Promise.all(files.map(function (f) {
        return f.text().then(function (css) { return N.themes.uploadTheme(f.name, css); });
      })).then(renderLocal);
      fileInput.value = "";
    }
  });

  function renderLocal() {
    return Promise.resolve(N.themes.getThemesList()).then(function (themes) {
      var enabled = arr("enabledThemes");
      localList.replaceChildren();
      if (!themes.length) localList.append(__rustcordEl("p", { text: "No local themes yet. Upload a .css file or put one in Rustcord's themes folder." }));
      themes.forEach(function (t) {
        var inFolder = /^rustcord:/.test(t.fileName);
        localList.append(__rustcordEl("div", { className: "rc-row" }, [
          __rustcordEl("input", {
            type: "checkbox", checked: enabled.indexOf(t.fileName) >= 0, title: "Enable " + t.name,
            onchange: function (e) { toggle("enabledThemes", t.fileName, e.target.checked); }
          }),
          __rustcordEl("div", { className: "rc-main" }, [
            __rustcordEl("div", { className: "rc-name", text: t.name }),
            __rustcordEl("div", { className: "rc-sub", text: "by " + t.author + (t.description ? " · " + t.description : "") })
          ]),
          inFolder ? __rustcordEl("span", { className: "rc-tag", text: "themes folder" }) :
            __rustcordEl("button", {
              className: "rc-danger", text: "Delete",
              onclick: function () {
                if (!window.confirm("Delete the theme “" + t.name + "”?")) return;
                toggle("enabledThemes", t.fileName, false);
                Promise.resolve(N.themes.deleteTheme(t.fileName)).then(renderLocal);
              }
            })
        ]));
      });
    });
  }

  var linksArea = __rustcordEl("textarea", {
    rows: 5, spellcheck: false, placeholder: "https://example.github.io/theme/theme.css",
    value: arr("themeLinks").join("\n")
  });

  function renderLinks() {
    var links = arr("themeLinks"), enabled = arr("enabledThemeLinks");
    linkList.replaceChildren();
    if (!equicord) {
      if (links.length) linkList.append(__rustcordEl("p", { text: "All theme links are active." }));
      return;
    }
    links.forEach(function (link) {
      linkList.append(__rustcordEl("div", { className: "rc-row" }, [
        __rustcordEl("input", {
          type: "checkbox", checked: enabled.indexOf(link) >= 0, title: "Enable " + link,
          onchange: function (e) { toggle("enabledThemeLinks", link, e.target.checked); }
        }),
        __rustcordEl("div", { className: "rc-main" }, [__rustcordEl("div", { className: "rc-sub", text: link })])
      ]));
    });
  }

  function saveLinks() {
    var seen = {};
    var links = linksArea.value.split(/\s*\n\s*/).map(function (l) { return l.trim(); }).filter(function (l) {
      var bare = l.replace(/^@(light|dark) /, "");
      if (!/^https?:\/\/\S+$/i.test(bare) || seen[l]) return false;
      return (seen[l] = true);
    });
    var before = arr("themeLinks");
    S.themeLinks = links;
    if (equicord) {
      // Newly added links start enabled; removed ones are dropped.
      S.enabledThemeLinks = arr("enabledThemeLinks").filter(function (l) { return links.indexOf(l) >= 0; })
        .concat(links.filter(function (l) { return before.indexOf(l) < 0; }));
    }
    linksArea.value = links.join("\n");
    renderLinks();
    __rustcordApplyThemes();
  }

  root.replaceChildren(
    __rustcordEl("h2", { text: "Local themes" }),
    __rustcordEl("p", { text: "Tick a theme to apply it. Uploaded themes are stored in Rustcord's browser profile." }),
    __rustcordEl("div", { className: "rc-bar" }, [
      __rustcordEl("button", { text: "Upload theme", onclick: function () { fileInput.click(); } }),
      __rustcordEl("button", { className: "rc-secondary", text: "Reload list", onclick: renderLocal }),
      fileInput
    ]),
    __rustcordEl("p", {}, [
      document.createTextNode("Themes folder: "),
      __rustcordEl("code", { text: __rustcordThemesConfig.dir }),
      document.createTextNode(" (restart Rustcord after adding files)")
    ]),
    localList,
    __rustcordEl("h2", { text: "Online themes" }),
    __rustcordEl("p", { text: "One link to a .css file per line. Start a line with @light or @dark to use it with only that mode." }),
    linksArea,
    __rustcordEl("div", { className: "rc-bar" }, [__rustcordEl("button", { text: "Save links", onclick: saveLinks })]),
    linkList,
    __rustcordEl("h2", { text: "QuickCSS" }),
    __rustcordEl("div", { className: "rc-row" }, [
      __rustcordEl("input", {
        type: "checkbox", checked: !!S.useQuickCss, title: "Enable QuickCSS",
        onchange: function (e) { S.useQuickCss = e.target.checked; __rustcordApplyThemes(); }
      }),
      __rustcordEl("div", { className: "rc-main", text: "Enable QuickCSS" }),
      __rustcordEl("button", { text: "Edit QuickCSS", onclick: __rustcordQuickCssEditor })
    ])
  );
  renderLocal();
  renderLinks();
}

window.__rustcordThemes = { tab: __rustcordThemesTab, build: __rustcordBuildThemes, editor: __rustcordQuickCssEditor };
