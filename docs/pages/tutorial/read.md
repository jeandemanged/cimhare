# 1. Read a model

## Read files

A CGMES model comes in several files: equipment (EQ), steady state hypothesis (SSH), topology (TP), state variables
(SV), and more. cimhare reads them into one **dataset**. Give it files, folders or zips:

=== "Python"

    ```python
    --8<-- "test_read.py:imports"

    --8<-- "test_read.py:read"
    ```

=== "Java"

    ```java
    --8<-- "ReadTest.java:imports"

    --8<-- "ReadTest.java:read"
    ```

    A dataset holds memory outside of the Java heap. The `try` frees it.

The dataset has a method for each class, here `ACLineSegment`, and each object has one for each of its
properties:

=== "Python"

    ```python
    --8<-- "test_read.py:values"
    ```

=== "Java"

    ```java
    --8<-- "ReadTest.java:values"
    ```

## Read more files

The Belgian files refer to objects of the boundary. Without it, these references lead to objects that no file
describes: they are **unresolved**. Files can be added at any time, and the links are then complete:

=== "Python"

    ```python
    --8<-- "test_read.py:add"
    ```

=== "Java"

    ```java
    --8<-- "ReadTest.java:add"
    ```

## Look at the files

A dataset remembers which file says what. Each file is an **instance**, with its profiles and its header:

=== "Python"

    ```python
    --8<-- "test_read.py:files"
    ```

=== "Java"

    ```java
    --8<-- "ReadTest.java:files"
    ```

The first file is the diagram layout (DL), as a folder is read in the order of the file names. The EQ file
declares two profiles: it also has short-circuit data (SC).

Do not count on this order: ask for a file by its profile. The package has a constant for each profile, in
`Profiles`. It is plain text, so `"EQ"` does the same:

=== "Python"

    ```python
    --8<-- "test_read.py:by-profile"
    ```

=== "Java"

    ```java
    --8<-- "ReadTest.java:by-profile"
    ```

`instance` gives an error if no file has the profile, or if several have it. With several countries, ask for all of
them:

=== "Python"

    ```python
    --8<-- "test_read.py:several"
    ```

=== "Java"

    ```java
    --8<-- "ReadTest.java:several"
    ```

## Files with mistakes

A mistake in a file does not stop the reading. cimhare keeps the value as it is written, and gives a warning with its
place. Here, a number has a comma instead of a point. This also shows how to read a file from memory:

=== "Python"

    ```python
    --8<-- "test_read.py:mistakes"
    ```

=== "Java"

    ```java
    --8<-- "ReadTest.java:mistakes"
    ```

To refuse such files instead, read in strict mode. The first mistake is then an error:

=== "Python"

    ```python
    --8<-- "test_read.py:strict"
    ```

=== "Java"

    ```java
    --8<-- "ReadTest.java:strict"
    ```

## Values that a file repeats

A file can give two values where the profiles allow one, for example a line with two resistances, or a tie flow with
two terminals. cimhare keeps them all, writes them all back, and gives a warning. The method of the property gives the
first one:

=== "Python"

    ```python
    --8<-- "test_read.py:repeated"
    ```

=== "Java"

    ```java
    --8<-- "ReadTest.java:repeated"
    ```

The limit is the one of the profiles of the file. If several files give a value, that is no mistake of one of them: see
[chapter 8](files.md#when-several-files-give-a-value).

Two files with the same model id give a `SameModel` warning. Often one of them was read twice, or a new version kept
the id of the old one.

## Read with other profiles

The package `cimhare-entsoe` comes with the profiles of CGMES and the Network Codes. For other profiles, or without
generated classes, use the core: load the profiles from their RDFS files, then name classes and properties as text. `rdfs` is a
folder with these files:

=== "Python"

    ```python
    --8<-- "test_read.py:core"
    ```

=== "Java"

    ```java
    --8<-- "ReadTest.java:core"
    ```

You can give several profile sets. The headers of the files then decide which one the dataset uses. All its files must
fit the same set.

Some files use another namespace for the same classes. An alias reads it as the one of the profiles. The files are
written back with their own namespace:

=== "Python"

    ```python
    --8<-- "test_read.py:alias"
    ```

=== "Java"

    ```java
    --8<-- "ReadTest.java:alias"
    ```
