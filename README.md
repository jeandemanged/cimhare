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
    <td><a href="https://central.sonatype.com/repository/maven-snapshots/io/github/jeandemanged/cimhare/"><img src="https://img.shields.io/maven-metadata/v?metadataUrl=https%3A%2F%2Fcentral.sonatype.com%2Frepository%2Fmaven-snapshots%2Fio%2Fgithub%2Fjeandemanged%2Fcimhare%2Fmaven-metadata.xml&amp;color=EA6B1F&amp;label=Snapshots" alt="cimhare in the Maven Central snapshots"></a></td>
  </tr>
  <tr>
    <th align="left" nowrap><code>cimhare-entsoe</code></th>
    <td><a href="https://pypi.org/project/cimhare-entsoe/"><img src="https://img.shields.io/pypi/v/cimhare-entsoe?color=17364F&amp;label=PyPI" alt="cimhare-entsoe on PyPI"></a></td>
    <td><a href="https://central.sonatype.com/artifact/io.github.jeandemanged/cimhare-entsoe"><img src="https://img.shields.io/maven-central/v/io.github.jeandemanged/cimhare-entsoe?color=17364F&amp;label=Maven%20Central" alt="cimhare-entsoe on Maven Central"></a></td>
    <td><a href="https://test.pypi.org/project/cimhare-entsoe/"><img src="https://img.shields.io/pypi/v/cimhare-entsoe?pypiBaseUrl=https%3A%2F%2Ftest.pypi.org&amp;color=EA6B1F&amp;label=TestPyPI" alt="cimhare-entsoe on TestPyPI"></a></td>
    <td><a href="https://central.sonatype.com/repository/maven-snapshots/io/github/jeandemanged/cimhare-entsoe/"><img src="https://img.shields.io/maven-metadata/v?metadataUrl=https%3A%2F%2Fcentral.sonatype.com%2Frepository%2Fmaven-snapshots%2Fio%2Fgithub%2Fjeandemanged%2Fcimhare-entsoe%2Fmaven-metadata.xml&amp;color=EA6B1F&amp;label=Snapshots" alt="cimhare-entsoe in the Maven Central snapshots"></a></td>
  </tr>
</table>

Read, edit and write IEC CIM models: CGMES 2.4.15 and 3.0, the ENTSO-E Network Codes profiles (NC), and any
other profile published as RDFS. One engine written in Rust, with Python, Java and C interfaces.

> **Beta.** The API, the C ABI and the binary format can still change between 0.x versions.

## Why cimhare

### Your code outlives the profile version

CIM keeps changing, and most of us work with several versions at once.

- **Any profile.** CGMES 2.4.15, CGMES 3.0, the Network Codes and your own extensions work the same way, side by side.
  cimhare reads the published profile files (RDFS, and PROF when there are some), so a new version is one more folder to
  load.
- **Typed classes when you want them.** `line.r`, `ds.ac_line_segments()`: your editor completes the names of CIM and
  shows their documentation. They come ready-made for the ENTSO-E profiles, and `cimhare codegen` makes them for yours.

### Whole grids, without the wait

Real models have millions of values. You should be able to open one just to have a look.

- **Fast and small.** The CGMES 3.0 RealGrid test model, 120 MB of CIM/XML, opens in about 0.4 s and takes under 70 MB
  of memory. Files, folders and zips, also zips in zips, are read in parallel.
- **Even faster the next time.** Save a dataset in the binary format of cimhare: it opens about ten times faster than
  CIM/XML.

### From grid model to analysis in one line

The answer is often in a table, while CIM is a web of objects.

- **Columns.** Get any attribute of a whole class at once, also through links (`"BaseVoltage/nominalVoltage"`), as NumPy
  arrays in Python and primitive arrays in Java.
