# SPDX-FileCopyrightText: 2026 Damien Jeandemange <damien.jeandemange@gmail.com>
# SPDX-License-Identifier: Apache-2.0

"""The whole API on a small model."""

import copy
import pickle
import gc
import os
import sys
import threading
import time
from collections.abc import Sequence
from pathlib import Path

import cimhare
import numpy as np
import pandas as pd
import pytest
from conftest import A, B, NS, RDFS, model


def names(objects):
    return [o.iri for o in objects]


def test_profiles(profiles):
    assert profiles.name == "test" and "test" in repr(profiles)
    assert [p.keyword for p in profiles.profiles] == ["EQ", "SSH"]
    eq = profiles.profiles[0]
    assert (eq.title, eq.version, eq.uris) == ("Equipment", "1.2.3", ["http://example.org/EQ/1.2"])
    assert all(isinstance(d, str) for d in profiles.diagnostics)
    thing = profiles.class_info("Thing")
    assert thing.documentation == "Root of everything." and thing.iri == NS + "Thing"
    assert "Line" in [c.name for c in thing.subclasses]
    line = profiles.class_info(profiles.classes.Line)
    assert line.superclasses == line.direct_superclasses == [thing] and line in thing.direct_subclasses
    p = {p.name: p for p in line.properties}
    assert (p["r"].type, p["r"].unit, p["r"].is_association) == ("Float", "ohm", False)
    assert p["r"].value_type == cimhare.ValueType.FLOAT and p["r"].declaring_class == line
    assert p["r"].profiles == [eq] and p["r"].documentation is None and p["r"].stereotypes == []
    assert p["r"] in line.own_properties and p["name"] not in line.own_properties
    assert line.property("Line.r") == p["r"] and p["r"].enumeration is None and p["r"].inverse is None
    color = p["color"].enumeration
    assert color == profiles.enumeration("Color") and color in profiles.enumerations
    assert p["color"].value_type == cimhare.ValueType.ENUMERATION
    assert [(l.name, l.enumeration) for l in color.literals] == [("red", color), ("blue", color)]
    assert color.literals[1].iri == NS + "Color.blue" and color.literals[1].documentation is None
    pins = p["Pins"]
    assert pins.is_many and pins.is_association and not pins.is_exchanged and pins.type == "Pin"
    assert pins.value_type == cimhare.ValueType.OBJECT and pins.target == profiles.class_info("Pin")
    assert pins.inverse.inverse == pins and pins.inverse.declaring_class.name == "Pin"
    one = pins.inverse.multiplicity(eq)
    assert (one.min, one.max, one.is_mandatory, one.is_many) == (1, 1, True, False)
    many = p["color"].multiplicity(eq)
    assert (many.min, many.max, many.is_many) == (0, None, True) and repr(many) == "<Multiplicity 0..n>"
    assert p["r"].multiplicity(profiles.profile("SSH")) is None
    assert profiles.profile("http://example.org/EQ/1.2") == eq
    assert eq.usage(line) == cimhare.ClassUsage.CONCRETE and line in eq.classes and eq in line.profiles
    assert line.is_a(thing) and not thing.is_a(line) and not line.is_compound
    assert len(profiles.class_infos) == len(profiles.classes) and line in profiles.class_infos
    with pytest.raises(KeyError, match="similar: Line"):
        profiles.class_info("line")
    with pytest.raises(KeyError, match="Color"):
        profiles.enumeration("Colour")
    with pytest.raises(KeyError):
        profiles.profile("XX")
    with pytest.raises(KeyError):
        line.property("rr")


def test_profile_errors(tmp_path):
    with pytest.raises(FileNotFoundError) as e:
        cimhare.load_profiles(tmp_path / "no.rdf")
    assert e.value.filename.endswith("no.rdf")
    with pytest.raises(cimhare.ProfileError, match="no RDFS file"):
        cimhare.load_profiles(tmp_path)
    with pytest.raises(ValueError):
        cimhare.load_profiles()
    assert cimhare.load_profiles(RDFS / "new-eq.rdf", cache=False).name.endswith("new-eq.rdf")


def test_constants(profiles):
    C = profiles.classes
    assert str(C.Line) == "Line" and str(C.Line.r) == "Line.r" and str(C.Line.name) == "Thing.name"
    assert C.Line == C["Line"] == C[NS + "Line"] != C.Pin
    assert C.Line.name == C.Pin.name and len({C.Line.name, C.Pin["name"]}) == 1
    assert "Line" in C and C.Line in C and "line" not in C and 3 not in C
    assert len(list(C)) == len(C) and {"Line", "Pin"} <= set(dir(C)) and "r" in dir(C.Line)
    assert str(C.Pin.Line / C.Line.r) == str(C.Pin.Line / "Line.r") == "Pin.Line/Line.r"
    assert str("Pin.Line" / C.Line.r) == "Pin.Line/Line.r"
    for wrong in (lambda: C.line, lambda: C.Line.R):
        with pytest.raises(AttributeError, match="similar"):
            wrong()
    with pytest.raises(KeyError):
        C.Line["R"]
    with pytest.raises(TypeError):
        C.Pin.Line / 1


def test_objects(ds, profiles):
    C = profiles.classes
    line = ds["_1"]
    assert line == ds["#_1"] == ds.get("_1") and hash(line) == hash(ds["_1"]) and line != ds["_2"]
    assert line.iri == "_1" and line.mrid == "1"
    assert (line.r, line.name, line.color) == (1.5, "één", "Color.red")
    assert line["r"] == line["Line.r"] == line[NS + "Line.r"] == line[C.Line.r] == 1.5
    assert line.address is None and ds["_2"].name is None
    assert sorted(names(line.Pins)) == ["_p", "_r"] and ds["_p"].Line == line
    assert line.class_info == ds.profiles.class_info("Line") and not hasattr(line.class_info, "id")
    assert line.class_name == "Line" and line.is_a("Thing") and line.is_a(C.Line) and not line.is_a("Pin")
    assert line.is_resolved and [i.name for i in line.instances] == ["input-1", "input-2"]
    assert {"r", "Pins", "iri", "to_dict"} <= set(dir(line)) and repr(line) == "<Line _1>"
    assert [(i.name, v) for i, v in line.get_all("name")] == [("input-1", "één"), ("input-2", "other")]
    assert sorted((i.name, p.iri) for i, p in line.get_all("Pins")) == [("input-1", "_p"), ("input-2", "_r")]
    assert ds["_p"].get_all("Line") == [(ds.instances[0], line)]
    assert set(line.referrers()) == {("Pin.Line", ds["_p"]), ("Pin.Line", ds["_r"])}
    with pytest.raises(AttributeError, match="Line has no \"R\"; similar: r"):
        line.R
    with pytest.raises(KeyError):
        line["R"]
    with pytest.raises(ValueError, match="path"):
        ds["_p"][C.Pin.Line / C.Line.r]
    assert not hasattr(line, "shape") and not hasattr(line, "_repr_html_")


def test_own_names_come_first(ds):
    # `__getattribute__` has a list of them
    line = ds["_1"]
    for name in dir(type(line)):
        getattr(line, name)


