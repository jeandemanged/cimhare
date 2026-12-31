# SPDX-FileCopyrightText: 2026 Damien Jeandemange <damien.jeandemange@gmail.com>
# SPDX-License-Identifier: Apache-2.0

"""Read, query, validate, edit and write IEC CIM models (CGMES, NC and any other profile with RDFS files).

    import cimhare

    cgmes = cimhare.load_profiles("CGMES/RDFS")
    ds = cimhare.read("grid.zip", "boundary/", profiles=cgmes)
    C = cgmes.classes

    for region in ds.objects(C.GeographicalRegion):
        for sub in region.Regions:
            for station in sub.Substations:
                print(region.name, station.name, len(station.VoltageLevels))

    lines = ds.objects(C.ACLineSegment)
    t = lines.columns("name", "r", "x")
    lines.set("r", t["r"] * 1.1)
    ds.write("out/")

Names
-----
A name is text, or a constant from `ProfileSet.classes` such as `C.ACLineSegment` and
`C.ACLineSegment.r`. Constants fail at once if they are misspelled. As text:

Classes: `"ACLineSegment"` or the full IRI. If two classes of the profile set have the same local
name, only the IRI works, and the error lists them.

Properties: the part after the dot (`"r"`, `"Terminals"`), the qualified name
(`"ACLineSegment.r"`) or the full IRI. Inherited ones count. An unknown name raises
`AttributeError` on objects and `KeyError` elsewhere, with similar names in the message.

Paths, only where the documentation says so: associations separated by `/`, such as
`"Region/Region/name"`.

Threads
-------
Any number of threads can read one dataset. An edit waits for running calls, and calls wait for a
running edit. Each call sees one state; between two calls there can be an edit. Reading files,
writing files and columns run without the GIL.
"""

from collections.abc import Iterator, Mapping, Sequence
from os import PathLike
from types import TracebackType
import builtins
import datetime
from collections.abc import Callable
from typing import Any, ClassVar, Literal, NoReturn, Self, final, overload

from typing_extensions import TypeVar, disjoint_base

import numpy as np
import numpy.typing as npt
import pyarrow  # type: ignore[import-untyped, import-not-found, unused-ignore]  # optional, untyped

__version__: str

type Path = str | PathLike[str]
type Scalar = float | int | bool | str | LangStr | Invalid | Compound
"""Value of an attribute.

Float and Decimal: `float`. Integer: `int`. Boolean: `bool`. Enumeration: `str`, the local name of
the literal, such as `"PhaseCode.ABC"`. Dates, durations and IRIs: `str`, as in the file.
"""

# --- profiles

def load_profiles(*sources: Path, name: str | None = None, cache: bool = True) -> ProfileSet:
    """Imports RDFS files, or all `.rdf` files of directories, as one profile set.

    `name` is only a label for messages; by default it is the first path.

    The result is cached in the user's cache directory, keyed by the content of the files and the
    version of cimhare. `cache=False` neither reads nor writes it.
    """

@final
class ProfileSet:
    """Profiles imported together. Immutable."""

    @property
    def name(self) -> str:
        """Label for messages: the `name` given to `load_profiles`, or the first path."""
    @property
    def diagnostics(self) -> list[str]:
        """Quirks of the RDFS files that were repaired."""
    @property
    def profiles(self) -> list[Profile]:
        """The profiles of the set, such as EQ, SSH, TP."""
    @property
    def classes(self) -> Classes:
        """Constants for all classes and their properties."""
    def class_info(self, name: ClassName) -> ClassInfo:
        """Describes a class and its properties, given by local name, IRI or constant."""
    @property
    def class_infos(self) -> list[ClassInfo]:
        """All classes, described."""
    def profile(self, name: str) -> Profile:
        """A profile by URI, or by keyword (`EQ`) if one profile has it."""
    @property
    def enumerations(self) -> list[EnumInfo]:
        """All enumerations, described."""
    def enumeration(self, name: str) -> EnumInfo:
        """By local name or IRI."""

@final
class Classes:
    """Constants for the classes of a profile set, by local name:

        C = cgmes.classes
        C.ACLineSegment             # a class
        C.ACLineSegment.r           # a property, also inherited: C.ACLineSegment.name
        C.Substation.Region / C.SubGeographicalRegion.name      # a path

    An unknown name raises `AttributeError`. Tab completion lists the names.
    """

    def __getattr__(self, name: str, /) -> ClassRef:
        """The class of this local name, such as `ACLineSegment`."""
    def __getitem__(self, name: str, /) -> ClassRef:
        """Also takes an IRI."""
    def __contains__(self, name: object, /) -> bool:
        """Whether the profile set has a class of this name or IRI."""
    def __iter__(self) -> Iterator[ClassRef]:
        """All classes, as constants."""
    def __len__(self) -> int:
        """Number of classes."""
    def __dir__(self) -> list[str]: ...

@final
class ClassRef:
    """A class as a constant. Its attributes are the properties of the class and nothing else;
    `str()` gives the name, and `ProfileSet.class_info` describes it."""

    def __getattr__(self, name: str, /) -> PropertyRef:
        """A property of the class, also an inherited one, by short name: `C.ACLineSegment.r`."""
    def __getitem__(self, name: str, /) -> PropertyRef:
        """A property by any form of its name, also an IRI."""
    def __dir__(self) -> list[str]: ...
    def __str__(self) -> str: ...
    def __hash__(self) -> int: ...
    def __eq__(self, other: object, /) -> bool: ...

@final
class PropertyRef:
    """A property, or a path of several, as a constant. `str()` gives the qualified name, such as
    `"IdentifiedObject.name"`; `/` makes a path."""

    def __truediv__(self, other: PropertyRef | str, /) -> PropertyRef:
        """A path: this property, then `other` on its target."""
    def __rtruediv__(self, other: str, /) -> PropertyRef:
        """A path: the property named `other`, then this one on its target."""
    def __str__(self) -> str: ...
    def __hash__(self) -> int: ...
    def __eq__(self, other: object, /) -> bool: ...

type ClassName = str | ClassRef
type PropertyName = str | PropertyRef

@final
class Profile:
    """One profile of a set, such as EQ."""

    @property
    def keyword(self) -> str | None:
        """Short name, such as `EQ`; None if the files give none."""
    @property
    def title(self) -> str:
        """Name, such as `Equipment`."""
    @property
    def version(self) -> str | None:
        """Version as the RDFS files give it, such as `3.0.0`."""
    @property
    def uris(self) -> list[str]:
        """The URIs that model headers use to name the profile, its own first."""
    @property
    def iri(self) -> str:
        """The name model headers use; empty if it has none."""
    @property
    def identifier(self) -> str | None:
        """Identifier from the PROF description, if loaded."""
    @property
    def description(self) -> str | None:
        """Description from the PROF description, if loaded."""
    @property
    def prior_version(self) -> str | None:
        """The IRI of the version before."""
    @property
    def fields(self) -> list[tuple[str, str]]:
        """Other descriptive statements: (predicate IRI, value)."""
    @property
    def resources(self) -> list[ResourceInfo]:
        """Its resources: vocabulary, constraints, specification..."""
    def resources_with(self, role: Role) -> list[ResourceInfo]:
        """Its resources that have the role, such as `Role.CONSTRAINTS`."""
    @property
    def vocabularies(self) -> list[ResourceInfo]:
        """Its vocabularies, which give its classes: usually one; empty if its RDFS is not loaded."""
    @property
    def classes(self) -> list[ClassInfo]:
        """Classes it mentions."""
    def usage(self, class_info: ClassInfo) -> ClassUsage | None:
        """How it uses a class, or `None` if it does not mention it."""

