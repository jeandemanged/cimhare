# Compare two versions

Read both versions, and look objects up in the other one. `before` and `after` are the folders with the files. This
compares the resistance of the lines:

=== "Python"

    ```python
    --8<-- "test_howto.py:compare"
    ```

=== "Java"

    ```java
    --8<-- "HowtoTest.java:compare"
    ```

- For all properties, compare [everything that the files say](../tutorial/text.md#ask-an-object-what-it-is) about an
  object.
- To know what your own program changed, use [a checkpoint](../tutorial/journal.md#what-changed-since-a-checkpoint).
- To compare files as text, write both in [canonical form](../tutorial/write.md#compare-files-as-text).