def test_special_values(ds):
    line = ds["_2"]
    assert isinstance(line.r, cimhare.Invalid) and line.r.text == "abc"
    with pytest.raises(TypeError):
        line.r * 2
    address = line.address
    assert address.class_name == "Address" and address.name == address["name"] == "street"
    assert address.to_dict() == {"name": "street"} and address.color is None and "name" in dir(address)
    with pytest.raises(AttributeError):
        address.nmae
    t = cimhare.LangStr("grid", "en")
    assert t == cimhare.LangStr("grid", "en") and str(t) == "grid" and repr(t) == "LangStr('grid', 'en')"


def test_unresolved_and_unknown(ds):
    gone = ds["_s"].Line
    assert not gone.is_resolved and gone.class_name is None and gone.class_info is None and repr(gone) == "<unresolved _gone>"
    assert names(ds.unresolved) == ["_gone"] and gone.instances == []
    with pytest.raises(cimhare.UnresolvedError, match="_gone"):
        gone.name
    assert getattr(gone, "name", "?") == "?" and issubclass(cimhare.UnresolvedError, cimhare.CimError)
    with pytest.raises(cimhare.UnresolvedError):
        gone.name = "x"
    assert names(gone.Pins if gone.is_resolved else []) == []
    strange = ds["_x"]
    assert strange.is_resolved and strange.class_name is None and not strange.is_a("Thing")
    with pytest.raises(AttributeError, match="do not have its class"):
        strange.name
    assert strange.to_dict() == {}


def test_to_dict(ds):
    assert ds["_1"].to_dict() == {
        "r": 1.5,
        "name": ["één", "other"],
        "color": "Color.red",
        "http://example.org/ext#Thing.odd": "1",
    }
    assert ds["_p"].to_dict() == {"Line": ds["_1"]}


def test_dataset(ds, profiles):
    assert ds.profiles is profiles and len(ds) == 7 and repr(ds) == "<Dataset: 7 objects from 2 files>"
    assert "_1" in ds and "_gone" in ds and "_no" not in ds and ds.get("_no") is None and 1 not in ds
    with pytest.raises(KeyError):
        ds["_no"]
    with pytest.raises(TypeError):
        iter(ds)
    a, b = ds.instances
    assert a != b and a.name == "input-1" and [p.keyword for p in a.profiles] == ["EQ"]
    assert a.header.id == "urn:uuid:a" and a.header.version == "001" and a.header.created is None
    assert a.header.profiles == ["http://example.org/EQ/1.2"] and a.header.dependent_on == []
    (conflict,) = ds.conflicts()
    assert (conflict.object, conflict.name, conflict.instances) == (ds["_1"], "Thing.name", [a, b])
    kinds = {w.kind: w for w in ds.warnings}
    assert kinds["InvalidValue"].file == "input-1" and kinds["InvalidValue"].line > 1
    assert "abc" in kinds["InvalidValue"].message and kinds["InvalidValue"].count == 1


def test_lists(ds, profiles):
    pins = ds.objects(profiles.classes.Pin)
    assert isinstance(pins, Sequence) and len(pins) == 4 and names(pins) == ["_p", "_q", "_r", "_s"]
    assert names(pins[1:3]) == ["_q", "_r"] and names(pins[::-2]) == ["_s", "_q"] and names(pins[9:]) == []
    assert pins[-1] == pins[3] == ds["_s"] and names(reversed(pins)) == ["_s", "_r", "_q", "_p"]
    assert ds["_q"] in pins and ds["_1"] not in pins and None not in pins
    assert pins.index(ds["_r"]) == 2 and pins.index(ds["_r"], -2) == 2 and pins.count(ds["_r"]) == 1
    for start, stop in ((3, None), (0, 2)):
        with pytest.raises(ValueError):
            pins.index(ds["_r"], start, stop) if stop else pins.index(ds["_r"], start)
    for i in (4, -5):
        with pytest.raises(IndexError):
            pins[i]
    assert len(ds.objects()) == 7 and len(ds.objects("Thing")) == 6 and repr(pins) == "<4 objects of Pin>"
    assert not ds.objects("Address")
    with pytest.raises(KeyError):
        ds.objects("pin")
    with pytest.raises(TypeError):
        ds.objects(1)


def test_columns(ds, profiles):
    C = profiles.classes
    t = ds.objects("Pin").columns("name", "Line", "Line/name", C.Pin.Line / C.Line.r, "Line/color")
    assert list(t) == ["name", "Line", "Line/name", "Pin.Line/Line.r", "Line/color"] and len(t) == 5
    assert list(t["name"]) == [None, None, "pin", None]
    assert list(t["Line"]) == ["_1", "_2", "_1", "_gone"]
    assert list(t["Line/name"]) == ["één", None, "één", None]
    assert list(t["Line/color"]) == ["Color.red", None, "Color.red", None]
    r = t[C.Pin.Line / C.Line.r]
    assert r.dtype == np.float64 and np.array_equal(r, [1.5, np.nan, 1.5, np.nan], equal_nan=True)
    assert t.invalid == {"Pin.Line/Line.r": 1} and t.iris == ["_p", "_q", "_r", "_s"]
    assert names(t.objects) == t.iris and "name" in t and "x" not in t and t == t and "4 rows" in repr(t)
    r[0] = 7
    assert ds["_1"].r == 1.5
    frame = pd.DataFrame(dict(t), index=t.iris)
    assert frame.loc["_r", "Line/name"] == "één" and frame["Pin.Line/Line.r"].isna().sum() == 2
    assert ds.objects("Address").columns("name")["name"].dtype == object
    with pytest.raises(ValueError, match="several"):
        ds.objects("Line").columns("Pins/name")
    with pytest.raises(KeyError, match="similar: name"):
        ds.objects("Line").columns("nmae")


def test_follow(ds):
    lines = ds.objects("Line")
    assert names(lines.follow("Pins")) == names(lines[0].Pins) + ["_q"]
    assert names(ds.objects("Pin").follow("Line")) == ["_1", "_2", "_gone"]
    sources, targets = lines.follow_pairs("Pins")
    assert sources.dtype == np.int64 and list(sources) == [0, 0, 1]
    assert list(targets) == list(lines.follow("Pins"))
    with pytest.raises(ValueError, match="association"):
        lines.follow("r")


def test_edit(ds, profiles):
    line = ds["_1"]
    line.r = 2
    assert line.r == 2.0 and type(line.r) is float
    line["Line.r"] = np.float32(0.5)
    assert line.r == 0.5
    line.color = "Color.blue"
    line[profiles.classes.Line.name] = "new"
    assert (line.color, line.name) == ("Color.blue", "new")
    del line.r
    assert line.r is None
    other = ds.instances[1]
    line.set_in(other, "name", "second")
    assert [v for _, v in line.get_all("name")] == ["new", "second"]
    for value in ("x", True, "Color.red"):
        with pytest.raises(cimhare.EditError):
            line.r = value
    with pytest.raises(cimhare.EditError):
        line.color = "green"
    for value in (None, [1.0], np.array([1.0]), object()):
        with pytest.raises(TypeError):
            line.r = value
    with pytest.raises(OverflowError):
        line.r = 2**70
    with pytest.raises(AttributeError):
        line.R = 1
    with pytest.raises(AttributeError):
        line.iri = "x"


