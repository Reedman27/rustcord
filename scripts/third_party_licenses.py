#!/usr/bin/env python3
# SPDX-FileCopyrightText: 2026 Reedman27
# SPDX-License-Identifier: LGPL-3.0-or-later
"""Write THIRD_PARTY_LICENSES.txt: the license texts of every Rust crate compiled into a
Rustcord binary, as MIT / BSD / Apache-2.0 and the others require when the binary is shared.

    python3 scripts/third_party_licenses.py [package] [output]
    # package: rustcord-qt (default) or rustcord; output: THIRD_PARTY_LICENSES.txt

Only runtime (normal) dependencies are followed; build tools such as `cc` are not in the
binary. Each crate's own LICENSE*/COPYING*/NOTICE* files are copied verbatim. If a crate
ships no license file, its SPDX expression is listed and the run fails, so a release is
never built with a notice missing.
"""
import json
import os
import subprocess
import sys

PATTERNS = ("license", "licence", "copying", "notice", "unlicense", "copyright")


def main():
    root_name = sys.argv[1] if len(sys.argv) > 1 else "rustcord-qt"
    out_path = sys.argv[2] if len(sys.argv) > 2 else "THIRD_PARTY_LICENSES.txt"
    host = next(l.split(": ", 1)[1] for l in subprocess.run(
        ["rustc", "-vV"], capture_output=True, text=True, check=True).stdout.splitlines()
        if l.startswith("host: "))
    target = os.environ.get("TARGET", host)
    # Resolve for the platform being built, so Android/macOS/UEFI-only crates are left out.
    meta = json.loads(subprocess.run(
        ["cargo", "metadata", "--format-version", "1", "--locked", "--filter-platform", target],
        capture_output=True, check=True).stdout)
    pkgs = {p["id"]: p for p in meta["packages"]}
    nodes = {n["id"]: n for n in meta["resolve"]["nodes"]}
    workspace = set(meta["workspace_members"])
    root = next(i for i in workspace if pkgs[i]["name"] == root_name)

    # Walk normal dependencies only.
    seen, stack = set(), [root]
    while stack:
        nid = stack.pop()
        if nid in seen:
            continue
        seen.add(nid)
        for dep in nodes[nid]["deps"]:
            if any(k["kind"] is None for k in dep["dep_kinds"]):
                stack.append(dep["pkg"])

    # Some crates are dual licensed "... OR Apache-2.0" but ship no license file. For those,
    # Apache-2.0 is chosen and its standard text (which has no per-project copyright line) is
    # taken verbatim from another crate in the graph.
    apache_text = None
    for pid in sorted(seen):
        d = os.path.dirname(pkgs[pid]["manifest_path"])
        f = os.path.join(d, "LICENSE-APACHE")
        if os.path.isfile(f):
            with open(f, encoding="utf-8", errors="replace") as fh:
                t = fh.read()
            if "Apache License" in t and "Version 2.0, January 2004" in t:
                apache_text = t.rstrip()
                break

    missing, sections = [], []
    for pid in sorted(seen - workspace, key=lambda i: (pkgs[i]["name"], pkgs[i]["version"])):
        p = pkgs[pid]
        d = os.path.dirname(p["manifest_path"])
        files = sorted(f for f in os.listdir(d)
                       if f.lower().startswith(PATTERNS) and os.path.isfile(os.path.join(d, f)))
        if p.get("license_file"):
            lf = os.path.basename(p["license_file"])
            if lf not in files and os.path.isfile(os.path.join(d, p["license_file"])):
                files.append(p["license_file"])
        head = f"{p['name']} {p['version']}\nLicense: {p.get('license') or 'see file'}\n"
        if p.get("repository"):
            head += f"Source: {p['repository']}\n"
        if p.get("authors"):
            head += "Authors: " + ", ".join(p["authors"]) + "\n"
        if not files and apache_text and "Apache-2.0" in (p.get("license") or ""):
            sections.append(head + "\nThis crate ships no license file; it is used here under "
                            "Apache-2.0 (one of the licenses it offers):\n\n" + apache_text + "\n")
            continue
        if not files:
            missing.append(f"{p['name']} {p['version']} ({p.get('license')})")
            sections.append(head + "\n(no license file shipped by this crate)\n")
            continue
        body = head
        for f in files:
            with open(os.path.join(d, f), encoding="utf-8", errors="replace") as fh:
                body += f"\n----- {f} -----\n\n{fh.read().rstrip()}\n"
        sections.append(body)

    sep = "\n" + "=" * 78 + "\n"
    text = (f"Third-party software in {root_name}\n\n"
            "Rustcord itself is licensed under the GNU LGPL, version 3 or later (COPYING.LESSER,\n"
            "COPYING). It includes the following Rust crates under their own licenses. The\n"
            "browser engine (Qt WebEngine or CEF/Chromium) is not included here: it is a shared\n"
            "library with its own license files, installed by your distribution or shipped\n"
            "next to the CEF build.\n" + sep + sep.join(sections))
    with open(out_path, "w", encoding="utf-8") as fh:
        fh.write(text)
    print(f"{out_path}: {len(sections)} crates ({target})")
    if missing:
        print("crates without a license file (add their text by hand):", *missing, sep="\n  ")
        sys.exit(1)


if __name__ == "__main__":
    main()
