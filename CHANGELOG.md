# Changelog

All notable changes are listed here. The format follows [Keep a Changelog](https://keepachangelog.com/), and
versions follow [Semantic Versioning](https://semver.org/); during the 0.x beta, any version may break the API,
the C ABI and the binary format.

## Unreleased

First beta release, to be 0.1.0.

- Profiles: import of RDFS and PROF files, cached; the profile model (profiles and their resources, classes,
  properties, enumerations, multiplicities per profile) in Rust, Python, Java and C.
- Reading CIM/XML, Turtle, N-Triples and TriG, from files, zips (also nested) and directories, in parallel;
  `md:FullModel` and DCAT headers; ENTSO-E namespace aliases; repairs reported as warnings, or a strict mode.
- A columnar dataset: objects merged across files, navigation in both directions, unresolved and undefined
  objects, conflicts between files.
- Columns as NumPy arrays; export to Arrow, as tables or one file per class.
- Editing: values, links, creation, deletion with cascade and dry run, new files, headers; checked against
  the profiles.
- Journal: checkpoints, history with messages, net changes, undo and redo, listeners.
- Writing by file or by profile, with new headers for changed files and a reference check; CIM/XML, Turtle
  and TriG; byte-identical or canonical output.
- A binary format for caching whole datasets.
- Typed classes generated for any profile set (`cimhare codegen`), in Python and Java; packages for CGMES
  2.4.15, CGMES 3.0 and NC 2.5.
- Python, Java (25+) and C interfaces, and the program `cimhare` (`inspect`, `roundtrip`, `profiles`,
  `codegen`).
