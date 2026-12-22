# 4. Columns

To calculate with many objects, read columns instead of objects. One call reads a value for each object, without
making an object for each row. In Python, `np`, `pd` and `pa` are NumPy, pandas and pyarrow.

=== "Python"

    ```python
    --8<-- "test_columns.py:columns"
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

## pandas

A table goes into a data frame as it is:

=== "Python"

    ```python
    --8<-- "test_columns.py:pandas"
    ```

## Links to several objects

`follow_pairs` in Python and `followPairs` in Java keep track of where each target comes from. The first part gives the
position of the source, the second the target:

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
    ```

=== "Java"

    ```java
    --8<-- "ColumnsTest.java:arrow-files"
    ```

In Python, one table can also stay in memory. It needs `pip install "cimhare[arrow]"`:

=== "Python"

    ```python
    --8<-- "test_columns.py:arrow"
    ```

A table has the columns `iri` and `class`, then the attributes and single links of the class. Absent values are nulls.

Arrow files are for analysis: cimhare does not read them back.
