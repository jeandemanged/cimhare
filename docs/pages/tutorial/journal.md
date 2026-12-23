# 6. History, undo and listeners

## Checkpoints

By default cimhare records nothing. A **checkpoint** starts the recording. From then on, `history` gives the commits, with
their messages and changes:

=== "Python"

    ```python
    --8<-- "test_journal.py:checkpoint"
    ```

=== "Java"

    ```java
    --8<-- "JournalTest.java:checkpoint"
    ```

Files that you add later are only recorded if you ask for it, and hold a checkpoint. Undo then removes them:

=== "Python"

    ```python
    --8<-- "test_journal.py:record"
    ```

=== "Java"

    ```java
    --8<-- "JournalTest.java:record"
    ```

You can hold several checkpoints. The oldest one decides how far back the history goes.

## What changed since a checkpoint

`changes` gives the net effect: one change for each value, from the first old value to the last new one, whatever
happened between them:

=== "Python"

    ```python
    --8<-- "test_journal.py:changes"
    ```

=== "Java"

    ```java
    --8<-- "JournalTest.java:changes"
    ```

An object that was created and then deleted is not in it.

## Undo and redo

=== "Python"

    ```python
    --8<-- "test_journal.py:undo"
    ```

=== "Java"

    ```java
    --8<-- "JournalTest.java:undo"
    ```

Undoing a deletion brings back the same objects, and your references to them work again.

A new change after an undo drops the commits that were undone. A checkpoint among them is then no longer valid.

When the checkpoint is no longer needed, release it. The history before the next one is then dropped:

=== "Python"

    ```python
    --8<-- "test_journal.py:release"
    ```

=== "Java"

    ```java
    --8<-- "JournalTest.java:release"
    ```

## Listeners

A listener is called after each commit, undo and redo, with the changes. It does not need a checkpoint:

=== "Python"

    ```python
    --8<-- "test_journal.py:listener"
    ```

=== "Java"

    ```java
    --8<-- "JournalTest.java:listener"
    ```

- `touches` tells whether an object of a class, or of its subclasses, changed. It also takes a property.
- A listener can read and change the dataset. Its changes are commits of their own, never part of an open edit.
- Listeners are called one at a time.
- An exception in a listener does not undo the commit.