def test_edit_block(ds):
    a, b = ds["_1"], ds["_2"]
    with ds.edit():
        a.r = 5.0
        b.r = 6.0
        assert a.r == 1.5
    assert (a.r, b.r) == (5.0, 6.0)
    with pytest.raises(ZeroDivisionError), ds.edit():
        a.r = 1.0
        1 / 0
    assert a.r == 5.0
    with pytest.raises(cimhare.EditError), ds.edit():
        a.r = 1.0
        b.r = "x"
    assert a.r == 5.0
    with ds.edit() as edit:
        with pytest.raises(RuntimeError), ds.edit():
            pass
        with pytest.raises(RuntimeError), edit:
            pass
        # another thread is not in the block
        t = threading.Thread(target=lambda: setattr(b, "r", 8.0))
        t.start()
        t.join()
        assert b.r == 8.0
    a.r = 9.0
    assert a.r == 9.0


def test_links(ds):
    one, two, p, q = ds["_1"], ds["_2"], ds["_p"], ds["_q"]
    pins = one.Pins
    assert isinstance(pins, cimhare.Targets) and isinstance(pins, cimhare.Objects)
    p.Line = two                        # the stored side; replaces
    assert names(one.Pins) == ["_r"] and sorted(names(two.Pins)) == ["_p", "_q"]
    one.Pins.add(q)                     # the other side; q leaves _2
    assert sorted(names(one.Pins)) == ["_q", "_r"] and names(two.Pins) == ["_p"]
    assert sorted(names(pins)) == ["_p", "_r"]  # the list as read
    two.Pins = [p, q]
    assert sorted(names(two.Pins)) == ["_p", "_q"] and q.Line == two
    # a pin needs a line
    with pytest.raises(cimhare.EditError, match="needs"):
        del q.Line
    with pytest.raises(cimhare.EditError, match="needs"):
        two.Pins.remove(q)
    with pytest.raises(cimhare.EditError, match="needs"):
        two.Pins = []
    assert q.Line == two
    with ds.edit():
        two.Pins.remove(q)
        q.Line = one
    assert q.Line == one
    for wrong, error in ((one.Pins, TypeError), ("x", TypeError), (p, cimhare.EditError)):
        with pytest.raises(error):
            p.Line = wrong
    with pytest.raises(TypeError):
        one.Pins = p
    with pytest.raises(TypeError):
        one.set_in(ds.instances[0], "Pins", [p])


def test_create_and_delete(ds, profiles):
    eq = ds.instances[0]
    with pytest.raises(cimhare.EditError, match="choose") as refused:
        ds.create("Line")              # both files are EQ
    assert ", ".join(i.name for i in ds.instances[:2]) in str(refused.value)
    line = ds.create("Line", {"r": 2.0, "Pins": [ds["_p"]]}, iri="_new", instance=eq)
    assert (line.r, names(line.Pins), line.iri) == (2.0, ["_p"], "_new")
    assert ds["_new"] == line and line.instances == [eq]
    with pytest.raises(cimhare.EditError, match="exists"):
        ds.create("Line", iri="_new", instance=eq)
    with pytest.raises(cimhare.EditError):
        ds.create("Thing", instance=eq)
    with ds.edit():
        pin = ds.create(profiles.classes.Pin, instance=eq)
        pin.Line = line                 # works before the end of the block
        with pytest.raises(cimhare.UnresolvedError):
            pin.Line
    assert pin.Line == line and pin.iri.startswith("urn:uuid:")

    plan = ds.delete(line, dry_run=True)
    assert sorted(names(n[0] for n in plan.needed_by)) == ["_p", pin.iri]
    assert [n[1] for n in plan.needed_by] == ["Pin.Line"] * 2
    with pytest.raises(cimhare.DeleteRefused) as refused:
        ds.delete(line)
    assert len(refused.value.needed_by) == 2 and ds["_new"] == line
    plan = ds.delete(line, cascade=True, dry_run=True)
    assert names(plan.objects)[0] == "_new" and len(plan.objects) == 3
    done = ds.delete(line, cascade=True)
    assert names(done.objects) == names(plan.objects)
    assert "_new" not in ds and "_p" not in ds and not line.is_resolved
    with pytest.raises(cimhare.UnresolvedError):
        line.r
    # in any order in a block
    with ds.edit():
        ds.delete(ds["_1"])
        for p in ("_r",):
            ds.delete(ds[p])
    assert "_1" not in ds


def test_changes_of_one_file(ds):
    """A file that starts or stops describing an object does not create or delete it."""
    line = ds["_1"]
    heard = []
    cp = ds.checkpoint()
    with ds.subscribe(heard.append):
        ds.add(model("c", '<c:Thing rdf:about="#_1"><c:Thing.name>third</c:Thing.name></c:Thing>'), record=True)
        assert "create" in [c.kind for c in heard[0]] and list(heard[0].created) == []
        # the new file calls the line just a Thing
        assert heard[0].touches("Line", "name") and ds.changes().touches("Line", "name")
        ds.undo()
        assert heard[1].deleted == [] and heard[1].touches("Line", "name")
        with ds.edit():
            ds.create("Line", iri="_n1", instance=ds.instances[0])
        with ds.edit():
            ds.delete(line, cascade=True)
            ds.create("Line", iri="_1", instance=ds.instances[0])
        assert list(heard[2].created) == [ds["_n1"]]
        assert "_1" not in heard[3].deleted and line not in heard[3].created
        ds.delete(ds["_1"])
        assert heard[4].deleted == ["_1"] and "_1" in ds.changes(cp).deleted
        assert list(ds.changes(cp).created) == [ds["_n1"]]


def test_object_that_changes_class(ds):
    heard = []
    with ds.subscribe(heard.append), ds.edit():
        ds.delete(ds["_2"])  # no pin is deleted with it
        ds.create("Pin", iri="_2", instance=ds.instances[0])
    changes = heard[0]
    assert changes.touches("Line") and changes.touches("Pin")


def test_class_at_the_time(ds):
    """What a commit touches does not depend on the class that an object got later."""
    cp = ds.checkpoint()
    line = ds.create("Line", iri="_new", instance=ds.instances[0])
    line.r = 1.0
    ds.delete(line)
    ds.create("Pin", iri="_new", instance=ds.instances[0])
    created, changed, deleted, again = [c.changes for c in ds.history(cp)]
    for c in created, changed, deleted:
        assert c.touches("Line") and not c.touches("Pin")
    assert changed.touches("Line", "r")
    assert again.touches("Pin") and not again.touches("Line")
    assert ds.changes(cp).touches("Pin")


def test_listener_ends_block(ds):
    line = ds["_1"]
    block = ds.edit()

    def listen(changes):
        if changes[0].kind == "file":
            block.__exit__(None, None, None)

    with ds.subscribe(listen):
        block.__enter__()
        line.name = "kept"
        ds.new_file("SSH")
    assert line.name == "kept"
    line.r = 9.0  # the thread is not in the block any more
    assert line.r == 9.0
    with ds.edit():
        line.r = 10.0
    assert line.r == 10.0


def test_listener_outside_block(ds):
    """What a listener changes is not part of the block that is open when it is called."""
    line = ds["_1"]

    def listen(changes):
        if changes[0].kind == "file":
            line.r = 7.0

    with ds.subscribe(listen), pytest.raises(KeyError):
        with ds.edit():
            line.name = "dropped"
            ds.new_file("SSH")
            assert line.r == 7.0
            raise KeyError
    assert line.r == 7.0 and line.name == "één"


