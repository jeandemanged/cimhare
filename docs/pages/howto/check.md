# Check a model

This lists what is wrong or incomplete in files you received:

=== "Python"

    ```python
    --8<-- "test_howto.py:check"
    ```

=== "Java"

    ```java
    --8<-- "HowtoTest.java:check"
    ```

- **Warnings:** mistakes in the files, such as a number that is not one.
- **Unresolved objects:** a file is missing, often the boundary.
- **Conflicts:** two files give different values for the same property.

These are checks of the data itself. To check the rules that ENTSO-E publishes with the profiles, [validate the
model](../tutorial/validate.md).
