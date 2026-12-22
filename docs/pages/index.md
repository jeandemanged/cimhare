---
title: cimhare
---

![cimhare](assets/logo.svg#only-light){ width="280" }
![cimhare](assets/logo-white.svg#only-dark){ width="280" }

# Read, edit and write IEC CIM models

cimhare works with CGMES 2.4.15 and 3.0, the ENTSO-E Network Codes profiles (NC), and any other profile
published as RDFS. One engine written in Rust, with the same API in Python and Java.

- **Any profile.** cimhare reads the profiles themselves, so CGMES, NC and your own extensions work the same
  way, and every value and link is checked against them.
- **Grid-size models.** Data is stored by column: whole models load in parallel, and columns go to NumPy or
  Arrow without walking objects.
- **Faithful.** What cimhare does not know is kept, and an unchanged file is written back byte for byte.
- **Safe editing.** Changes are transactions with undo, redo and a history.

## Install

--8<-- "install.md:command"

[Install](install.md) has the packages for CGMES 2.4.15, the Network Codes and other profiles.

## Read a model

=== "Python"

    ```python
    --8<-- "test_read.py:imports"

    --8<-- "test_read.py:read"
    ```

=== "Java"

    ```java
    --8<-- "ReadTest.java:imports"

    --8<-- "ReadTest.java:read"
    ```

The [tutorial](tutorial/index.md) starts from here.

!!! note "Beta"

    The API can still change between 0.x versions. These pages describe the development version, which can be
    ahead of the last release.

Every Python and Java example on this site is part of a test that runs on Linux, Windows and macOS before each change is
accepted.
