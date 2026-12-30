# C API

The C library (`libcimhare_c.so`, `cimhare_c.dll`, `libcimhare_c.dylib`) and its header `cimhare.h` come in the
archives of the GitHub releases. [`tour.c`](../crates/cimhare-capi/examples/tour.c) walks through the API. Rules:

- Every function returns a status (`CIMHARE_STATUS_OK`, …); `cimhare_last_error()` describes the last failure on the
  thread.
- Strings are `cimhare_str` (pointer and length, UTF-8, not null-terminated).
- A result that the library returns (a string, a list, a struct) is valid until the next call on the same
  thread: copy what you keep.
- Objects you get from `…_new`, `…_load` or `…_read` are freed with the matching `…_free`.
- Queries leave up to 16 idle threads, which wait for the next ones. Do not unload the library while the program runs.
- The ABI version, `cimhare_abi_version()`, is 0 during the beta: it may change without notice.
