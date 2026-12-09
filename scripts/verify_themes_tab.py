#!/usr/bin/env python3
# SPDX-License-Identifier: LGPL-3.0-or-later
"""Rustcord's Themes tab for the Vencord / Equicord userscript builds, against the real
bundles in headless Chromium (stub discord.com page, as verify_mods.py does).

Usage: verify_themes_tab.py <bundle.user.js>... [--shot screenshot.png]
"""
import os, pathlib, subprocess, sys, tempfile
from playwright.sync_api import sync_playwright

root = pathlib.Path(__file__).resolve().parent.parent
FOLDER_CSS = "/**\n * @name Midnight Folder\n * @author Rustcord tests\n * @description From the themes folder\n */\n:root{--rc-folder:1}"
UPLOAD_CSS = "/**\n * @name Uploaded One\n * @author me\n */\n:root{--rc-upload:1}"
ONLINE = "https://themes.example/online.css"


def check(cond, what):
    print(("ok   " if cond else "FAIL ") + what)
    return bool(cond)


def run(pw, bundle, shot):
    config = pathlib.Path(tempfile.mkdtemp(prefix="rustcord-themes-"))
    (config / "themes").mkdir()
    (config / "themes" / "midnight.css").write_text(FOLDER_CSS)
    script = subprocess.run(
        ["cargo", "run", "-q", "-p", "rustcord-core", "--example", "dump", "--", "page-script", str(config)],
        input=pathlib.Path(bundle).read_bytes(), capture_output=True, check=True, cwd=root).stdout.decode()
    ok = check("__rustcordThemesTab(" in script.split("function __rustcordThemesTab")[0],
               f"{bundle}: Themes stub patched")
    exe = "/opt/pw-browsers/chromium"
    browser = pw.chromium.launch(**({"executable_path": exe} if os.path.isfile(exe) else {}))
    page = browser.new_page(viewport={"width": 760, "height": 820})
    errs = []
    page.on("pageerror", lambda e: errs.append(str(e)))
    page.on("dialog", lambda d: d.accept())
    page.route("https://discord.com/**", lambda r: r.fulfill(content_type="text/html",
        body="<!doctype html><html><head></head><body style='margin:0;background:#313338'></body></html>"))
    page.route(ONLINE, lambda r: r.fulfill(content_type="text/css", body=":root{--rc-online:1}"))
    page.add_init_script(script)
    page.goto("https://discord.com/app")
    page.wait_for_timeout(2500)
    ok &= check(page.evaluate("typeof window.__rustcordThemes?.build") == "function", "Themes tab code loaded")
    equicord = page.evaluate("Array.isArray(Vencord.Settings.enabledThemeLinks)")

    page.evaluate("""() => { const d = document.createElement('div'); d.id = 'tab';
        d.style.cssText = 'padding:16px 20px;background:#313338'; document.body.append(d);
        window.__rustcordThemes.build(d); }""")
    page.wait_for_timeout(500)
    rows = page.locator("#tab .rc-name").all_inner_texts()
    ok &= check(rows == ["Midnight Folder"], f"themes folder listed with its @name {rows}")

    page.set_input_files("#tab input[type=file]", files=[
        {"name": "uploaded.css", "mimeType": "text/css", "buffer": UPLOAD_CSS.encode()}])
    page.wait_for_timeout(700)
    rows = page.locator("#tab .rc-name").all_inner_texts()
    ok &= check(rows == ["Midnight Folder", "Uploaded One"], f"uploading a theme adds it {rows}")

    page.locator("#tab input[title='Enable Midnight Folder']").check()
    page.locator("#tab input[title='Enable Uploaded One']").check()
    page.wait_for_timeout(800)
    enabled = page.evaluate("Vencord.Settings.enabledThemes")
    ok &= check(sorted(enabled) == ["rustcord:midnight.css", "uploaded.css"], f"ticking saves the choice {enabled}")
    applied = page.evaluate("""async () => {
        const s = [...document.querySelectorAll('style')].find(e => /@import url\\("blob:/.test(e.textContent));
        if (!s) return [];
        const urls = [...s.textContent.matchAll(/url\\("(blob:[^"]+)"\\)/g)].map(m => m[1]);
        return Promise.all(urls.map(u => fetch(u).then(r => r.text())));
    }""")
    ok &= check(any("--rc-folder" in c for c in applied) and any("--rc-upload" in c for c in applied),
                f"both themes are applied to the page ({len(applied)} stylesheets)")

    page.locator("#tab input[title='Enable Uploaded One']").uncheck()
    page.wait_for_timeout(800)
    applied = page.evaluate("""() => [...document.querySelectorAll('style')]
        .filter(e => /@import url\\("blob:/.test(e.textContent)).map(e => (e.textContent.match(/blob:/g) || []).length)""")
    ok &= check(applied == [1], f"unticking removes it {applied}")

    page.fill("#tab textarea", ONLINE + "\nnot a link\n" + ONLINE)
    page.get_by_text("Save links").click()
    page.wait_for_timeout(800)
    links = page.evaluate("[Vencord.Settings.themeLinks, Vencord.Settings.enabledThemeLinks ?? null]")
    ok &= check(links[0] == [ONLINE], f"theme links saved, junk dropped {links[0]}")
    if equicord:
        ok &= check(links[1] == [ONLINE], "Equicord: new link enabled")
    online = page.evaluate(f"""() => [...document.querySelectorAll('style')].some(e => e.textContent.includes('{ONLINE}'))""")
    ok &= check(online, "online theme imported")

    if shot:
        page.locator("#tab").screenshot(path=shot)
        print("screenshot:", shot)

    page.get_by_text("Edit QuickCSS").click()
    page.fill(".rustcord-qcss textarea", ":root{--rc-quick:1}")
    page.wait_for_timeout(600)
    quick = page.evaluate("VencordNative.quickCss.get()")
    ok &= check(quick == ":root{--rc-quick:1}", "QuickCSS editor saves as you type")
    page.keyboard.press("Escape")
    ok &= check(page.locator(".rustcord-qcss").count() == 0, "Escape closes the QuickCSS editor")
    applied = page.evaluate("[...document.querySelectorAll('style')].some(e => e.textContent.includes('--rc-quick'))")
    ok &= check(applied, "QuickCSS applied to the page")

    page.locator("#tab .rc-row:has-text('Uploaded One') button").click()
    page.wait_for_timeout(600)
    rows = page.locator("#tab .rc-name").all_inner_texts()
    ok &= check(rows == ["Midnight Folder"], f"deleting an uploaded theme {rows}")
    gone = page.evaluate("VencordNative.themes.deleteTheme('rustcord:midnight.css').then(() => 'deleted', e => 'refused')")
    ok &= check(gone == "refused", "folder themes cannot be deleted from the page")
    ok &= check(not errs, f"no page errors {errs[:3]}")
    browser.close()
    return ok


def main():
    args = sys.argv[1:]
    shot = None
    if "--shot" in args:
        i = args.index("--shot")
        shot = args[i + 1]
        del args[i:i + 2]
    ok = True
    with sync_playwright() as pw:
        for n, bundle in enumerate(args):
            ok &= run(pw, bundle, shot if n == 0 else None)
    print("PASS: themes tab" if ok else "FAIL: themes tab")
    sys.exit(0 if ok else 1)


if __name__ == "__main__":
    main()
