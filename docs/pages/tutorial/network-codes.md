# 12. Network Codes

The Network Codes profiles (NC) describe contingencies, remedial actions, security analysis and more. They add to a
CGMES grid model.

The examples use [ReliCapGrid](https://github.com/entsoe/relicapgrid), a public model of ENTSO-E. `belgovia` is its
folder `Instance/Belgovia`.

=== "Python"

    ```python
    --8<-- "test_network_codes.py:imports"
    ```

=== "Java"

    ```java
    --8<-- "NetworkCodesTest.java:imports"
    ```

=== "Python"

    ```python
    --8<-- "test_network_codes.py:read"
    ```

=== "Java"

    ```java
    --8<-- "NetworkCodesTest.java:read"
    ```

An element of a contingency refers to equipment of the grid. That is in a CGMES file, which this package does not
read.

## Network Codes and grid together

Load the profiles of both as one set, with the core. `cgmes` and `codes` are the folders of the CGMES 3.0 and NC 2.5
profiles, from the
[Application Profiles Library](https://github.com/entsoe/application-profiles-library):

=== "Python"

    ```python
    --8<-- "test_network_codes.py:grid"
    ```

=== "Java"

    ```java
    --8<-- "NetworkCodesTest.java:grid"
    ```

For typed classes of such a set, [generate your own](codegen.md).

!!! note "Java: two classes named `Dataset`"

    The Network Codes have a class `Dataset`. If you import both packages with `*`, also import the one you mean:
    `import io.github.jeandemanged.cimhare.Dataset;`.
