#!/usr/bin/env python3
"""Write THIRD-PARTY-NOTICES.md: every Rust crate TenebraeMail is built from, with its version,
license and source, read from Cargo's metadata.

Run from anywhere:  python3 scripts/third_party_notices.py
(Re-run it after changing dependencies.)
"""

import json
import re
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
OUTPUT = ROOT / "THIRD-PARTY-NOTICES.md"
EXTRA_LICENSES = ROOT / "licenses"
SPDX_TEXTS = Path("/usr/share/licenses/spdx")
LICENSE_FILE = re.compile(r"^(licen[cs]e|copying|notice|copyright|unlicense)", re.IGNORECASE)


def license_texts(package):
    """(file name, text) for the license/notice files shipped in a crate's source package, or the
    standard texts of its declared licenses if it ships none."""
    folder = Path(package["manifest_path"]).parent
    files = sorted(p for p in folder.iterdir() if p.is_file() and LICENSE_FILE.match(p.name))
    texts = [(p.name, p.read_text(errors="replace").strip()) for p in files]
    if not texts and EXTRA_LICENSES.is_dir():
        extra = sorted(EXTRA_LICENSES.glob(f"{package['name']}-*"))
        texts = [(p.name.removeprefix(package["name"] + "-"), p.read_text(errors="replace").strip())
                 for p in extra]
    if texts:
        return texts
    ids = re.findall(r"[A-Za-z0-9.\-]+", (package.get("license") or "").replace("/", " OR "))
    for spdx in (i for i in ids if i not in ("OR", "AND", "WITH")):
        standard = SPDX_TEXTS / f"{spdx}.txt"
        if standard.is_file():
            texts.append((f"{spdx} (standard text)", standard.read_text(errors="replace").strip()))
    return texts


def license_section(packages, ids):
    """License texts, each printed once with the crates that ship it."""
    groups = {}
    missing = []
    for pid in sorted(ids, key=lambda i: packages[i]["name"].lower()):
        p = packages[pid]
        texts = license_texts(p)
        if not texts:
            missing.append(f"{p['name']} {p['version']} ({p.get('license')})")
        for name, text in texts:
            key = re.sub(r"\s+", " ", text)
            entry = groups.setdefault(key, {"name": name, "text": text, "crates": []})
            entry["crates"].append(f"{p['name']} {p['version']}")
    parts = []
    for entry in sorted(groups.values(), key=lambda e: (e["name"].lower(), e["crates"][0])):
        parts.append(f"### {entry['name']}\n\nUsed by: {', '.join(entry['crates'])}\n\n"
                     f"```text\n{entry['text']}\n```")
    if missing:
        parts.append("### Without a license file\n\nThese packages ship no license file; their "
                     "declared licenses are listed above: " + ", ".join(missing))
    return "\n\n".join(parts)


def closure(nodes, starts, kinds, workspace_ids):
    """Package ids reachable from `starts` through dependencies of the given kinds."""
    seen, stack = set(), list(starts)
    while stack:
        package = stack.pop()
        if package in seen:
            continue
        seen.add(package)
        for dep in nodes[package]["deps"]:
            if any(k["kind"] in kinds for k in dep["dep_kinds"]):
                stack.append(dep["pkg"])
    return seen - workspace_ids


def table(packages, ids):
    rows = ["| Crate | Version | License | Source |", "| --- | --- | --- | --- |"]
    for pid in sorted(ids, key=lambda i: (packages[i]["name"].lower(), packages[i]["version"])):
        p = packages[pid]
        source = p.get("repository") or p.get("homepage") or f"https://crates.io/crates/{p['name']}"
        license_ = (p.get("license") or "see source").replace("|", "\\|")
        rows.append(f"| {p['name']} | {p['version']} | {license_} | <{source}> |")
    return "\n".join(rows)


def main():
    metadata = json.loads(subprocess.run(
        ["cargo", "metadata", "--format-version", "1", "--locked"],
        cwd=ROOT, check=True, capture_output=True, text=True).stdout)
    packages = {p["id"]: p for p in metadata["packages"]}
    nodes = {n["id"]: n for n in metadata["resolve"]["nodes"]}
    workspace_ids = set(metadata["workspace_members"])

    shipped = closure(nodes, workspace_ids, {None}, workspace_ids)
    everything = closure(nodes, workspace_ids, {None, "build"}, workspace_ids)
    build_only = everything - shipped

    text = f"""# Third-party notices

TenebraeMail is built on the work of many open-source projects. This file lists the system/UI
frameworks and every Rust crate it uses, generated from Cargo's metadata by
`scripts/third_party_notices.py` (re-run it after changing dependencies).

Their copyright notices and license texts are reproduced in the **License texts** section below.
A license given as "A OR B" lets you choose either. TenebraeMail itself is licensed under
**GPL-3.0-or-later** (see `LICENSE`), which is compatible with every framework and crate listed
below (including permissive licenses such as MIT, Apache-2.0, BSD, ISC, Zlib, 0BSD, Unicode-3.0,
CDLA-Permissive-2.0, Public Domain, as well as weak-copyleft licenses MPL-2.0, LGPL-2.0+,
LGPL-2.1+, and LGPL-3.0).

## System & UI Frameworks

Dynamically linked as system libraries on Linux or bundled per platform package on Windows:

| Project | Copyright / Maintainer | License | Source |
| --- | --- | --- | --- |
| Qt 6 (QtCore, QtGui, QtWidgets, QtQml, QtQuick, QtQuickControls2, QtSvg, QtWebEngineQuick) | The Qt Company Ltd. and contributors | LGPL-3.0-only OR GPL-2.0-only OR GPL-3.0-only | <https://www.qt.io/> |
| KDE Frameworks 6 (Kirigami, KCoreAddons, KI18n, KIconThemes, KNotifications, KStatusNotifierItem, qqc2-desktop-style) | KDE Community | LGPL-2.0-or-later / LGPL-2.1-or-later / LGPL-3.0-or-later | <https://invent.kde.org/frameworks> |
| Breeze Icons | KDE Community | LGPL-3.0-or-later | <https://invent.kde.org/frameworks/breeze-icons> |
| CXX-Qt | Klarälvdalens Datakonsult AB (KDAB) | MIT OR Apache-2.0 | <https://github.com/KDAB/cxx-qt> |
| SQLite (bundled via `libsqlite3-sys` / `rusqlite`) | SQLite Consortium / D. Richard Hipp | Public Domain (blessing) | <https://www.sqlite.org/> |

## Compiled into TenebraeMail ({len(shipped)} crates)

{table(packages, shipped)}

## Used only while building ({len(build_only)} crates)

Code generators and build tools run by Cargo; they are not part of the program itself.

{table(packages, build_only)}

## License texts

Copyright notices and license texts of the crates compiled into TenebraeMail, as shipped in their
source packages (identical texts are shown once).

{license_section(packages, shipped)}
"""
    OUTPUT.write_text(text)
    print(f"wrote {OUTPUT.relative_to(ROOT)}: {len(shipped)} compiled-in crates, {len(build_only)} build-only")


if __name__ == "__main__":
    sys.exit(main())
