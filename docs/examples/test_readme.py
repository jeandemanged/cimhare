# SPDX-FileCopyrightText: 2026 Damien Jeandemange <damien.jeandemange@gmail.com>
# SPDX-License-Identifier: Apache-2.0
"""The Python examples of the READMEs, which PyPI and GitHub show, run as they are."""

import re
import shutil
from pathlib import Path

import pytest
from conftest import data

ROOT = Path(__file__).resolve().parents[2]
READMES = ["README.md", "bindings/python/README.md", "bindings/python/packages/cimhare-entsoe/README.md"]


@pytest.mark.parametrize("readme", READMES)
def test_readme(readme: str, folder: Path, tmp_path: Path, monkeypatch: pytest.MonkeyPatch) -> None:
    examples = re.findall(r"^```python\n(.*?)^```", (ROOT / readme).read_text(encoding="utf-8"), re.M | re.S)
    assert examples
    # the files that the examples name
    shutil.copytree(folder / "MicroGrid-BE-MAS", tmp_path / "model/BE")
    shutil.copytree(folder / "MicroGrid-BD-MAS", tmp_path / "model/BD")
    shutil.make_archive(str(tmp_path / "MicroGrid"), "zip", tmp_path / "model")
    shutil.copytree(data("profiles/cgmes-3.0/CGMES/RDFS"), tmp_path / "CGMES/RDFS")
    monkeypatch.chdir(tmp_path)
    for example in examples:
        shutil.rmtree("out", ignore_errors=True)
        exec(compile(example, readme, "exec"), {})
        assert list(Path("out").iterdir())