def test_new_file(ds):
    ssh = ds.new_file("SSH", depends_on=["urn:uuid:a"], scenario_time="2026-01-01T00:00:00Z")
    assert ssh.name == "new-3-SSH.xml" and ssh.header.dependent_on == ["urn:uuid:a"]
    other = ssh.describe("_elsewhere", "Line")
    other.name = "far"
    assert other.instances == [ssh] and other.name == "far"
    assert names(ds.undefined) == ["_elsewhere"]
    with pytest.raises(cimhare.EditError):
        ssh.describe("_p", "Line")      # a pin
    with pytest.raises(cimhare.EditError):
        other.r = 1.0                    # nobody defines it, so it cannot go to EQ
    with pytest.raises(ValueError):
        ds.new_file("XX")


def test_remove(ds):
    a, b = ds.instances
    line = ds["_1"]
    seen = []
    start = ds.checkpoint()
    with ds.subscribe(seen.append):
        ds.remove(b)
        assert ds.instances == [a] and b.is_removed and not a.is_removed
        assert line.instances == [a] and [p.iri for p in line.Pins] == [ds["_p"].iri]
        assert "_r" not in ds
        # nothing refers to it any more
        assert "_gone" not in [o.iri for o in ds.unresolved]
        assert b.name == "input-2" and b.header.version == "001"
        assert any(iri.endswith("_r") for iri in seen[0].deleted) and line.iri not in seen[0].deleted
        assert seen[0][-1].kind == "remove_file" and seen[0][-1].instance == b
        for refused in (
            lambda: ds.remove(b),
            lambda: b.describe("_1", "Line"),
            lambda: line.set_in(b, "name", "x"),
            lambda: setattr(b.header, "version", "2"),
        ):
            with pytest.raises(cimhare.EditError, match="input-2 was removed"):
                refused()
        # a file read later gets another name and does not become the old one
        ds.add(B, record=True)
        assert [i.name for i in ds.instances] == ["input-1", "input-3"] and b.is_removed
        assert ds.instances[1] != b and ds["_r"].is_resolved
        ds.remove(ds.instances[1])
        ds.undo_to(start)
    assert not b.is_removed and b in ds.instances


def test_remove_in_a_block(ds):
    a, b = ds.instances
    with pytest.raises(ZeroDivisionError), ds.edit():
        ds.remove(b)
        raise ZeroDivisionError
    assert ds.instances == [a, b]
    with ds.edit("without b"):
        ds["_1"].r = 9.0
        ds.remove(b)
        assert ds.instances == [a, b]       # reads give the old state until the end
    assert ds.instances == [a] and ds["_1"].r == 9.0
    other = cimhare.read(A, profiles=ds.profiles)
    with pytest.raises(ValueError):
        other.remove(a)


def test_set(ds):
    lines = ds.objects("Line")
    lines.set("r", 3)
    assert [x.r for x in lines] == [3.0, 3.0]
    lines.set("r", np.array([1.0, np.nan]))
    assert [x.r for x in lines] == [1.0, 3.0]
    lines.set("r", np.ma.MaskedArray([7.0, 8.0], mask=[True, False]))
    assert [x.r for x in lines] == [1.0, 8.0]
    lines.set("name", ["a", None])
    assert [x.name for x in lines] == ["a", None]
    lines.set("r", pd.Series([4.0, 5.0]))
    lines.set("r", lines.columns("r")["r"] * 2)
    assert [x.r for x in lines] == [8.0, 10.0]
    for wrong, error in (
        ([1.0], ValueError),
        (np.ones((2, 2)), ValueError),
        (None, TypeError),
        ([1.0, "x"], cimhare.EditError),
        ([1.0, []], TypeError),
    ):
        with pytest.raises(error):
            lines.set("r", wrong)
    with pytest.raises(KeyError):
        lines.set("R", 1)
    with pytest.raises(TypeError):
        ds.objects("Pin").set("Line", "x")
    assert [x.r for x in lines] == [8.0, 10.0]


def test_add(ds):
    line, pins = ds["_1"], ds["_1"].Pins
    ds.add(model("c", '<c:Pin rdf:ID="_t"><c:Pin.Line rdf:resource="#_1"/></c:Pin><c:Line rdf:ID="_gone"/>'))
    assert sorted(names(line.Pins)) == ["_p", "_r", "_t"] and len(pins) == 2 and not ds.unresolved
    assert [i.name for i in ds.instances] == ["input-1", "input-2", "input-3"]
    with pytest.raises(cimhare.ReadError):
        ds.add(b"<broken")
    assert len(ds.instances) == 3 and line.r == 1.5


def test_read_errors(profiles, tmp_path):
    with pytest.raises(FileNotFoundError):
        cimhare.read(tmp_path / "no.xml", profiles=profiles)
    with pytest.raises(cimhare.ReadError, match="input-1:3"):
        cimhare.read(A, profiles=profiles, strict=True)
    with pytest.raises(ValueError):
        cimhare.read(profiles=profiles)
    with pytest.raises(ValueError):
        cimhare.read(A, profiles=[])
    with pytest.raises(TypeError):
        cimhare.read(1, profiles=profiles)
    wrong = A.replace(NS.encode(), b"http://wrong#", 1)
    ds = cimhare.read(wrong, profiles=[profiles], namespace_aliases={"http://wrong#": NS}, threads=1)
    assert ds["_1"].r == 1.5


def test_write(ds, profiles, tmp_path):
    ds["_1"].r = 2.5
    ds.write(tmp_path / "out")
    again = cimhare.read(tmp_path / "out", profiles=profiles)
    for o in ds.objects():
        assert again[o.iri].to_dict().keys() == o.to_dict().keys()
    assert again["_1"].r == 2.5 and len(again.instances) == 2
    with pytest.raises(FileExistsError):
        ds.write(tmp_path / "out")
    ds.write(str(tmp_path / "one.zip"), canonical=True, instances=ds.instances[:1])
    assert len(cimhare.read(tmp_path / "one.zip", profiles=profiles).instances) == 1
    with pytest.raises(ValueError, match="another dataset"):
        ds.write(tmp_path / "x", instances=again.instances)


def test_binary(ds, profiles, tmp_path):
    ds["_1"].r = 2.5
    report = ds.write(tmp_path / "all.chb")
    assert report.files == [] and report.missing == []
    again = cimhare.read(tmp_path / "all.chb", profiles=profiles)
    assert [i.name for i in again.instances] == [i.name for i in ds.instances]
    for o in ds.objects():
        assert repr(again[o.iri].to_dict()) == repr(o.to_dict())
    assert again["_1"].r == 2.5
    with pytest.raises(FileExistsError):
        ds.write(tmp_path / "all.chb")
    # by option, whatever the extension: the same bytes
    assert ds.write(tmp_path / "all.bin", format="binary").files == []
    assert (tmp_path / "all.bin").read_bytes() == (tmp_path / "all.chb").read_bytes()
    other = cimhare.load_profiles(RDFS / "old-ssh.rdf", name="other")
    with pytest.raises(cimhare.ReadError, match="other profiles"):
        cimhare.read(tmp_path / "all.chb", profiles=other)
    with pytest.raises(cimhare.ReadError, match="whole dataset"):
        cimhare.read(tmp_path / "all.chb", tmp_path / "all.chb", profiles=profiles)