- **Arrow.** Export a table for each class, and carry on in pandas, Polars, DuckDB, R or any other tool that reads
  [Apache Arrow](https://arrow.apache.org).
- **SPARQL.** Ask for patterns, such as lines without limits, and get objects and numbers back, not text.
- **Links in both directions.** Go from a line to its terminals as easily as from a terminal to its line, although the
  files only store one of the two.

### Know that it is right before you send it

ENTSO-E publishes hundreds of rules with its profiles, as SHACL shapes. Checking them should not take another tool.

- **`ds.validate()`** checks a model with these rules, which come with the packages. Each one runs on what it is for: a
  file, the model of an operator, or the merged grid.
- **Results you can act on.** Get the object, the property, the value and what the rule expects. What could not be
  checked is listed too: rules written in SPARQL do not run yet.
- **Your own rules** work the same way.

### Change a model without fear

A wrong value is best found when you type it, not when the receiver rejects the file.

- **Checked as you go.** Values and links are checked against the profiles. A group of edits is saved as a whole or
  not at all.
- **No surprise.** See everything that a deletion would take with it, before you do it.
- **Undo, redo and history.** Go back to any checkpoint, list what changed since, and get notified of each change.

### Send files that others can rely on

A grid model is a set of files that refer to each other, and that replace each other every hour or every month.

- **Nothing gets lost.** What was in a file is still there when you write it back, even what no profile describes. This
  is tested on every conformity model that ENTSO-E publishes.
- **Headers that are right.** A changed file gets a new identifier and version, and says what it supersedes and depends
  on. cimhare warns about references that lead nowhere, and about files that are now out of date.
- **Only the changes, if you like.** Read, apply and write CIM difference models: for your own edits, or between two
  versions of a grid.
- **Easy to compare.** In canonical form, the same content always gives the same bytes, so `diff` and Git work.

### The formats you meet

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

## Quick start

### Python

```sh
pip install cimhare-entsoe
```

```python
from cimhare_entsoe import cgmes3                   # or cgmes24, nc25

ds = cgmes3.read("MicroGrid.zip")                   # the profiles come with the package

for line in ds.ac_line_segments():                  # objects, with the names of CIM
    print(line.name, line.r, [t.connectivity_node for t in line.terminals])

lines = ds.ac_line_segments()
table = lines.columns("name", "r", "BaseVoltage/nominalVoltage")    # NumPy arrays
ds.to_arrow("tables/")                              # or an Arrow file for each class

before = ds.checkpoint()
with ds.edit("New impedance"):                      # all or nothing
    lines[0].set_r(2.5)

ds.write("out/", profiles=["EQ"])                   # the edited EQ, with a new header
ds.write_differences("changes/", since=before)      # or only what changed
```

### Java

Add `io.github.jeandemanged:cimhare-entsoe` to your project (see [Install](#install)), and run with
`--enable-native-access=ALL-UNNAMED`.

```java
import io.github.jeandemanged.cimhare.cgmes3.*;
import java.nio.file.Path;

try (var ds = Cgmes3Dataset.read(Path.of("MicroGrid.zip"))) {
    for (ACLineSegment line : ds.acLineSegments())
        if (line.hasR()) System.out.println(line.name() + " " + line.r());
}
```

The [tutorial](https://cimhare.readthedocs.io/en/stable/tutorial/) goes on from here, step by step, in both languages.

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

Give a version instead to pin one build: `"cimhare-entsoe==0.2.0.dev7"`.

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

- **Merging:** assemble individual grid models with their boundary into a common grid model, with a conflict report;
  `cimhare merge`, and `cimhare diff` for the difference models that the library already writes.
- **More languages:** a Julia binding, and typed classes for Julia, C++ and Rust.
- **Conversion between profile versions:** compare profile sets, a mapping format and engine, and a curated
  CGMES 2.4.15 to 3.0 conversion; `cimhare convert`.
- **Validation:** the rules that are written in SPARQL, the rest of SHACL, and reports in the standard format.
- **Possibly later:** JSON-LD, if CIM data starts being exchanged in it, and packages on crates.io.

## Licence

Copyright 2026 Damien Jeandemange. Apache License 2.0 (see [LICENSE](LICENSE) and [NOTICE](NOTICE)).
`cimhare-entsoe` also contains the ENTSO-E profiles and their SHACL shapes, under the Apache License 2.0, © ENTSO-E. The ENTSO-E test data
that the tests use is fetched, not part of this repository.

cimhare is not made or endorsed by ENTSO-E.
