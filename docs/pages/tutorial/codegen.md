# 13. Generate your own classes

The typed packages are made by the program `cimhare`. It does the same for any profiles: your extensions, a set of
CGMES and NC together, or another version.

The program is not in the packages. Build it from the [sources](https://github.com/jeandemanged/cimhare), with Rust, by
`cargo build --release -p cimhare-cli`. It is then `target/release/cimhare`:

```sh
--8<-- "codegen.txt"
```

`rdfs` is the folder with the RDFS files. To form one set of several folders, join them with `+`.

=== "Python"

    The package is in `generated/python/mygrid`. With `generated/python` on the Python path:

    ```python
    --8<-- "test_codegen.py:use"
    ```

=== "Java"

    The sources are in `generated/java`, laid out for Maven. The dataset is `com.example.mygrid.MygridDataset`. They need
    the core, `io.github.jeandemanged:cimhare`.

The profiles are copied into the package, so it reads models without other files.

## Names

- Names follow the style of the language: `ac_line_segments()` in Python, `acLineSegments()` in Java.
- A name that is reserved in the language, or already taken, gets an underscore at its end.
- Enumeration values keep their case, as `s` and `S` can be different units.

`--no-docs` leaves out the documentation of the classes, and `--no-profiles` the profiles; reading then needs them given.
