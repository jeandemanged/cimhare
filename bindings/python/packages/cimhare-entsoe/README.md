<p align="center"><img src="https://raw.githubusercontent.com/jeandemanged/cimhare/main/assets/brand/logo/cimhare-logo.png" alt="cimhare" width="240"></p>

# cimhare-entsoe

Typed classes of [cimhare](https://github.com/jeandemanged/cimhare) for the ENTSO-E profiles, which come with the
package, so reading needs nothing else:

```python
from cimhare_entsoe import cgmes3

ds = cgmes3.read("model.zip")
for line in ds.ac_line_segments():
    print(line.name, line.r)
```

| Data | Module |
| --- | --- |
| CGMES 2.4.15 | `cimhare_entsoe.cgmes24` |
| CGMES 3.0 | `cimhare_entsoe.cgmes3` |
| Network Codes 2.5 | `cimhare_entsoe.nc25` |

The [documentation](https://cimhare.readthedocs.io) has a tutorial. The profiles are © ENTSO-E, under the Apache
License 2.0 (see NOTICE-ENTSOE).
