# SPDX-FileCopyrightText: 2026 Damien Jeandemange <damien.jeandemange@gmail.com>
# SPDX-License-Identifier: Apache-2.0

"""Read, query, validate, edit and write IEC CIM models (CGMES, NC and any other profile with RDFS files)."""

from collections.abc import Iterator, Mapping, Sequence
from os import PathLike
from typing import Any, NoReturn, Union


from . import _cimhare
from ._cimhare import (
    Applied,
    ClassInfo,
    ClassRef,
    ClassUsage,
    Classes,
    Compound,
    Conflict,
    Change,
    Changes,
    Checkpoint,
    Commit,
    Dataset,
    Deletion,
    DifferenceConflict,
    Edit,
    EnumInfo,
    Header,
    Instance,
    Invalid,
    LangStr,
    LiteralInfo,
    Multiplicity,
    NotRun,
    Object,
    Objects,
    Profile,
    ProfileSet,
    PropertyInfo,
    PropertyRef,
    QueryResult,
    ReadWarning,
    Report,
    ResourceInfo,
    Role,
    Row,
    ShapeFile,
    ShapeProblem,
    ShapeRun,
    Shapes,
    Subscription,
    Targets,
    ValidationResult,
    ValueType,
    WriteReport,
    Written,
    load_profiles,
    load_shapes,
    read,
)

__version__ = _cimhare.__version__

Path = Union[str, PathLike[str]]
Scalar = Union[float, int, bool, str, LangStr, Invalid, Compound]
ClassName = Union[str, ClassRef]
PropertyName = Union[str, PropertyRef]

Sequence.register(Objects)
Sequence.register(Changes)
Sequence.register(QueryResult)


class Iri(str):
    """The IRI of something that is not an object, such as a class, a property or a model. Otherwise a `str`."""

    __slots__ = ()


class EnumValue(str):
    """A value of an enumeration: a `str` with its local name, such as `UnitSymbol.s`, that also has the `iri`."""

    __slots__ = ("_iri",)
    _iri: str

    def __new__(cls, name: str, iri: str) -> "EnumValue":
        self = super().__new__(cls, name)
        self._iri = iri
        return self

    @property
    def iri(self) -> str:
        """Full IRI."""
        return self._iri

    def __reduce__(self) -> tuple[Any, ...]:
        return type(self), (str.__str__(self), self._iri)


class Table(Mapping[Any, Any]):
    """Columns under the paths they were asked for, as text. The arrays are copies. Made by
    `Objects.columns`."""

    __slots__ = ("_objects", "_columns", "_invalid")

    def __init__(self, *args: Any, **kwargs: Any) -> NoReturn:
        """Not to be called: tables are made by `Objects.columns`."""
        raise TypeError("tables are made by Objects.columns")

    @classmethod
    def _new(cls, objects: Objects, columns: dict[str, Any], invalid: dict[str, int]) -> "Table":
        """For the compiled module."""
        self = cls.__new__(cls)
        self._objects, self._columns, self._invalid = objects, columns, invalid
        return self

    @property
    def objects(self) -> Objects:
        """The object of each row."""
        return self._objects

    @property
    def iris(self) -> list[str]:
        """The IRI of each row."""
        return self._objects._iris()

    @property
    def invalid(self) -> dict[str, int]:
        """Number of invalid values, for the columns that have any."""
        return dict(self._invalid)

    def __getitem__(self, path: Any) -> Any:
        """The column of a path, as asked for."""
        return self._columns[str(path)]

    def __iter__(self) -> Iterator[str]:
        """The paths, as asked for."""
        return iter(self._columns)

    def __len__(self) -> int:
        """Number of columns."""
        return len(self._columns)

    # comparing arrays gives arrays, so the comparison of mappings would fail
    __eq__ = object.__eq__
    __hash__ = object.__hash__

    def __repr__(self) -> str:
        return f"<Table: {len(self._objects)} rows, {', '.join(self._columns)}>"


class CimError(Exception):
    """Base of the errors below."""


class ProfileError(CimError):
    """Profiles cannot be imported."""


class ReadError(CimError):
    """A file cannot be read."""


class DifferenceError(ReadError):
    """A difference model does not fit the model it changes. `conflicts` lists where."""

    conflicts: list[Any] = []


class WriteError(CimError):
    """The model cannot be written."""


class QueryError(CimError):
    """A query is not valid or not supported, or its evaluation failed."""


class QueryTimeout(QueryError, TimeoutError):
    """A query took too long."""


class EditError(CimError):
    """A change is refused."""


class UnresolvedError(CimError, AttributeError):
    """No file describes the object, for example because the boundary is not loaded."""


class DeleteRefused(EditError):
    """Objects that stay need a deleted one. `needed_by` lists their references: object, property,
    target."""

    needed_by: list[Any] = []
