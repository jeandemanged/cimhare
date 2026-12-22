// SPDX-FileCopyrightText: 2026 Damien Jeandemange <damien.jeandemange@gmail.com>
// SPDX-License-Identifier: Apache-2.0
/* A tour of the C API.
   cc -Iinclude examples/tour.c -lcimhare_c */
#include "cimhare.h"
#include <stdio.h>
#include <string.h>

static cimhare_str str(const char *s) { return (cimhare_str){s, strlen(s)}; }

static int check(cimhare_status s) {
  if (s == CIMHARE_STATUS_OK) return 1;
  cimhare_str e = cimhare_last_error();
  fprintf(stderr, "%.*s\n", (int)e.len, e.ptr);
  return 0;
}

int main(int argc, char **argv) {
  if (argc != 3 || cimhare_abi_version() != CIMHARE_ABI_VERSION) return 2;
  cimhare_profiles *profiles = NULL;
  cimhare_dataset *ds = NULL;
  cimhare_table *table = NULL;
  cimhare_edit *edit = NULL;
  int failed = 1;
  cimhare_str rdfs = str(argv[1]);
  cimhare_input model = {.name = str(argv[2])};
  if (!check(cimhare_profiles_load((cimhare_str){NULL, 0}, &rdfs, 1, true, &profiles))) goto end;
  const cimhare_profiles *sets[] = {profiles};
  if (!check(cimhare_read(sets, 1, &model, 1, NULL, &ds))) goto end;

  /* one object: its terminals */
  uint32_t line, terminals;
  cimhare_ids lines, found;
  if (!check(cimhare_class(profiles, str("ACLineSegment"), &line))) goto end;
  if (!check(cimhare_property(profiles, line, str("Terminals"), &terminals))) goto end;
  if (!check(cimhare_objects(ds, line, &lines))) goto end;
  size_t count = lines.len;

  /* many objects: name and resistance (`lines` is valid until this call returns) */
  cimhare_str paths[] = {str("name"), str("r")};
  if (!check(cimhare_table_new(ds, lines.ptr, lines.len, paths, 2, &table))) goto end;
  cimhare_column name, r;
  if (!check(cimhare_table_column(table, 0, &name))) goto end;
  if (!check(cimhare_table_column(table, 1, &r))) goto end;
  for (size_t i = 0; i < count; i++)
    printf("%.*s %g\n", (int)(name.offsets[i + 1] - name.offsets[i]), name.text + name.offsets[i],
           r.numbers[i]);

  if (!check(cimhare_objects(ds, line, &lines)) || lines.len == 0) goto end;
  uint32_t first = lines.ptr[0];
  if (!check(cimhare_targets(ds, first, terminals, &found))) goto end;
  printf("%zu terminals\n", found.len);

  /* change and write */
  double value = 0.1;
  if (!check(cimhare_edit_new(ds, &edit))) goto end;
  if (!check(cimhare_edit_set_numbers(edit, &first, &value, 1, str("r")))) goto end;
  cimhare_status done = cimhare_edit_commit(edit);
  edit = NULL;
  if (!check(done) || !check(cimhare_write(ds, str("out.zip"), false))) goto end;
  failed = 0;
end:
  cimhare_edit_free(edit);
  cimhare_table_free(table);
  cimhare_dataset_free(ds);
  cimhare_profiles_free(profiles);
  return failed;
}
