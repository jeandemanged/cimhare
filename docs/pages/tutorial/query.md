# 5. SPARQL queries

[SPARQL](https://www.w3.org/TR/sparql11-query/) is the query language of RDF, the data model behind CIM. It is a good fit
for questions about patterns: objects that are linked in a certain way, that lack something, or that you want to count by
group.

=== "Python"

    ```python
    --8<-- "test_query.py:select"
    ```

=== "Java"

    ```java
    --8<-- "QueryTest.java:select"
    ```

- **The names** are those of the profiles, written in full: `cim:ACLineSegment.r`, not `r`.
- **The prefixes** of the profiles, such as `cim` and `eu`, are declared already. So are `rdf`, `rdfs`, `xsd`, `md`,
  `dcat` and `dct`.
- **Objects come back as objects**, numbers as numbers, and enumeration values as text such as `UnitSymbol.s`.
- **The result is a copy.** Later edits do not change it.

## Follow links, group and count

A path follows links with `/`. A link can be followed in the direction that files write it, for example from the
equipment to its container, and with `^` in the other one:

=== "Python"

    ```python
    --8<-- "test_query.py:group"
    ```

=== "Java"

    ```java
    --8<-- "QueryTest.java:group"
    ```

`a cim:EnergyConsumer` alone finds nothing, as each load has a more specific class, such as `ConformLoad`.
`a/rdfs:subClassOf*` includes the subclasses.

## Yes or no

An `ASK` query has an answer instead of rows:

=== "Python"

    ```python
    --8<-- "test_query.py:ask"
    ```

=== "Java"

    ```java
    --8<-- "QueryTest.java:ask"
    ```

## Which file says it

A query sees what all files say together. `GRAPH` tells the files apart. A file has the IRI of its model, and its header
can be queried too:

=== "Python"

    ```python
    --8<-- "test_query.py:files"
    ```

=== "Java"

    ```java
    --8<-- "QueryTest.java:files"
    ```

Files that have the same model id are one graph, and a file without a header has its name as the IRI. To have one graph
for each file, ask for graphs of files. Their IRIs are the names of the files, such as `file:EQ.xml`:

=== "Python"

    ```python
    --8<-- "test_query.py:graphs"
    ```

=== "Java"

    ```java
    --8<-- "QueryTest.java:graphs"
    ```

If two files have the same name, the second one is `file:EQ.xml#2`.

## Text, IRIs and enumeration values

A result tells objects, enumeration values, other IRIs and text apart:

=== "Python"

    ```python
    --8<-- "test_query.py:types"
    ```

=== "Java"

    ```java
    --8<-- "QueryTest.java:types"
    ```

## Subclasses

The class hierarchy comes from the profiles, not from a file, so only queries that name `rdfs:subClassOf` find it:

- `?x a/rdfs:subClassOf* cim:Switch` finds all switches, also inside `GRAPH`.
- `?c rdfs:subClassOf cim:Switch` gives the direct subclasses, and `?c rdfs:subClassOf+ cim:Switch` all of them.
- `?s ?p ?o` gives what the files say, without the hierarchy. To get both, add it:
  `{ ?s ?p ?o } UNION { ?s rdfs:subClassOf ?o . BIND(rdfs:subClassOf AS ?p) }`.

## If rows are missing

SPARQL gives no error for a comparison that can never be true. Look at the warnings of the result:

=== "Python"

    ```python
    --8<-- "test_query.py:warnings"
    ```

=== "Java"

    ```java
    --8<-- "QueryTest.java:warnings"
    ```

Values have the types of the profiles, so numbers are compared with numbers. Most RDF tools do not know the profiles,
and see the values of CIM/XML as text. Queries written for them can run with text values, as above. Numbers then appear in their
shortest form, `1.5` for `1.50`, as cimhare does not keep how a file writes them.

Text functions such as `CONTAINS` and `REGEX` have no result for an object or an enumeration value, as the standard asks.
This gives a warning too: write `CONTAINS(STR(?x), "…")`.

## What is supported

| | |
| --- | --- |
| Supported | `SELECT` and `ASK` of SPARQL 1.1, with `OPTIONAL`, `UNION`, `MINUS`, `EXISTS`, subqueries, aggregates, paths, `GRAPH` and `FROM` |
| Refused with an error | `CONSTRUCT`, `DESCRIBE`, `SERVICE`, updates, functions that are not in the standard |

- **Changes** are made with [edits](edit.md), not with SPARQL updates.
- **Numbers** are compared by value: `1.50` in a file equals `1.5`, and `STR` gives `1.5`. Calculations keep all the
  digits of the model, also for `xsd:float`.
- **Times** are compared by value too. `STR` writes them without zeros at the end: `15:30:00Z` for `15:30:00.000Z`.
- **`GROUP_CONCAT`** joins values of all kinds, as if you had written `STR(?x)`. In the standard, it has no result for objects,
  enumeration values and numbers.
- **Language tags** match in any case, and `LANG` gives them in lower case.
- **A prefix with two meanings** gives a warning. If you load profiles of CGMES and the Network Codes together, both use
  `cim`, for different namespaces. Declare it in the query to choose: `PREFIX cim: <http://iec.ch/TC57/CIM100#>`.
- **Very long queries** are refused, such as tens of thousands of conditions with `||`. `IN` and `VALUES` take long
  lists.
- **Regular expressions** that would silently find something else are refused. `\w` and `\d` stand for thousands of
  characters, so `\w{1,20}` is too large; `[A-Za-z0-9_]{1,20}` is not.
- **The order** of rows is only certain with `ORDER BY`.
- **A slow query** can be given a time limit. It then fails when the time is over.

For values of many objects without conditions, [columns](columns.md) are simpler and faster.