@final
class ResourceInfo:
    """A resource of one or more profiles: a vocabulary, constraints, a specification..."""

    @property
    def iri(self) -> str:
        """IRI of the resource."""
    @property
    def role(self) -> Role:
        """What it is for; `Role.OTHER` for a role cimhare does not know, see `role_iri`."""
    @property
    def role_iri(self) -> str | None:
        """The IRI of its role, also one cimhare does not know."""
    @property
    def artifacts(self) -> list[str]:
        """Where its files are, as written: URLs that cimhare does not fetch."""
    @property
    def format(self) -> str | None:
        """Media type."""
    @property
    def conforms_to(self) -> list[str]:
        """IRIs of the standards it conforms to."""
    @property
    def label(self) -> str | None:
        """Name, as the PROF files give it."""
    @property
    def description(self) -> str | None:
        """Description, as the PROF files give it."""
    @property
    def profiles(self) -> list[Profile]:
        """The profiles that list it."""

@final
class Role:
    """What a resource of a profile is for, after the W3C Profiles Vocabulary."""

    VOCABULARY: ClassVar[Role]
    CONSTRAINTS: ClassVar[Role]
    VALIDATION: ClassVar[Role]
    SPECIFICATION: ClassVar[Role]
    GUIDANCE: ClassVar[Role]
    SCHEMA: ClassVar[Role]
    EXAMPLE: ClassVar[Role]
    MAPPING: ClassVar[Role]
    OTHER: ClassVar[Role]

@final
class ClassUsage:
    """How a profile uses a class."""

    CONCRETE: ClassVar[ClassUsage]
    """Files define objects of this class."""
    EXTENDED: ClassVar[ClassUsage]
    """Files add properties to objects defined in another profile."""
    ABSTRACT: ClassVar[ClassUsage]
    """Only a superclass or a reference target."""

@final
class ValueType:
    """Kind of the values of a property."""

    FLOAT: ClassVar[ValueType]
    INTEGER: ClassVar[ValueType]
    BOOLEAN: ClassVar[ValueType]
    TEXT: ClassVar[ValueType]
    """Also dates, durations and IRIs."""
    ENUMERATION: ClassVar[ValueType]
    OBJECT: ClassVar[ValueType]
    """The property is an association."""
    COMPOUND: ClassVar[ValueType]

@final
class Multiplicity:
    """Number of values allowed in one profile."""

    @property
    def min(self) -> int:
        """Least number of values."""
    @property
    def max(self) -> int | None:
        """`None` if unbounded."""
    @property
    def is_mandatory(self) -> bool:
        """Whether `min` is at least 1."""
    @property
    def is_many(self) -> bool:
        """Whether more than one value is allowed."""

@final
class ClassInfo:
    """A class of the profile set: a type of objects, or of compound values."""

    @property
    def name(self) -> str:
        """Local name, such as `ACLineSegment`."""
    @property
    def iri(self) -> str:
        """Full IRI."""
    @property
    def documentation(self) -> str | None:
        """Description from the RDFS files. It is HTML, for example with `<sub>`."""
    @property
    def stereotypes(self) -> list[str]:
        """Those cimhare does not interpret, such as `European`."""
    @property
    def superclasses(self) -> list[ClassInfo]:
        """All superclasses, nearest first."""
    @property
    def direct_superclasses(self) -> list[ClassInfo]:
        """The superclasses one level up: one, or none for a root class, in the published profiles."""
    @property
    def subclasses(self) -> list[ClassInfo]:
        """All subclasses, at any depth."""
    @property
    def direct_subclasses(self) -> list[ClassInfo]:
        """The subclasses one level down."""
    def is_a(self, other: ClassInfo) -> bool:
        """Whether it is `other` or one of its subclasses."""
    @property
    def properties(self) -> list[PropertyInfo]:
        """Attributes and associations, with inherited ones."""
    @property
    def own_properties(self) -> list[PropertyInfo]:
        """Attributes and associations it declares itself."""
    @property
    def is_compound(self) -> bool:
        """Whether it is a type of values and not of objects."""
    @property
    def profiles(self) -> list[Profile]:
        """The profiles that mention it."""
    # last: the name hides the builtin in the rest of the class
    def property(self, name: str) -> PropertyInfo:
        """Also an inherited one, by short name, local name or IRI."""

@final
class PropertyInfo:
    """An attribute or an end of an association, of a class of the profile set."""

    @property
    def name(self) -> str:
        """Short name, such as `r`."""
    @property
    def iri(self) -> str:
        """Full IRI."""
    @property
    def documentation(self) -> str | None:
        """Description from the RDFS files. It is HTML, for example with `<sub>`."""
    @property
    def stereotypes(self) -> list[str]:
        """Those cimhare does not interpret, such as `European`."""
    @property
    def declaring_class(self) -> ClassInfo:
        """The class that declares it; subclasses inherit it."""
    @property
    def type(self) -> str:
        """`"Float"`, `"String"`, … or the name of the enumeration, compound or target class."""
    @property
    def value_type(self) -> ValueType:
        """Kind of its values."""
    @property
    def is_association(self) -> bool:
        """Whether its values are objects."""
    @property
    def is_many(self) -> bool:
        """Whether objects return a list."""
    @property
    def is_exchanged(self) -> bool:
        """`False` for the end of an association that files do not write."""
    @property
    def unit(self) -> str | None:
        """Such as `"kV"`."""
    @property
    def enumeration(self) -> EnumInfo | None:
        """The enumeration of its values, for an enumeration attribute."""
    @property
    def target(self) -> ClassInfo | None:
        """Target class of an association, or class of a compound."""
    @property
    def inverse(self) -> PropertyInfo | None:
        """The other end of an association."""
    @property
    def profiles(self) -> list[Profile]:
        """The profiles that include it."""
    def multiplicity(self, profile: Profile) -> Multiplicity | None:
        """In one profile; `None` if that profile does not include it."""

@final
class EnumInfo:
    """An enumeration of the profile set, such as `UnitSymbol`."""

    @property
    def name(self) -> str:
        """Local name, such as `UnitSymbol`."""
    @property
    def iri(self) -> str:
        """Full IRI."""
    @property
    def documentation(self) -> str | None:
        """Description from the RDFS files. It is HTML, for example with `<sub>`."""
    @property
    def literals(self) -> list[LiteralInfo]:
        """In the order of the RDFS files."""

@final
class LiteralInfo:
    """A value of an enumeration, such as `UnitSymbol.kV`."""

    @property
    def name(self) -> str:
        """Without the enumeration, such as `kV` or `s`."""
    @property
    def iri(self) -> str:
        """Full IRI, such as `…#UnitSymbol.kV`."""
    @property
    def documentation(self) -> str | None:
        """Description from the RDFS files. It is HTML, for example with `<sub>`."""
    @property
    def enumeration(self) -> EnumInfo:
        """The enumeration it belongs to."""

# --- reading