def test_formats(ds, profiles, tmp_path):
    ds["_1"].r = 2.5
    for format, extension in [("trig", ".trig"), ("turtle", ".ttl")]:
        out = tmp_path / format
        report = ds.write(out, format=format)
        assert all(f.name.endswith(extension) for f in report.files)
        again = cimhare.read(out, profiles=profiles)
        for o in ds.objects():
            assert repr(again[o.iri].to_dict()) == repr(o.to_dict())
    with pytest.raises(ValueError, match="format"):
        ds.write(tmp_path / "x", format="n3")


def test_arrow(ds, tmp_path):
    pa = pytest.importorskip("pyarrow")
    lines = ds.objects("Line")
    t = lines.to_arrow()
    assert isinstance(t, pa.Table) and t.num_rows == len(lines)
    assert t.column_names[:2] == ["iri", "class"]
    assert t["iri"].to_pylist() == [o.iri for o in lines]
    assert t["r"].type == pa.float64()
    assert t["r"].to_pylist() == [1.5, None]  # "abc" is not a float
    t = lines.to_arrow("name", "r")
    assert t.column_names == ["iri", "class", "name", "r"]
    pins = ds.objects("Pin").to_arrow("Line", "Line/r")
    assert pins["Line"].type == pa.dictionary(pa.int32(), pa.string())
    assert pins["Line/r"].type == pa.float64()
    with pytest.raises(KeyError):
        lines.to_arrow("nothing")
    with pytest.raises(ValueError, match="paths"):
        ds.objects().to_arrow()
    files = ds.to_arrow(tmp_path / "arrow")
    assert sorted(f.name for f in files) == ["Line.arrow", "Pin.arrow"]
    with pa.memory_map(str(tmp_path / "arrow" / "Pin.arrow")) as f:
        assert pa.ipc.open_file(f).read_all().num_rows == len(ds.objects("Pin"))
    with pytest.raises(FileExistsError):
        ds.to_arrow(tmp_path / "arrow")


def test_threads(ds):
    """Readers, writers and the garbage collector at once; must not block."""
    lines, stop, errors = ds.objects("Line"), threading.Event(), []

    class Cycle:
        """Uses the dataset when the garbage collector finds it."""

        def __init__(self):
            self.me = self

        def __del__(self):
            ds["_1"].to_dict()

    def read():
        try:
            while not stop.is_set():
                Cycle()
                a, b = lines.columns("r")["r"]
                assert a == b
                ds["_1"].r, ds["_1"].to_dict(), list(lines), lines.follow("Pins")
        except BaseException as e:
            errors.append(e)

    lines.set("r", 0.0)
    threads = [threading.Thread(target=read, daemon=True) for _ in range(4)]
    old = gc.get_threshold()
    gc.set_threshold(20)
    for t in threads:
        t.start()
    for i in range(2000):
        if i % 2:
            lines.set("r", float(i))
        else:
            with ds.edit():
                for x in lines:
                    x.r = float(i)
    stop.set()
    for t in threads:
        t.join(30)
        assert not t.is_alive()
    gc.set_threshold(*old)
    assert not errors


def test_journal(ds):
    line, pin = ds["_1"], ds["_p"]
    line.r = 1.0
    assert not ds.undo() and ds.history() == [] and len(ds.changes()) == 0
    cp = ds.checkpoint("start")
    assert ds.checkpoints == [cp] and cp.valid and cp.label == "start"
    with ds.edit("two"):
        line.r = 2.0
    line.r = 3.0
    history = ds.history(since=cp)
    assert [c.message for c in history] == ["two", None]
    assert history[0].number + 1 == history[1].number
    assert history[0].kind == "edit" and history[0].time.tzinfo is not None
    (c,) = history[0].changes
    assert (c.kind, c.object, c.property, c.old, c.new) == ("set", line, "Line.r", 1.0, 2.0)
    net = ds.changes(since=cp)
    assert net.kind == "net" and [(c.old, c.new) for c in net] == [(1.0, 3.0)]
    assert list(net.changed) == [line] and net[-1].new == 3.0 and len(net[:5]) == 1

    # undo moves back; a change then drops what was undone
    later = ds.checkpoint("later")
    assert ds.undo() and line.r == 2.0
    assert [c.message for c in ds.history()] == ["two"]
    assert ds.redo() and line.r == 3.0
    assert ds.undo() and ds.undo() and line.r == 1.0 and not ds.undo()
    assert ds.redo()
    line.r = 9.0
    assert not ds.redo() and not later.valid
    with pytest.raises(cimhare.EditError, match="no longer valid"):
        ds.changes(since=later)
    later.release()
    assert ds.checkpoints == [cp]

    # links and deletions, undone with the same objects
    ds.delete(pin)
    assert "_p" not in ds and not pin.is_resolved
    ds.undo()
    assert pin.is_resolved and pin.Line == line
    ds.undo_to(cp)
    assert line.r == 1.0

    # a recorded load
    ds.add(model("c", '<c:Line rdf:ID="_new"><c:Line.r>4</c:Line.r></c:Line>'), record=True)
    (load,) = ds.history()[-1:]
    assert load.kind == "load" and [c.kind for c in load.changes] == ["file", "create", "set"]
    assert ds.undo() and "_new" not in ds and len(ds.instances) == 2
    assert ds.redo() and ds["_new"].r == 4.0

    # released with the last Python object
    del cp
    gc.collect()
    assert ds.checkpoints == [] and not ds.undo()


def test_listeners(ds):
    line = ds["_1"]
    heard = []

    def listen(changes):
        heard.append((changes.kind, changes.message, len(changes)))
        if changes.message == "first":
            line.r = 7.0  # delivered after this one

    with ds.subscribe(listen):
        with ds.edit("first"):
            line.r = 5.0
        assert heard == [("edit", "first", 1), ("edit", None, 1)] and line.r == 7.0
        cp = ds.checkpoint()
        ds.delete(ds["_p"])
        ds.undo()
        assert heard[-2:] == [("edit", None, 1 + 1), ("undo", None, 2)]
        changes = []
        ds.subscribe(lambda c: changes.append(c)).close()
        line.r = 8.0
        assert changes == []

    def touched(changes):
        heard.append(
            (changes.touches("Line"), changes.touches("Line", "r"), changes.touches("Line", "Pins"),
             changes.touches("Pin", "Line"), changes.touches("Line", "name"))
        )

    heard.clear()
    sub = ds.subscribe(touched)
    line.r = 9.0
    ds["_p"].Line = ds["_2"]
    assert heard == [(True, True, False, False, False), (True, False, True, True, False)]
    sub.close()

    def broken(changes):
        raise ValueError("listener")

    sub = ds.subscribe(broken)
    with pytest.raises(ValueError):  # through sys.unraisablehook, which pytest turns into an error
        import warnings

        with warnings.catch_warnings():
            warnings.simplefilter("error")
            seen = []
            old = sys.unraisablehook
            sys.unraisablehook = lambda u: seen.append(u.exc_value)
            try:
                line.r = 10.0
            finally:
                sys.unraisablehook = old
            assert line.r == 10.0
            raise seen[0]
    sub.close()
    del cp


