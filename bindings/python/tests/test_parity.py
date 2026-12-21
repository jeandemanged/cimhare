# SPDX-FileCopyrightText: 2026 Damien Jeandemange <damien.jeandemange@gmail.com>
# SPDX-License-Identifier: Apache-2.0

"""The profile model has the same members in Java and Python, after style conversion."""

import re
from pathlib import Path

import cimhare

JAVA = Path(__file__).parents[2] / "java/cimhare/src/main/java/io/github/jeandemanged/cimhare"
TYPES = [
    "Profile",
    "ClassInfo",
    "PropertyInfo",
    "EnumInfo",
    "LiteralInfo",
    "Multiplicity",
    "ResourceInfo",
    "Role",
    "ValueType",
    "ClassUsage",
]
# Java's own ways of saying what Python says differently
JAVA_ONLY = {"to_string", "equals", "hash_code", "values", "value_of", "unbounded"}


def snake(name: str) -> str:
    return re.sub(r"(?<!^)(?=[A-Z])", "_", name).lower()


def java_members(name: str) -> set[str]:
    text = (JAVA / f"{name}.java").read_text()
    if re.search(rf"public enum {name}\b", text):
        body = text[text.index("{") + 1 :]
        constants = re.match(r"\s*((?:/\*\*.*?\*/\s*)?[A-Z_]+(?:\s*,\s*(?:/\*\*.*?\*/\s*)?[A-Z_]+)*)", body, re.S)
        assert constants, name
        names = re.findall(r"\b([A-Z][A-Z_]+)\b", re.sub(r"/\*\*.*?\*/", "", constants.group(1), flags=re.S))
        return {n.lower() for n in names}
    methods = re.findall(r"^\s+public (?:static )?[\w<>\[\], .?]+? (\w+)\(", text, re.M)
    fields = re.findall(r"^\s+public static final \w+ (\w+)\s*=", text, re.M)
    record = re.search(rf"public record {name}\(([^)]*)\)", text)
    components = [c.split()[-1] for c in record.group(1).split(",")] if record else []
    return {snake(m) for m in methods + components} | {f.lower() for f in fields}


def python_members(name: str) -> set[str]:
    t = getattr(cimhare, name)
    return {m.lower() for m in vars(t) if not m.startswith("_")}


def test_same_members() -> None:
    wrong = []
    for name in TYPES:
        java = java_members(name) - JAVA_ONLY
        python = python_members(name)
        if java != python:
            wrong.append(f"{name}: only Java {sorted(java - python)}, only Python {sorted(python - java)}")
    assert not wrong, "\n".join(wrong)
