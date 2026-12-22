# Before you start

The tutorial goes through cimhare with **MicroGrid**, a small model that ENTSO-E publishes to test CGMES
software: a part of Belgium, a part of the Netherlands, and the boundary between them. Choose Python or Java in any
example, and the whole site follows.

## Get the model

1. [Install](../install.md) the package for CGMES 3.0.
2. Download the
   [CGMES 3.0 test configurations](https://www.entsoe.eu/Documents/CIM_documents/Grid_Model_CIM/CGMES_ConformityAssessmentScheme_TestConfigurations_v3-0-3.zip)
   from ENTSO-E, and unpack them.
3. In the examples, `folder` is the path of `v3.0/MicroGrid/MicroGid-BaseCase` in it (written that way, without
   the second *r*). It has a folder per file sender: `MicroGrid-BE-MAS`, `MicroGrid-NL-MAS` and
   `MicroGrid-BD-MAS`, the boundary.

## How to read the examples

Results are shown as assertions. `assert len(ds.instances) == 8` in Python, or
`assertEquals(8, ds.instances().size())` in Java, says that there are 8 files. In Java these come from JUnit.

The chapters that are not written yet are covered by the
[user guide](https://github.com/jeandemanged/cimhare/blob/main/docs/user-guide.md).
