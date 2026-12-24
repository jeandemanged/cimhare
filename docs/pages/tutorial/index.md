# Before you start

## The tutorial uses CGMES 3.0, cimhare does not require it

An example needs a model, and a model has a version. This tutorial uses one small CGMES 3.0 model from start to
end. **What you learn applies to every profile that cimhare reads.** Only the module, and the classes that its
profiles define, change:

| Your data | Python | Java |
| --- | --- | --- |
| CGMES 2.4.15 | `from cimhare_entsoe import cgmes24` | `Cgmes24Dataset` |
| **CGMES 3.0, in this tutorial** | `from cimhare_entsoe import cgmes3` | `Cgmes3Dataset` |
| Network Codes 2.5 | `from cimhare_entsoe import nc25` | `Nc25Dataset` |
| Other profiles | `import cimhare`, with your RDFS files | `Dataset`, with your RDFS files |

[Chapter 12](cgmes24.md) shows CGMES 2.4.15, [chapter 13](network-codes.md) the Network Codes, and the end of
[chapter 1](read.md#read-with-other-profiles) other profiles.

## The model: MicroGrid

ENTSO-E publishes MicroGrid to test CGMES software. It has a part of Belgium, a part of the Netherlands, and the
boundary between them.

1. [Install](../install.md) the package `cimhare-entsoe`.
2. Download the
   [CGMES 3.0 test configurations](https://www.entsoe.eu/Documents/CIM_documents/Grid_Model_CIM/CGMES_ConformityAssessmentScheme_TestConfigurations_v3-0-3.zip)
   from ENTSO-E, and unpack them.
3. Find the folder `v3.0/MicroGrid/MicroGid-BaseCase` (written that way, without the second *r*). The examples
   call it `folder`. It contains:

| Folder | Content |
| --- | --- |
| `MicroGrid-BE-MAS` | Belgium |
| `MicroGrid-NL-MAS` | the Netherlands |
| `MicroGrid-BD-MAS` | the boundary |

## How to read the examples

- **Python or Java:** choose a tab in any example, and the other examples follow.
- **Results are assertions.** `assert len(ds.instances) == 8` in Python, or
  `assertEquals(8, ds.instances().size())` in Java, tells you that there are 8 files. You do not need these lines in
  your own code. In Java they come from JUnit.
- **`ds` is the dataset** of [chapter 1](read.md): Belgium with the boundary. Java examples usually leave out the `try`
  that opens and closes it.
- **What only one language has** is in a comment of its example.
