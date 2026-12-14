#!/usr/bin/env python3
"""Gathers the licences of everything that Paramaxis is built with.

Run it from the root of the repository whenever Cargo.lock changes:

    python3 notices/gather.py

It writes crates/paramaxis-core/notices.txt, which the app and the command line
show. It stops if something has a licence that nobody has looked at yet, or
comes without the words that have to go with copies of it.
"""

import html
import json
import os
import re
import subprocess
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
OUT = "crates/paramaxis-core/notices.txt"

# Those that let a program of any licence be given away or sold with them, if
# their notices go with it. Anything else has to be looked at by a person first.
LOOKED_AT = {
    "MIT", "Apache-2.0", "Zlib", "Unlicense", "BSD-2-Clause", "BSD-3-Clause", "ISC",
    "BSL-1.0", "0BSD", "CC0-1.0", "Unicode-3.0", "MPL-2.0", "LLVM-exception",
}  # fmt: skip

# Packages that leave their licence out, with it as their own repositories had it
# on 14 December 2026. block and dispatch have none there either: both are by the
# author of malloc_buf, and say that they are MIT as that is.
UPSTREAM = [
    (r"objc2 0\.5|objc2-encode|objc-sys|block2 0\.5", ["objc2.txt", "objc2-old.txt"]),
    (r"objc2|block2|dispatch2", ["objc2.txt"]),
    (r"malloc_buf|block |dispatch ", ["ssheldon.txt"]),
    (r"i_key_sort", ["i_key_sort.txt"]),
    (r"clipboard-win", ["clipboard-win.txt"]),
]

# What the standard library of Rust brings along that goes into programs.
IN_RUST = {
    "addr2line", "adler2", "cfg-if", "foldhash", "gimli", "hashbrown", "libc", "memchr",
    "miniz_oxide", "object", "rustc-demangle", "unwinding",
}  # fmt: skip


def read(path):
    with open(path, encoding="utf-8", errors="replace") as f:
        return f.read().replace("\r\n", "\n").strip("\n﻿ ")


def is_mit(text):
    return "Permission is hereby granted, free of charge" in " ".join(text.split())


def is_apache(text):
    return "TERMS AND CONDITIONS FOR USE, REPRODUCTION, AND DISTRIBUTION" in text


def is_gpl(text):
    return re.search(r"GNU (LESSER |LIBRARY )?GENERAL PUBLIC LICENSE", text[:600]) is not None


def files(package):
    """The licences and the notices that a package has with it."""
    home = os.path.dirname(package["manifest_path"])
    licences, notices = [], []
    for name in sorted(os.listdir(home)):
        path, big = os.path.join(home, name), name.upper()
        if not os.path.isfile(path):
            if big in ("LICENSES", "LICENSE"):
                inside = [os.path.join(path, n) for n in sorted(os.listdir(path))]
                licences += [read(p) for p in inside if os.path.isfile(p)]
            continue
        if big.startswith(("NOTICE", "THIRD_PARTY", "THIRD-PARTY")):
            notices.append(read(path))
        elif big.startswith(("LICEN", "COPYING", "UNLICENSE")):
            licences.append(read(path))
    return licences, notices


