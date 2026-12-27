# 11. Difference models

A difference model says what to remove from a model and what to add to it. cimhare reads and writes both kinds:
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

## Write what you changed

Write the differences since a [checkpoint](journal.md). Each file that changed gives one:

=== "Python"

    ```python
    --8<-- "test_differences.py:write-since"
    ```

=== "Java"

    ```java
    --8<-- "DifferencesTest.java:write-since"
    ```

- **The start** must be a model that others can have. A file that was already changed at the checkpoint, or that you
  created, is refused: write it first, then make the checkpoint.
- **The header:** the changed file gets a new model id, as when you write it in full, and the difference has the same
  id. It supersedes the model at the checkpoint, so the next difference can follow this one.
- **Files added or removed** since the checkpoint are refused, because a difference cannot say that. Leave them out with
  the option for the files or profiles to write.

To undo a difference at the receiver, go back and write from the later checkpoint:

=== "Python"

    ```python
    --8<-- "test_differences.py:inverse"
    ```

=== "Java"

    ```java
    --8<-- "DifferencesTest.java:inverse"
    ```

This gives the file a new model id, which is a change of the dataset. As after any change, what you undid cannot be
redone, and the later checkpoint is no longer valid. So write the difference that goes forward before you go back.

## Compare two datasets

You can also start from another dataset with the same profiles, for example to send the next hour as a difference:

=== "Python"

    ```python
    --8<-- "test_differences.py:write-base"
    ```

=== "Java"

    ```java
    --8<-- "DifferencesTest.java:write-base"
    ```

- **Which files:** they are paired by their profiles and modeling authority set. A file that only one side has is
  refused, unless you leave it out.
- **What is the same:** objects with the same identifier, and numbers with the same value. The order does not matter.
- **The header:** the difference has the id of the new file, so files that depend on it still find it.

Numbers are written the shortest way: `380.0` in a file becomes `380` in its difference. cimhare compares values, but
a program that compares the text can find that such a difference does not fit.
