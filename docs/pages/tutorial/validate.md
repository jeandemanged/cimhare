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

MicroGrid is ENTSO-E's own test model, and still has results. Six are for information: identifiers of the boundary that are
not written as they should be. The 17 violations are lines, busbars and transformers that the SSH
lists as `cim:Equipment`, only to say whether they are in service. The shape for that class asks for an `mRID` there too,
while CIM/XML already identifies the object by `rdf:about`. The objects do have their `mRID`, in the EQ. You can expect
these violations for other models, and ignore them.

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

The report lists every rule that did not run, and a dataset only conforms if there are none. With the shapes of ENTSO-E for
CGMES 3.0 there is always one, which uses `sh:length`: that does not exist in SHACL. So look at the results instead.

## Only what matters

A result of any severity means that the dataset does not conform, even one that is only for information: the SHACL standard
says so. And one rule can report the same thing for every object of a large model. Two options help:

=== "Python"

    ```python
    --8<-- "test_validate.py:choose"
    ```

=== "Java"

    ```java
    --8<-- "ValidateTest.java:choose"
    ```

- **The severity** leaves out all rules that are less serious. They do not run, and do not matter for whether the dataset
  conforms.
- **The limit** is for each rule, on all files together, so that a rule with many results does not hide the others. The
  report lists the rules that have more.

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

### Rules in SPARQL

A rule that compares several values, or follows references, is often easier as a query. It looks for what is wrong:
`$this` is the object to check, `$PATH` the property of the shape, and each solution is a result. Values of the solution
can be in the message:

```turtle
--8<-- "resistance.ttl"
```

=== "Python"

    ```python
    --8<-- "test_validate.py:sparql"
    ```

=== "Java"

    ```java
    --8<-- "ValidateTest.java:sparql"
    ```

The prefixes of the query are those that `sh:prefixes` names, not those of the file. A query on a large model can take
long. With a timeout, one that takes longer is listed as not run.

## The report for other tools

The standard has a format for reports, `sh:ValidationReport`, which other SHACL tools read:

=== "Python"

    ```python
    --8<-- "test_validate.py:turtle"
    ```

=== "Java"

    ```java
    --8<-- "ValidateTest.java:turtle"
    ```

There, `sh:conforms` is `false` also if a rule did not run. Comments at the start of the file list these.

## Which version of the shapes

| Module | Shapes of ENTSO-E |
| --- | --- |
| `cgmes24` | [`cgmes2.4`](https://github.com/entsoe/application-profiles-library/tree/cgmes2.4), the release of November 2025 |
| `cgmes3` | [`CGMES-AP`](https://github.com/entsoe/CGMES-AP/tree/e96dd4e323b1e2236e141dd03bf9adea81672e00) of 15 October 2026, which is newer than the release `cgmes3.0` |
| `nc25` | [`ncp-2.5.0`](https://github.com/entsoe/application-profiles-library/tree/ncp-2.5.0), the release of September 2026 |

To use another version, load its files as [your own rules](#your-own-rules).

## What is supported

All of [SHACL Core](https://www.w3.org/TR/shacl/), and rules and targets in SPARQL (`sh:sparql`, `sh:SPARQLTarget`).

The tests of cimhare include the [test suite of the W3C](https://w3c.github.io/data-shapes/data-shapes-test-suite/):
113 of its 121 tests pass. The other 8 are about what the next two sections describe, and are
[listed with their reasons](https://github.com/jeandemanged/cimhare/blob/main/crates/cimhare-shacl/src/w3c.rs).

### Not supported

A shape that uses one of these does not run. The report lists it with the reason, and `conforms` is false.

- **Constraint components that a file defines itself** (`sh:ConstraintComponent`): new kinds of constraints, with parameters
  of their own. Write the check as a rule in SPARQL (`sh:sparql`) instead. ENTSO-E's shapes have none.
- **`$currentShape` and `$shapesGraph` in queries**, with which a query reads the shapes themselves. The standard makes them
  optional. Write the values into the query instead.
- **`sh:js`, `sh:rule` and `sh:expression`**, which are extensions and not part of the standard: checks in JavaScript, rules
  that add data, and computed values. Use `sh:sparql` for checks.

Imports are not downloaded. If a file imports (`owl:imports`) another one that is not among the loaded files, the report lists
that too, and the other shapes of the file still run. Load both files together.

### Where cimhare allows more than the standard

- **Integers:** a value of the CIM type `Integer` is valid for `xsd:byte`, `xsd:positiveInteger` and the like if it is in their
  range: 55 is a valid `xsd:byte`, 300 is not. The standard asks for the exact type, which CIM does not have.
- **`VALUES` in queries** is allowed for other variables than `$this`. The standard forbids it for all.
- **Subqueries** that do not use `$this` need not select it. In the standard, each one must.

### Good to know

- **Subclasses:** a shape for a class also checks its subclasses, unless the same file has other shapes for them. ENTSO-E
  repeats for each class what holds for it: the shapes for a regulating control do not fit a tap changer control. In your
  own files, too, repeat for a subclass what should hold for both.
- **In queries**, `MINUS`, `SERVICE` and `VALUES` for `$this` are not allowed, as in the standard. `HAVING` can use the names
  that `SELECT` gives, as ENTSO-E's rules do. A query sees the files that the rule runs on. Of what it
  follows from there to other files, it sees the class, as paths do; `?x a cim:Substation` alone lists only the own files.
- **Numbers** are checked as cimhare reads them. A value that is no number is a wrong `sh:datatype`.
- **References to files that are not loaded**, such as the boundary, can give results. Load them too.
- **Other SHACL tools** can give other results for some rules: see [the differences, with examples](../howto/shacl-tools.md).
