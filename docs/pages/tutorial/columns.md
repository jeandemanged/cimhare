# 4. Columns

To calculate with many objects, read columns instead of objects. One call reads a value for each object, without
making an object for each row.

=== "Python"

    ```python
    --8<-- "test_columns.py:numpy"

    --8<-- "test_columns.py:columns"

    --8<-- "test_columns.py:pandas"
    ```

=== "Java"

    ```java
    --8<-- "ColumnsTest.java:columns"
    ```

- **A path** follows links with `/`. It can only go through links to one object: for the others, use `follow` first.
- **The order** is that of the objects, so row 1 of each column is `lines[1]`.
- **A column is a copy.** Later edits do not change it.

=== "Python"

    | Values | NumPy array | Absent |
    | --- | --- | --- |
    | Float, Decimal | `float64` | NaN |
    | Integer | masked `int64` | masked |
    | Boolean | masked `bool` | masked |
    | Text, enumeration | `object`, of `str` | `None` |
    | Link | `object`, of IRIs | `None` |

=== "Java"

    | Values | Method | Absent |
    | --- | --- | --- |
    | Float, Decimal | `doubles(path)` | NaN |
    | Integer | `longs(path)` | see `isPresent(path, row)` |
    | Boolean | `booleans(path)` | see `isPresent(path, row)` |
    | Text, enumeration | `strings(path)` | `null` |
    | Link | `objects(path)` | `null` |

## Links to several objects

A link can be followed in pairs, to know where each target comes from. The first part gives the position of the source,
the second the target:

=== "Python"

    ```python
    --8<-- "test_columns.py:pairs"
    ```

=== "Java"

    ```java
    --8<-- "ColumnsTest.java:pairs"
    ```

## Arrow

[Apache Arrow](https://arrow.apache.org) is a table format that DuckDB, Polars, R and many other tools read. This
writes a file for each class, with all its values and links:

=== "Python"

    ```python
    --8<-- "test_columns.py:arrow-files"

    --8<-- "test_columns.py:arrow"
    ```

=== "Java"

    ```java
    --8<-- "ColumnsTest.java:arrow-files"
    ```

A table has the columns `iri` and `class`, then the attributes and single links of the class. Absent values are nulls.

Arrow files are for analysis: cimhare does not read them back.
