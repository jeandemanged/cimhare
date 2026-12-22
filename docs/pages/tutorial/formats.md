# 9. Formats

| Format | Read | Write | Use |
| --- | --- | --- | --- |
| CIM/XML | yes | yes | exchange, the default |
| TriG | yes | yes | exchange, for the Network Codes; one graph for each file |
| Turtle | yes | yes | RDF tools |
| N-Triples | yes | no | RDF tools |
| Binary, `.chb` | yes | yes | cache, only for cimhare |
| Arrow | no | yes | analysis, see [chapter 4](columns.md#arrow) |

Difference models are read from CIM/XML only: see [Apply difference models](../howto/differences.md).

## TriG and Turtle

cimhare recognises the format of a file by its content, so reading is the same for all of them:

=== "Python"

    ```python
    --8<-- "test_formats.py:trig"
    ```

=== "Java"

    ```java
    --8<-- "FormatsTest.java:trig"
    ```

## The binary format

This saves the whole dataset in one file, which reads much faster than CIM/XML:

=== "Python"

    ```python
    --8<-- "test_formats.py:binary"
    ```

=== "Java"

    ```java
    --8<-- "FormatsTest.java:binary"
    ```

It is a cache, not a format to exchange or keep. Only cimhare reads it, with the same profiles, and a new version of
cimhare can refuse it. The history is not saved.