def read(
    *inputs: Path | bytes,
    profiles: ProfileSet | Sequence[ProfileSet],
    strict: bool = False,
    namespace_aliases: Mapping[str, str] | None = None,
    threads: int = 0,
    to: Path | Sequence[Path] | None = None,
    on_conflict: Literal["error", "ignore"] = "error",
) -> Dataset:
    """Reads files, zips (also nested) and directories into one dataset. `bytes` are a model or a zip,
    and get the names `input-1`, `input-2`, and so on.

    With several profile sets, the headers decide which one is used. Mistakes in the files are
    repaired and listed in `Dataset.warnings`; with `strict=True` the first one raises `ReadError`.

    `namespace_aliases` maps wrong namespaces to the right ones. `threads=0` means one per core.

    A `.chb` file, written by `Dataset.write`, holds a whole dataset in the binary format: it opens
    only with the profiles it was written with, and other files given with it are added to it.

    Difference models among the files are applied to the others, whatever the order they are given in.
    `to` and `on_conflict` are for them: see `Dataset.apply`.
    """

@disjoint_base
class Dataset:
    """A model in memory. Made with `read`. Generated packages subclass it."""

    def __new__(cls, other: Dataset) -> Self:
        """The same dataset, for a generated package."""
    def _set_types(self, types: dict[str, type[Object]]) -> None:
        """For generated packages: the class of each class IRI, for every object returned from now on."""
    def _create(
        self, class_iri: str, iri: str | None, instance: Instance | None, mrid: str | None
    ) -> Object:
        """For generated packages: creates an object, with its mRID if the IRI of that property is given."""

    @property
    def profiles(self) -> ProfileSet:
        """The profile set the dataset was read with."""
    @property
    def warnings(self) -> list[ReadWarning]:
        """What was repaired or looked odd, in input order."""
    @property
    def instances(self) -> list[Instance]:
        """The files, in load order."""
    def instance(self, profile: str) -> Instance:
        """The only file with a profile, by keyword (`EQ`) or URI. `KeyError` if there is none, `ValueError` with
        their names if there are several: use `instances_of` then."""
    def instances_of(self, profile: str) -> list[Instance]:
        """The files with a profile, by keyword (`EQ`) or URI, in load order. A file can have several profiles."""

    def add(
        self,
        *inputs: Path | bytes,
        strict: bool = False,
        threads: int = 0,
        record: bool = False,
        to: Path | Sequence[Path] | None = None,
        on_conflict: Literal["error", "ignore"] = "error",
        message: str | None = None,
    ) -> None:
        """Reads more files, for example SV for a loaded grid. Objects in use stay valid.

        If it fails, the dataset is unchanged. With `record=True` and a checkpoint held, the files are
        one commit, which `undo` removes. Otherwise a load is not a change: it cannot be undone, and
        commits from before it can no longer undo the adding of files.

        Difference models among the files are applied to the whole dataset, as `apply` does, in a commit
        of their own. `message` is for both commits.
        """
    def apply(
        self,
        *inputs: Path | bytes,
        to: Path | Sequence[Path] | None = None,
        on_conflict: Literal["error", "ignore"] = "error",
        message: str | None = None,
    ) -> Applied:
        """Applies difference models (`dm:DifferenceModel`, `dcatcim:DifferenceSet`), as one commit.

            ds = cgmes3.read("NL_EQ.xml", "BD.xml")
            ds.apply("NL_EQ_diff.xml")

        The order of the files does not matter: a difference comes after those that it supersedes or
        depends on. Each changes the files whose model it supersedes, or those that `to` names, by their
        name or model id. If it changes one file, that takes its model id and header.

        A difference that does not fit raises `DifferenceError`, for example because it removes a value
        that is not there. With `on_conflict="ignore"` it is applied as far as possible, and what it adds
        replaces what is there. If the call fails, the dataset is unchanged.

        References to objects that the difference removes stay, see `unresolved`.
        """

    # objects

    def __getitem__(self, iri: str, /) -> Object:
        """The object with an identifier: `_x`, `#_x` and `urn:uuid:x` all work.

        Also gives objects that are only referred to, see `Object.is_resolved`.
        """
    def get(self, iri: str) -> Object | None:
        """The object with an identifier, as `ds[iri]`, or None if no file mentions it."""
    def __contains__(self, iri: str, /) -> bool:
        """Whether some file mentions the identifier."""
    __iter__: None  # use `objects`
    def __len__(self) -> int:
        """Number of objects that some file describes."""
    def objects(self, class_name: ClassName | None = None) -> Objects:
        """Objects of a class and its subclasses, in load order. Without a class all objects, in an
        order without meaning that is the same each time."""

    # checks

    @property
    def unresolved(self) -> Objects:
        """Objects that are referred to, but that no file describes."""
    @property
    def undefined(self) -> Objects:
        """Objects that files add to (`rdf:about`), but that none defines, for example because the EQ is
        not loaded."""
    def conflicts(self) -> list[Conflict]:
        """Values on which files disagree. Goes through the whole dataset."""

    # changes

    def create(
        self,
        class_name: ClassName,
        values: Mapping[PropertyName, Any] | None = None,
        *,
        iri: str | None = None,
        instance: Instance | None = None,
    ) -> Object:
        """Creates an object, with a new `urn:uuid:` unless `iri` is given:

            sub = ds.create("Substation", {"name": "North", "Region": region})

        It goes to the file whose profile defines the class. If several could take it, `EditError`
        says which, and `instance` chooses. Missing mandatory properties are not checked.
        """
    def delete(self, *objects: Object, cascade: bool = False, dry_run: bool = False) -> Deletion:
        """Deletes objects from all files, and says what that did.

        References to them that are optional are removed. Objects that need them, through a mandatory
        reference, refuse the deletion (`DeleteRefused`), or with `cascade=True` are deleted too, and so
        on. Containment is not followed: deleting a substation leaves its equipment.

        `dry_run=True` changes nothing and says what would happen. In a block, objects that need each
        other can be deleted in any order; the result then describes the dataset before the block.
        """
    def remove(self, instance: Instance) -> None:
        """Removes a file from the dataset with all that it says, for example to replace the SSH of one
        hour by the next. The file on disk is not touched.

            ds.remove(ds.instance("SSH"))
            ds.add("next_hour_SSH.xml")

        Objects that only this file describes are gone. The others keep what the other files say. Links
        to objects that are gone stay, and those are in `unresolved` until another file describes them.

        It is a change like any other: one commit, or part of the `edit` block.
        """
    def new_file(
        self,
        profiles: str | Sequence[str],
        *,
        name: str | None = None,
        id: str | None = None,
        depends_on: Sequence[str] | None = None,
        supersedes: Sequence[str] | None = None,
        scenario_time: str | None = None,
        version: str | None = None,
        description: str | None = None,
        modeling_authority_set: str | None = None,
    ) -> Instance:
        """Adds an empty file with a header, for example an SSH file. `profiles` are keywords, such as
        `"SSH"`. `depends_on` names the models it needs, which do not have to be loaded.

            ssh = ds.new_file("SSH", depends_on=[eq_model_id])
            load = ssh.describe("_8fdc…", "EnergyConsumer")
            load.p = 10.0

        It is added at once, also in a block.
        """

    def edit(self, message: str | None = None) -> Edit:
        """Groups changes. All are applied at the end of the block, or none if it raises:

            with ds.edit("New impedance of line L1"):
                line.r = 0.1
                line.x = 0.2

        The block is one commit of the journal, with the message.

        It applies to changes of this thread. Inside the block, reads still give the old values, and an
        object created in it raises `UnresolvedError` until the end, except that `add` works on its
        associations with several targets. Without a block, each change is
        of its own. A change that is refused raises at once, except what the rest of the block can make
        right: a deletion that others refuse, or a mandatory link that is removed. Those raise at the
        end. Blocks of one thread cannot be nested (`RuntimeError`).
        """

    # journal

    def checkpoint(self, label: str | None = None) -> Checkpoint:
        """A position in the journal, like a git tag. Commits are recorded from the oldest checkpoint
        held on; without one, nothing is recorded and editing costs nothing more.

            cp = ds.checkpoint("loaded")
            ...
            ds.changes(since=cp)     # net effect
            ds.undo_to(cp)
        """
    @property
    def checkpoints(self) -> list[Checkpoint]:
        """The checkpoints held, oldest first."""
    def history(self, since: Checkpoint | None = None) -> list[Commit]:
        """The commits since the checkpoint, or since the oldest one held, oldest first, like git log.
        Undone commits are not in it."""
    def changes(self, since: Checkpoint | None = None) -> Changes:
        """The net effect since the checkpoint, or since the oldest one held: values set several times
        give one change, from the first old value to the last new one; an object created and deleted
        gives nothing. Creations come first, then values and links, then deletions. If the checkpoint
        is ahead, after an undo, the changes lead from it to the state now."""
    def undo(self) -> bool:
        """Moves back one commit, as `git reset`. False if there is none: undo stops at the oldest
        checkpoint held. Undoing a deletion brings back the same objects; `Object` handles work again.
        """
    def redo(self) -> bool:
        """Moves forward one undone commit. A new change after an undo drops the undone commits, and
        checkpoints that need them become invalid. False if there is nothing to redo."""
    def undo_to(self, checkpoint: Checkpoint) -> None:
        """Moves back, or forward, to the checkpoint."""
    def subscribe(self, callback: Callable[[Changes], None]) -> Subscription:
        """Calls `callback(changes)` after each commit, undo and redo, until `close()`; also without a
        checkpoint.

        It is called with no lock held, so it can read and change the dataset. Its changes are
        delivered after the current ones have reached every listener. Calls come one at a time, from the
        thread that made the change, or from one that is delivering. An exception does not undo the
        commit: it goes to `sys.unraisablehook`.
        """

    # querying

    def query(
        self,
        text: str,
        *,
        instances: Sequence[Instance] | None = None,
        timeout: float | None = None,
        values: Literal["typed", "text"] = "typed",
        graphs: Literal["models", "files"] = "models",
    ) -> QueryResult:
        """Runs a SPARQL query, `SELECT` or `ASK`:

            for line, r in ds.query("SELECT ?line ?r { ?line cim:ACLineSegment.r ?r FILTER(?r > 1) }"):
                print(line.name, r)

        The prefixes of the profiles (`cim`, `eu`, …) are declared, and `rdf`, `rdfs`, `xsd`, `md`, `dcat` and `dct`.
        The query sees what all files say together; `GRAPH ?file { … }` takes one file, by the IRI of its
        model. With `graphs="files"` it is one file by its name as an IRI, such as `file:EQ.xml`, see
        `Instance.graph_name`. `instances` limits the query to some files.

        Values have the types of the profiles, so `?r = 1` works and `?r = "1"` is never true. With
        `values="text"` all are text, for queries written for stores that do not know the profiles.

        `timeout` is in seconds: `QueryTimeout`. A query that is not valid, or not supported (`CONSTRUCT`,
        `DESCRIBE`, `SERVICE`, updates), raises `QueryError`. Look at `warnings` if rows are missing.
        In an `edit` block it sees the dataset as it was before.
        """
    def validate(
        self,
        shapes: Shapes,
        *,
        instances: Sequence[Instance] | None = None,
        scope: Literal["instance", "together"] | None = None,
        severity: Literal["Violation", "Warning", "Info"] | None = None,
        limit: int | None = None,
        timeout: float | None = None,
        threads: int = 0,
    ) -> Report:
        """Checks the dataset with SHACL shapes, see `load_shapes`:

            report = ds.validate(cimhare.load_shapes("CGMES/SHACL"))
            for r in report.results:
                print(r.severity, r.iri, r.property, r.message)

        Each shape file runs on what it is for, by its name and the headers of the files: those of a profile on
        each file with that profile, those across profiles on the files of each operator and on the merged model.
        `Report.runs` has what ran. `scope` runs all shapes on each file by itself (`"instance"`), or on all files
        together, instead. `instances` limits it to some files, as if the others were not loaded.

        `severity` leaves out shapes that are less serious: they do not run, and do not matter for
        `Report.conforms`. `limit` stops each shape after that many results, on all files together:
        `Report.not_run` has those with more.

        `timeout` is in seconds, for each SPARQL query in a shape, on what it runs on: one that takes longer is in
        `Report.not_run`.

        In an `edit` block it sees the dataset as it was before.
        """

    # writing

    def to_arrow(self, path: Path) -> list[Path]:
        """Writes one Arrow IPC file per class with objects into a directory, made if needed:
        `ACLineSegment.arrow`, … with the columns of `Objects.to_arrow` for the objects of exactly that
        class. Never overwrites a file (`FileExistsError`). Returns the paths."""
    def write(
        self,
        path: Path,
        *,
        format: Literal["cimxml", "turtle", "trig", "binary"] = "cimxml",
        canonical: bool = False,
        instances: Sequence[Instance] | None = None,
        profiles: Sequence[str] | None = None,
        headers: Literal["auto", "new", "keep"] = "auto",
        check: Literal["warn", "error", "off"] = "warn",
    ) -> WriteReport:
        """Writes one file per instance into a directory, or into a zip if `path` ends in `.zip`.

            report = ds.write("out/", profiles=["SSH", "SV"])

        `format` is that of the files: CIM/XML, Turtle, or TriG with one named graph per file, named by
        its model id. `instances` and `profiles` (keywords) choose the files; with neither, all. The
        files look like their sources. With `canonical=True` the same content always gives the same bytes. Existing
        files are never overwritten: `FileExistsError`.

        Headers: with `"auto"`, a file changed since it was read or written gets a new id, `created`
        now, `Supersedes` the old id and its version plus one; `DependentOn` follows the new ids of
        files written with it. `"new"` renews every file written, `"keep"` none. The new headers stay
        in the dataset, as one commit that `undo` takes back.

        References that neither the file nor a file it depends on defines are in `report.missing`;
        with `check="error"` nothing is written and `WriteError` has them in `.missing`.

        With `format="binary"`, or if `path` ends in `.chb`, the whole dataset goes into one file in the binary format of
        cimhare, for caching: about ten times faster to read than CIM/XML, but only cimhare reads it,
        with the same profiles. It is a copy, not a new model: headers stay as they are, the other
        options do not apply, and the report lists no files. The journal is not saved.
        """
    def write_differences(
        self,
        path: Path,
        *,
        since: Checkpoint | None = None,
        base: Dataset | None = None,
        canonical: bool = False,
        instances: Sequence[Instance] | None = None,
        profiles: Sequence[str] | None = None,
        check: Literal["warn", "error", "off"] = "warn",
    ) -> WriteReport:
        """Writes a CIM/XML difference model for each file that changed since a checkpoint, or that is not
        the same as in another dataset with the same profiles:

            before = ds.checkpoint()
            line.r = 0.5
            ds.write_differences("out/", since=before)

            old, new = cgmes3.read("SSH_0830.xml"), cgmes3.read("SSH_0930.xml")
            new.write_differences("out/", base=old)

        They are of the kind `dm:DifferenceModel`, or `dcatcim:DifferenceSet` for the Network Codes. `EQ.xml`
        gives `EQ_diff.xml`, in a directory, or in a zip if `path` ends in `.zip`. Files whose data is the
        same are left out. `apply` and `read` take the files.

        Each difference supersedes the model that it starts from, which must be as it was read or written.
        It has the id and header of the file, so that applying it gives exactly that model. A file that
        changed since it was read or written gets a new header first, as with `write`. That is a change
        like any other: after `undo_to`, it drops the undone changes and the checkpoints among them, also
        `since`.

        A file added or removed since the checkpoint, or that only one dataset has, raises `WriteError`,
        unless `instances` or `profiles` leave it out. With `base`, files are paired by their profiles and
        modeling authority set; for `instances` the profiles are enough if only one file of `base` has them.
        `base` is never changed.

        `canonical` and `check` are as for `write`; `check` is about the whole files.
        """

