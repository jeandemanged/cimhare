# SPDX-FileCopyrightText: 2026 Damien Jeandemange <damien.jeandemange@gmail.com>
# SPDX-License-Identifier: Apache-2.0
"""Tutorial, chapter 7: docs/pages/tutorial/files.md."""

from pathlib import Path

from cimhare_entsoe import cgmes3


def test_headers(ds: cgmes3.Dataset) -> None:
    # --8<-- [start:header]
    eq = ds.instance(cgmes3.Profiles.EQ)
    header = eq.header

    assert header.id == "urn:uuid:095c6b30-255d-40d5-85fe-2c9fe6c9846d"
    assert header.version == "001"
    assert header.modeling_authority_set == "http://elia.be/CGMES"

    header.description = "Study of line 1"  # an edit, like any other
    # --8<-- [end:header]
    assert header.description == "Study of line 1"


def test_new_file(folder: Path) -> None:
    # --8<-- [start:new]
    belgium = folder / "MicroGrid-BE-MAS/20210325T1530Z_1D_BE_EQ_001.xml"
    ds = cgmes3.read(belgium, folder / "MicroGrid-BD-MAS")
    eq = ds.instance(cgmes3.Profiles.EQ)

    ssh = ds.new_file(
        cgmes3.Profiles.SSH,
        name="BE_SSH.xml",
        depends_on=[eq.header.id],  # the models that this one needs
        scenario_time="2021-03-26T15:30:00Z",
    )
    with ds.edit("Loads of the next day"):
        for load in ds.conform_loads():
            load.set_p(100)
            load.set_q(20)

    assert ds.conform_loads()[0].instances == [eq, ssh]
    # --8<-- [end:new]


def test_alone(folder: Path) -> None:
    # --8<-- [start:describe]
    ds = cgmes3.read(folder / "MicroGrid-BD-MAS")  # without Belgium

    ssh = ds.new_file(
        cgmes3.Profiles.SSH, depends_on=["urn:uuid:095c6b30-255d-40d5-85fe-2c9fe6c9846d"]
    )
    load = ssh.describe("cb459405-cc14-4215-a45c-416789205904", "ConformLoad")
    load["p"] = 100

    assert len(ds.undefined) == 1  # its EQ file is not loaded
    # --8<-- [end:describe]


def test_several_files(ds: cgmes3.Dataset) -> None:
    # --8<-- [start:set-in]
    load = ds.conform_loads()[0]
    today = ds.instance(cgmes3.Profiles.SSH)
    tomorrow = ds.new_file(cgmes3.Profiles.SSH, name="tomorrow.xml")

    load.set_in(tomorrow, "p", 99)

    assert load.get_all("p") == [(today, 1), (tomorrow, 99)]
    assert load.p == 1  # the first file counts
    assert len(ds.conflicts()) == 1
    # --8<-- [end:set-in]


def test_remove(folder: Path) -> None:
    # --8<-- [start:remove]
    day = folder.parent / "MicroGrid-Type3/IGMs"
    ds = cgmes3.read(
        day / "20171002T0930Z_ENTSO-E_EQ_BD_2.xml",
        day / "20210422T2230Z_1D_BE_EQ_001.xml",
        day / "20210423T0830Z_1D_BE_SSH_001.xml",  # 8:30
    )
    load = ds.conform_load("cb459405-cc14-4215-a45c-416789205904")
    assert load.p == 200

    ds.remove(ds.instance(cgmes3.Profiles.SSH))
    assert load.p is None

    ds.add(day / "20210423T0930Z_1D_BE_SSH_001.xml")  # 9:30
    assert load.p == 195
    # --8<-- [end:remove]
