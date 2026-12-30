# SPDX-FileCopyrightText: 2026 Damien Jeandemange <damien.jeandemange@gmail.com>
# SPDX-License-Identifier: Apache-2.0
"""The Python and Java APIs offer the same things: every public member of one has its counterpart in
the other, or is listed here with the reason why not. Compares names only: tests of each
binding check what they do."""

import ast
import re
from pathlib import Path

ROOT = Path(__file__).parents[3]
STUB = ROOT / "bindings/python/python/cimhare/__init__.pyi"
JAVA = ROOT / "bindings/java/cimhare/src/main/java/io/github/jeandemanged/cimhare"

# Python class -> Java class, where the names differ
CLASSES = {
    "Object": "CimObject",
    "Objects": "CimObjects",
    "LangStr": "LangString",
    "EnumValue": "Literal",
    "ReadWarning": "Warning",
    "WriteError": "WriteException",
    "EditError": "EditException",
    "DeleteRefused": "DeleteRefusedException",
    "CimError": "CimhareException",
    "ReadError": "FormatException",
    "DifferenceError": "DifferenceException",
    "QueryError": "QueryException",
    "QueryTimeout": "QueryTimeoutException",
}
# Python class or member -> its Java counterpart: another name, or another class
RENAMED = {
    "Written": "WriteReport.Written",
    "Compound": "CimObject.Compound",
    "Invalid": "CimObject.Invalid",
    "Targets.add": "Edit.link",
    "Targets.remove": "Edit.unlink",
    "ClassInfo.is_a": "ClassInfo.isA",
    "Object.to_dict": "CimObject.toMap",
    "Object.set_in": "CimObject.set",
    "Checkpoint.release": "Checkpoint.close",
    "Checkpoint.valid": "Checkpoint.isValid",
    "Commit.kind": "Commit.isLoad",
    "Changes.message": "Event.message",
    "Changes.kind": "Event.kind",
    "Changes.entry": "Event.number",
    "Change.old": "Change.before",
    "Change.new": "Change.after",
    "Change.instance": "Change.file",
    "Conflict.instances": "Conflict.files",
    "Conflict.name": "Conflict.property",
    "DifferenceConflict.name": "DifferenceConflict.property",
    "Row.keys": "Row.names",
    "Targets": "CimObjects",
    "load_profiles": "ProfileSet.load",
    "read": "Dataset.read",
    "load_shapes": "Shapes.load",
}
# what only Python has, and why
PYTHON_ONLY = {
    "ProfileSet.classes": "names for the completion of dynamic code; Java has the generated classes",
    "Classes": "as ProfileSet.classes",
    "ClassRef": "as ProfileSet.classes",
    "PropertyRef": "as ProfileSet.classes",
    "Objects.to_arrow": "an Arrow table in memory would need the Arrow library as a dependency",
    "QueryResult.to_arrow": "as Objects.to_arrow",
    "Report.to_arrow": "as Objects.to_arrow",
    "QueryResult.index": "indexOf of List",
    "QueryResult.count": "a stream",
    "ProfileError": "a FormatException in Java",
    "UnresolvedError": "a NoSuchElementException in Java",
}
# what only Java has, and why
JAVA_ONLY = {
    "Iri.value": "a str in Python",
    "Literal.literal": "a str in Python",
    "CimEnum": "for generated enumerations; Python uses str",
    "GeneratedCode": "for generated code",
    "Link": "a tuple in Python",
    "Input": "a path or bytes in Python",
    "NewFile": "the keyword arguments of new_file",
    "ReadOptions": "the keyword arguments of read",
    "WriteOptions": "the keyword arguments of write",
    "QueryOptions": "the keyword arguments of query",
    "ValidateOptions": "the keyword arguments of validate",
    "Shapes.close": "the garbage collector",
    "QueryResult.get": "[]",
    "QueryResult.size": "len()",
    "Row.get": "[]",
    "Row.has": "None for no value",
    "Row.object": "[]",
    "Row.getDouble": "[]",
    "Row.getLong": "[]",
    "Row.getBoolean": "[]",
    "Row.getString": "[]",
    "Row.toMap": "dict(row)",
    "Event": "Changes in Python",
    "Edit": "changes go through the objects in Python, inside `with ds.edit()`",
    "CimObject": "[] and attributes in Python",
    "Table": "a mapping to NumPy arrays in Python",
    "CimObjects.Pairs": "a tuple in Python",
    "WriteReport.Missing": "a tuple in Python",
    "Dataset.close": "the garbage collector",
    "Dataset.isOpen": "the garbage collector",
    "Dataset.deletion": "delete(dry_run=True)",
    "CimObjects.dataset": "not needed: objects of a list know theirs",
    "CimObjects.setEach": "set, which takes one value or several",
    "CimObjects.get": "[]",
    "CimObjects.size": "len()",
    "Changes.get": "[]",
    "Changes.size": "len()",
    "Checkpoint.history": "ds.history(checkpoint)",
    "Checkpoint.changes": "ds.changes(checkpoint)",
    "Header.file": "the instance it was read from",
    "Instance.dataset": "the dataset it was read from",
    "ProfileSet.property": "class_info(name).property(name)",
    "ProfileSet.close": "the garbage collector",
}