@final
class WriteReport:
    """What a write did."""

    @property
    def files(self) -> list[Written]:
        """The files written, in order."""
    @property
    def missing(self) -> list[tuple[Instance, Object, str, Object]]:
        """(file, object, property, target) of references that neither the file nor a file it depends
        on defines."""
    @property
    def not_loaded(self) -> list[str]:
        """Model ids that files written depend on but no loaded file has; references that could be in
        them are not reported."""
    @property
    def stale(self) -> list[Instance]:
        """Files not written that name a model by an id it no longer has."""

@final
class Written:
    """One file a write made."""

    @property
    def instance(self) -> Instance:
        """The file of the dataset."""
    @property
    def name(self) -> str:
        """Name of the file written, in the directory or zip."""
    @property
    def id(self) -> str | None:
        """Model id written; None without a header."""
    @property
    def supersedes(self) -> str | None:
        """The model id it replaces, if it got a new header."""
    @property
    def new_header(self) -> bool:
        """Whether it got a new header: new id, `created`, `Supersedes`."""

@final
class Edit:
    """A block of changes, made by `Dataset.edit`: `with ds.edit("message"): ...`."""

    def __enter__(self) -> Edit:
        """Starts the block."""
    def __exit__(
        self,
        exc_type: type[BaseException] | None,
        exc: BaseException | None,
        traceback: TracebackType | None,
    ) -> None:
        """Applies the changes of the block as one commit, or none if it raises."""

