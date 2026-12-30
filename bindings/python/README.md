<p align="center"><img src="https://raw.githubusercontent.com/jeandemanged/cimhare/main/assets/brand/logo/cimhare-logo.png" alt="cimhare" width="240"></p>

# cimhare for Python

Read, query, validate, edit and write IEC CIM power grid models: CGMES, the ENTSO-E Network Codes (NC), and any
other profile published as RDFS. The engine is written in Rust.

**For ENTSO-E data, install [cimhare-entsoe](https://pypi.org/project/cimhare-entsoe/)**, which adds typed classes for
CGMES 2.4.15, CGMES 3.0 and NC 2.5, with their profiles:

```sh
pip install cimhare-entsoe
```

This package, `cimhare`, is the core that it uses. Install it alone to work with other profiles:

```sh
pip install cimhare
pip install "cimhare[arrow]"    # to keep Arrow tables in memory, with pyarrow
```

The [tutorial](https://cimhare.readthedocs.io/en/stable/tutorial/) shows how to use both, with
[other profiles](https://cimhare.readthedocs.io/en/stable/tutorial/read/#read-with-other-profiles) too.

## What it does

- **Any profile:** classes and properties come from the profiles, and every value and link is checked against them.
- **Large models:** files load in parallel, and columns go to NumPy, pandas or Arrow without a loop in Python.
- **SPARQL queries** on the model itself, which give objects and numbers back, not text.
- **Validation with SHACL,** also with rules written in SPARQL. The rules of ENTSO-E come with `cimhare-entsoe`.
- **Links in both directions,** although files write only one of them.
- **Safe editing:** changes are transactions, with undo, redo, a history and listeners.
- **Formats:** CIM/XML and its difference models, Turtle, TriG, and a fast binary format for caching.
- **Typed:** with type hints and docstrings for your editor.

Wheels are available for Linux (x86_64, aarch64), Windows (x86_64) and macOS (Apple silicon), for Python 3.11 and later.

This is a beta: the API can still change between 0.x versions.

## Links

- [Documentation](https://cimhare.readthedocs.io), with a tutorial and the API
- [Source code](https://github.com/jeandemanged/cimhare) and [issues](https://github.com/jeandemanged/cimhare/issues)
- [Changelog](https://github.com/jeandemanged/cimhare/blob/main/CHANGELOG.md)

Copyright 2026 Damien Jeandemange. Apache License 2.0.

cimhare is not made or endorsed by ENTSO-E.
