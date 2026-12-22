# Install

A typed package brings classes for one set of profiles, with the profiles themselves, and the core with it.
Take the one for your data:

| Data | Python 3.11+ | Java 25+ |
| --- | --- | --- |
| CGMES 2.4.15 | `cimhare-cgmes24` | `io.github.jeandemanged:cimhare-cgmes24` |
| CGMES 3.0 | `cimhare-cgmes3` | `io.github.jeandemanged:cimhare-cgmes3` |
| Network Codes 2.5 | `cimhare-nc25` | `io.github.jeandemanged:cimhare-nc25` |
| Other profiles | `cimhare`, the core | `io.github.jeandemanged:cimhare` |

For example, for CGMES 3.0:

=== "Python"

    ```sh
    pip install cimhare-cgmes3
    ```

=== "Java"

    ```xml
    <dependency>
      <groupId>io.github.jeandemanged</groupId>
      <artifactId>cimhare-cgmes3</artifactId>
      <version>X.Y.Z</version> <!-- the last release -->
    </dependency>
    ```

- **Python:** add `"cimhare[arrow]"` for the export to Arrow tables, which needs pyarrow.
- **Java:** run with `--enable-native-access=ALL-UNNAMED`, as cimhare calls its compiled library. In
  a modular application, name the module `io.github.jeandemanged.cimhare` instead of `ALL-UNNAMED`.

The compiled library comes with the packages, for Linux (x86_64, aarch64), Windows (x86_64) and macOS (Apple
silicon).

The last releases are on [PyPI](https://pypi.org/project/cimhare/) and
[Maven Central](https://central.sonatype.com/artifact/io.github.jeandemanged/cimhare). The
[README](https://github.com/jeandemanged/cimhare#development-builds) tells how to get development builds.