@final
class Instance:
    """One file of a dataset."""

    @property
    def name(self) -> str:
        """Path of the file, for a file in a zip `grid.zip/EQ.xml`."""
    def graph_name(self, graphs: Literal["models", "files"] = "models") -> Iri:
        """Name of the named graph that the file is in, for `Dataset.query`: the IRI of its model, or its name
        as an IRI, such as `file:EQ.xml`, if it has none or with `graphs="files"`."""
    @property
    def is_removed(self) -> bool:
        """Whether the file is no longer in the dataset, after `Dataset.remove`. It keeps its name and
        header, but changing or writing it is an error."""
    @property
    def profiles(self) -> list[Profile]:
        """The profiles of the file, from its header, or chosen by its content."""
    @property
    def header(self) -> Header | None:
        """The model header; None if the file has none."""
    def describe(self, iri: str, class_name: ClassName) -> Object:
        """Adds an object to this file without defining it (`rdf:about`), as SSH adds to what EQ
        defines. Works when the file that defines it is not loaded. The profiles of the file must have
        the class, and it must agree with what other files say."""

@final
class Header:
    """Model header, with text as in the file. Setting a field changes the file, which then gets a new
    header when written; the journal records it. `id` and `created` are the writer's."""

    @property
    def id(self) -> str:
        """Model id, such as `urn:uuid:…`."""
    @property
    def created(self) -> str | None:
        """When the model was made, as in the file."""
    @property
    def scenario_time(self) -> str | None:
        """The time the model is for, as in the file."""
    @scenario_time.setter
    def scenario_time(self, value: str | None) -> None: ...
    @property
    def version(self) -> str | None:
        """Version of the model, as in the file."""
    @version.setter
    def version(self, value: str | None) -> None: ...
    @property
    def description(self) -> str | None:
        """Description of the model."""
    @description.setter
    def description(self, value: str | None) -> None: ...
    @property
    def modeling_authority_set(self) -> str | None:
        """IRI of the modelling authority."""
    @modeling_authority_set.setter
    def modeling_authority_set(self, value: str | None) -> None: ...
    @property
    def profiles(self) -> list[str]:
        """URIs of the profiles the file conforms to."""
    @property
    def dependent_on(self) -> list[str]:
        """Model ids of the models it needs."""
    @dependent_on.setter
    def dependent_on(self, value: list[str]) -> None: ...
    @property
    def supersedes(self) -> list[str]:
        """Model ids of the models it replaces."""
    @supersedes.setter
    def supersedes(self, value: list[str]) -> None: ...

# --- objects

@disjoint_base
class Object:
    """An object of a dataset. Light: it only knows its dataset. Generated packages
    subclass it.

    Properties of the class are Python attributes:

        line.r                  # a value, or None if no file gives one
        line.r = 0.15           # edit
        del line.r              # remove
        line.BaseVoltage        # Object or None
        line.BaseVoltage = bv   # link; None or del removes it
        line.Terminals          # Targets, as the profiles allow several; works in both directions.
                                # The order has no meaning, but is the same each time
        line.Terminals.add(t)   # also from this side, which files do not write
        line.Terminals = [a, b] # these and no others

    Where an association allows one object, a new link replaces the old one, on both sides: a terminal
    added to a line leaves its old one. Removing a mandatory link raises `EditError`, unless the same
    block replaces it or deletes the object.

    Whether an association gives one object or several depends on the profiles only, never on the
    data. If files disagree on a value, the first in load order counts; see `Dataset.conflicts`.

    The members below are the only names that are not from the profiles, and no published profile has a
    property with one of these names. `obj["ACLineSegment.r"]` works like `obj.r` and takes any
    form of the name.

    Two are equal if they are the same object of the same dataset. They can be dictionary keys.
    """

    def __new__(cls, other: Object) -> Self:
        """The same object, as a generated class: `ACLineSegment(obj)`."""
    @property
    def iri(self) -> str:
        """`urn:uuid:…` for UUIDs, otherwise the identifier as written, without `#`."""
    @property
    def mrid(self) -> str:
        """The CIM mRID: the `IdentifiedObject.mRID` value if a file gives one, otherwise the
        identifier without `urn:uuid:` and a leading `_`. CGMES 2.4.15 files usually carry the mRID
        only in `rdf:ID`, as `_` and the mRID. In typed classes, `mRID` is the attribute alone."""
    @property
    def class_name(self) -> str | None:
        """Most specific class. `None` if no file describes the object, or if the profiles do not have
        the class."""
    @property
    def class_info(self) -> ClassInfo | None:
        """Description of that class. `None` where `class_name` is."""
    @property
    def is_resolved(self) -> bool:
        """Whether some file describes the object. Reading a property of one that is not resolved
        raises `UnresolvedError`."""
    @property
    def instances(self) -> list[Instance]:
        """The files that describe the object."""

    def __getattr__(self, name: str, /) -> Any:
        """A property of the class: a value, an `Object`, `Targets`, or None if no file gives it."""
    def __setattr__(self, name: str, value: Any, /) -> None:
        """Sets a property: one commit, or part of the `edit` block."""
    def __delattr__(self, name: str, /) -> None:
        """Removes a property: one commit, or part of the `edit` block."""
    def __getitem__(self, name: PropertyName, /) -> Any:
        """A property by any form of its name: `obj["ACLineSegment.r"]`, `obj[C.ACLineSegment.r]`."""
    def __setitem__(self, name: PropertyName, value: Any, /) -> None:
        """Sets a property by any form of its name."""
    def __delitem__(self, name: PropertyName, /) -> None:
        """Removes a property by any form of its name."""
    def __dir__(self) -> list[str]:
        """Includes the properties of the class, so that tab completion finds them."""
    def __hash__(self) -> int: ...
    def __eq__(self, other: object, /) -> bool: ...

    def is_a(self, class_name: ClassName) -> bool:
        """Whether the class is this one or a subclass of it."""
    def get_all(self, name: PropertyName) -> list[tuple[Instance, Any]]:
        """Every value of an attribute, or target of an association in either direction, with the file that gives
        it. Also those that a file has too many of, such as a second `TieFlow.Terminal`."""
    def set_in(self, instance: Instance, name: PropertyName, value: Scalar) -> None:
        """Sets a property in a given file, if `obj.name = value` cannot choose one. The file does not have
        to describe the object yet. For associations with several targets, use `add`."""
    def to_dict(self) -> dict[str, Any]:
        """Everything the files say, in one call: short names to values, associations as written to
        `Object`, and undeclared properties under their IRI. Several different values give a list,
        and so does an association that allows several."""
    def referrers(self) -> list[tuple[str, Object]]:
        """Every object that refers to this one, with the qualified name of the property."""

