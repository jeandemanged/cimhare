# 2. Objects and links

`ds` is the dataset of [chapter 1](read.md): Belgium with the boundary. In Java, `ds` is always opened in a `try`,
which these examples leave out.

## Find an object

Each class has a method that gives one object by its identifier, and one that gives them all:

=== "Python"

    ```python
    --8<-- "test_objects.py:find"
    ```

=== "Java"

    ```java
    --8<-- "ObjectsTest.java:find"
    ```

- **`iri`** is the identifier as cimhare keeps it. Files write it in several ways (`rdf:ID="_1708…"`, `#_1708…`,
  `urn:uuid:1708…`), and each of them finds the object.
- **`mrid`** is the CIM mRID.

For an identifier that no file mentions, the result is `None` in Python and `null` in Java.

## Values, and values that are absent

A property has a method that tells whether a file gives its value. Here only the EQ file is read, and the power of a
load is in the SSH file:

=== "Python"

    ```python
    --8<-- "test_objects.py:values"
    ```

=== "Java"

    ```java
    --8<-- "ObjectsTest.java:values"
    ```

In Python an absent value is `None`. In Java, `pOr(0)` gives a default, and `p()` throws an exception. This way
numbers stay a plain `double`.

A value from an enumeration is a constant:

=== "Python"

    ```python
    --8<-- "test_objects.py:enum"
    ```

=== "Java"

    ```java
    --8<-- "ObjectsTest.java:enum"
    ```

## Follow links

A link gives one object or several. The profiles decide which, never the data. Links work from both ends, although
files write only one of them:

=== "Python"

    ```python
    --8<-- "test_objects.py:links"
    ```

=== "Java"

    ```java
    --8<-- "ObjectsTest.java:links"
    ```

To follow a link from many objects in one call, use `follow` with the CIM name of the link. Each target comes once:

=== "Python"

    ```python
    --8<-- "test_objects.py:follow"
    ```

=== "Java"

    ```java
    --8<-- "ObjectsTest.java:follow"
    ```

## Superclasses

The method of a superclass gives the objects of all its subclasses, each as its own class:

=== "Python"

    ```python
    --8<-- "test_objects.py:classes"
    ```

=== "Java"

    ```java
    --8<-- "ObjectsTest.java:classes"
    ```

## Where an object comes from

Several files can describe one object. The line is defined in EQ, and SSH adds to it. `instances` gives these files:

=== "Python"

    ```python
    --8<-- "test_objects.py:files"
    ```

=== "Java"

    ```java
    --8<-- "ObjectsTest.java:files"
    ```

`referrers` gives every object that refers to this one, with the property that does:

=== "Python"

    ```python
    --8<-- "test_objects.py:referrers"
    ```

=== "Java"

    ```java
    --8<-- "ObjectsTest.java:referrers"
    ```

## Objects that no file describes

A reference can lead to an object that is in no loaded file. The object exists, with its identifier, but it is not
resolved: `is_resolved` in Python and `isResolved()` in Java are false, and reading a property fails. See
[chapter 1](read.md#read-more-files) for how to list these objects, and
[Check a model](../howto/check.md) for what refers to them.