def test_write_headers_and_check(ds, tmp_path):
    a, b = ds.instances
    # B refers to a line of A, and to an object nobody defines, without depending on A; it describes _1
    # itself, in a profile that defines lines
    report = ds.write(tmp_path / "b", instances=[b])
    assert len(report.files) == 1
    assert not report.files[0].new_header and report.files[0].id == "urn:uuid:b"
    assert sorted(t.iri for _, _, _, t in report.missing) == ["_2", "_gone"]
    assert {(f, p) for f, _, p, _ in report.missing} == {(b, "Pin.Line")}
    with pytest.raises(cimhare.WriteError) as e:
        ds.write(tmp_path / "refused", instances=[b], check="error")
    assert len(e.value.missing) == 2 and not (tmp_path / "refused").exists()

    # once B depends on A, only the object nobody defines is missing; B gets a new header
    cp = ds.checkpoint()
    b.header.dependent_on = ["urn:uuid:a"]
    assert b.header.dependent_on == ["urn:uuid:a"]
    assert [c.kind for c in ds.changes(since=cp)] == ["header"]
    report = ds.write(tmp_path / "b2", instances=[b])
    (w,) = report.files
    assert w.new_header and w.supersedes == "urn:uuid:b" and w.id.startswith("urn:uuid:")
    assert [t.iri for *_, t in report.missing] == ["_gone"]
    h = b.header
    assert h.id == w.id and h.supersedes == ["urn:uuid:b"] and h.version == "002"
    assert ds.write(tmp_path / "b3", instances=[b]).files[0].id == w.id

    # A changes and is written alone: B still names its old id
    ds["_1"].r = 9.0
    report = ds.write(tmp_path / "a", instances=[a], check="off")
    assert report.stale == [b] and report.missing == []
    # both: B names the new A
    report = ds.write(tmp_path / "ab", headers="new")
    ids = {f.instance: f.id for f in report.files}
    assert b.header.dependent_on == [ids[a]] and report.stale == []
    with pytest.raises(ValueError):
        ds.write(tmp_path / "x", headers="always")
    ds.undo_to(cp)
    assert b.header.id == "urn:uuid:b" and b.header.dependent_on == []


def test_write_new_file(ds, tmp_path):
    ssh = ds.new_file("SSH", depends_on=["urn:uuid:a"], version="001")
    (w,) = ds.write(tmp_path / "new", instances=[ssh]).files
    # never published: it keeps its id and version, and supersedes nothing
    assert w.new_header and w.supersedes is None and w.id == ssh.header.id
    assert ssh.header.version == "001"


def test_typed_hooks(ds):
    class Line(cimhare.Object):
        __slots__ = ()

        @property
        def resistance(self) -> float:
            return self["r"]

    class Typed(cimhare.Dataset):
        def lines(self) -> cimhare.Objects:
            return self.objects("Line")

    line = ds["_1"]
    assert type(line) is cimhare.Object and Line(line) == line
    typed = Typed(ds)
    assert typed.lines()[0] == line and type(typed.lines()[0]) is cimhare.Object
    typed._set_types({ds.profiles.class_info("Line").iri: Line})
    got = typed["_1"]
    assert type(got) is Line and got.resistance == got.r == 1.5 and got.iri == "_1"
    # also through the dataset it wraps, and from links
    assert type(ds["_1"]) is Line and type(ds["_p"].Line) is Line and type(ds["_p"]) is cimhare.Object
    got.r = 2.0
    assert ds["_1"].r == 2.0
    with pytest.raises(KeyError):
        typed._set_types({"http://example.org/none#X": Line})


def difference(n: str, base: str, reverse: str, forward: str, needs: str = "") -> bytes:
    text = model(n, "").decode()
    links = f'<md:Model.Supersedes rdf:resource="urn:uuid:{base}"/>'
    if needs:
        links += f'<md:Model.DependentOn rdf:resource="urn:uuid:{needs}"/>'
    parts = "".join(
        f'<dm:{side}Differences rdf:parseType="Statements">{body}</dm:{side}Differences>'
        for side, body in [("reverse", reverse), ("forward", forward)]
    )
    text = text.replace("<md:FullModel", "<dm:DifferenceModel")
    text = text.replace("</md:FullModel>", links + parts + "</dm:DifferenceModel>")
    return text.replace("xmlns:md", 'xmlns:dm="http://iec.ch/TC57/61970-552/DifferenceModel/1#" xmlns:md').encode()


def r_of_1(value: str) -> str:
    return f'<rdf:Description rdf:about="#_1"><c:Line.r>{value}</c:Line.r></rdf:Description>'


def test_differences(ds, profiles):
    line = ds["_1"]
    first = difference("d1", "a", r_of_1("1.5"), r_of_1("2.5"))
    second = difference("d2", "a", r_of_1("2.5"), r_of_1("3.5"), needs="d1")
    heard = []
    cp = ds.checkpoint()
    with ds.subscribe(heard.append):
        done = ds.apply(second, first, message="Two at once")
    assert line.r == 3.5 and [i.name for i in done.instances] == ["input-1"] and done.conflicts == []
    assert ds.instances[0].header.id == "urn:uuid:d2"
    assert [c.message for c in ds.history(cp)] == ["Two at once"] and heard[0].touches("Line", "r")
    ds.undo()
    assert line.r == 1.5 and ds.instances[0].header.id == "urn:uuid:a"

    with pytest.raises(cimhare.DifferenceError, match="does not fit") as e:
        ds.apply(second)
    (conflict,) = e.value.conflicts
    assert (conflict.kind, conflict.file, conflict.object) == ("missing", "input-1", "_1")
    assert (conflict.name, conflict.value, conflict.found) == ("Line.r", "2.5", "1.5")
    assert line.r == 1.5
    done = ds.apply(second, on_conflict="ignore")
    assert line.r == 3.5 and len(done.conflicts) == 1
    ds.undo()

    with pytest.raises(cimhare.ReadError, match="no file is named"):
        ds.apply(first, to="other.xml")
    other = difference("d3", "unknown", "", r_of_1("9"))
    with pytest.raises(cimhare.ReadError, match="which no file has"):
        ds.apply(other)
    with pytest.raises(ValueError):
        ds.apply(first, on_conflict="maybe")
    with pytest.raises(cimhare.ReadError, match="not a difference"):
        ds.apply(B)
    ds.add(first, to=["input-1"], message="Added")
    assert line.r == 2.5 and ds.history(cp)[-1].message == "Added"

    # differences take numbers too, so the next file has a name of its own
    named = cimhare.read(first, A, profiles=profiles)
    named.add(B)
    assert [i.name for i in named.instances] == ["input-2", "input-3"]

    # a load and a difference in one call are two events
    listened = cimhare.read(A, profiles=profiles)
    heard.clear()
    with listened.subscribe(heard.append):
        listened.add(B, first, record=True)
    assert len(heard) == 2 and len(listened.instances) == 2
    assert heard[1].touches("Line", "r") and not heard[0].touches("Line", "r")

    # with the models, in any order
    read = cimhare.read(second, first, A, B, profiles=profiles)
    assert read["_1"].r == 3.5 and len(read.instances) == 2
    with pytest.raises(cimhare.DifferenceError):
        cimhare.read(A, second, profiles=profiles)
    read = cimhare.read(A, second, profiles=profiles, on_conflict="ignore")
    assert read["_1"].r == 3.5
    assert [w.kind for w in read.warnings][-1] == "DifferenceConflict"


