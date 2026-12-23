# 9. Difference models

A difference model says what to remove from a model and what to add to it. cimhare reads both kinds:
`dm:DifferenceModel` of CGMES, and `dcatcim:DifferenceSet` of the Network Codes, in CIM/XML.

## Read them with the models

Give the differences to `read` with the other files, in any order:

=== "Python"

    ```python
    --8<-- "test_differences.py:read"
    ```

=== "Java"

    ```java
    --8<-- "DifferencesTest.java:read"
        …
    }
    ```

cimhare reads the complete models first, then applies the differences. Each one comes after those that it supersedes
or depends on, as their headers say. A model that a difference depends on does not have to be there.

The headers are checked before anything else is read. These are errors at once, also with large files: differences that
wait for each other in a circle, and a difference to a model that no file has.

## Apply them later

`apply` changes a dataset that you already have. All differences of one call are one change, so undo, history and
listeners work as usual:

=== "Python"

    ```python
    --8<-- "test_differences.py:apply"
    ```

=== "Java"

    ```java
    --8<-- "DifferencesTest.java:apply"
    ```

- **Which file changes:** the one whose model id the difference supersedes, or had before another difference. If a
  difference supersedes an EQ and an SSH, each value goes to the file whose profile has it. A value that both have, such
  as the mRID, changes in both.
- **The header:** the file takes the model id and the header of the difference, but keeps its profiles. If a difference
  changes two files, they keep their headers, and get new ids when you write them.
- **Objects that get another class** keep all values that the difference does not mention.
- **Objects that go:** what other files say about them stays, and so do links to them. `ds.unresolved` lists them. Often
  the matching SSH and TP come later.

## When a difference does not fit

A difference can remove a value that the model does not have, or add one where another stays. Then nothing changes, and
the error lists every conflict:

=== "Python"

    ```python
    --8<-- "test_differences.py:conflict"
    ```

=== "Java"

    ```java
    --8<-- "DifferencesTest.java:conflict"
    ```

| Kind | The difference |
| --- | --- |
| `missing` | removes something, or changes an object, that is not there |
| `occupied` | adds a value where another one stays |
| `left` | removes an object, but not all that the model says about it |

You can apply such a difference anyway. What it adds then replaces what is there. In this example `to` also names the
file to change, by its name or model id, which helps when the header of a difference is wrong:

=== "Python"

    ```python
    --8<-- "test_differences.py:ignore"
    ```

=== "Java"

    ```java
    --8<-- "DifferencesTest.java:ignore"
    ```

`read` has the same options. It lists the conflicts it ignored in `ds.warnings`, as `DifferenceConflict`.
