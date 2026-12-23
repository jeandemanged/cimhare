# Install

The package `cimhare-entsoe` has typed classes for the ENTSO-E profiles, with the profiles themselves, and brings the
core with it:

| Data | Python 3.11+ | Java 25+ |
| --- | --- | --- |
| CGMES 2.4.15 | `cimhare_entsoe.cgmes24` | `io.github.jeandemanged.cimhare.cgmes24` |
| CGMES 3.0 | `cimhare_entsoe.cgmes3` | `io.github.jeandemanged.cimhare.cgmes3` |
| Network Codes 2.5 | `cimhare_entsoe.nc25` | `io.github.jeandemanged.cimhare.nc25` |

=== "Python"

    ```sh
    pip install cimhare-entsoe
    ```

    Add `"cimhare[arrow]"` to keep Arrow tables in memory, which needs pyarrow.

=== "Java"

    ```xml
    <dependency>
      <groupId>io.github.jeandemanged</groupId>
      <artifactId>cimhare-entsoe</artifactId>
      <version>X.Y.Z</version> <!-- the last release -->
    </dependency>
    ```

    Run with `--enable-native-access=ALL-UNNAMED`, as cimhare calls its compiled library. In a modular application,
    name the module `io.github.jeandemanged.cimhare` instead of `ALL-UNNAMED`.

For other profiles only, install the core alone: `cimhare` instead of `cimhare-entsoe`.

The compiled library comes with the packages, for Linux (x86_64, aarch64), Windows (x86_64) and macOS (Apple
silicon).

The last releases are on [PyPI](https://pypi.org/project/cimhare-entsoe/) and
[Maven Central](https://central.sonatype.com/artifact/io.github.jeandemanged/cimhare-entsoe). The
[README](https://github.com/jeandemanged/cimhare#development-builds) tells how to get development builds.

!!! note "From version 0.1.0"

    `cimhare-entsoe` replaces the packages `cimhare-cgmes24`, `cimhare-cgmes3` and `cimhare-nc25`. Remove them, and in
    Python write `from cimhare_entsoe import cgmes3` instead of `import cimhare_cgmes3`. Java imports stay the same.