def test_write_differences(profiles, tmp_path):
    ds, old = cimhare.read(A, profiles=profiles), cimhare.read(A, profiles=profiles)
    base = old.instances[0].header.id
    cp = ds.checkpoint()
    ds["_1"].r = 2.5
    report = ds.write_differences(tmp_path / "since", since=cp, check="off")
    (file,) = report.files
    assert file.supersedes == base and file.id == ds.instances[0].header.id != base
    again = cimhare.read(A, tmp_path / "since", profiles=profiles)
    assert again["_1"].r == 2.5 and again.instances[0].header.id == file.id

    # from another dataset: the same difference, and no other id
    (other,) = ds.write_differences(tmp_path / "base.zip", base=old, check="off").files
    assert (other.id, other.supersedes) == (file.id, base)
    old.apply(tmp_path / "base.zip")
    assert old["_1"].r == 2.5
    assert ds.write_differences(tmp_path / "none", base=old).files == []

    for wrong in ({}, {"since": cp, "base": old}):
        with pytest.raises(TypeError, match="either since or base"):
            ds.write_differences(tmp_path / "x", **wrong)
    with pytest.raises(cimhare.WriteError, match="itself"):
        ds.write_differences(tmp_path / "x", base=ds)
    with pytest.raises(ValueError, match="another dataset"):
        old.write_differences(tmp_path / "x", since=cp)
    with pytest.raises(FileExistsError):
        ds.write_differences(tmp_path / "since", since=cp, check="off")


def test_write_differences_and_listeners(profiles, tmp_path):
    ds, old = cimhare.read(A, profiles=profiles), cimhare.read(A, profiles=profiles)
    ds["_1"].r = 2.5
    heard = []

    def follow(changes):
        heard.append(changes)
        old["_1"].r = 2.5  # the base can be changed: nothing holds it any more

    with ds.subscribe(follow):
        ds.write_differences(tmp_path / "out", base=old, check="off")
    assert len(heard) == 1 and old["_1"].r == 2.5


def test_instances_by_profile(ds: cimhare.Dataset) -> None:
    keyword = ds.instances[0].profiles[0].keyword
    assert keyword is not None
    have = [i for i in ds.instances if any(p.keyword == keyword for p in i.profiles)]
    assert ds.instances_of(keyword) == have
    uri = ds.instances[0].profiles[0].uris[0]
    assert ds.instances_of(uri) == have
    if len(have) == 1:
        assert ds.instance(keyword) == have[0]
    first = ds.new_file(keyword, name="more-1.xml")
    second = ds.new_file(keyword, name="more-2.xml")
    assert ds.instances_of(keyword) == [*have, first, second]
    with pytest.raises(ValueError, match="more-1.xml, more-2.xml"):
        ds.instance(keyword)
    with pytest.raises(KeyError, match="has no 'nope'|has no \"nope\""):
        ds.instance("nope")
    empty = next(p.keyword for p in ds.profiles.profiles if p.keyword and not ds.instances_of(p.keyword))
    with pytest.raises(KeyError, match="no file has the profile"):
        ds.instance(empty)


def test_query(ds: cimhare.Dataset) -> None:
    found = ds.query("SELECT ?l ?r ?c ?n { ?l a ex:Line ; ex:Line.r ?r OPTIONAL { ?l ext:Thing.color ?c } } ORDER BY ?l")
    assert (len(found), found.names, found.warnings, found.answer) == (2, ["l", "r", "c", "n"], [], None)
    line, r, color, nothing = found[0]
    assert line == ds["_1"] and (r, color, nothing) == (1.5, "Color.red", None)
    row = found[-1]
    assert row["l"] == row["?l"] == row[0] == ds["_2"] and row["r"] == row[-3] == "abc"
    assert dict(found[0]) == {"l": ds["_1"], "r": 1.5, "c": "Color.red", "n": None}
    assert len(row) == 4 and [r["l"].iri for r in found] == ["_1", "_2"] == [r[0].iri for r in found[:5]]
    assert "r=1.5" in repr(found[0]) and "2 rows" in repr(found)
    with pytest.raises(KeyError, match="only l, r, c, n"):
        row["x"]
    for wrong in (4, -5):
        with pytest.raises(IndexError):
            row[wrong]
    with pytest.raises(IndexError):
        found[2]
    with pytest.raises(TypeError):
        row[1.5]  # type: ignore[index]

    # rows are equal by their names and values
    first, last = found
    again = ds.query("SELECT ?l ?r ?c ?n { ?l a ex:Line ; ex:Line.r ?r OPTIONAL { ?l ext:Thing.color ?c } }")
    assert first == found[0] and first != last and set(again) == {first, last} and first != tuple(first)
    assert last in found and found.index(last) == 1 and found.count(last) == 1 and "x" not in found
    with pytest.raises(ValueError):
        found.index(last, 0, 1)
    numbers = "SELECT (0e0/0 AS ?nan) ('a'@en-GB AS ?t) (COUNT(*) AS ?n) {}"
    assert ds.query(numbers)[0] in ds.query(numbers)
    assert ds.query("SELECT ?l { ?l a ex:Line }")[0] not in ds.query("SELECT (?x AS ?m) { ?x a ex:Line }")

    ask = ds.query("ASK { ?l ex:Line.r ?r FILTER(?r > 1) }")
    assert ask and ask.answer is True and len(ask) == 0
    assert not ds.query("ASK { ?l ex:Line.r ?r FILTER(?r > 2) }")
    assert not ds.query("SELECT ?l { ?l ex:Line.r ?r FILTER(?r > 2) }")

    # text, values of enumerations and IRIs are different
    kinds = ds.query("SELECT ?c (STR(?c) AS ?t) ?class { ?l ext:Thing.color ?c ; a ?class }")[0]
    assert type(kinds["c"]) is cimhare.EnumValue and type(kinds["t"]) is str
    assert kinds["c"].iri == kinds["t"] and kinds["c"].iri.endswith("Color.red")
    assert type(kinds["class"]) is cimhare.Iri and kinds["class"] == NS + "Line"
    color = ds["_1"].color
    assert color == "Color.red" and color.iri == kinds["c"].iri
    for same in (pickle.loads(pickle.dumps(color)), copy.deepcopy(color)):
        assert same == color and same.iri == color.iri

    # graphs
    graph = "SELECT DISTINCT ?g { GRAPH ?g { ?l ex:Line.r ?r } }"
    file = ds.instances[0]
    assert file.graph_name("files") == "file:input-1"
    assert file.graph_name("files") in [row["g"] for row in ds.query(graph, graphs="files")]
    assert file.graph_name() in [row["g"] for row in ds.query(graph)]

    # one file, text, a limit, warnings
    pins = "SELECT ?p { ?p a ex:Pin }"
    assert len(ds.query(pins)) == 4 and len(ds.query(pins, instances=[ds.instances[0]], timeout=60)) == 1
    assert not ds.query(pins, instances=[])
    text = "SELECT ?l { ?l ex:Line.r '1.5' }"
    assert not ds.query(text) and "FILTER" in ds.query(text).warnings[0]
    assert ds.query(text, values="text")[0]["l"] == ds["_1"]
    slow = "SELECT (COUNT(*) AS ?n) { ?a ?b ?c . ?d ?e ?f . ?g ?h ?i . ?j ?k ?l . ?m ?n1 ?o FILTER(?a != ?d) }"
    with pytest.raises(cimhare.QueryTimeout, match="0.05 s") as e:
        ds.query(slow, timeout=0.05)
    assert isinstance(e.value, TimeoutError)
    for bad in ("SELECT", "DESCRIBE <#_1>", "SELECT * { SERVICE <http://x> { ?s ?p ?o } }"):
        with pytest.raises(cimhare.QueryError):
            ds.query(bad)
    with pytest.raises(ValueError):
        ds.query(pins, graphs="other")  # type: ignore[arg-type]
    with pytest.raises(ValueError):
        ds.query(pins, values="other")  # type: ignore[arg-type]
    with pytest.raises(ValueError):
        ds.query(pins, timeout=-1)

    # complete: later changes do not matter
    found = ds.query("SELECT ?l ?r { ?l ex:Line.r ?r } ORDER BY ?l")
    ds["_1"].r = 7
    assert found[0]["r"] == 1.5 and ds.query("ASK { <#_1> ex:Line.r ?r FILTER(?r = 7) }")


