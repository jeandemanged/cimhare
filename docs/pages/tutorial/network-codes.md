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

An element of a contingency refers to equipment of the grid. That is in a CGMES file, which `nc25` does not
read.

## Network Codes and grid together

Read the grid with its own module, into a second dataset. Both sides are then typed. The files use the same
identifiers for the same equipment, so an identifier leads from one dataset to the other:

=== "Python"

    ```python
    --8<-- "test_network_codes.py:two-imports"

    --8<-- "test_network_codes.py:two"
    ```

=== "Java"

    ```java
    --8<-- "NetworkCodesTest.java:two-imports"

    --8<-- "NetworkCodesTest.java:two"
    ```

Each dataset has its own edits, history and files to write.

One limit: in the Network Codes dataset, a new contingency can only refer to equipment that one of its files already
mentions.

## In one dataset

You can also load the profiles of both as one set, with the core and names as text. `cgmes` and `codes` are the folders of
the CGMES 3.0 and NC 2.5 profiles, from the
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

The Network Codes 2.5 and CGMES are made from different versions of CIM. To cimhare, a line of one is not a line of the
other, although both are called `ACLineSegment`. In one dataset this sets limits:

- **One module at most.** A dataset has the typed classes of one module, and classes for both cannot be generated yet.
- **A name that both have** needs its full IRI, such as `http://iec.ch/TC57/CIM100#ACLineSegment`.
- **Links from the Network Codes to the grid** can be read and followed, with a warning for each. New ones are refused.
