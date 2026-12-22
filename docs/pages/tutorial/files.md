# 7. Files and headers

## Headers

The header says what a file is for: its identifier, the time, the version, who made it, and what it depends on.

=== "Python"

    ```python
    --8<-- "test_files.py:header"
    ```

=== "Java"

    ```java
    --8<-- "FilesTest.java:header"
    ```

`id` and `created` cannot be set: cimhare renews them when it writes a file that changed. A file can have no header.

## Make an SSH file for an EQ

A new file starts empty, with its header. The values you then set go to it, because its profile has them:

=== "Python"

    ```python
    --8<-- "test_files.py:new"
    ```

=== "Java"

    ```java
    --8<-- "FilesTest.java:new"
    ```

`depends_on` in Python and `withDependentOn` in Java name the models that this one needs.

## Make an SSH file without the EQ

The EQ does not have to be loaded. `describe` adds an object to a file without defining it, as SSH does:

=== "Python"

    ```python
    --8<-- "test_files.py:describe"
    ```

=== "Java"

    ```java
    --8<-- "FilesTest.java:describe"
    ```

Such objects are **undefined**: files add to them, but no loaded file defines them.

## When several files give a value

You can say which file gets a value. If files then disagree, the first one that was loaded counts, and the value is
listed as a conflict:

=== "Python"

    ```python
    --8<-- "test_files.py:set-in"
    ```

=== "Java"

    ```java
    --8<-- "FilesTest.java:set-in"
    ```