def python_api() -> dict[str, set[str]]:
    api: dict[str, set[str]] = {"": set()}
    for node in ast.parse(STUB.read_text(encoding="utf-8")).body:
        if isinstance(node, ast.FunctionDef):
            api[""].add(node.name)
        if isinstance(node, ast.ClassDef):
            members = set()
            for m in node.body:
                if isinstance(m, ast.FunctionDef):
                    members.add(m.name)
                if isinstance(m, ast.AnnAssign) and isinstance(m.target, ast.Name):
                    members.add(m.target.id)
            api[node.name] = {m for m in members if not m.startswith("_")}
    return {c: m for c, m in api.items() if not c.startswith("_")}


def java_api() -> dict[str, set[str]]:
    api = {}
    for file in sorted(JAVA.glob("*.java")):
        text = re.sub(r"/\*.*?\*/|//[^\n]*", "", file.read_text(encoding="utf-8"), flags=re.S)
        if not re.search(rf"^public [\w ]*\b{file.stem}\b", text, re.M):
            continue
        public = "" if re.search(r"^public interface", text, re.M) else "public "
        members = set(re.findall(rf"^    {public}(?:[\w.<>\[\], ?]+ )?(\w+)\(", text, re.M)) - {file.stem}
        record = re.search(rf"^public record {file.stem}\((.*?)\)\s*(?:implements \w+ )?\{{", text, re.M | re.S)
        if record:
            members |= set(re.findall(r"(\w+)\s*(?:,|$)", re.sub(r"<[^>]*>", "", record[1])))
        api[file.stem] = members - {"equals", "hashCode", "toString"}
    return api


def camel(name: str) -> str:
    first, *rest = name.split("_")
    return first + "".join(w.capitalize() for w in rest)


def counterpart(name: str, java: dict[str, set[str]]) -> bool:
    """Whether Java has the counterpart of a Python `Class`, `Class.member` or function."""
    owner, _, member = name.partition(".")
    if name in RENAMED:
        target = RENAMED[name]
    elif owner in RENAMED:
        return counterpart_class(RENAMED[owner], java)
    else:
        target = CLASSES.get(owner, owner) + (f".{camel(member)}" if member else "")
    cls, _, method = target.partition(".")
    return cls in java and (not method or method in java[cls])


def counterpart_class(nested: str, java: dict[str, set[str]]) -> bool:
    outer, _, inner = nested.partition(".")
    return inner in java[outer]


def names(api: dict[str, set[str]]) -> set[str]:
    return {f"{c}.{m}".strip(".") for c, members in api.items() for m in members} | {c for c in api if c}


def test_python_in_java() -> None:
    java = java_api()
    missing = {
        n
        for n in names(python_api())
        if n not in PYTHON_ONLY and n.partition(".")[0] not in PYTHON_ONLY and not counterpart(n, java)
    }
    enums = {"Role", "ClassUsage", "ValueType"}  # their members are constants, not methods
    missing = {n for n in missing if n.partition(".")[0] not in enums}
    assert not missing, f"in Python, not in Java: {sorted(missing)}"


def test_java_in_python() -> None:
    python = python_api()
    back = {java: py for py, java in CLASSES.items()}
    known = set(RENAMED.values())
    missing = set()
    for name in names(java_api()):
        owner, _, member = name.partition(".")
        if name in JAVA_ONLY or owner in JAVA_ONLY or name in known:
            continue
        members = {camel(m) for m in python.get(back.get(owner, owner), set())}
        setter = member[3:4].lower() + member[4:] if member.startswith("set") else None  # assignment
        if (member and member not in members and setter not in members) or back.get(owner, owner) not in python:
            missing.add(name)
    assert not missing, f"in Java, not in Python: {sorted(missing)}"


def test_exceptions_are_needed() -> None:
    """Nothing is listed that no longer exists, or that no longer differs."""
    python, java = python_api(), java_api()
    assert set(PYTHON_ONLY) <= names(python)
    assert set(JAVA_ONLY) <= names(java)
    assert not {n for n in PYTHON_ONLY if counterpart(n, java)}
    assert set(RENAMED) <= names(python)
    assert set(CLASSES) <= set(python) and set(CLASSES.values()) <= set(java)