def main():
    asked = ["cargo", "metadata", "--format-version", "1", "--locked"]
    made = json.loads(subprocess.run(asked, check=True, stdout=subprocess.PIPE).stdout)
    packages = [p for p in made["packages"] if p["source"]]
    beside = {}
    for p in packages:
        for text in files(p)[0]:
            if is_mit(text) and p["repository"]:
                beside.setdefault(p["repository"], text)
    apache = next(t for p in packages for t in files(p)[0] if is_apache(t) and "APPENDIX" in t)

    wrong, entries = [], []
    for p in packages:
        name, licence = f"{p['name']} {p['version']}", p["license"] or ""
        licence = licence.replace("/", " OR ")
        options = re.split(r" OR ", licence) if " AND " not in licence else [licence]
        ids = set(re.findall(r"[\w.-]+", licence)) - {"AND", "OR", "WITH"}
        fine = [o for o in options if set(re.findall(r"[\w.-]+", o)) - {"AND", "OR", "WITH"} <= LOOKED_AT]
        if not ids or not fine or (" AND " in licence and not ids <= LOOKED_AT):
            wrong.append(f"{name}: look at its licence, {licence or 'not given'}")
            continue
        licences, notices = files(p)
        licences = [t for t in licences if not is_gpl(t)]
        mit = [t for t in licences if is_mit(t)]
        found = []
        if " AND " in licence:
            # Every part of it, though either of two that are offered will do.
            both = "MIT OR Apache-2.0" in licence or "Apache-2.0 OR MIT" in licence
            found = [t for t in licences if not (both and mit and is_apache(t))]
        elif "MIT" in ids and mit:
            found = mit
        elif "Apache-2.0" in ids:
            found = [apache]
        elif licences:
            found = licences
        elif p["repository"] in beside and "MIT" in ids:
            found = [beside[p["repository"]]]
        elif ids == {"CC0-1.0"}:
            found = ["Given to everyone by its author, under CC0 1.0:\n"
                     "https://creativecommons.org/publicdomain/zero/1.0/"]
        else:
            for pattern, texts in UPSTREAM:
                if re.match(pattern, name + " "):
                    found = [read(os.path.join(HERE, "upstream", t)) for t in texts]
                    break
        if not found:
            wrong.append(f"{name}: has no licence with it ({licence}, {p['repository']})")
        where = f"https://crates.io/crates/{p['name']}/{p['version']}"
        if "MPL-2.0" in ids:
            found.insert(0, "Used as it is. Its source can be had, under these same terms, from\n"
                         f"{where}\nor {p['repository']}")
        entries.append((name, licence, where, "\n\n----\n\n".join(found + notices)))

    entries += rust()
    core, app = "crates/paramaxis-core/fonts/", "crates/paramaxis/words/"
    entries.append(("Fira Sans", "OFL-1.1", "https://github.com/mozilla/Fira", read(core + "OFL.txt")))
    for name, file in [("British", "british"), ("American", "american")]:
        entries.append((f"{name} spelling dictionary", "SCOWL and others", "http://wordlist.sourceforge.net",
                        read(f"{app}{file}-licence.txt")))
    for p in packages:
        if p["name"] == "sctk-adwaita":
            ofl = read(core + "OFL.txt")
            ofl = ofl[ofl.index("This Font Software is licensed under"):]
            whose = ("Copyright (c) 2009-2011, Understanding Limited (dave@understandinglimited.com),\n"
                     "Copyright (c) 2010-2011, Jakub Steiner (jimmac@gmail.com).")
            entries.append(("Cantarell", "OFL-1.1", "https://gitlab.gnome.org/GNOME/cantarell-fonts",
                            "In the title bars of windows on Linux.\n\n" + whose + "\n\n" + ofl))

    if wrong:
        sys.exit("\n".join(wrong))
    # Those with the same words have them once.
    same = {}
    for name, licence, where, text in entries:
        one = same.setdefault(" ".join(text.split()), ([], text))
        one[0].append(f"@ {name} | {licence} | {where}")
    blocks = sorted((sorted(set(names), key=str.lower), text) for names, text in same.values())
    for _, text in blocks:
        assert not re.search(r"^(@ |%%%%)", text, re.M), text[:200]
    with open(OUT, "w", encoding="utf-8") as f:
        f.write("\n%%%%\n".join("\n".join(names) + "\n\n" + text for names, text in blocks) + "\n")
    print(f"{len(entries)} things, {len(blocks)} different texts, {os.path.getsize(OUT) // 1024} KB")


def rust():
    """The standard library, and what is in it."""
    root = subprocess.run(["rustc", "--print", "sysroot"], check=True, stdout=subprocess.PIPE)
    docs = os.path.join(root.stdout.decode().strip(), "share/doc/rust")
    version = subprocess.run(["rustc", "--version"], check=True, stdout=subprocess.PIPE)
    version = version.stdout.decode().split()[1]
    page = read(os.path.join(docs, "COPYRIGHT-library.html"))
    tidy = lambda t: html.unescape(re.sub(r"<[^>]*>", "", t)).strip()
    own = ("Copyright (c) The Rust Project Developers (see https://thanks.rust-lang.org)\n\n"
           + read(os.path.join(docs, "licenses/MIT.txt")).split("<copyright holders>")[1].strip() + "\n\n----\n\nIts tables of characters:\n\n"
           + read(os.path.join(docs, "licenses/Unicode-3.0.txt")))
    all = [(f"Rust standard library {version}", "MIT OR Apache-2.0", "https://www.rust-lang.org", own)]
    for part in page.split("<h3>📦 ")[1:]:
        name, version = re.match(r"(.+?)-(\d[^<]*)<", part).groups()
        if name not in IN_RUST:
            continue
        licence = tidy(re.search(r"<b>License:</b>(.*?)</p>", part, re.S)[1])
        texts = [tidy(t) for t in re.findall(r"<pre>(.*?)</pre>", part, re.S)]
        mit = [t for t in texts if is_mit(t)]
        where = f"https://crates.io/crates/{name}/{version}"
        assert mit or texts, name
        all.append((f"{name} {version} (in Rust)", licence, where, "\n\n----\n\n".join(mit or texts)))
    return all


main()
