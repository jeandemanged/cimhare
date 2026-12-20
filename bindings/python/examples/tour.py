# SPDX-FileCopyrightText: 2026 Damien Jeandemange <damien.jeandemange@gmail.com>
# SPDX-License-Identifier: Apache-2.0

"""A tour of the API: python tour.py RDFS_FOLDER MODEL...  Writes out.zip."""

import sys

import cimhare


def main(rdfs: str, *models: str) -> None:
    cgmes = cimhare.load_profiles(rdfs)
    C = cgmes.classes
    ds = cimhare.read(*models, profiles=cgmes)
    for w in ds.warnings:
        print(f"{w.file}:{w.line}: {w.message}")

    # walk down
    for region in ds.objects(C.GeographicalRegion):
        for sub in region.Regions:
            for station in sub.Substations:
                print(region.name, sub.name, station.name, len(station.VoltageLevels))

    # the same for all at once
    t = ds.objects("Substation").columns("name", "Region/name", "Region/Region/name")
    for name, region_name in zip(t["name"], t["Region/Region/name"]):
        print(region_name, name)

    # calculate and edit
    lines = ds.objects(C.ACLineSegment)
    r = C.ACLineSegment.r
    lines.set(r, lines.columns(r)[r] * 1.1)
    with ds.edit():
        for line in lines[:10]:
            line.r, line.x = 0.1, 0.2

    # nodes of a line
    ends = lines[0].Terminals
    print([end.TopologicalNode.name for end in ends if end.TopologicalNode])
    print(lines[0].to_dict())

    ds.write("out.zip")


if __name__ == "__main__":
    main(*sys.argv[1:])
