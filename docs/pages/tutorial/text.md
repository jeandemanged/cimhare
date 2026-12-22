# 3. Names as text

Typed classes are good when you know the classes in advance. A tool that takes class names from its user, or that must
work with any profile, uses names as text. Every dataset has this access, with or without a typed package.

## Classes and properties by name

=== "Python"

    ```python
    --8<-- "test_text.py:text"
    ```

=== "Java"

    ```java
    --8<-- "TextTest.java:text"
    ```

A property name is its short name (`r`), its full name (`ACLineSegment.r`) or its IRI. Upper and lower case count, as in
the profiles. In Python, `line.r` works too, also without a typed package.

## Look a name up once

Text is checked each time it is used. In Python, `classes` has a constant for each name, which editors complete. In
Java, a `PropertyInfo` avoids the lookup, and reads numbers without boxing them:

=== "Python"

    ```python
    --8<-- "test_text.py:constants"
    ```

=== "Java"

    ```java
    --8<-- "TextTest.java:constants"
    ```

A name that does not exist is an error, with similar names in its message:

=== "Python"

    ```python
    --8<-- "test_text.py:mistake"
    ```

=== "Java"

    ```java
    --8<-- "TextTest.java:mistake"
    ```

## Ask an object what it is

=== "Python"

    ```python
    --8<-- "test_text.py:class"
    ```

=== "Java"

    ```java
    --8<-- "TextTest.java:class"
    ```

This gives everything that the files say about it, by short name:

=== "Python"

    ```python
    --8<-- "test_text.py:all"
    ```

=== "Java"

    ```java
    --8<-- "TextTest.java:all"
    ```

## Typed classes for a dataset you already have

A dataset read with the core gets typed access with `wrap`. It is the same dataset, not a copy. The profiles must be
those of the package, or `wrap` fails:

=== "Python"

    ```python
    --8<-- "test_text.py:wrap"
    ```

=== "Java"

    ```java
    --8<-- "TextTest.java:wrap"
    ```
