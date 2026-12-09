#!/usr/bin/env python3
# SPDX-FileCopyrightText: 2026 Reedman27
# SPDX-License-Identifier: LGPL-3.0-or-later
"""Checks that need an independent implementation: decode the generated PNG with Pillow and
run the theme injection script in a real Chromium (Playwright).

    python3 scripts/verify_assets.py

Needs: cargo, Pillow, playwright (with its Chromium; or set CHROMIUM=/path/to/chrome).
"""
import io
import os
import subprocess
import sys
import tempfile

from PIL import Image
from playwright.sync_api import sync_playwright

DUMP = ["cargo", "run", "-q", "-p", "rustcord-core", "--example", "dump", "--"]


def run(args, stdin=b""):
    return subprocess.run(DUMP + args, input=stdin, capture_output=True, check=True).stdout


def check_png():
    for size in (64, 128, 256):
        img = Image.open(io.BytesIO(run(["png", str(size)])))
        img.load()
        assert img.size == (size, size) and img.mode == "RGBA", (img.size, img.mode)
        assert img.getpixel((size // 2, size // 2)) == (0x58, 0x65, 0xF2, 255)
        assert img.getpixel((0, 0))[3] == 0
    print("png: decodes in Pillow at 64/128/256, centre colour and transparent corner correct")


def check_theme_script():
    css = (
        ":root{--rustcord-accent:#5865f2;}\n"
        "body{background:rgb(1, 2, 3) !important}\n"
        '.x::after{content:"quote \\" and </style><script>window.pwned=1</script>"}\n'
    )
    script = run(["theme-script"], css.encode()).decode()
    pages = {
        "no CSP": "<!doctype html><title>t</title><body><p id=x>x</p>",
        "CSP like a site that allows inline styles": (
            "<!doctype html><meta http-equiv=Content-Security-Policy "
            "content=\"style-src 'self' 'unsafe-inline'\"><title>t</title><body><p id=x>x</p>"
        ),
    }
    with sync_playwright() as p:
        browser = p.chromium.launch(executable_path=os.environ.get("CHROMIUM") or None)
        for name, html in pages.items():
            page = browser.new_page()
            page.set_content(html)
            page.evaluate(script)
            page.evaluate(script)  # a second page load must replace, not duplicate
            assert page.evaluate("document.querySelectorAll('#rustcord-theme').length") == 1, name
            assert page.evaluate("getComputedStyle(document.body).backgroundColor") == "rgb(1, 2, 3)", name
            assert page.evaluate("getComputedStyle(document.documentElement).getPropertyValue('--rustcord-accent').trim()") == "#5865f2", name
            assert page.evaluate("window.pwned") is None, name
            assert page.evaluate("document.querySelectorAll('script').length") == 0, name
            page.close()
        browser.close()
    print("theme script: applies, is idempotent and cannot inject markup in real Chromium")


def check_cascade_and_live_update():
    """The theme must stay after stylesheets Discord adds later, and re-running the script
    (live apply) must replace or, for empty CSS, remove it."""
    script = run(["theme-script"], b"#x{color:rgb(0, 128, 0)}").decode()
    empty = run(["theme-script"], b"").decode()
    with sync_playwright() as p:
        browser = p.chromium.launch(executable_path=os.environ.get("CHROMIUM") or None)
        page = browser.new_page()
        page.set_content("<!doctype html><head><title>t</title></head><body><p id=x>x</p>")
        page.evaluate(script)
        page.evaluate("""() => { const s = document.createElement('style');
            s.textContent = '#x{color:rgb(200, 0, 0)}'; document.head.appendChild(s); }""")
        page.wait_for_timeout(200)
        assert page.evaluate("getComputedStyle(document.getElementById('x')).color") == "rgb(0, 128, 0)"
        assert page.evaluate("document.documentElement.lastElementChild.id") == "rustcord-theme"
        page.evaluate("document.getElementById('rustcord-theme').remove()")
        page.wait_for_timeout(200)
        assert page.evaluate("document.querySelectorAll('#rustcord-theme').length") == 1, "not restored"
        page.evaluate(empty)
        page.wait_for_timeout(200)
        assert page.evaluate("document.querySelectorAll('#rustcord-theme').length") == 0, "not removed"
        browser.close()
    print("theme script: wins over later stylesheets, is restored if removed, empty CSS removes it")


def check_import_hoisting():
    """A theme's @import must still load when an accent colour rule precedes the theme."""
    with tempfile.TemporaryDirectory() as d:
        os.makedirs(os.path.join(d, "themes"))
        with open(os.path.join(d, "themes", "remote.css"), "w") as f:
            f.write("@import url(https://x.test/imp.css);\n#x{outline:1px solid red}\n")
        css = run(["build-css", d, "#123456", "remote"]).decode()
    naive = ":root{--rustcord-accent:#123456;}\n@import url(https://x.test/imp.css);\n"
    with sync_playwright() as p:
        browser = p.chromium.launch(executable_path=os.environ.get("CHROMIUM") or None)
        results = {}
        for name, text in {"built": css, "naive concatenation": naive}.items():
            page = browser.new_page()
            page.route("https://x.test/imp.css", lambda r: r.fulfill(
                status=200, content_type="text/css", body="#x{border-left:5px solid red}"))
            page.set_content("<!doctype html><body><p id=x>x</p>")
            page.evaluate(run(["theme-script"], text.encode()).decode())
            page.wait_for_timeout(400)
            results[name] = page.evaluate("getComputedStyle(document.getElementById('x')).borderLeftWidth")
            page.close()
        browser.close()
    assert results["naive concatenation"] == "0px", results  # proves the browser drops it
    assert results["built"] == "5px", results
    print("theme css: @import is hoisted and loads; the naive order is dropped by Chromium")


if __name__ == "__main__":
    check_png()
    check_theme_script()
    check_cascade_and_live_update()
    check_import_hoisting()
    sys.exit(0)
