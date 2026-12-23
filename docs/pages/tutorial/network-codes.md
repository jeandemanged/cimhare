# 13. Network Codes

The Network Codes profiles (NC) describe contingencies, remedial actions, security analysis and more. They add to a
CGMES grid model.

The examples use [ReliCapGrid](https://github.com/entsoe/relicapgrid), a public model of ENTSO-E. `belgovia` is its
folder `Instance/Belgovia`.

=== "Python"

    ```python
    --8<-- "test_network_codes.py:imports"

    --8<-- "test_network_codes.py:read"
    ```

=== "Java"

    ```java
    --8<-- "NetworkCodesTest.java:imports"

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
    --8<-- "NetworkCodesTest.java:core"

    --8<-- "NetworkCodesTest.java:grid"
    ```

Typed classes for both together do not exist yet, and cannot be generated: many classes have the same name in both.
Use [names as text](text.md), with the full IRI for a class that both have.
