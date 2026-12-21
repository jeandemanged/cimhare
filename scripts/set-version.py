#!/usr/bin/env python3
# SPDX-FileCopyrightText: 2026 Damien Jeandemange <damien.jeandemange@gmail.com>
# SPDX-License-Identifier: Apache-2.0
"""Set, or check, the version of every part of cimhare at once.

    scripts/set-version.py 0.2.0-dev    start the next version: Rust 0.2.0-dev, Python 0.2.0.dev0, Java 0.2.0-SNAPSHOT
    scripts/set-version.py 0.2.0        a release: 0.2.0 everywhere
    scripts/set-version.py --dev 42     a numbered development build of the current version: Rust 0.2.0-dev.42,
                                        Python 0.2.0.dev42; Java stays 0.2.0-SNAPSHOT
    scripts/set-version.py --check 0.2.0    fail unless every file has that version
    scripts/set-version.py --current    print the Rust version

The Rust version is the source: the core Python package takes it from Cargo.toml.
"""

import re
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
CARGO = ROOT / "Cargo.toml"
POMS = [ROOT / "bindings/java/pom.xml"] + sorted((ROOT / "bindings/java").glob("cimhare*/pom.xml"))
PYPROJECTS = sorted((ROOT / "bindings/python/packages").glob("cimhare-*/pyproject.toml"))
SEMVER = re.compile(r"(\d+\.\d+\.\d+)(?:-dev(?:\.(\d+))?)?")


def parse(version: str) -> tuple[str, str | None, str | None]:
    """The base X.Y.Z, then None for a release or the dev number ("0" for plain -dev)."""
    m = SEMVER.fullmatch(version)
    if not m:
        sys.exit(f"set-version: {version!r} is not X.Y.Z, X.Y.Z-dev or X.Y.Z-dev.N")
    dev = None if "-dev" not in version else (m.group(2) or "0")
    return m.group(1), dev, m.group(2)


def spellings(version: str) -> tuple[str, str, str]:
    """The version as Rust, Python and Maven write it."""
    base, dev, _ = parse(version)
    if dev is None:
        return version, base, base
    return version, f"{base}.dev{dev}", f"{base}-SNAPSHOT"


def cargo_version() -> str:
    m = re.search(r'(?ms)^\[workspace\.package\].*?^version = "([^"]+)"', CARGO.read_text())
    if not m:
        sys.exit("set-version: no version in [workspace.package] of Cargo.toml")
    return m.group(1)


def maven_version() -> str:
    m = re.search(r"<artifactId>cimhare-parent</artifactId>\s*<version>([^<]+)</version>", POMS[0].read_text())
    if not m:
        sys.exit("set-version: no version in bindings/java/pom.xml")
    return m.group(1)


def files() -> dict[Path, str]:
    return {p: p.read_text() for p in [CARGO, *POMS, *PYPROJECTS]}


def write(version: str, maven: bool = True) -> None:
    rust, python, java = spellings(version)
    old_java = maven_version()
    out = files()
    out[CARGO] = re.sub(r'(?ms)(^\[workspace\.package\].*?^version = ")[^"]+"', rf'\g<1>{rust}"', out[CARGO], count=1)
    for p in POMS:
        if maven:
            # the parent's own version, and each module's reference to it
            out[p] = re.sub(
                r"(<artifactId>cimhare-parent</artifactId>\s*<version>)" + re.escape(old_java) + "<",
                rf"\g<1>{java}<",
                out[p],
            )
    for p in PYPROJECTS:
        out[p] = re.sub(r'(?m)^version = "[^"]+"', f'version = "{python}"', out[p], count=1)
        out[p] = re.sub(r'"cimhare==[^"]+"', f'"cimhare=={python}"', out[p])
    for p, text in out.items():
        p.write_text(text)
    print(f"Rust {rust}, Python {python}, Java {java if maven else maven_version()}")


def check(version: str) -> None:
    rust, python, java = spellings(version)
    bad = []
    if cargo_version() != rust:
        bad.append(f"Cargo.toml has {cargo_version()}")
    for p in POMS:
        found = re.findall(r"<artifactId>cimhare-parent</artifactId>\s*<version>([^<]+)<", p.read_text())
        if found != [java]:
            bad.append(f"{p.relative_to(ROOT)} has {found}")
    for p in PYPROJECTS:
        text = p.read_text()
        if f'version = "{python}"' not in text or f'"cimhare=={python}"' not in text:
            bad.append(f"{p.relative_to(ROOT)} is not at {python}")
    if bad:
        sys.exit(f"set-version: not at {version}:\n  " + "\n  ".join(bad))
    print(f"all at {version}")


def main(args: list[str]) -> None:
    if args == ["--current"]:
        print(cargo_version())
    elif len(args) == 2 and args[0] == "--dev":
        if not args[1].isdigit():
            sys.exit("set-version: --dev takes a number")
        base, dev, _ = parse(cargo_version())
        if dev is None:
            sys.exit(f"set-version: {cargo_version()} is a release, not a development version")
        write(f"{base}-dev.{args[1]}", maven=False)
    elif len(args) == 2 and args[0] == "--check":
        check(args[1])
    elif len(args) == 1 and not args[0].startswith("-"):
        write(args[0])
    else:
        sys.exit(__doc__)


if __name__ == "__main__":
    main(sys.argv[1:])
