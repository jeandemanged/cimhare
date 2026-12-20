# SPDX-FileCopyrightText: 2026 Damien Jeandemange <damien.jeandemange@gmail.com>
# SPDX-License-Identifier: Apache-2.0

"""Read, edit and write IEC CIM models (CGMES, NC and any other profile with RDFS files)."""

from collections.abc import Mapping, Sequence
from os import PathLike
from typing import Union


from . import _cimhare
from ._cimhare import (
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
    Edit,
    EnumInfo,
    Header,
    Instance,
    Invalid,
    LangStr,
    LiteralInfo,
    Multiplicity,
    Object,
    Objects,
    Profile,
    ProfileSet,
    PropertyInfo,
    PropertyRef,
    ReadWarning,
    ResourceInfo,
    Role,
    Subscription,
    Targets,
    ValueType,
    WriteReport,
    Written,
    load_profiles,
    read,
)

__version__ = _cimhare.__version__

Path = Union[str, PathLike[str]]
Scalar = Union[float, int, bool, str, LangStr, Invalid, Compound]
ClassName = Union[str, ClassRef]
PropertyName = Union[str, PropertyRef]

Sequence.register(Objects)
Sequence.register(Changes)


class Table(Mapping):
    """Columns under the paths they were asked for. The arrays are copies."""

    __slots__ = ("_objects", "_columns", "_invalid")

    def __init__(self, *args, **kwargs):
        raise TypeError("tables are made by Objects.columns")

    @classmethod
    def _new(cls, objects, columns, invalid):
        self = cls.__new__(cls)
        self._objects, self._columns, self._invalid = objects, columns, invalid
        return self

    @property
    def objects(self):
        """The object of each row."""
        return self._objects

    @property
    def iris(self):
        """The IRI of each row."""
        return self._objects._iris()

    @property
    def invalid(self):
        """Number of invalid values, for the columns that have any."""
        return dict(self._invalid)

    def __getitem__(self, path):
        return self._columns[str(path)]

    def __iter__(self):
        return iter(self._columns)

    def __len__(self):
        return len(self._columns)

    # comparing arrays gives arrays, so the comparison of mappings would fail
    __eq__ = object.__eq__
    __hash__ = object.__hash__

    def __repr__(self):
        return f"<Table: {len(self._objects)} rows, {', '.join(self._columns)}>"


class CimError(Exception):
    """Base of the errors below."""


class ProfileError(CimError):
    """Profiles cannot be imported."""


class ReadError(CimError):
    """A file cannot be read."""


class WriteError(CimError):
    """The model cannot be written."""


class EditError(CimError):
    """A change is refused."""


class UnresolvedError(CimError, AttributeError):
    """No file describes the object, for example because the boundary is not loaded."""


class DeleteRefused(EditError):
    """Objects that stay need a deleted one. `needed_by` lists their references: object, property,
    target."""

    needed_by: list = []
