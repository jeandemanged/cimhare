# Split a model by country

A dataset can have the files of several senders. Each header names its modelling authority, so the files of one can be
chosen by it. This reads Belgium and the Netherlands together, and writes a zip for each:

=== "Python"

    ```python
    --8<-- "test_howto.py:split"
    ```

=== "Java"

    ```java
    --8<-- "HowtoTest.java:split"
    ```

The write is refused if a reference would lead nowhere. References to the boundary are fine, as long as the header names
it and it is loaded.

This splits between files. cimhare does not split one file: which objects belong together is for you to decide.