_O = TypeVar("_O", bound=Object, default=Object, covariant=True)

@disjoint_base
class Objects(Sequence[_O]):
    """Several objects, in order: a read-only sequence, like a tuple, not a copy of the objects. The list is fixed when it is made; the objects are live.

    Generated packages give the class of the objects: `Objects[ACLineSegment]`.
    """

    @overload
    def __getitem__(self, index: int, /) -> _O:
        """The object at a position, or the objects of a slice."""
    @overload
    def __getitem__(self, index: slice, /) -> Objects[_O]: ...
    def __len__(self) -> int:
        """Number of objects."""
    def __iter__(self) -> Iterator[_O]:
        """The objects, in order."""

    def columns(self, *paths: PropertyName) -> Table:
        """Values of many objects in one call, one row per object. Takes paths:

            ds.objects("Substation").columns("name", "Region/name", "Region/Region/name")

        A path must not go through an association that allows several targets (`ValueError`); use
        `follow` for those. A property that only some of the classes have is missing for the others.
        """
    def to_arrow(self, *paths: PropertyName) -> pyarrow.Table:
        """A `pyarrow.Table`, one row per object, for analytics. Needs `pyarrow` (`pip install cimhare[arrow]`).

        Columns `iri` and `class` (dictionary), then one per path, named as given, or by default every
        attribute and single-valued association of their class, by short name (`r`, `BaseVoltage`).
        Values are merged across files; this cannot be read back as a dataset (the binary format can).

        | Values | Arrow type |
        | --- | --- |
        | Float, Decimal | `float64` |
        | Integer | `int64` |
        | Boolean | `bool` |
        | text | `large_string` |
        | enumeration | `dictionary<int32, string>`, as `UnitSymbol.s` |
        | association | `dictionary<int32, string>` of IRIs |

        Absent and invalid values are nulls. The type depends on the profiles only. Without paths, the
        objects must have one class (`ValueError`).
        """
    def follow(self, name: PropertyName) -> Objects:
        """All targets of an association, each once, in order of first appearance:

            stations.follow("VoltageLevels").follow("Bays")
        """
    def follow_pairs(self, name: PropertyName) -> tuple[npt.NDArray[np.int64], Objects]:
        """Like `follow`, with one entry per link: the position of the source, and the target."""
    def set(self, name: PropertyName, values: Scalar | Sequence[Scalar | None] | npt.ArrayLike) -> None:
        """Sets an attribute: one value for all, or one for each. All or nothing.

        NaN, None and masked values in a list leave the object as it is, so a column with gaps can be
        changed and set again.
        """

@final
class Targets(Objects[_O]):
    """The targets of an association of one object, as they were when read. `add` and `remove` change
    the association, not this list: read it again."""

    def add(self, *objects: Object) -> None:
        """Links objects. Where the other side allows only one, they leave their old one."""
    def remove(self, *objects: Object) -> None:
        """Unlinks objects. Removing a mandatory link raises `EditError`, unless the same block replaces it."""

@final
class Checkpoint:
    """A position in the journal of one dataset. Released when no Python object refers to it any
    more, or with `release()`; then the journal keeps only what the oldest remaining checkpoint needs."""

    @property
    def label(self) -> str | None:
        """The label given to `Dataset.checkpoint`."""
    @property
    def valid(self) -> bool:
        """False once a change after an undo dropped the commits it needs (`EditError` when used)."""
    def release(self) -> None:
        """Releases it now; the journal then keeps only what the oldest remaining checkpoint needs."""
    def __eq__(self, value: object, /) -> bool: ...
    def __hash__(self) -> int: ...

@final
class Commit:
    """One committed edit, or one recorded load."""

    @property
    def number(self) -> int:
        """1, 2, … for the life of the dataset, also for commits that were not recorded. Never used
        twice: after an undo and a new change, history can show 1, 2, 5."""
    @property
    def time(self) -> datetime.datetime:
        """When it was committed, in UTC."""
    @property
    def message(self) -> str | None:
        """The message given to `Dataset.edit`."""
    @property
    def kind(self) -> Literal["edit", "load"]:
        """`edit` for changes, `load` for files added with `record=True`."""
    @property
    def changes(self) -> Changes:
        """What it changed."""

@final
class Changes(Sequence[Change]):
    """The changes of one commit, undo or redo, or the net effect since a checkpoint. For an undo,
    the changes that undid the commit."""

    @overload
    def __getitem__(self, index: int, /) -> Change:
        """The change at a position, or the changes of a slice."""
    @overload
    def __getitem__(self, index: slice, /) -> list[Change]: ...
    def __len__(self) -> int:
        """Number of changes."""
    @property
    def message(self) -> str | None:
        """Of the commit; None for a net effect."""
    @property
    def kind(self) -> Literal["edit", "load", "undo", "redo", "net"]:
        """What made them: a commit (`edit`, `load`), `undo`, `redo`, or `net` for a net effect."""
    @property
    def entry(self) -> int | None:
        """Number of the commit made, undone or redone; None for a net effect."""
    @property
    def created(self) -> Objects:
        """Objects created: no file described them before. A file that only adds to an object does not
        create it, although its change is of kind `create`."""
    @property
    def deleted(self) -> list[str]:
        """IRIs of the deleted objects: no file describes them after."""
    @property
    def changed(self) -> Objects:
        """Objects with a value or a link that changed."""
    def touches(self, class_name: ClassName, property: PropertyName | None = None) -> bool:
        """Whether a change is about objects of the class or its subclasses, and the property if given.
        A link is about the objects at both ends, so `touches("Line", "Terminals")` sees terminals
        linked to a line."""

