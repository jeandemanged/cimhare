---
title: cimhare
---

![cimhare](assets/logo.svg#only-light){ width="280" }
![cimhare](assets/logo-white.svg#only-dark){ width="280" }

# Read, query, validate, edit and write IEC CIM models

cimhare works with CGMES 2.4.15 and 3.0, the ENTSO-E Network Codes profiles (NC), and any other profile
published as RDFS. One engine written in Rust, with the same API in Python and Java.

- **Any profile.** cimhare reads the profiles themselves, so CGMES, NC and your own extensions work the same
  way, and every value and link is checked against them.
- **Grid-size models.** Data is stored by column: whole models load in parallel, and columns go to NumPy or
  Arrow without walking objects.
- **Faithful.** What cimhare does not know is kept, and a file read and written again has the same content.
- **Safe editing.** Changes are transactions with undo, redo and a history.
- **Difference models.** Read, apply and write them, from your edits or from two versions of a model.
- **SPARQL queries.** Ask for patterns across the model, and get objects and numbers back.
- **Validation.** The SHACL rules of ENTSO-E come with the packages, and you can add your own.

## Where to go

- [Install](install.md): the packages for CGMES 2.4.15, CGMES 3.0, the Network Codes and other profiles.
- [Tutorial](tutorial/index.md): cimhare step by step, on a small public model.
- How to [split a model by country](howto/split.md), [compare two versions](howto/compare.md) or
  [check a model](howto/check.md).
- Reference: the [Python API](reference/python.md) and the [Java API](reference/java.md).

!!! note "Beta"

    The API can still change between 0.x versions, so read the pages of the version that you use:
    [stable](https://cimhare.readthedocs.io/en/stable/) is the last release, and
    [latest](https://cimhare.readthedocs.io/en/latest/) is the development version.

Every Python and Java example on this site is part of a test that runs on Linux, Windows and macOS before each change is
accepted.
