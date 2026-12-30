<p align="center"><img src="assets/brand/logo/cimhare-logo.svg" alt="cimhare" width="240"></p>

<p align="center">
  <a href="https://github.com/jeandemanged/cimhare/actions/workflows/ci.yml"><img src="https://github.com/jeandemanged/cimhare/actions/workflows/ci.yml/badge.svg?branch=main" alt="CI"></a>
  <a href="https://github.com/jeandemanged/cimhare/releases"><img src="https://img.shields.io/github/v/release/jeandemanged/cimhare?sort=semver&amp;color=EA6B1F" alt="Release"></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-Apache--2.0-blue" alt="Licence: Apache-2.0"></a>
</p>
<p align="center">
  <img src="https://img.shields.io/badge/Rust-1.88%2B-17364F?logo=rust" alt="Rust 1.88+">
  <img src="https://img.shields.io/badge/Python-3.11%2B-17364F?logo=python&amp;logoColor=white" alt="Python 3.11+">
  <img src="https://img.shields.io/badge/Java-25%2B-17364F?logo=openjdk&amp;logoColor=white" alt="Java 25+">
  <img src="https://img.shields.io/badge/platforms-Linux%20%7C%20Windows%20%7C%20macOS-EA6B1F" alt="Linux, Windows, macOS">
  <img src="https://img.shields.io/badge/CGMES-2.4.15%20%7C%203.0-EA6B1F" alt="CGMES 2.4.15 and 3.0">
  <img src="https://img.shields.io/badge/NC-2.5-EA6B1F" alt="NC 2.5">
</p>

<table align="center">
  <tr><th rowspan="2">Package</th><th colspan="2">Released</th><th colspan="2"><a href="#development-builds">Development</a></th></tr>
  <tr><th>Python</th><th>Java</th><th>Python</th><th>Java</th></tr>
  <tr>
    <th align="left" nowrap><code>cimhare</code></th>
    <td><a href="https://pypi.org/project/cimhare/"><img src="https://img.shields.io/pypi/v/cimhare?color=17364F&amp;label=PyPI" alt="cimhare on PyPI"></a></td>
    <td><a href="https://central.sonatype.com/artifact/io.github.jeandemanged/cimhare"><img src="https://img.shields.io/maven-central/v/io.github.jeandemanged/cimhare?color=17364F&amp;label=Maven%20Central" alt="cimhare on Maven Central"></a></td>
    <td><a href="https://test.pypi.org/project/cimhare/"><img src="https://img.shields.io/pypi/v/cimhare?pypiBaseUrl=https%3A%2F%2Ftest.pypi.org&amp;color=EA6B1F&amp;label=TestPyPI" alt="cimhare on TestPyPI"></a></td>
    <td><a href="#development-builds"><img src="https://img.shields.io/maven-metadata/v?metadataUrl=https%3A%2F%2Fcentral.sonatype.com%2Frepository%2Fmaven-snapshots%2Fio%2Fgithub%2Fjeandemanged%2Fcimhare%2Fmaven-metadata.xml&amp;color=EA6B1F&amp;label=Maven%20Central" alt="cimhare snapshot on Maven Central"></a></td>
  </tr>
  <tr>
    <th align="left" nowrap><code>cimhare-entsoe</code></th>
    <td><a href="https://pypi.org/project/cimhare-entsoe/"><img src="https://img.shields.io/pypi/v/cimhare-entsoe?color=17364F&amp;label=PyPI" alt="cimhare-entsoe on PyPI"></a></td>
    <td><a href="https://central.sonatype.com/artifact/io.github.jeandemanged/cimhare-entsoe"><img src="https://img.shields.io/maven-central/v/io.github.jeandemanged/cimhare-entsoe?color=17364F&amp;label=Maven%20Central" alt="cimhare-entsoe on Maven Central"></a></td>
    <td><a href="https://test.pypi.org/project/cimhare-entsoe/"><img src="https://img.shields.io/pypi/v/cimhare-entsoe?pypiBaseUrl=https%3A%2F%2Ftest.pypi.org&amp;color=EA6B1F&amp;label=TestPyPI" alt="cimhare-entsoe on TestPyPI"></a></td>
    <td><a href="#development-builds"><img src="https://img.shields.io/maven-metadata/v?metadataUrl=https%3A%2F%2Fcentral.sonatype.com%2Frepository%2Fmaven-snapshots%2Fio%2Fgithub%2Fjeandemanged%2Fcimhare-entsoe%2Fmaven-metadata.xml&amp;color=EA6B1F&amp;label=Maven%20Central" alt="cimhare-entsoe snapshot on Maven Central"></a></td>
  </tr>
