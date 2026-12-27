# 9. Validate

ENTSO-E publishes the rules for its profiles as [SHACL](https://www.w3.org/TR/shacl/) shapes: which attributes are
mandatory, which values are allowed, what must fit together across files. The package `cimhare-entsoe` contains them.

=== "Python"

    ```python
    --8<-- "test_validate.py:validate"
    ```

=== "Java"

    ```java
    --8<-- "ValidateTest.java:validate"
    ```

MicroGrid is ENTSO-E's own test model, and still has 17 results. They are lines, busbars and transformers that the SSH
lists as `cim:Equipment`, only to say whether they are in service. The shape for that class asks for an `mRID` there too,
while CIM/XML already identifies the object by `rdf:about`. The objects do have their `mRID`, in the EQ. You can expect
these results for other models, and ignore them.

## Find a mistake

A result says what is wrong, where, and which rule says so. A negative resistance is a valid number, but no valid value
for a line:

=== "Python"

    ```python
    --8<-- "test_validate.py:mistake"
    ```

=== "Java"

    ```java
    --8<-- "ValidateTest.java:mistake"
    ```

- **The message** is the one of the shape. What the rule expects is often clearer, as it has the limit.
- **The severity** is `Violation`, `Warning` or `Info`.
- **The report is a copy.** Later edits do not change it.

## What ran, and what did not

A rule for one file is wrong for all files together, and the other way round. So each shape file runs on what it is for:

| Scope | Shapes | Run on |
| --- | --- | --- |
| `instance` | those of a profile, such as SSH | each file with that profile |
| `model` | those across profiles, and for a model with or without its solution | the files of one operator that go together, by their headers; an SSH and the one that supersedes it make one model each |
| `merged` | those that also hold for all operators | the files of a merged model, with the updated SSH of each operator |

=== "Python"

    ```python
    --8<-- "test_validate.py:scope"
    ```

=== "Java"

    ```java
    --8<-- "ValidateTest.java:scope"
    ```

cimhare does not run all rules yet: those written in SPARQL are missing. The report lists every rule that did not run,
and a dataset only conforms if there are none. So with the shapes of ENTSO-E, look at the results instead.

## Your own rules

Write shapes in Turtle, and load them from files, folders or zips. A file that another one imports (`owl:imports`) is
found by its IRI or file name, next to that file first. If your file imports shapes for a profile and names none itself,
it is for that profile too:

```turtle
--8<-- "line-length.ttl"
```

=== "Python"

    ```python
    --8<-- "test_validate.py:own"
    ```

=== "Java"

    ```java
    --8<-- "ValidateTest.java:own"
    ```

The scope `together` runs them on all files as one model. The other choice, `instance`, takes each file by itself.

## Which version of the shapes

| Module | Shapes of ENTSO-E |
| --- | --- |
| `cgmes24` | [`cgmes2.4`](https://github.com/entsoe/application-profiles-library/tree/cgmes2.4), the release of November 2025 |
| `cgmes3` | [`CGMES-AP`](https://github.com/entsoe/CGMES-AP/tree/e96dd4e323b1e2236e141dd03bf9adea81672e00) of 15 October 2026, which is newer than the release `cgmes3.0` |
| `nc25` | [`ncp-2.5.0`](https://github.com/entsoe/application-profiles-library/tree/ncp-2.5.0), the release of September 2026 |

To use another version, load its files as [your own rules](#your-own-rules).

## What is supported

| | |
| --- | --- |
| Supported | Cardinality, datatype, node kind, class, lists of values, ranges, lengths, comparison of two properties, `sh:and`, `sh:or`, `sh:xone`, `sh:not`, `sh:node`, closed and qualified shapes; paths with `^`, `/` and `|`; all targets of SHACL Core |
| Listed as not run | `sh:sparql`, targets by SPARQL, `sh:pattern`, `sh:equals`, `sh:disjoint`, `sh:languageIn`, `sh:uniqueLang`, paths with `*`, `+` and `?` |

- **Subclasses:** a shape for a class also checks its subclasses, unless the shapes for the same profile have others for
  them. ENTSO-E lists each class with the shapes that are for it: those for a regulating control do not fit a tap changer
  control.
- **Numbers** are checked as cimhare reads them. A value that is no number is a wrong `sh:datatype`.
- **References to files that are not loaded**, such as the boundary, can give results. Load them too.
