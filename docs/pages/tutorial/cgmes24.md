# 14. CGMES 2.4.15

Everything in this tutorial works in the same way with CGMES 2.4.15. Only the module is another one:

=== "Python"

    ```python
    --8<-- "test_cgmes24.py:imports"
    ```

=== "Java"

    ```java
    --8<-- "Cgmes24ChapterTest.java:imports"
    ```

In this chapter, `folder` is `MicroGrid/BaseCase_BC` in the
[CGMES 2.4.15 test configurations](https://www.entsoe.eu/Documents/CIM_documents/Grid_Model_CIM/TestConfigurations_packageCASv2.0.zip)
of ENTSO-E. The zip in it has Belgium, the Netherlands and the boundary, and does not have to be unpacked:

=== "Python"

    ```python
    --8<-- "test_cgmes24.py:read"
    ```

=== "Java"

    ```java
    --8<-- "Cgmes24ChapterTest.java:read"
    ```

## The mRID

CGMES 2.4.15 files usually have no `IdentifiedObject.mRID`. The mRID is in the identifier. `mrid` gives it in both
versions, so use it instead of `mRID`, which is the attribute alone:

=== "Python"

    ```python
    --8<-- "test_cgmes24.py:mrid"
    ```

=== "Java"

    ```java
    --8<-- "Cgmes24ChapterTest.java:mrid"
    ```

## Other differences

- Profiles have other keywords: the boundary is `Profiles.EQ_BD` and `Profiles.TP_BD` instead of `Profiles.EQBD`.
- Some classes and properties do not exist in both versions. A program for both can use
  [names as text](text.md).
- cimhare does not convert from one version to the other.