@pytest.mark.skipif(not hasattr(os, "fork"), reason="there is no fork")
@pytest.mark.filterwarnings("ignore::DeprecationWarning")
def test_query_after_fork(ds: cimhare.Dataset) -> None:
    q = "SELECT ?l { ?l a ex:Line }"
    assert len(ds.query(q)) == 2
    # the threads of the first query are not in the new process
    child = os.fork()
    if child == 0:
        os._exit(0 if len(ds.query(q)) == 2 else 1)
    # only so that a child that never ends does not block the tests
    end = time.monotonic() + 300
    while (done := os.waitpid(child, os.WNOHANG)) == (0, 0) and time.monotonic() < end:
        time.sleep(0.01)
    if done == (0, 0):
        os.kill(child, 9)
        os.waitpid(child, 0)
    assert done == (child, 0)


def test_query_arrow(ds: cimhare.Dataset) -> None:
    pa = pytest.importorskip("pyarrow")
    q = """SELECT ?l ?r ?c (STRLEN(STR(?l)) AS ?n) (?n / 4 AS ?q) (isIRI(?l) AS ?b) ?m ?z
        { ?l a ex:Line ; ex:Line.r ?m OPTIONAL { ?l ext:Thing.color ?c ; ex:Line.r ?r } } ORDER BY ?l"""
    t = ds.query(q).to_arrow()
    words, text = pa.dictionary(pa.int32(), pa.string()), pa.large_string()
    assert t.schema.types == [words, pa.float64(), words, pa.int64(), pa.float64(), pa.bool_(), text, text]
    assert t.column("l").to_pylist() == ["_1", "_2"] and t.column("r").to_pylist() == [1.5, None]
    assert t.column("m").to_pylist() == ["1.5", "abc"] and t.column("z").null_count == 2
    with pytest.raises(ValueError):
        ds.query("ASK {}").to_arrow()


SHAPES = b"""@prefix sh: <http://www.w3.org/ns/shacl#> . @prefix c: <http://example.org/cim#> . @prefix s: <http://s#> .
s:R a sh:PropertyShape ; sh:targetClass c:Line ; sh:path c:Line.r ; sh:maxInclusive 1.0 ; sh:message "too much" ;
  sh:name "R" ; sh:severity sh:Warning ."""


def test_validate(ds: cimhare.Dataset, tmp_path: Path) -> None:
    shapes = cimhare.load_shapes(SHAPES)
    assert [(f.name, f.iri, f.profile) for f in shapes.files] == [("input-1", None, None)] and shapes.problems == []
    report = ds.validate(shapes, scope="together")
    assert not report.conforms and report.not_run == [] and "2 results" in repr(report)
    assert report.results is report.results and len(report.results) == 2
    r = {r.iri: r for r in report.results}["_1"]
    assert (r.object, r.class_name, r.property, r.property_iri) == (ds["_1"], "Line", "Line.r", NS + "Line.r")
    assert (r.value, r.severity, r.message, r.expected) == (1.5, "Warning", "too much", "must be at most 1.0")
    assert (r.constraint, r.shape, r.shape_name, r.shape_file) == ("MaxInclusive", "http://s#R", "R", "input-1")
    assert r.instance in ds.instances and "too much" in repr(r)
    [run] = report.runs
    assert (run.shape_file, run.scope, run.instances, run.result_count) == ("input-1", "together", ds.instances, 2)

    # less serious ones left out, and only the first results
    assert ds.validate(shapes, scope="together", severity="Violation").conforms
    assert len(ds.validate(shapes, scope="together", severity="Warning").results) == 2
    first = ds.validate(shapes, scope="together", limit=1)
    assert [r.iri for r in first.results] == [report.results[0].iri] and [n.shape for n in first.not_run] == ["http://s#R"]
    assert ds.validate(shapes, scope="together", limit=2).not_run == []
    assert len(ds.validate(shapes, scope="together", timeout=60).results) == 2
    with pytest.raises(ValueError, match="limit"):
        ds.validate(shapes, limit=0)
    with pytest.raises(ValueError, match="severity"):
        ds.validate(shapes, severity="warning")  # type: ignore[arg-type]

    target = tmp_path / "report.ttl"
    report.write_turtle(target)
    text = target.read_text()
    assert text.count("sh:ValidationResult") == 2 and "sh:conforms false" in text and "<#_1>" in text
    with pytest.raises(FileExistsError):
        report.write_turtle(target)
    with pytest.raises(FileNotFoundError):
        report.write_turtle(tmp_path / "no" / "such.ttl")

    # complete: a later edit does not change it
    ds["_1"].r = 0.5
    ds["_2"].r = 0.5
    assert r.value == 1.5 and r.iri == "_1"
    good = ds.validate(shapes, scope="instance", threads=1)
    with pytest.raises(ValueError, match="timeout"):
        ds.validate(shapes, timeout=-1)
    assert good.conforms and good.results == () and len(good.runs) == len(ds.instances)
    assert ds.validate(shapes, instances=[]).runs == []

    more = cimhare.load_shapes(SHAPES + b" s:P a sh:PropertyShape ; sh:targetClass c:Line ; sh:path c:Line.r ; sh:js 'x' .")
    [problem] = more.problems
    assert (problem.file, problem.shape) == ("input-1", "http://s#P") and "sh:js" in problem.reason
    [left_out] = ds.validate(more, scope="together").not_run
    assert (left_out.shape_file, left_out.shape, left_out.instance) == ("input-1", "http://s#P", None)
    assert left_out.reason == problem.reason and not ds.validate(more, scope="together").conforms

    with pytest.raises(ValueError, match="scope"):
        ds.validate(shapes, scope="merged")  # type: ignore[arg-type]
    with pytest.raises(FileNotFoundError):
        cimhare.load_shapes("no/such.ttl")
    with pytest.raises(cimhare.ReadError):
        cimhare.load_shapes(RDFS)
    with pytest.raises(ValueError):
        cimhare.load_shapes()


def test_validate_arrow(ds: cimhare.Dataset) -> None:
    pa = pytest.importorskip("pyarrow")
    t = ds.validate(cimhare.load_shapes(SHAPES), scope="together").to_arrow()
    assert sorted(t.column("object").to_pylist()) == ["_1", "_2"] and t.column("value").type == pa.large_string()
    assert t.column("severity").to_pylist() == ["Warning"] * 2 and t.column("property").type.value_type == pa.string()
