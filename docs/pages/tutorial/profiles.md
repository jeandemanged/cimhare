# 10. Profiles

cimhare has no CIM class built in. All it knows comes from the profiles, and you can ask them too.

## Classes and properties

=== "Python"

    ```python
    --8<-- "test_profiles.py:class"
    ```

=== "Java"

    ```java
    --8<-- "ProfilesTest.java:class"
    ```

`properties` lists the attributes and links of a class with the inherited ones, `own_properties` in Python and
`ownProperties` in Java only those it declares itself.

=== "Python"

    ```python
    --8<-- "test_profiles.py:property"
    ```

=== "Java"

    ```java
    --8<-- "ProfilesTest.java:property"
    ```

## What a profile asks for

How many values a property has depends on the profile:

=== "Python"

    ```python
    --8<-- "test_profiles.py:multiplicity"
    ```

=== "Java"

    ```java
    --8<-- "ProfilesTest.java:multiplicity"
    ```

A profile either defines the objects of a class, or adds to objects that another one defines:

=== "Python"

    ```python
    --8<-- "test_profiles.py:usage"
    ```

=== "Java"

    ```java
    --8<-- "ProfilesTest.java:usage"
    ```

## Enumerations

=== "Python"

    ```python
    --8<-- "test_profiles.py:enumeration"
    ```

=== "Java"

    ```java
    --8<-- "ProfilesTest.java:enumeration"
    ```

## Load your own profiles

Give the RDFS files, or folders with them. Together they form one **profile set**. The first import takes a moment, and
the result is cached.

From the Network Codes on, ENTSO-E also publishes a PROF file for each profile. It has the name by which data files
refer to the profile, and lists what comes with it, such as the rules to check the data. For the Network Codes, load
the PROF files too, or files cannot be matched with their profiles:

=== "Python"

    ```python
    --8<-- "test_profiles.py:prof"
    ```

=== "Java"

    ```java
    --8<-- "ProfilesTest.java:prof"
    ```

CGMES 2.4.15 and 3.0 do not need PROF files.
