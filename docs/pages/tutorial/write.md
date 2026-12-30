# 10. Write

## Write the files

cimhare writes one file for each file of the dataset, with the same name. Characters that Windows does not allow in
names, such as `:`, become `_` on all systems:

=== "Python"

    ```python
    --8<-- "test_write.py:write"
    ```

=== "Java"

    ```java
    --8<-- "WriteTest.java:write"
    ```

- **An existing file is never overwritten.** Write to a new folder or zip.
- **The content is the same** as what was read, also what the profiles do not know and values that are not valid.
  Prefixes and the style of identifiers stay too, but line ends and spaces can differ.

## New headers for changed files

Choose the files by their profile. A file that changed is a new model, so it gets a new header: a new identifier, the
time it was made, the next version, and the identifier that it replaces (`Supersedes`):

=== "Python"

    ```python
    --8<-- "test_write.py:headers"
    ```

=== "Java"

    ```java
    --8<-- "WriteTest.java:headers"
    ```

Files that did not change keep their header. `DependentOn` follows the new identifiers of files written together. You can
also renew all headers, or none:

=== "Python"

    ```python
    --8<-- "test_write.py:keep"
    ```

=== "Java"

    ```java
    --8<-- "WriteTest.java:keep"
    ```

Here the TP file was not written, and still depends on the old SSH. The report calls it **stale**. Write it too, to keep
the files consistent:

=== "Python"

    ```python
    --8<-- "test_write.py:stale"
    ```

=== "Java"

    ```java
    --8<-- "WriteTest.java:stale"
    ```

## References that lead nowhere

cimhare checks that each reference leads to an object of the same file, or of a file it depends on. The report lists
those that do not. You can also have the write refused:

=== "Python"

    ```python
    --8<-- "test_write.py:missing"
    ```

=== "Java"

    ```java
    --8<-- "WriteTest.java:missing"
    ```

If a file depends on one that is not loaded, its references cannot all be checked. The report then names that model:

=== "Python"

    ```python
    --8<-- "test_write.py:not-loaded"
    ```

=== "Java"

    ```java
    --8<-- "WriteTest.java:not-loaded"
    ```

## Compare files as text

In canonical form, the same content always gives the same bytes. Two versions can then be compared with `diff`:

=== "Python"

    ```python
    --8<-- "test_write.py:canonical"
    ```

=== "Java"

    ```java
    --8<-- "WriteTest.java:canonical"
    ```
