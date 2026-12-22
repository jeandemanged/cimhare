# SPDX-FileCopyrightText: 2026 Damien Jeandemange <damien.jeandemange@gmail.com>
# SPDX-License-Identifier: Apache-2.0

"""Typed and dynamic access give the same results on MicroGrid BE. Run with the package dir on sys.path."""
import sys
import pathlib

import cimhare
import cgmes3

be = pathlib.Path(sys.argv[1])
typed = cgmes3.read(be)
dynamic = cimhare.read(be, profiles=cgmes3.profile_set())
assert type(dynamic[typed.ac_line_segments()[0].iri]).__name__ == "Object"  # its own dataset: not typed

# reading
for line, other in zip(typed.ac_line_segments(), dynamic.objects("ACLineSegment"), strict=True):
    assert isinstance(line, cgmes3.ACLineSegment) and line.iri == other.iri
    assert (line.r, line.x, line.name) == (other.r, other.x, other.name)
    assert line.has_r() == (other.r is not None)
    assert [t.iri for t in line.terminals] == [t.iri for t in other.Terminals]
    assert all(isinstance(t, cgmes3.Terminal) for t in line.terminals)
    bv = line.base_voltage
    assert (bv.iri if bv else None) == (other.BaseVoltage.iri if other.BaseVoltage else None)
machines = typed.synchronous_machines()
assert len(machines) == len(dynamic.objects("SynchronousMachine")) > 0
m = machines[0]
assert m.operating_mode.cim_name() == dynamic[m.iri].operatingMode.rsplit(".", 1)[-1]
assert typed.ac_line_segment(m.iri) is None and typed.synchronous_machine(m.iri) == m
assert len(typed.conducting_equipments()) == len(dynamic.objects("ConductingEquipment"))
info = cgmes3.ACLineSegment.info()
assert info == typed.profiles.class_info("ACLineSegment") == cgmes3.ACLineSegment.info(typed.profiles)
assert info.documentation and info.property("r").documentation and info.property("r").unit == "ohm"
assert [c.name for c in info.superclasses] == [
    "Conductor", "ConductingEquipment", "Equipment", "PowerSystemResource", "IdentifiedObject"
]
assert info.direct_superclasses == [cgmes3.Conductor.info()]
top = cgmes3.IdentifiedObject.info()
assert info in top.subclasses and info not in top.direct_subclasses
assert info.is_a(cgmes3.ConductingEquipment.info())
symbols = [l.name for l in typed.profiles.enumeration("UnitSymbol").literals]
assert "s" in symbols and "S" in symbols

# changing, the same way in both
line = typed.ac_line_segments()[0]
other = dynamic[line.iri]
with typed.edit("typed"):
    line.set_r(2.5)
    m.set_operating_mode(cgmes3.SynchronousMachineOperatingMode.condenser)
with dynamic.edit("dynamic"):
    other.r = 2.5
    dynamic[m.iri].operatingMode = "SynchronousMachineOperatingMode.condenser"
assert line.r == other.r == 2.5
assert dynamic[m.iri].operatingMode == typed.synchronous_machine(m.iri).operating_mode.value
line.unset_r()
del other.r
assert line.r is None and other.r is None and not line.has_r()
table = typed.ac_line_segments().columns(cgmes3.ACLineSegment.R, cgmes3.ACLineSegment.X)
assert table is not None

# the same output when written
out = pathlib.Path(sys.argv[2])
typed.write(out / "typed", profiles=["EQ", "SSH"], headers="keep", check="off")
dynamic.write(out / "dynamic", profiles=["EQ", "SSH"], headers="keep", check="off")
for f in sorted((out / "typed").iterdir()):
    assert f.read_bytes() == (out / "dynamic" / f.name).read_bytes(), f.name
print("ok")