</table>

Read, query, validate, edit and write IEC CIM models: CGMES 2.4.15 and 3.0, the ENTSO-E Network Codes
profiles (NC), and any other profile published as RDFS. One engine written in Rust, with Python, Java and C interfaces.

> **Beta.** The API, the C ABI and the binary format can still change between 0.x versions.

## Features

- **Any CIM profile.** Classes and properties come from the profile files (RDFS), not from the code. CGMES 2.4.15,
  CGMES 3.0, NC 2.5, newer versions and your own extensions all work.
- **Typed classes.** `line.r`, `ds.ac_line_segments()`, with completion and documentation in your editor. Ready-made for the
  ENTSO-E profiles; `cimhare codegen` generates them for others.
- **Performance.** The CGMES 3.0 RealGrid test model, 120 MB of CIM/XML, opens in about 0.4 s and takes under 70 MB of
  memory. The binary format opens about ten times faster.
- **Validation.** SHACL Core and rules in SPARQL. ENTSO-E's shapes come with `cimhare-entsoe`, and you can add your own.
- **SPARQL queries.** `SELECT` and `ASK`, directly on the model, without a separate RDF store.
- **Difference models.** Read, apply and write them, from your edits or from two versions of a model.
- **Editing.** Values and links are checked against the profiles. Transactions, undo and redo, history, change events, and
  a preview of what a deletion removes.