@final
class Change:
    """One change. A link is given once, on the end that files write."""

    @property
    def kind(
        self,
    ) -> Literal["create", "delete", "set", "link", "unlink", "file", "remove_file", "header"]:
        """What changed: an object, a value, a link, a file or a header."""
    @property
    def object(self) -> Object | None:
        """None for a file. A deleted object is still an `Object`, with `is_resolved` False."""
    @property
    def old(self) -> Any:
        """Value, or target of a link, before; None if there was none."""
    @property
    def new(self) -> Any:
        """Value, or target of a link, after; None if there is none."""
    @property
    def instance(self) -> Instance:
        """The file it is in."""
    # last: it hides the decorator for what would follow
    @property
    def property(self) -> str | None:
        """Qualified name."""

@final
class Subscription:
    """A listener, until `close()`. Dropping it does not end it."""

    def close(self) -> None:
        """Stops the calls. Calls being delivered still finish."""
    def __enter__(self) -> Subscription:
        """The subscription, closed at the end of the block."""
    def __exit__(self, *exc: object) -> None:
        """Closes it."""

@final
class Deletion:
    """What a deletion does, or would do. References as (object, property, target)."""

    @property
    def objects(self) -> Objects:
        """The deleted objects: those asked for, then the cascade."""
    @property
    def unlinked(self) -> list[tuple[Object, str, Object]]:
        """Optional references to them, which are removed."""
    @property
    def needed_by(self) -> list[tuple[Object, str, Object]]:
        """Mandatory references to them, which refuse the deletion. Empty with cascade."""

@final
class Table(Mapping[PropertyName, npt.NDArray[Any]]):
    """Columns under the paths they were asked for, as text. `pandas.DataFrame(dict(t))` works.

    The arrays are copies: they are yours to change, and later edits do not change them.

    | Values | Array | Missing |
    | --- | --- | --- |
    | Float, Decimal | `float64` | NaN |
    | Integer | masked `int64` | masked |
    | Boolean | masked `bool` | masked |
    | text, enumeration | `object`, of `str` | None |
    | association | `object`, of IRIs | None |

    The type depends on the profiles only, never on the data. Values that are not valid for their type
    are missing, and counted in `invalid`. Compounds cannot be columns; a path can go through them.
    """

    @property
    def objects(self) -> Objects:
        """The object of each row."""
    @property
    def iris(self) -> list[str]:
        """The IRI of each row."""
    @property
    def invalid(self) -> dict[str, int]:
        """Number of invalid values, for the columns that have any."""
    def __init__(self, *args: Any, **kwargs: Any) -> NoReturn:
        """Not to be called: tables are made by `Objects.columns`."""
    def __getitem__(self, path: PropertyName, /) -> npt.NDArray[Any]:
        """The column of a path, as asked for."""
    def __iter__(self) -> Iterator[str]:
        """The paths, as asked for."""
    def __len__(self) -> int:
        """Number of columns."""

@final
class QueryResult(Sequence[Row]):
    """What `Dataset.query` found: the rows of a `SELECT`, or the `answer` of an `ASK`. Complete: later edits do
    not change it. True if there are rows, or if the answer is yes."""

    @property
    def names(self) -> list[str]:
        """Names of the variables, without `?`."""
    @property
    def answer(self) -> bool | None:
        """The answer of an `ASK`; None for a `SELECT`."""
    @property
    def warnings(self) -> list[str]:
        """Parts of the query that are valid but probably do not mean what they should, such as a number
        compared with text, or a class that the profiles do not have."""
    def __len__(self) -> int:
        """Number of rows."""
    def __bool__(self) -> bool:
        """The answer, or whether there are rows."""
    @overload
    def __getitem__(self, index: int, /) -> Row:
        """A row."""
    @overload
    def __getitem__(self, index: slice, /) -> list[Row]:
        """Several rows."""
    def __contains__(self, value: object, /) -> bool:
        """Whether a row is equal to this one."""
    def index(self, value: object, start: int = 0, stop: int = ..., /) -> int:
        """Position of a row; `ValueError` if it is not there."""
    def count(self, value: object, /) -> int:
        """How often a row occurs."""
    def to_arrow(self) -> pyarrow.Table:
        """A `pyarrow.Table`, one column per variable. Needs `pyarrow` (`pip install cimhare[arrow]`).

        | Values | Arrow type |
        | --- | --- |
        | numbers | `int64` if all are integers, otherwise `float64` |
        | Boolean | `bool` |
        | objects and other IRIs | `dictionary<int32, string>` of IRIs |
        | enumeration | `dictionary<int32, string>`, as `UnitSymbol.s` |
        | anything else, also mixed | `large_string` |
        """

@final
class Row:
    """One row of a `QueryResult`: `row["line"]`, `row[0]`, `line, r = row` or `dict(row)`.

    A value is an `Object`, a number, a `bool`, a `str` or a `LangStr`. The two kinds of `str` that are not text have
    classes: `EnumValue`, such as `UnitSymbol.s`, and `Iri`. None if the variable has no value. Rows are equal if their names and values are.
    """

    def keys(self) -> list[str]:
        """Names of the variables, for `dict(row)`."""
    def __len__(self) -> int:
        """Number of variables."""
    def __getitem__(self, key: str | int, /) -> Any:
        """A value by name or position."""
    def __iter__(self) -> Iterator[Any]:
        """The values, in the order of `keys()`."""
    def __eq__(self, other: object, /) -> bool: ...
    def __hash__(self) -> int: ...

# --- validation

def load_shapes(*inputs: Path | bytes) -> Shapes:
    """Reads SHACL shapes from Turtle files, or from directories and zips with them. Files that `owl:imports` refers
    to are found among the inputs.

    What cannot be read or checked is in `Shapes.problems`, and in `Report.not_run`. Raises `ReadError` if an
    input has no Turtle file."""

@final
class Shapes:
    """SHACL shapes, made by `load_shapes`. They can check any number of datasets."""

    @property
    def files(self) -> list[ShapeFile]:
        """The files with shapes to run."""
    @property
    def problems(self) -> list[ShapeProblem]:
        """What cannot be checked, such as files that are not valid and constraints that are not supported."""

@final
class ShapeFile:
    """A file with shapes."""

    @property
    def name(self) -> str:
        """File name."""
    @property
    def iri(self) -> str | None:
        """IRI of its version, if it gives one."""
    @property
    def profile(self) -> str | None:
        """Keyword of the profile that it is for, such as `SSH`; None if it is not for one."""

@final
class ShapeProblem:
    """Something in a shape file that cannot be checked."""

    @property
    def file(self) -> str:
        """File name."""
    @property
    def shape(self) -> str | None:
        """IRI of the shape; None for the whole file."""
    @property
    def reason(self) -> str:
        """What is wrong."""

