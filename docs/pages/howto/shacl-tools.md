# Compare with other SHACL tools

On ENTSO-E's test models, cimhare gives the same results as [Apache Jena](https://jena.apache.org/documentation/shacl/),
except in the five cases below. Each has a rule and a piece of a CGMES 2.4.15 model that show the difference. For Jena,
the results are those of version 5.6 on the same files.

| | cimhare | Jena |
| --- | --- | --- |
| [A subclass with its own shape](#a-subclass-with-its-own-shape) | No result | 1 result, if it has the class hierarchy |
| [Values without a type](#values-without-a-type) | No result | 2 results |
| [A shape that another file switches off](#a-shape-that-another-file-switches-off) | No result | 1 result, if it gets one file at a time |
| [An empty list of classes](#an-empty-list-of-classes) | Listed as not run | 1 result |
| [A rule on the whole model](#a-rule-on-the-whole-model) | 1 result | No result |

## A subclass with its own shape

A hydro unit is a kind of generating unit. Only its own shape allows `energyConversionCapability`.

```turtle title="subclass.ttl"
--8<-- "other-tools/subclass.ttl:rule"
```

```xml title="The model"
--8<-- "other-tools/model.xml:unit"
```

- **cimhare** checks the unit with `ex:HydroGeneratingUnit` only, because the same file has a shape for that class. The
  property is allowed.
- **Jena** also checks it with `ex:GeneratingUnit` if the data contains the class hierarchy (`rdfs:subClassOf`), and reports
  the property. CGMES files do not contain it. Without it, Jena gives no result either.

ENTSO-E's files need the first: they repeat for each class what holds for it. A shape for `cim:GeneratingUnit` in a file
without one for `cim:HydroGeneratingUnit` does check hydro units.

## Values without a type

CIM/XML does not say that `120` is a number, or that a text is an address.

```turtle title="text.ttl"
--8<-- "other-tools/text.ttl:rule"
```

```xml title="The model"
--8<-- "other-tools/model.xml:header"
```

```xml title="The model"
--8<-- "other-tools/model.xml:unit"
```

- **cimhare** knows the types from the profile: `nominalP` is a `float`, and `Model.profile` an address.
- **Jena** reads both as text (`xsd:string`), and reports both. For numbers and dates, tools for CIM usually add the types
  from the profile before they validate.

## A shape that another file switches off

ENTSO-E publishes some rules in one file, and switches them off in a second one that imports it.

```turtle title="simple.ttl"
--8<-- "other-tools/simple.ttl:rule"
```

```turtle title="validation.ttl"
--8<-- "other-tools/validation.ttl:rule"
```

```xml title="The model"
--8<-- "other-tools/model.xml:control"
```

- **cimhare**, given both files, reads them together. The rule is off. With `simple.ttl` alone, it reports the terminal.
- **Jena** reports the terminal if it runs `simple.ttl` by itself. Merge the files into one graph first to avoid it.

## An empty list of classes

This rule wants the class of the terminal to be in a list that has nothing in it, so no reference can be right. ENTSO-E
has it for `cim:Measurement.Terminal`.

```turtle title="empty-list.ttl"
--8<-- "other-tools/empty-list.ttl:rule"
```

```xml title="The model"
--8<-- "other-tools/model.xml:limits"
```

- **cimhare** takes it for a mistake in the rule, and lists it in `report.not_run`.
- **Jena** reports every reference.

## A rule on the whole model

Rules that count something have no object to be about. ENTSO-E gives them a name that is not in the model as target.

```turtle title="whole-model.ttl"
--8<-- "other-tools/whole-model.ttl:rule"
```

```xml title="The model"
--8<-- "other-tools/model.xml:substation"
```

- **cimhare** runs the query, and reports "The model has only 1 substation."
- **Jena** starts from the values of `sh:path`, here `rdf:type`. The target has none, so it does not run the query.
