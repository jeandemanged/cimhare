# 5. Edit

## Change a value

=== "Python"

    ```python
    --8<-- "test_edit.py:set"
    ```

=== "Java"

    ```java
    --8<-- "EditTest.java:set"
    ```

Each change is checked against the profiles, and goes to the file that has the property for this object: `r` to EQ,
the power of a load to SSH. A link is set in the same way, from either end.

## Several changes at once

An **edit** groups changes. They are applied together at its end, as one **commit** with your message. Until then,
reading gives the old values:

=== "Python"

    ```python
    --8<-- "test_edit.py:block"
    ```

=== "Java"

    ```java
    --8<-- "EditTest.java:block"
    ```

    Without `commit()`, closing the edit drops its changes. Always open it in a `try`: until it is closed, all
    changes of its thread wait in it.

An edit belongs to its thread, and a thread has one at a time. If a change is refused, nothing of the edit is
applied:

=== "Python"

    ```python
    --8<-- "test_edit.py:refused"
    ```

=== "Java"

    ```java
    --8<-- "EditTest.java:refused"
    ```

## Change many objects

This sets one value for each object, in one commit. NaN leaves an object as it is, so gaps in a column stay gaps:

=== "Python"

    ```python
    --8<-- "test_edit.py:many"
    ```

=== "Java"

    ```java
    --8<-- "EditTest.java:many"
    ```

`set` with a single value gives it to all of them.

## Create objects

Each class that a file can define has a method to create an object:

=== "Python"

    ```python
    --8<-- "test_edit.py:create"
    ```

=== "Java"

    ```java
    --8<-- "EditTest.java:create"
    ```

- **The identifier** is a new UUID, unless you give one. In CGMES 3.0 and the Network Codes, which require the mRID, it
  is filled in too.
- **The file** is the one whose profile defines the class. Here, both the EQ file of Belgium and the boundary can have
  terminals, so the example says which. A line can only be in the first.
- **Missing values are not checked.** cimhare does not tell you that a line also needs a length.

## Delete objects

Other objects can need the one you delete. A terminal must have its equipment, so a line with terminals cannot simply
go. Look at what would happen, then delete them together:

=== "Python"

    ```python
    --8<-- "test_edit.py:delete"
    ```

=== "Java"

    ```java
    --8<-- "EditTest.java:delete"
    ```

Links that are optional are removed and do not refuse the deletion. Containment is not followed: deleting a substation
does not delete the equipment in it.