@final
class Report:
    """What `Dataset.validate` found. Complete: later edits do not change it."""

    @property
    def conforms(self) -> bool:
        """Whether there are no results, and nothing that could not be checked: see `not_run`. As in the
        standard, results of any severity matter, unless `validate` got a `severity`."""
    @property
    def results(self) -> tuple[ValidationResult, ...]:
        """What does not conform, in the order of the shape files."""
    @property
    def runs(self) -> list[ShapeRun]:
        """The shape files that ran, and on what."""
    @property
    def not_run(self) -> list[NotRun]:
        """What could not be checked: unsupported parts of shapes, files that no shapes are for, and shapes
        with more results than the `limit`."""
    def to_arrow(self) -> pyarrow.Table:
        """The results as a `pyarrow.Table`, all text: `object`, `class`, `property`, `value`, `expected`,
        `severity`, `message`, `constraint`, `shape`, `shape_name`, `shape_file` and `file`. Needs `pyarrow`
        (`pip install cimhare[arrow]`)."""
    def write_turtle(self, path: Path) -> None:
        """Writes it as an `sh:ValidationReport` in Turtle, the format of the standard, for other tools. The file
        must not exist. `sh:conforms` is `conforms`, so also false if something could not be checked: comments at
        the start of the file say what."""

@final
class ValidationResult:
    """Something that does not conform to a shape."""

    @property
    def object(self) -> Object | None:
        """The object that was checked; None for the model of a header, or a value."""
    @property
    def iri(self) -> str:
        """IRI of what was checked."""
    @property
    def class_name(self) -> str | None:
        """Name of its class."""
    @property
    def property(self) -> str | None:
        """The property, such as `ACLineSegment.r`; longer paths are written as in SPARQL. None if it is about
        the object itself."""
    @builtins.property
    def property_iri(self) -> str | None:
        """IRI of the property; None for a longer path."""
    @builtins.property
    def value(self) -> Any:
        """The value that does not conform, as in a `Row`. None if it is about how many there are."""
    @builtins.property
    def severity(self) -> str:
        """`Violation`, `Warning` or `Info`, or the IRI of another one."""
    @builtins.property
    def message(self) -> str:
        """The message of the shape."""
    @builtins.property
    def expected(self) -> str:
        """What the constraint expects, such as `at least 1 needed, has 0`. Messages of shapes often leave it
        out."""
    @builtins.property
    def constraint(self) -> str:
        """The constraint of SHACL, such as `MinCount`."""
    @builtins.property
    def shape(self) -> str:
        """IRI of the shape."""
    @builtins.property
    def shape_name(self) -> str:
        """Name of the shape."""
    @builtins.property
    def shape_file(self) -> str:
        """Name of the file with the shape."""
    @builtins.property
    def instance(self) -> Instance | None:
        """The file with the object: of several, the one that defines it."""

@final
class ShapeRun:
    """A shape file that ran on some files of the dataset."""

    @property
    def shape_file(self) -> str:
        """Name of the shape file."""
    @property
    def scope(self) -> str:
        """`instance`, `model` for the files of one operator, `merged` for the model of several, or `together`."""
    @property
    def instances(self) -> list[Instance]:
        """What it ran on."""
    @property
    def result_count(self) -> int:
        """Number of results."""

@final
class NotRun:
    """Something that could not be checked."""

    @property
    def shape_file(self) -> str | None:
        """Name of the shape file; None if it is not about one."""
    @property
    def shape(self) -> str | None:
        """IRI of the shape; None if it is not about one."""
    @property
    def instance(self) -> Instance | None:
        """The file that is not checked; None if it is not about one."""
    @property
    def reason(self) -> str:
        """Why."""

# --- special values

@final
class Compound:
    """A value with parts, such as an address: `location.mainAddress.streetDetail.name`. Read only."""

    @property
    def class_name(self) -> str | None:
        """Class of the value, such as `StreetAddress`."""
    def __getattr__(self, name: str, /) -> Any:
        """A part, by short name: a value, a `Compound`, or None."""
    def __getitem__(self, name: str, /) -> Any:
        """A part, by any form of its name."""
    def to_dict(self) -> dict[str, Any]:
        """The parts, by short name; nested compounds as dictionaries."""

class Iri(str):
    """The IRI of something that is not an object, such as a class, a property or a model. Otherwise a `str`."""

class EnumValue(str):
    """A value of an enumeration: a `str` with its local name, such as `UnitSymbol.s`, that also has the `iri`."""

    def __new__(cls, name: str, iri: str) -> EnumValue: ...
    @property
    def iri(self) -> str:
        """Full IRI."""

@final
class LangStr:
    """Text with a language."""

    def __new__(cls, text: str, language: str) -> LangStr: ...
    @property
    def text(self) -> str:
        """The text."""
    @property
    def language(self) -> str:
        """Language tag, such as `en`."""

@final
class Invalid:
    """Text from a file that is not valid for the type of the attribute, such as `abc` for a number.
    It is not a `str` or `float`, so calculating with it raises `TypeError`."""

    @property
    def text(self) -> str:
        """The text as in the file."""

# --- messages

@final
class ReadWarning:
    """Something read that was repaired, or looked odd."""

    @property
    def kind(self) -> str:
        """Such as `"InvalidValue"`."""
    @property
    def file(self) -> str:
        """Name of the file, as `Instance.name`."""
    @property
    def line(self) -> int:
        """0 if it is not about a line."""
    @property
    def message(self) -> str:
        """What happened."""
    @property
    def count(self) -> int:
        """How often it occurs in the file."""

@final
class Applied:
    """What `Dataset.apply` did."""

    @property
    def instances(self) -> list[Instance]:
        """The files that the differences are for."""
    @property
    def conflicts(self) -> list[DifferenceConflict]:
        """What did not fit, with `on_conflict="ignore"`."""

@final
class DifferenceConflict:
    """Where a difference model does not fit the model it changes."""

    @property
    def kind(self) -> Literal["missing", "occupied", "left"]:
        """`"missing"`: it removes something, or changes an object, that is not there. `"occupied"`: it
        adds a value where another one stays. `"left"`: it removes an object, but not all that the
        model says about it."""
    @property
    def file(self) -> str:
        """Name of the file with the difference."""
    @property
    def object(self) -> str:
        """IRI of the object, which the dataset may not have."""
    @property
    def name(self) -> str | None:
        """Qualified name of the property, or None if it is about the object itself."""
    @property
    def value(self) -> str | None:
        """What the difference removes or adds, as text; links as IRIs."""
    @property
    def found(self) -> str | None:
        """What the model has instead, as text."""

@final
class Conflict:
    """A property for which files give different values."""

    @property
    def object(self) -> Object:
        """The object the files disagree on."""
    @property
    def name(self) -> str:
        """Qualified name of the property."""
    @property
    def instances(self) -> list[Instance]:
        """The files that have a value, the one that counts first."""

class CimError(Exception):
    """Base of the errors below."""

class ProfileError(CimError):
    """Profiles cannot be imported."""

class ReadError(CimError):
    """A file cannot be read. A missing file raises `FileNotFoundError`."""

class DifferenceError(ReadError):
    """A difference model does not fit the model it changes."""

    conflicts: list[DifferenceConflict]

class WriteError(CimError):
    """The model cannot be written. With `check="error"`, `missing` has the references, as in
    `WriteReport.missing`."""

    missing: list[tuple[Instance, Object, str, Object]]

class QueryError(CimError):
    """A query is not valid or not supported, or its evaluation failed."""

class QueryTimeout(QueryError, TimeoutError):
    """A query took too long."""

class EditError(CimError):
    """A change is refused, for example a wrong type, or no single file it belongs to."""

class UnresolvedError(CimError, AttributeError):
    """No file describes the object, for example because the boundary is not loaded."""

class DeleteRefused(EditError):
    """Objects that stay need a deleted one."""

    needed_by: list[tuple[Object, str, Object]]
