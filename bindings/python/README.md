<p align="center"><img src="https://raw.githubusercontent.com/jeandemanged/cimhare/main/assets/brand/logo/cimhare-logo.png" alt="cimhare" width="240"></p>

# cimhare for Python

Read, edit and write IEC CIM models: CGMES, NC and any other profile with RDFS files.

```python
import cimhare

cgmes = cimhare.load_profiles("CGMES/RDFS")
ds = cimhare.read("grid.zip", "boundary/", profiles=cgmes)

for region in ds.objects("GeographicalRegion"):
    for sub in region.Regions:
        print(region.name, sub.name, len(sub.Substations))

lines = ds.objects("ACLineSegment")
t = lines.columns("name", "r", "x")     # NumPy arrays
lines.set("r", t["r"] * 1.1)
ds.write("out/")
```

The profiles (RDFS files) are not part of this package; ENTSO-E publishes them. The packages
`cimhare-cgmes24`, `cimhare-cgmes3` and `cimhare-nc25` carry the CGMES 2.4.15, CGMES 3.0 and NC 2.5 profiles,
with typed classes:

```python
import cimhare_cgmes3 as cgmes3

ds = cgmes3.read("MicroGrid.zip")
for line in ds.ac_line_segments():
    print(line.name, line.r)
```

The [user guide](https://github.com/jeandemanged/cimhare/blob/main/docs/user-guide.md) covers everything:
profiles, reading, columns and Arrow, editing, journal, writing, formats and typed classes. The type stubs
document the whole API, and [`examples/tour.py`](examples/tour.py) shows most of it.

Copyright 2026 Damien Jeandemange. Apache License 2.0.