- **Links in both directions.** From a terminal to its line, and from the line to its terminals.
- **Columns and Arrow.** Attributes of a whole class as NumPy arrays or Java arrays, and export to
  [Apache Arrow](https://arrow.apache.org) for pandas, Polars, DuckDB or R.
- **Lossless.** What the profiles do not know is kept and written back. Tested on ENTSO-E's conformity models.
- **File headers.** A changed file gets a new identifier and version, with what it supersedes and depends on.
- **Canonical output.** The same content gives the same bytes, so files can be compared with `diff` or Git.

### Formats

| Format | Read | Write | Good for |
| --- | :---: | :---: | --- |
| CIM/XML | ✓ | ✓ | exchange with others |
| CIM/XML difference models | ✓ | ✓ | sending only what changed |
| TriG | ✓ | ✓ | exchange, for the Network Codes |
| Turtle | ✓ | ✓ | RDF tools |
| N-Triples | ✓ | | RDF tools |
| Binary (`.chb`) | ✓ | ✓ | a cache, to open the same data again fast |
| Apache Arrow | | ✓ | analysis |

File headers can be `md:FullModel`, as in CGMES, or DCAT, as in the Network Codes.

## Getting started

[Install](#install) `cimhare-entsoe`, then follow the [tutorial](https://cimhare.readthedocs.io/en/stable/tutorial/). It
goes step by step on a small public model, in Python and Java: read files, look at objects and links, get columns, query,
edit, validate and write. All its examples are tested.

## Install

| Language | Core | Typed classes |
| --- | --- | --- |
| Python 3.11+ | `cimhare` | `cimhare-entsoe` |
| Java 25+ | `io.github.jeandemanged:cimhare` | `io.github.jeandemanged:cimhare-entsoe` |
| C, command line | archives of the [GitHub releases](https://github.com/jeandemanged/cimhare/releases) | |

The Python wheels and the Java jar include the compiled library for Linux (x86_64, aarch64), Windows
(x86_64) and macOS (Apple silicon). `cimhare-entsoe` has the classes and profiles of CGMES 2.4.15, CGMES 3.0
and NC 2.5, and brings the core with it.

### Stable releases

Releases (`X.Y.Z`) are on PyPI and Maven Central, with nothing to configure.

```sh
pip install cimhare-entsoe            # or cimhare alone, for the core
pip install "cimhare[arrow]"          # with pyarrow, for the Arrow export
```

```xml
<dependency>
  <groupId>io.github.jeandemanged</groupId>
  <artifactId>cimhare-entsoe</artifactId>
  <version>X.Y.Z</version>
</dependency>
```

Run Java with `--enable-native-access=ALL-UNNAMED`, as cimhare calls its compiled library.

### Development builds

Development builds of the next version are published from time to time, to try changes before a release.
They can change or break at any time.

**Python**, on TestPyPI, as `X.Y.Z.devN`. The other dependencies (numpy, pyarrow) come from PyPI. The
`.dev0` in the version asks for development builds of cimhare only, so they are not taken for the
dependencies too (as `--pre` would):

```sh
pip install --index-url https://test.pypi.org/simple/ --extra-index-url https://pypi.org/simple/ "cimhare-entsoe>=0.0.0.dev0"
```

With uv:

```sh
uv pip install --index https://test.pypi.org/simple/ --index-strategy unsafe-best-match "cimhare-entsoe>=0.0.0.dev0"
```

Give a version instead to pin one build: `"cimhare-entsoe==X.Y.Z.devN"`.

**Java**, on the Maven Central snapshots, as `X.Y.Z-SNAPSHOT`. Add the repository to the project's
`pom.xml`, or to a profile of `~/.m2/settings.xml` for every project:

```xml
<repositories>
  <repository>
    <id>central-snapshots</id>
    <url>https://central.sonatype.com/repository/maven-snapshots/</url>
    <releases><enabled>false</enabled></releases>
    <snapshots><enabled>true</enabled></snapshots>
  </repository>
</repositories>

<dependency>
  <groupId>io.github.jeandemanged</groupId>
  <artifactId>cimhare-entsoe</artifactId>
  <version>X.Y.Z-SNAPSHOT</version>
</dependency>
```

Gradle: `maven { url = uri("https://central.sonatype.com/repository/maven-snapshots/") }` in `repositories`.
Snapshots are kept about 90 days.

## Documentation

- **[cimhare.readthedocs.io](https://cimhare.readthedocs.io):** a tutorial in Python and Java, how-to pages, and the
  reference of both APIs.
- [C API](docs/c.md) and [command line](docs/cli.md)
- [Development guide](docs/development.md): building, testing, test data, releasing.
- [Changelog](CHANGELOG.md)

## Future plans

In rough order; nothing here is promised for a date.

- **Complete sets of files:** say which files a model still needs, such as the boundary, and which ones another file
  supersedes.
- **`cimhare diff`** on the command line, for the difference models that the library already writes.
- **More languages:** a Julia binding, and typed classes for Julia, C++ and Rust.
- **Conversion between profile versions:** compare profile sets, a mapping format and engine, and a curated
  CGMES 2.4.15 to 3.0 conversion; `cimhare convert`.
- **Possibly later:** JSON-LD, if CIM data starts being exchanged in it, and packages on crates.io.

## Licence

Copyright 2026 Damien Jeandemange. Apache License 2.0 (see [LICENSE](LICENSE) and [NOTICE](NOTICE)).
`cimhare-entsoe` also contains the ENTSO-E profiles and their SHACL shapes, under the Apache License 2.0, © ENTSO-E. The ENTSO-E test data
that the tests use is fetched, not part of this repository.

cimhare is not made or endorsed by ENTSO-E.
