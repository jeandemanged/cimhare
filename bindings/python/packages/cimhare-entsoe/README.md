<p align="center"><img src="https://raw.githubusercontent.com/jeandemanged/cimhare/main/assets/brand/logo/cimhare-logo.png" alt="cimhare" width="240"></p>

# cimhare-entsoe

Read, query, validate, edit and write ENTSO-E grid models in Python, with a typed class for each CIM class. The
profiles come with the package:

| Data | Module |
| --- | --- |
| CGMES 2.4.15 | `cimhare_entsoe.cgmes24` |
| CGMES 3.0 | `cimhare_entsoe.cgmes3` |
| Network Codes 2.5 (NC) | `cimhare_entsoe.nc25` |

```sh
pip install cimhare-entsoe
```

The names of classes, attributes and links are those of CIM, in Python style. Your editor completes them, and shows
their documentation from the profiles. The [tutorial](https://cimhare.readthedocs.io/en/stable/tutorial/) shows them step
by step.

## What it does

- **Validation:** check a model with the SHACL rules that ENTSO-E publishes. They come with the package.
- **SPARQL queries,** which give typed objects and numbers back.
- **Columns** of a whole class as NumPy arrays, and tables for Arrow and pandas.
- **Safe editing:** values and links are checked against the profiles, with undo, redo and a history.
- **Files:** CIM/XML and its difference models, Turtle, TriG, and a fast binary format. Headers are kept up to date.

The engine is [cimhare](https://pypi.org/project/cimhare/), which is installed with this package.

This is a beta: the API can still change between 0.x versions.

## Versions

| Module | Profiles | SHACL shapes |
| --- | --- | --- |
| `cgmes24` | CGMES 2.4.15, ENTSO-E release `cgmes2.4` | the same release |
| `cgmes3` | CGMES 3.0, ENTSO-E release `cgmes3.0` | ENTSO-E repository `CGMES-AP`, 15 October 2026 |
| `nc25` | Network Codes 2.5, ENTSO-E release `ncp-2.5.0` | the same release |

## Links

- [Documentation](https://cimhare.readthedocs.io), with a tutorial and the API
- [Source code](https://github.com/jeandemanged/cimhare) and [issues](https://github.com/jeandemanged/cimhare/issues)
- [Changelog](https://github.com/jeandemanged/cimhare/blob/main/CHANGELOG.md)

Copyright 2026 Damien Jeandemange. Apache License 2.0. The profiles and shapes are © ENTSO-E, also under the Apache
License 2.0 (see NOTICE-ENTSOE).

cimhare is not made or endorsed by ENTSO-E.
