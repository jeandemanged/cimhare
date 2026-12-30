// SPDX-FileCopyrightText: 2026 Damien Jeandemange <damien.jeandemange@gmail.com>
// SPDX-License-Identifier: Apache-2.0
/* Calls every function of the C API. Run by c.rs: test <RDFS directory> <model> <new directory> */
#include "cimhare.h"
#include <math.h>
#include <pthread.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#define CHECK(x)                                                                                   \
  do {                                                                                             \
    if (!(x)) {                                                                                    \
      cimhare_str e = cimhare_last_error();                                                        \
      fprintf(stderr, "%s:%d: %s\nlast error: %.*s\n", __FILE__, __LINE__, #x, (int)e.len, e.ptr); \
      exit(1);                                                                                     \
    }                                                                                              \
  } while (0)
#define OK(x) CHECK((x) == CIMHARE_STATUS_OK)
#define FAILS(x, status) CHECK((x) == CIMHARE_STATUS_ERROR_##status && cimhare_last_error().len > 0)

static cimhare_str str(const char *s) { return (cimhare_str){s, strlen(s)}; }
static int is(cimhare_str a, const char *b) {
  return a.len == strlen(b) && memcmp(a.ptr, b, a.len) == 0;
}
static int has(cimhare_str a, const char *b) {
  char *copy = calloc(a.len + 1, 1);
  memcpy(copy, a.ptr, a.len);
  int found = strstr(copy, b) != NULL;
  free(copy);
  return found;
}
static const uint32_t NONE = UINT32_MAX;

static cimhare_dataset *ds;
static uint32_t line_1, r_id;

static void *read_many(void *arg) {
  (void)arg;
  cimhare_str path = str("r");
  for (int i = 0; i < 2000; i++) {
    cimhare_table *t;
    cimhare_column c;
    cimhare_value v;
    OK(cimhare_table_new(ds, &line_1, 1, &path, 1, &t));
    OK(cimhare_table_column(t, 0, &c));
    OK(cimhare_get(ds, line_1, r_id, &v));
    CHECK(c.numbers[0] >= 100 && v.number >= c.numbers[0]);
    cimhare_table_free(t);
  }
  return NULL;
}

static int last_kind = -1;
static size_t last_count = 0;
static int last_named = 0;
static void listen(void *user_data, const cimhare_event *e) {
  (*(int *)user_data)++;
  last_kind = (int)e->kind;
  last_count = e->change_count;
  last_named = is(e->message, "new name"); /* valid during the call only */
  CHECK(e->change_count == 0 || e->changes != NULL);
}

int main(int argc, char **argv) {
  CHECK(argc == 4);
  CHECK(cimhare_abi_version() == CIMHARE_ABI_VERSION);
  cimhare_str rdfs = str(argv[1]), model = str(argv[2]), none = {NULL, 0};

  /* profiles */
  cimhare_profiles *p = NULL;
  OK(cimhare_profiles_load(none, &rdfs, 1, true, &p));
  cimhare_profiles_free(p);
  OK(cimhare_profiles_load(str("test"), &rdfs, 1, true, &p)); /* from the cache */
  cimhare_profiles *q = NULL;
  cimhare_str missing = str("/does/not/exist");
  FAILS(cimhare_profiles_load(none, &missing, 1, false, &q), IO);
  FAILS(cimhare_profiles_load(none, &model, 1, false, NULL), ARGUMENT);
  FAILS(cimhare_profiles_load(none, NULL, 0, false, &q), ARGUMENT);
  FAILS(cimhare_profiles_load(none, NULL, 1, false, &q), ARGUMENT);
  cimhare_str bad = {"\xff", 1};
  FAILS(cimhare_profiles_load(bad, &rdfs, 1, false, &q), ARGUMENT);
  CHECK(q == NULL);

  uint32_t line, pin, id, pins, pin_line, name_id, color, address;
  OK(cimhare_class(p, str("Line"), &line));
  OK(cimhare_class(p, str("Pin"), &pin));
  FAILS(cimhare_class(p, str("Lime"), &id), NOT_FOUND);
  CHECK(has(cimhare_last_error(), "Line"));
  OK(cimhare_property(p, line, str("r"), &r_id));
  OK(cimhare_property(p, line, str("Line.r"), &id));
  CHECK(id == r_id);
  OK(cimhare_property(p, line, str("Pins"), &pins));
  OK(cimhare_property(p, line, str("name"), &name_id));
  OK(cimhare_property(p, line, str("color"), &color));
  OK(cimhare_property(p, line, str("address"), &address));
  OK(cimhare_property(p, pin, str("Line"), &pin_line));
  FAILS(cimhare_property(p, NONE, str("r"), &id), ARGUMENT);
  FAILS(cimhare_property(p, pin, str("r"), &id), NOT_FOUND);
  FAILS(cimhare_property(NULL, pin, str("r"), &id), ARGUMENT);

  CHECK(cimhare_class_count(NULL) == 0);
  uint32_t classes = cimhare_class_count(p);
  size_t properties = 0;
  for (uint32_t c = 0; c < classes; c++) {
    cimhare_class_info info;
    OK(cimhare_class_describe(p, c, &info));
    CHECK(info.name.len > 0 && has(info.iri, "example.org"));
    size_t n = info.properties.len;
    uint32_t *copy = malloc((n + 1) * sizeof *copy); /* valid only until the next call */
    if (n) memcpy(copy, info.properties.ptr, n * sizeof *copy);
    for (size_t i = 0; i < n; i++) {
      cimhare_property_info a;
      OK(cimhare_property_describe(p, copy[i], &a));
      CHECK(a.name.len > 0);
      properties++;
    }
    free(copy);
  }
  CHECK(properties > 5);
  cimhare_class_info info;
  FAILS(cimhare_class_describe(p, classes, &info), ARGUMENT);
  cimhare_property_info a;
  OK(cimhare_property_describe(p, pins, &a));
  CHECK(a.value_type == CIMHARE_TYPE_OBJECT && a.class_id == pin && a.is_many && !a.is_exchanged);
  OK(cimhare_property_describe(p, r_id, &a));
  CHECK(a.value_type == CIMHARE_TYPE_FLOAT && a.class_id == NONE && is(a.name, "r"));
  FAILS(cimhare_property_describe(p, NONE, &a), ARGUMENT);

  /* the profile model */
  CHECK(cimhare_profile_count(p) >= 1 && cimhare_profile_count(NULL) == 0);
  uint32_t eq, thing, e_color;
  OK(cimhare_profile(p, str("EQ"), &eq));
  FAILS(cimhare_profile(p, str("XX"), &id), NOT_FOUND);
  cimhare_profile_info pi;
  OK(cimhare_profile_describe(p, eq, &pi));
  CHECK(is(pi.keyword, "EQ") && is(pi.title, "Equipment") && pi.uris.len >= 1 && pi.classes.len > 0);
  /* without PROF: one vocabulary resource, under the profile's own name; read pi before the next call */
  CHECK(pi.vocabularies.len == 1);
  uint32_t vocabulary = pi.vocabularies.ptr[0];
  CHECK(pi.iri.len > 0 && pi.resources.len == 1 && vocabulary == pi.resources.ptr[0]);
  CHECK(pi.field_predicates.len == pi.field_values.len);
  size_t iri_len = pi.iri.len;
  OK(cimhare_profile(p, pi.uris.ptr[0], &id));
  CHECK(id == eq);
  CHECK(cimhare_resource_count(p) >= 1);
  cimhare_resource_info ri;
  OK(cimhare_resource_describe(p, vocabulary, &ri));
  CHECK(ri.role == CIMHARE_ROLE_VOCABULARY && ri.role_iri.ptr != NULL && ri.profiles.len == 1 &&
        ri.profiles.ptr[0] == eq && ri.iri.len == iri_len);
  FAILS(cimhare_resource_describe(p, cimhare_resource_count(p), &ri), ARGUMENT);
  FAILS(cimhare_profile_describe(p, cimhare_profile_count(p), &pi), ARGUMENT);
  cimhare_class_usage usage;
  OK(cimhare_profile_class_usage(p, eq, line, &usage));
  CHECK(usage == CIMHARE_CLASS_USAGE_CONCRETE);
  OK(cimhare_class(p, str("Thing"), &thing));
  OK(cimhare_class_describe(p, thing, &info));
  CHECK(is(info.documentation, "Root of everything.") && info.subclasses.len >= info.direct_subclasses.len && info.direct_subclasses.len > 0 && info.profiles.len >= 1);
  OK(cimhare_class_describe(p, line, &info));
  CHECK(info.superclasses.len == 1 && info.superclasses.ptr[0] == thing && info.direct_superclasses.len == 1 && info.stereotypes.len == 0);
  int own_r = 0;
  for (size_t i = 0; i < info.own_properties.len; i++) own_r |= info.own_properties.ptr[i] == r_id;
  CHECK(own_r && info.own_properties.len < info.properties.len);
  OK(cimhare_property_describe(p, r_id, &a));
  CHECK(a.declaring_class == line && a.enumeration == NONE && a.inverse == NONE && a.profiles.len >= 1);
  CHECK(is(a.type_name, "Float"));
  OK(cimhare_property_describe(p, pins, &a));
  CHECK(a.inverse == pin_line && is(a.type_name, "Pin") && a.profiles.len >= 1);
  OK(cimhare_property_describe(p, pin_line, &a));
  CHECK(a.inverse == pins && a.declaring_class == pin);
  uint32_t lo, hi;
  bool in_eq;
  OK(cimhare_property_multiplicity(p, pin_line, eq, &lo, &hi, &in_eq));
  CHECK(in_eq && lo == 1 && hi == 1);
  OK(cimhare_property_multiplicity(p, color, eq, &lo, &hi, &in_eq));
  CHECK(in_eq && lo == 0 && hi == NONE);
  OK(cimhare_property_multiplicity(p, pins, eq, &lo, &hi, &in_eq));
  CHECK(in_eq && lo == 0 && hi == NONE);
  FAILS(cimhare_property_multiplicity(p, r_id, NONE, &lo, &hi, &in_eq), ARGUMENT);
  CHECK(cimhare_enumeration_count(p) >= 1);
  OK(cimhare_enumeration(p, str("Color"), &e_color));
  FAILS(cimhare_enumeration(p, str("Colour"), &id), NOT_FOUND);
  CHECK(has(cimhare_last_error(), "Color"));
  OK(cimhare_property_describe(p, color, &a));
  CHECK(a.enumeration == e_color && a.value_type == CIMHARE_TYPE_ENUMERATION);
  cimhare_enumeration_info ei;
  OK(cimhare_enumeration_describe(p, e_color, &ei));
  CHECK(is(ei.name, "Color") && ei.literals.len == 2);
  uint32_t blue = ei.literals.ptr[1];
  cimhare_literal_info li;
  OK(cimhare_literal_describe(p, blue, &li));
  CHECK(is(li.name, "blue") && has(li.iri, "Color.blue") && li.enumeration == e_color && li.documentation.ptr == NULL);
  FAILS(cimhare_literal_describe(p, NONE, &li), ARGUMENT);
  FAILS(cimhare_enumeration_describe(p, cimhare_enumeration_count(p), &ei), ARGUMENT);

  /* reading */
  const cimhare_profiles *sets[] = {p, p};
  FAILS(cimhare_read(sets, 1, &(cimhare_input){.name = missing}, 1, NULL, &ds), IO);
  FAILS(cimhare_read(sets, 1, &(cimhare_input){.name = rdfs}, 1, NULL, &ds), FORMAT);
  cimhare_read_options strict = {.threads = 1, .strict = true};
  FAILS(cimhare_read(sets, 1, &(cimhare_input){.name = model}, 1, &strict, &ds), FORMAT);
  const cimhare_profiles *null_set[] = {NULL};
  FAILS(cimhare_read(null_set, 1, &(cimhare_input){.name = model}, 1, NULL, &ds), ARGUMENT);
  OK(cimhare_read(sets, 2, &(cimhare_input){.name = model}, 1, NULL, &ds));
  cimhare_profiles_info about;
  OK(cimhare_profiles_describe(p, &about));
  CHECK(is(about.name, "test"));
  FAILS(cimhare_profiles_describe(NULL, &about), ARGUMENT);
  OK(cimhare_dataset_profiles(ds, &q));
  bool same = false;
  OK(cimhare_profiles_same(p, q, &same));
  CHECK(same);
  cimhare_profiles_free(p); /* the dataset keeps them */
  p = q;
  {
    /* from memory, with a namespace to correct */
    FILE *f = fopen(argv[2], "rb");
    CHECK(f != NULL);
    static uint8_t bytes[1 << 16];
    cimhare_input in = {.name = str("memory.xml"), .data = bytes};
    in.size = fread(bytes, 1, sizeof bytes, f);
    fclose(f);
    cimhare_alias alias = {str("http://wrong.example/"), str("http://right.example/")};
    cimhare_read_options o = {.namespace_aliases = &alias, .namespace_alias_count = 1};
    const cimhare_profiles *one[] = {p};
    cimhare_dataset *other = NULL;
    OK(cimhare_read(one, 1, &in, 1, &o, &other));
    cimhare_str name;
    OK(cimhare_instance_name(other, 0, &name));
    CHECK(is(name, "memory.xml"));
    cimhare_dataset_free(other);
  }
  CHECK(cimhare_class_count(p) == classes);

  size_t warnings = cimhare_warning_count(ds);
  CHECK(warnings > 0);
  for (size_t i = 0; i < warnings; i++) {
    cimhare_warning w;
    OK(cimhare_warning_get(ds, i, &w));
    CHECK(w.kind.len > 0 && w.message.len > 0 && w.count > 0 && has(w.file, "forms.xml"));
  }
  cimhare_warning w;
  FAILS(cimhare_warning_get(ds, warnings, &w), ARGUMENT);
  CHECK(cimhare_instance_count(ds) == 1 && cimhare_instance_count(NULL) == 0);
  {
    uint32_t only = 9;
    cimhare_ids all;
    FAILS(cimhare_instance_of(ds, str("nope"), &only), NOT_FOUND);
    FAILS(cimhare_instances_of(ds, str("nope"), &all), NOT_FOUND);
    OK(cimhare_instances_of(ds, str("EQ"), &all));
    CHECK(all.len == 1 && all.ptr[0] == 0);
    OK(cimhare_instance_of(ds, str("EQ"), &only));
    CHECK(only == 0);
  }
  cimhare_str s;
  OK(cimhare_instance_name(ds, 0, &s));
  CHECK(has(s, "forms.xml"));
  FAILS(cimhare_instance_name(ds, 1, &s), ARGUMENT);
  /* everything about each object, with the parts of compounds */
  {
    size_t compounds = 0, undeclared = 0;
    cimhare_ids all;
    OK(cimhare_objects(ds, NONE, &all));
    uint32_t n = (uint32_t)all.len, *ids = malloc(n * sizeof *ids);
    memcpy(ids, all.ptr, n * sizeof *ids);
    for (uint32_t i = 0; i < n; i++) {
      const cimhare_part *parts;
      size_t count;
      OK(cimhare_object_values(ds, ids[i], &parts, &count));
      for (size_t k = 0; k < count; k++) {
        CHECK(parts[k].name.len > 0 && parts[k].value.value_type != CIMHARE_TYPE_NONE);
        undeclared += parts[k].property == NONE;
        if (parts[k].value.value_type != CIMHARE_TYPE_COMPOUND) continue;
        compounds++;
        for (size_t j = 0; j < parts[k].value.part_count; j++) CHECK(parts[k].value.part_names[j].len > 0);
      }
    }
    free(ids);
    CHECK(compounds > 0 && undeclared > 0);
    const cimhare_part *parts;
    size_t count;
    FAILS(cimhare_object_values(ds, NONE, &parts, &count), ARGUMENT);
  }
  /* a failed addition changes nothing */
  FAILS(cimhare_dataset_add(ds, &(cimhare_input){.name = missing}, 1, NULL), IO);
  CHECK(cimhare_instance_count(ds) == 1);

  /* objects */
  OK(cimhare_object_find(ds, str("_1"), &line_1));
  OK(cimhare_object_find(ds, str("#_1"), &id));
  CHECK(id == line_1);
  FAILS(cimhare_object_find(ds, str("nothing"), &id), NOT_FOUND);
  cimhare_object_info o;
  OK(cimhare_object_describe(ds, line_1, &o));
  CHECK(is(o.iri, "_1") && is(o.mrid, "1") && o.class_id == line && o.is_resolved);
  FAILS(cimhare_object_describe(ds, NONE, &o), ARGUMENT);
  uint32_t gone, line_5;
  OK(cimhare_object_find(ds, str("_7"), &gone));
  OK(cimhare_object_describe(ds, gone, &o));
  CHECK(!o.is_resolved && o.class_id == NONE);
  OK(cimhare_object_find(ds, str("_5"), &line_5));
  cimhare_ids ids;
  OK(cimhare_objects(ds, NONE, &ids));
  size_t all = ids.len;
  OK(cimhare_objects(ds, line, &ids));
  size_t lines = ids.len;
  CHECK(lines >= 5 && all == lines + 1);
  FAILS(cimhare_objects(ds, classes, &ids), ARGUMENT);

  cimhare_value v;
  OK(cimhare_get(ds, line_1, r_id, &v));
  CHECK(v.value_type == CIMHARE_TYPE_FLOAT && v.number == 1.5);
  OK(cimhare_get(ds, line_1, name_id, &v));
  CHECK(v.value_type == CIMHARE_TYPE_TEXT && is(v.text, "a <b> c") && v.language.ptr == NULL);
  OK(cimhare_get(ds, line_1, color, &v));
  CHECK(v.value_type == CIMHARE_TYPE_ENUMERATION && is(v.text, "Color.red"));
  OK(cimhare_get(ds, line_1, address, &v));
  CHECK(v.value_type == CIMHARE_TYPE_NONE);
  FAILS(cimhare_get(ds, line_1, pins, &v), ARGUMENT);
  FAILS(cimhare_get(ds, line_1, NONE, &v), ARGUMENT);
  FAILS(cimhare_targets(ds, line_1, r_id, &ids), ARGUMENT);
  OK(cimhare_targets(ds, line_1, pins, &ids));
  CHECK(ids.len == 0 && ids.ptr == NULL);
  OK(cimhare_targets(ds, line_5, pins, &ids));
  CHECK(ids.len == 1);
  uint32_t first_pin = ids.ptr[0]; /* results last until the next call */
  OK(cimhare_get(ds, first_pin, pin_line, &v));
  CHECK(v.value_type == CIMHARE_TYPE_OBJECT && v.object == line_5);

  /* typed, for generated code */
  double rv = -1;
  bool present = true;
  OK(cimhare_get_float(ds, line_1, r_id, &rv, &present));
  CHECK(present && rv == 1.5);
  rv = -1;
  FAILS(cimhare_get_float(ds, line_5, address, &rv, &present), ARGUMENT); /* compound */
  uint32_t target = 0;
  OK(cimhare_get_object(ds, first_pin, pin_line, &target, &present));
  CHECK(present && target == line_5);
  OK(cimhare_get_object(ds, gone, pin_line, &target, &present)); /* the same as cimhare_get */
  OK(cimhare_get(ds, gone, pin_line, &v));
  CHECK(present == (v.value_type == CIMHARE_TYPE_OBJECT) && (!present || target == v.object));
  FAILS(cimhare_get_object(ds, line_1, pins, &target, &present), ARGUMENT);
  FAILS(cimhare_get_float(ds, line_1, name_id, &rv, &present), ARGUMENT);
  FAILS(cimhare_get_float(ds, line_1, pins, &rv, &present), ARGUMENT);
  int64_t i;
  FAILS(cimhare_get_integer(ds, line_1, r_id, &i, &present), ARGUMENT);
  FAILS(cimhare_get_float(ds, line_1, r_id, NULL, &present), ARGUMENT);

  /* many objects; the result of one call is an argument of the next */
  cimhare_ids sources, targets;
  OK(cimhare_objects(ds, line, &ids));
  OK(cimhare_follow(ds, ids.ptr, ids.len, str("Pins"), &sources, &targets));
  CHECK(sources.len == targets.len && sources.len == 3);
  FAILS(cimhare_follow(ds, &line_1, 1, str("r"), &sources, &targets), ARGUMENT);
  cimhare_table *t = NULL;
  cimhare_str paths[] = {str("r"), str("name"), str("color")};
  OK(cimhare_objects(ds, line, &ids));
  OK(cimhare_table_new(ds, ids.ptr, ids.len, paths, 3, &t));
  cimhare_column r, n, c;
  OK(cimhare_table_column(t, 0, &r));
  OK(cimhare_table_column(t, 1, &n));
  OK(cimhare_table_column(t, 2, &c));
  FAILS(cimhare_table_column(t, 3, &c), ARGUMENT);
  CHECK(r.len == lines && r.value_type == CIMHARE_TYPE_FLOAT && r.integers == NULL);
  CHECK(c.value_type == CIMHARE_TYPE_ENUMERATION);
  int found = 0;
  for (size_t i = 0; i < lines; i++) {
    int valid = r.validity[i / 8] >> (i % 8) & 1;
    CHECK(valid == !isnan(r.numbers[i]));
    cimhare_str text = {n.text + n.offsets[i], (size_t)(n.offsets[i + 1] - n.offsets[i])};
    found += is(text, "a <b> c") && r.numbers[i] == 1.5;
  }
  CHECK(found == 1 && n.offsets[0] == 0);
  cimhare_table_free(t);
  cimhare_str many = str("Pins/name"), unknown = str("x");
  FAILS(cimhare_table_new(ds, &line_1, 1, &many, 1, &t), ARGUMENT);
  FAILS(cimhare_table_new(ds, &line_1, 1, &unknown, 1, &t), NOT_FOUND);
  FAILS(cimhare_table_new(ds, &NONE, 1, paths, 1, &t), ARGUMENT);
  FAILS(cimhare_table_new(ds, &line_1, SIZE_MAX, paths, 1, &t), ARGUMENT);
  OK(cimhare_table_new(ds, NULL, 0, paths, 2, &t));
  OK(cimhare_table_column(t, 1, &n));
  CHECK(n.len == 0);
  cimhare_table_free(t);

  /* changes */
  cimhare_edit *e = NULL;
  OK(cimhare_edit_new(ds, &e));
  cimhare_value x = {0};
  x.value_type = CIMHARE_TYPE_FLOAT;
  x.number = 7;
  OK(cimhare_edit_set(e, line_1, r_id, &x, NONE));
  OK(cimhare_get(ds, line_1, r_id, &v));
  CHECK(v.number == 1.5); /* not before the commit */
  x.value_type = CIMHARE_TYPE_TEXT;
  x.text = str("new");
  FAILS(cimhare_edit_set(e, line_1, r_id, &x, NONE), EDIT);
  OK(cimhare_edit_set(e, line_1, name_id, &x, 0));
  FAILS(cimhare_edit_set(e, line_1, name_id, &x, 1), ARGUMENT);
  x.text = str("Color.blue");
  OK(cimhare_edit_set(e, line_1, color, &x, NONE));
  FAILS(cimhare_edit_set(e, line_1, pins, &x, NONE), ARGUMENT);
  x.value_type = 99;
  FAILS(cimhare_edit_set(e, line_1, r_id, &x, NONE), ARGUMENT);
  OK(cimhare_edit_commit(e));
  OK(cimhare_get(ds, line_1, r_id, &v));
  CHECK(v.number == 7);
  OK(cimhare_get(ds, line_1, name_id, &v));
  CHECK(is(v.text, "new"));
  OK(cimhare_get(ds, line_1, color, &v));
  CHECK(is(v.text, "Color.blue"));

  OK(cimhare_edit_new(ds, &e));
  x.value_type = CIMHARE_TYPE_NONE;
  OK(cimhare_edit_set(e, line_1, name_id, &x, NONE));
  uint32_t two[] = {line_1, line_5};
  double numbers[] = {100, NAN};
  OK(cimhare_edit_set_numbers(e, two, numbers, 2, str("r")));
  FAILS(cimhare_edit_set_numbers(e, two, numbers, 2, str("x")), NOT_FOUND);
  OK(cimhare_edit_commit(e));
  OK(cimhare_get(ds, line_1, r_id, &v));
  CHECK(v.number == 100);
  OK(cimhare_get(ds, line_5, r_id, &v));
  CHECK(v.value_type == CIMHARE_TYPE_NONE);
  rv = 42;
  OK(cimhare_get_float(ds, line_5, r_id, &rv, &present));
  CHECK(!present && rv == 42);
  OK(cimhare_edit_new(ds, &e));
  OK(cimhare_edit_set_float(e, line_5, r_id, 2.25));
  FAILS(cimhare_edit_set_float(e, line_5, name_id, 1), ARGUMENT);
  FAILS(cimhare_edit_set_integer(e, line_5, r_id, 1), ARGUMENT);
  FAILS(cimhare_edit_set_boolean(e, line_5, r_id, true), ARGUMENT);
  OK(cimhare_edit_commit(e));
  OK(cimhare_get_float(ds, line_5, r_id, &rv, &present));
  CHECK(present && rv == 2.25);
  OK(cimhare_get(ds, line_1, name_id, &v));
  CHECK(v.value_type == CIMHARE_TYPE_NONE);
  FAILS(cimhare_edit_commit(NULL), ARGUMENT);

  /* dropped */
  OK(cimhare_edit_new(ds, &e));
  x.value_type = CIMHARE_TYPE_INTEGER;
  x.integer = 5;
  OK(cimhare_edit_set(e, line_1, r_id, &x, NONE));
  cimhare_edit_free(e);
  OK(cimhare_get(ds, line_1, r_id, &v));
  CHECK(v.number == 100);

  /* links and new objects; a change can use what the edit created before */
  OK(cimhare_targets(ds, line_5, pins, &ids));
  uint32_t pin_5 = ids.ptr[0], new_line, new_pin;
  OK(cimhare_edit_new(ds, &e));
  x.value_type = CIMHARE_TYPE_OBJECT;
  x.object = line_1;
  OK(cimhare_edit_set(e, pin_5, pin_line, &x, NONE)); /* moves the pin */
  FAILS(cimhare_edit_create(e, line, str("a b"), NONE, &id), EDIT);
  FAILS(cimhare_edit_create(e, NONE, none, NONE, &id), ARGUMENT);
  OK(cimhare_edit_create(e, line, str("_new"), NONE, &new_line));
  OK(cimhare_edit_create(e, pin, none, NONE, &new_pin));
  x.object = new_line;
  OK(cimhare_edit_set(e, new_pin, pin_line, &x, NONE));
  x.object = new_pin;
  FAILS(cimhare_edit_set(e, new_pin, pin_line, &x, NONE), EDIT); /* a pin is no line */
  OK(cimhare_edit_commit(e));
  OK(cimhare_targets(ds, line_1, pins, &ids));
  CHECK(ids.len == 1 && ids.ptr[0] == pin_5);
  OK(cimhare_targets(ds, line_5, pins, &ids));
  CHECK(ids.len == 0);
  OK(cimhare_targets(ds, new_line, pins, &ids));
  CHECK(ids.len == 1 && ids.ptr[0] == new_pin);
  OK(cimhare_object_describe(ds, new_pin, &o));
  CHECK(has(o.iri, "urn:uuid:") && o.class_id == pin && o.is_resolved);

  /* a pin needs its line */
  cimhare_deletion_plan plan;
  OK(cimhare_deletion(ds, &new_line, 1, false, &plan));
  CHECK(plan.objects.len == 1 && plan.unlinked_count == 0 && plan.needed_by_count == 1);
  CHECK(plan.needed_by[0].object == new_pin && plan.needed_by[0].property == pin_line &&
        plan.needed_by[0].target == new_line);
  OK(cimhare_deletion(ds, &new_line, 1, true, &plan));
  CHECK(plan.objects.len == 2 && plan.objects.ptr[0] == new_line && plan.needed_by_count == 0);
  FAILS(cimhare_deletion(ds, &NONE, 1, true, &plan), ARGUMENT);
  OK(cimhare_edit_new(ds, &e));
  OK(cimhare_edit_delete(e, &new_line, 1, false));
  FAILS(cimhare_edit_commit(e), EDIT);
  const cimhare_link *by;
  size_t by_count;
  OK(cimhare_refused_by(ds, &by, &by_count));
  CHECK(by_count == 1 && by[0].object == new_pin && by[0].property == pin_line && by[0].target == new_line);
  OK(cimhare_edit_new(ds, &e));
  OK(cimhare_edit_unlink(e, pin_5, pin_line, line_1));
  FAILS(cimhare_edit_commit(e), EDIT);
  OK(cimhare_refused_by(ds, &by, &by_count));
  CHECK(by_count == 0);
  OK(cimhare_edit_new(ds, &e));
  x.value_type = CIMHARE_TYPE_NONE;
  OK(cimhare_edit_set(e, pin_5, pin_line, &x, NONE));
  x.value_type = CIMHARE_TYPE_OBJECT;
  x.object = line_5;
  OK(cimhare_edit_set(e, pin_5, pin_line, &x, NONE)); /* replaced in the same edit */
  OK(cimhare_edit_delete(e, &new_line, 1, true));
  FAILS(cimhare_edit_delete(e, &NONE, 1, true), ARGUMENT);
  FAILS(cimhare_edit_unlink(e, pin_5, r_id, line_1), ARGUMENT);
  OK(cimhare_edit_commit(e));
  FAILS(cimhare_object_find(ds, str("_new"), &id), NOT_FOUND);
  OK(cimhare_targets(ds, line_5, pins, &ids));
  CHECK(ids.len == 1 && ids.ptr[0] == pin_5);

  /* a new file, that adds to an object no loaded file defines */
  uint32_t ssh, far;
  cimhare_str keywords[] = {str("SSH")}, needs[] = {str("urn:uuid:a")}, wrong = str("XX");
  cimhare_new_file_options nf = {0};
  nf.profiles = &wrong;
  nf.profile_count = 1;
  FAILS(cimhare_new_file(ds, &nf, &ssh), ARGUMENT);
  FAILS(cimhare_new_file(ds, NULL, &ssh), ARGUMENT);
  nf.name = str("ssh.xml");
  nf.profiles = keywords;
  nf.dependent_on = needs;
  nf.dependent_on_count = 1;
  nf.version = str("3");
  OK(cimhare_new_file(ds, &nf, &ssh));
  cimhare_instance_info ii;
  OK(cimhare_instance_describe(ds, ssh, &ii));
  CHECK(is(ii.name, "ssh.xml") && is(ii.version, "3") && ii.id.ptr != NULL && ii.description.ptr == NULL);
  CHECK(ii.profiles.len == 1 && ii.dependent_on.len == 1 && is(ii.dependent_on.ptr[0], "urn:uuid:a"));
  CHECK(ii.supersedes.len == 0 && ii.profile_uris.len >= 1);
  FAILS(cimhare_instance_describe(ds, 99, &ii), ARGUMENT);
  CHECK(cimhare_instance_count(ds) == 2);
  OK(cimhare_edit_new(ds, &e));
  FAILS(cimhare_edit_describe(e, ssh, str("_far"), pin, &far), EDIT); /* not in SSH */
  OK(cimhare_edit_describe(e, ssh, str("_far"), line, &far));
  x.value_type = CIMHARE_TYPE_TEXT;
  x.text = str("far");
  OK(cimhare_edit_set(e, far, name_id, &x, NONE));
  OK(cimhare_edit_commit(e));
  OK(cimhare_get(ds, far, name_id, &v));
  CHECK(is(v.text, "far"));
  /* what the files say about it */
  cimhare_ids from, refer;
  const cimhare_value *values;
  OK(cimhare_object_instances(ds, far, &from));
  CHECK(from.len == 1 && from.ptr[0] == ssh);
  OK(cimhare_get_all(ds, far, name_id, &from, &values));
  CHECK(from.len == 1 && from.ptr[0] == ssh && is(values[0].text, "far"));
    OK(cimhare_get_all(ds, far, pins, &from, &values)); /* also the targets of an association */
    for (size_t i = 0; i < from.len; i++) CHECK(values[i].value_type == CIMHARE_TYPE_OBJECT);
  OK(cimhare_undefined(ds, &from));
  found = 0;
  for (size_t i = 0; i < from.len; i++) found += from.ptr[i] == far;
  CHECK(found == 1);
  OK(cimhare_unresolved(ds, &from));
  CHECK(from.len >= 1);
  OK(cimhare_referrers(ds, line_5, &refer, &from));
  CHECK(from.len == 1 && from.ptr[0] == pin_5 && refer.ptr[0] == pin_line);
  const cimhare_conflict *conflicts;
  size_t conflict_count;
  OK(cimhare_conflicts(ds, &conflicts, &conflict_count));
  CHECK(conflict_count == 0 && conflicts == NULL);
  cimhare_checkpoint *before = NULL;
  OK(cimhare_checkpoint_new(ds, none, &before));
  OK(cimhare_edit_new(ds, &e));
  OK(cimhare_edit_describe(e, ssh, str("_1"), line, &id));
  x.text = str("other");
  OK(cimhare_edit_set(e, line_1, name_id, &x, 0));
  OK(cimhare_edit_set(e, line_1, name_id, &(cimhare_value){.value_type = CIMHARE_TYPE_TEXT, .text = str("ssh")}, ssh));
  OK(cimhare_edit_commit(e));
  OK(cimhare_conflicts(ds, &conflicts, &conflict_count));
  CHECK(conflict_count == 1 && conflicts[0].object == line_1 && conflicts[0].property == name_id);
  CHECK(conflicts[0].instances.len == 2 && conflicts[0].instances.ptr[0] == 0);
  /* one value for many, or one each */
  OK(cimhare_edit_new(ds, &e));
  cimhare_value each[] = {{.value_type = CIMHARE_TYPE_FLOAT, .number = 8}, {.value_type = CIMHARE_TYPE_NONE}};
  OK(cimhare_edit_set_many(e, two, 2, str("r"), each, 1));
  each[0].number = 9;
  OK(cimhare_edit_set_many(e, two, 2, str("r"), each, 2));
  FAILS(cimhare_edit_set_many(e, two, 1, str("r"), each, 2), ARGUMENT);
  FAILS(cimhare_edit_set_many(e, two, 2, str("Pins"), each, 1), ARGUMENT);
  OK(cimhare_edit_commit(e));
  OK(cimhare_get(ds, line_1, r_id, &v));
  CHECK(v.number == 9);
  OK(cimhare_get(ds, line_5, r_id, &v));
  CHECK(v.number == 8);
  OK(cimhare_undo_to(before));
  cimhare_checkpoint_free(before);
  OK(cimhare_edit_new(ds, &e));
  x.value_type = CIMHARE_TYPE_FLOAT;
  FAILS(cimhare_edit_set(e, far, r_id, &x, NONE), EDIT); /* r is in EQ, which does not define it */
  OK(cimhare_edit_commit(e));

  /* a file taken out, in one commit; its id stays its own */
  bool removed;
  cimhare_checkpoint *with_ssh = NULL;
  OK(cimhare_checkpoint_new(ds, none, &with_ssh));
  OK(cimhare_edit_new(ds, &e));
  FAILS(cimhare_edit_remove(e, 99), ARGUMENT);
  OK(cimhare_edit_remove(e, ssh));
  OK(cimhare_edit_commit(e));
  OK(cimhare_edit_new(ds, &e));
  FAILS(cimhare_edit_remove(e, ssh), EDIT);
  OK(cimhare_edit_commit(e));
  CHECK(cimhare_instance_count(ds) == 1);
  OK(cimhare_instances(ds, &from));
  CHECK(from.len == 1 && from.ptr[0] == 0);
  OK(cimhare_instance_is_removed(ds, ssh, &removed));
  CHECK(removed);
  OK(cimhare_instance_describe(ds, ssh, &ii));
  CHECK(is(ii.name, "ssh.xml"));
  OK(cimhare_undo_to(with_ssh));
  cimhare_checkpoint_free(with_ssh);
  OK(cimhare_instance_is_removed(ds, ssh, &removed));
  CHECK(!removed && cimhare_instance_count(ds) == 2);

  /* journal: messages, history, net effect, undo, listeners */
  cimhare_checkpoint *cp = NULL;
  OK(cimhare_checkpoint_new(ds, str("start"), &cp));
  int calls = 0;
  uint64_t listener;
  OK(cimhare_subscribe(ds, listen, &calls, &listener));
  FAILS(cimhare_subscribe(ds, NULL, NULL, &listener), ARGUMENT);
  OK(cimhare_edit_new(ds, &e));
  OK(cimhare_edit_message(e, str("new name")));
  x.value_type = CIMHARE_TYPE_TEXT;
  x.text = str("named");
  OK(cimhare_edit_set(e, line_1, name_id, &x, NONE));
  OK(cimhare_edit_commit(e));
  CHECK(calls == 1 && last_kind == CIMHARE_EVENT_KIND_COMMIT && last_count == 1);
  CHECK(last_named);
  const cimhare_commit *commits;
  size_t count;
  OK(cimhare_history(cp, &commits, &count));
  CHECK(count == 1 && is(commits[0].message, "new name") && !commits[0].is_load);
  CHECK(commits[0].time > 1700000000 && commits[0].change_count == 1);
  uint64_t commit = commits[0].number;
  const cimhare_checkpoint_info *held;
  OK(cimhare_checkpoints(ds, &held, &count));
  CHECK(count == 1 && held[0].is_valid && held[0].number == cimhare_checkpoint_number(cp));
  CHECK(cimhare_checkpoint_number(NULL) == 0);
  FAILS(cimhare_history(NULL, &commits, &count), ARGUMENT);
  const cimhare_change *changes;
  OK(cimhare_changes(cp, &changes, &count));
  CHECK(count == 1 && changes[0].kind == CIMHARE_CHANGE_KIND_SET && changes[0].object == line_1);
  CHECK(changes[0].property == name_id && changes[0].after_count == 1 && is(changes[0].after[0].text, "named"));
  CHECK(changes[0].before_count == 0 && changes[0].before == NULL);
  OK(cimhare_commit_changes(cp, commit, &changes, &count));
  CHECK(count == 1 && changes[0].object == line_1 && changes[0].after_count == 1 && is(changes[0].after[0].text, "named"));
  FAILS(cimhare_commit_changes(cp, commit + 1, &changes, &count), ARGUMENT);
  bool done;
  OK(cimhare_undo(ds, &done));
  CHECK(done && calls == 2 && last_kind == CIMHARE_EVENT_KIND_UNDO);
  OK(cimhare_get(ds, line_1, name_id, &v));
  CHECK(v.value_type == CIMHARE_TYPE_NONE);
  OK(cimhare_undo(ds, &done));
  CHECK(!done);
  OK(cimhare_redo(ds, &done));
  CHECK(done && last_kind == CIMHARE_EVENT_KIND_REDO);
  OK(cimhare_get(ds, line_1, name_id, &v));
  CHECK(is(v.text, "named"));
  OK(cimhare_undo_to(cp));
  CHECK(calls == 4);
  OK(cimhare_unsubscribe(ds, listener));
  cimhare_checkpoint_free(cp);
  cimhare_checkpoint_free(NULL);
  OK(cimhare_redo(ds, &done));
  CHECK(!done); /* released: nothing is kept */

  /* several calls as one: what comes after the mark is dropped */
  OK(cimhare_checkpoint_new(ds, (cimhare_str){NULL, 0}, &cp));
  uint32_t half;
  size_t mark;
  OK(cimhare_edit_new(ds, &e));
  OK(cimhare_edit_create(e, line, str("_half"), 0, &half));
  OK(cimhare_edit_mark(e, &mark));
  CHECK(mark == 1);
  OK(cimhare_edit_set_float(e, half, r_id, 1));
  OK(cimhare_edit_rollback(e, mark));
  /* any attribute that the file must have, as this profile has no mRID */
  OK(cimhare_edit_set_mrid(e, half, name_id));
  FAILS(cimhare_edit_set_mrid(e, half, pins), ARGUMENT);
  OK(cimhare_edit_commit(e));
  OK(cimhare_get(ds, half, r_id, &v));
  CHECK(v.value_type == CIMHARE_TYPE_NONE);
  OK(cimhare_get(ds, half, name_id, &v));
  CHECK(is(v.text, "half"));
  OK(cimhare_changes(cp, &changes, &count));
  CHECK(changes[0].kind == CIMHARE_CHANGE_KIND_CREATE && changes[0].object == half && changes[0].alone);
  CHECK(count == 2 && !changes[1].alone);
  CHECK(changes[1].object_class == line && changes[1].target_class == NONE);
  cimhare_checkpoint_free(cp);

  /* threads: the value only grows, so a later read never sees less */
  pthread_t threads[4];
  for (int i = 0; i < 4; i++) CHECK(pthread_create(&threads[i], NULL, read_many, NULL) == 0);
  for (int i = 1; i <= 500; i++) {
    double next = 100 + i;
    OK(cimhare_edit_new(ds, &e));
    OK(cimhare_edit_set_numbers(e, &line_1, &next, 1, str("r")));
    OK(cimhare_edit_commit(e));
  }
  for (int i = 0; i < 4; i++) CHECK(pthread_join(threads[i], NULL) == 0);

  /* writing with options: the reference check, and a new header after a header edit */
  {
    char path[4096];
    cimhare_write_options wo = {0};
    cimhare_write_report report;
    snprintf(path, sizeof path, "%s-warn", argv[3]);
    OK(cimhare_write_files(ds, str(path), &wo, &report));
    CHECK(report.file_count >= 1 && report.stale.len == 0);
    CHECK(report.files[0].instance == 0 && is(report.files[0].name, "forms.xml") && report.files[0].id.ptr != NULL);
    CHECK(report.files[0].new_header && report.files[0].supersedes.ptr != NULL && report.not_loaded.len == 1);
    size_t missing = report.missing_count;
    CHECK(missing > 0 && report.missing[0].instance == 0); /* #_7#_8 is defined nowhere */
    wo.check = CIMHARE_CHECK_FAIL;
    snprintf(path, sizeof path, "%s-fail", argv[3]);
    FAILS(cimhare_write_files(ds, str(path), &wo, &report), FORMAT);
    CHECK(report.missing_count == missing && report.file_count == 0);
    wo.check = 7;
    FAILS(cimhare_write_files(ds, str(path), &wo, NULL), ARGUMENT);
    OK(cimhare_edit_new(ds, &e));
    cimhare_str text = str("edited in C");
    OK(cimhare_edit_header(e, 0, CIMHARE_HEADER_FIELD_DESCRIPTION, &text, 1));
    FAILS(cimhare_edit_header(e, 0, 9, &text, 1), ARGUMENT);
    cimhare_checkpoint *before_header;
    OK(cimhare_checkpoint_new(ds, none, &before_header));
    OK(cimhare_edit_commit(e));
    const cimhare_change *headers;
    size_t header_count;
    OK(cimhare_changes(before_header, &headers, &header_count));
    CHECK(header_count == 1 && headers[0].kind == CIMHARE_CHANGE_KIND_HEADER);
    CHECK(headers[0].object == NONE && headers[0].instance == 0);
    cimhare_checkpoint_free(before_header);
    wo.check = CIMHARE_CHECK_OFF;
    cimhare_str ssh = str("EQ");
    wo.profiles = &ssh;
    wo.profile_count = 1;
    snprintf(path, sizeof path, "%s-header", argv[3]);
    OK(cimhare_write_files(ds, str(path), &wo, &report));
    CHECK(report.file_count == 1 && report.missing_count == 0);
    char file[4200];
    snprintf(file, sizeof file, "%s/forms.xml", path);
    FILE *f = fopen(file, "rb");
    CHECK(f != NULL);
    static char written[1 << 16];
    size_t n = fread(written, 1, sizeof written - 1, f);
    fclose(f);
    written[n] = 0;
    CHECK(strstr(written, "edited in C") != NULL);
    CHECK(strstr(written, "Model.Supersedes rdf:resource=\"urn:uuid:") != NULL); /* the id of the first write */
    /* the binary format by option, whatever the extension */
    wo.format = CIMHARE_FORMAT_BINARY;
    snprintf(path, sizeof path, "%s-whole.bin", argv[3]);
    OK(cimhare_write_files(ds, str(path), &wo, &report));
    CHECK(report.file_count == 0 && report.missing_count == 0);
    f = fopen(path, "rb");
    CHECK(f != NULL);
    fclose(f);
    wo.format = 9;
    FAILS(cimhare_write_files(ds, str(path), &wo, NULL), ARGUMENT);
    /* Arrow: one file per class */
    cimhare_strs arrows;
    snprintf(path, sizeof path, "%s-arrow", argv[3]);
    OK(cimhare_write_arrow(ds, str(path), &arrows));
    CHECK(arrows.len >= 1 && has(arrows.ptr[0], ".arrow"));
    FAILS(cimhare_write_arrow(ds, str(path), NULL), IO); /* never overwrites */
  }

  /* queries */
  {
    cimhare_result *found = NULL;
    cimhare_result_info info;
    cimhare_result_values column;
    cimhare_str text = str("SELECT ?l ?t ?x (1 AS ?one) (true AS ?yes) { ?l a ?t }");
    cimhare_query_options options = {0};
    OK(cimhare_query(ds, text, NULL, &found));
    OK(cimhare_result_describe(found, &info));
    CHECK(info.row_count > 1 && info.names.len == 5 && is(info.names.ptr[4], "yes"));
    CHECK(!info.is_answer && info.warnings.len == 0);
    size_t rows = info.row_count;
    size_t objects = 0;
    OK(cimhare_result_column(found, 0, &column));
    for (size_t i = 0; i < rows; i++) {
      if (column.kinds[i] == CIMHARE_TYPE_OBJECT) {
        cimhare_object_info o;
        OK(cimhare_object_describe(ds, (uint32_t)column.values[i], &o));
        objects++;
      } else {
        CHECK(column.kinds[i] == CIMHARE_TYPE_IRI && column.offsets[i + 1] > column.offsets[i]);
      }
    }
    CHECK(objects > 0);
    OK(cimhare_result_column(found, 1, &column));
    CHECK(column.kinds[0] == CIMHARE_TYPE_IRI);
    CHECK(memcmp(column.text + column.offsets[0], "http", 4) == 0);
    OK(cimhare_result_column(found, 2, &column));
    CHECK(column.kinds[rows - 1] == CIMHARE_TYPE_NONE);
    OK(cimhare_result_column(found, 3, &column));
    CHECK(column.kinds[0] == CIMHARE_TYPE_INTEGER && column.values[0] == 1);
    OK(cimhare_result_column(found, 4, &column));
    CHECK(column.kinds[0] == CIMHARE_TYPE_BOOLEAN && column.values[0] == 1);
    FAILS(cimhare_result_column(found, 5, &column), ARGUMENT);
    cimhare_result_free(found);

    uint32_t no_files = 0;
    options.instances = &no_files; /* not NULL, and none of them */
    OK(cimhare_query(ds, text, &options, &found));
    OK(cimhare_result_describe(found, &info));
    CHECK(info.row_count == 0);
    cimhare_result_free(found);
    options.instance_count = 1;
    no_files = NONE;
    FAILS(cimhare_query(ds, text, &options, &found), ARGUMENT);
    memset(&options, 0, sizeof options);
    options.text_values = true;
    cimhare_str typed = str("ASK { ?l ex:Line.r ?r FILTER(isNumeric(?r)) }");
    OK(cimhare_query(ds, typed, NULL, &found));
    OK(cimhare_result_describe(found, &info));
    CHECK(info.is_answer && info.answer && info.names.len == 0);
    cimhare_result_free(found);
    OK(cimhare_query(ds, typed, &options, &found));
    OK(cimhare_result_describe(found, &info));
    CHECK(info.is_answer && !info.answer);
    cimhare_result_free(found);
    memset(&options, 0, sizeof options);

    /* graphs, and values of enumerations */
    cimhare_str graph;
    OK(cimhare_instance_graph_name(ds, 0, true, &graph));
    CHECK(has(graph, "file:"));
    options.graphs_of_files = true;
    OK(cimhare_query(ds, str("SELECT DISTINCT ?g ?c { GRAPH ?g { ?l ext:Thing.color ?c } } ORDER BY ?g"), &options,
                     &found));
    OK(cimhare_result_describe(found, &info));
    CHECK(info.row_count > 0);
    OK(cimhare_result_column(found, 0, &column));
    CHECK(column.kinds[0] == CIMHARE_TYPE_IRI && strncmp(column.text, "file:", 5) == 0);
    OK(cimhare_result_column(found, 1, &column));
    CHECK(column.kinds[0] == CIMHARE_TYPE_ENUMERATION);
    cimhare_literal_info literal;
    cimhare_profiles *of_dataset = NULL;
    OK(cimhare_dataset_profiles(ds, &of_dataset));
    OK(cimhare_literal_describe(of_dataset, (uint32_t)column.values[0], &literal));
    CHECK(has(literal.iri, "Color."));
    cimhare_profiles_free(of_dataset);
    cimhare_result_free(found);
    FAILS(cimhare_instance_graph_name(ds, NONE, true, &graph), ARGUMENT);
    options.timeout = -1;
    FAILS(cimhare_query(ds, text, &options, &found), ARGUMENT);
    options.timeout = 0.02;
    text = str("SELECT (COUNT(*) AS ?n) { ?a ?b ?c . ?d ?e ?f . ?g ?h ?i . ?j ?k ?l . ?m ?o ?p . ?q ?r ?s . ?t "
               "?u ?v FILTER(?a != ?d) }");
    CHECK(cimhare_query(ds, text, &options, &found) == CIMHARE_STATUS_ERROR_TIMEOUT);
    CHECK(cimhare_query(ds, str("SELECT"), NULL, &found) == CIMHARE_STATUS_ERROR_QUERY);
    CHECK(has(cimhare_last_error(), "not a valid query"));
    FAILS(cimhare_query(ds, text, NULL, NULL), ARGUMENT);
    cimhare_result_free(NULL);
  }

  /* validation */
  {
    static const char ttl[] =
        "@prefix sh: <http://www.w3.org/ns/shacl#> . @prefix c: <http://example.org/cim#> . @prefix s: <http://s#> .\n"
        "s:R a sh:PropertyShape ; sh:targetClass c:Line ; sh:path c:Line.r ; sh:maxInclusive 1.0 ;\n"
        "  sh:message 'too much' ; sh:name 'R' ; sh:js 'x' .\n";
    cimhare_input file = {str("r.ttl"), (const uint8_t *)ttl, sizeof ttl - 1};
    cimhare_shapes *shapes = NULL;
    cimhare_shapes_info about;
    cimhare_shape_file shape_file;
    cimhare_shape_problem problem;
    OK(cimhare_shapes_load(&file, 1, &shapes));
    OK(cimhare_shapes_describe(shapes, &about));
    CHECK(about.file_count == 1 && about.problem_count == 1);
    OK(cimhare_shapes_file(shapes, 0, &shape_file));
    CHECK(is(shape_file.name, "r.ttl") && !shape_file.iri.ptr && !shape_file.profile.ptr);
    OK(cimhare_shapes_problem(shapes, 0, &problem));
    CHECK(is(problem.file, "r.ttl") && is(problem.shape, "http://s#R") && has(problem.reason, "sh:js"));
    FAILS(cimhare_shapes_file(shapes, 1, &shape_file), ARGUMENT);
    FAILS(cimhare_shapes_problem(shapes, 1, &problem), ARGUMENT);

    cimhare_report *report = NULL;
    cimhare_report_info size;
    cimhare_validate_options options = {0};
    OK(cimhare_validate(ds, shapes, NULL, &report));
    cimhare_report_free(report);
    options.scope = CIMHARE_SCOPE_TOGETHER;
    options.threads = 1;
    OK(cimhare_validate(ds, shapes, &options, &report));
    cimhare_shapes_free(shapes); /* the report stays valid */
    OK(cimhare_report_describe(report, &size));
    CHECK(!size.conforms && size.result_count > 0 && size.run_count == 1 && size.not_run_count == 1);
    for (size_t i = 0; i < size.result_count; i++) {
      cimhare_validation_result x;
      OK(cimhare_report_result(ds, report, i, &x));
      CHECK(x.object.value_type == CIMHARE_TYPE_OBJECT && x.object.text.len > 0 && is(x.class_name, "Line"));
      CHECK(is(x.property, "Line.r") && is(x.property_iri, "http://example.org/cim#Line.r"));
      CHECK(x.value.value_type == CIMHARE_TYPE_TEXT || x.value.number > 1);
      CHECK(is(x.severity, "Violation") && is(x.message, "too much") && has(x.expected, "at most 1"));
      CHECK(is(x.constraint, "MaxInclusive") && is(x.shape, "http://s#R") && is(x.shape_name, "R"));
      CHECK(is(x.shape_file, "r.ttl") && x.instance != NONE);
    }
    cimhare_validation_result x;
    FAILS(cimhare_report_result(ds, report, size.result_count, &x), ARGUMENT);
    cimhare_run run;
    OK(cimhare_report_run(report, 0, &run));
    CHECK(is(run.shape_file, "r.ttl") && is(run.scope, "together") && run.result_count == size.result_count);
    CHECK(run.instances.len >= 1);
    FAILS(cimhare_report_run(report, 1, &run), ARGUMENT);
    cimhare_not_run not_run;
    OK(cimhare_report_not_run(report, 0, &not_run));
    CHECK(is(not_run.shape_file, "r.ttl") && is(not_run.shape, "http://s#R") && not_run.instance == NONE);
    CHECK(has(not_run.reason, "sh:js"));
    FAILS(cimhare_report_not_run(report, 1, &not_run), ARGUMENT);
    char target[4096];
    snprintf(target, sizeof target, "%s-report.ttl", argv[3]);
    OK(cimhare_report_write_turtle(ds, report, str(target)));
    FAILS(cimhare_report_write_turtle(ds, report, str(target)), IO); /* it exists */
    remove(target);
    cimhare_report_free(report);

    OK(cimhare_shapes_load(&file, 1, &shapes));
    options.scope = 9;
    FAILS(cimhare_validate(ds, shapes, &options, &report), ARGUMENT);
    options.scope = CIMHARE_SCOPE_TOGETHER;
    options.timeout = 60;
    OK(cimhare_validate(ds, shapes, &options, &report));
    cimhare_report_free(report);
    options.timeout = -1;
    FAILS(cimhare_validate(ds, shapes, &options, &report), ARGUMENT);
    options.timeout = 0;
    options.limit = 1;
    options.severity = CIMHARE_SEVERITY_VIOLATION;
    OK(cimhare_validate(ds, shapes, &options, &report));
    OK(cimhare_report_describe(report, &size));
    CHECK(size.result_count == 1);
    cimhare_report_free(report);
    options.limit = 0;
    options.severity = 3;
    FAILS(cimhare_validate(ds, shapes, &options, &report), ARGUMENT);
    options.severity = CIMHARE_SEVERITY_INFO;
    options.scope = CIMHARE_SCOPE_AUTO;
    options.instances = &NONE;
    options.instance_count = 1;
    FAILS(cimhare_validate(ds, shapes, &options, &report), ARGUMENT);
    FAILS(cimhare_validate(ds, NULL, NULL, &report), ARGUMENT);
    cimhare_shapes_free(shapes);
    file = (cimhare_input){str("/no/such.ttl"), NULL, 0};
    FAILS(cimhare_shapes_load(&file, 1, &shapes), IO);
    file = (cimhare_input){model, NULL, 0};
    FAILS(cimhare_shapes_load(&file, 1, &shapes), FORMAT);
    cimhare_shapes_free(NULL);
    cimhare_report_free(NULL);
  }

  /* writing, and an edit that outlives its dataset */
  cimhare_str out = str(argv[3]);
  OK(cimhare_write(ds, out, true));
  FAILS(cimhare_write(ds, out, true), IO);
  OK(cimhare_edit_new(ds, &e));
  cimhare_dataset_free(ds);
  OK(cimhare_edit_commit(e));
  FAILS(cimhare_read(sets, 0, &(cimhare_input){.name = out}, 1, NULL, &ds), FORMAT);
  sets[0] = p;
  OK(cimhare_read(sets, 1, &(cimhare_input){.name = out}, 1, NULL, &ds));
  OK(cimhare_object_find(ds, str("_1"), &line_1));
  OK(cimhare_get(ds, line_1, r_id, &v));
  CHECK(v.number == 600);

  /* a difference model; `to`, because the ids of files that were written are new */
  const char *difference =
      "<rdf:RDF xmlns:rdf=\"http://www.w3.org/1999/02/22-rdf-syntax-ns#\" xmlns:c=\"http://example.org/cim#\" "
      "xmlns:dm=\"http://iec.ch/TC57/61970-552/DifferenceModel/1#\"><dm:DifferenceModel rdf:about=\"urn:uuid:d\">"
      "<dm:reverseDifferences rdf:parseType=\"Statements\"><rdf:Description rdf:about=\"#_1\">"
      "<c:Line.r>7</c:Line.r></rdf:Description></dm:reverseDifferences>"
      "<dm:forwardDifferences rdf:parseType=\"Statements\"><rdf:Description rdf:about=\"#_1\">"
      "<c:Line.r>8</c:Line.r></rdf:Description></dm:forwardDifferences></dm:DifferenceModel></rdf:RDF>";
  cimhare_input change = {
      .name = str("d.xml"), .data = (const uint8_t *)difference, .size = strlen(difference)};
  cimhare_str file;
  OK(cimhare_instance_name(ds, 0, &file));
  char *name = malloc(file.len); /* valid only until the next call */
  memcpy(name, file.ptr, file.len);
  cimhare_str to = {name, file.len};
  cimhare_read_options how = {.to = &to, .to_count = 1, .message = str("difference")};
  cimhare_applied applied;
  const cimhare_difference_conflict *conflict;
  size_t misfit_count;
  FAILS(cimhare_apply(ds, &change, 1, NULL, &applied), FORMAT);
  OK(cimhare_difference_conflicts(&conflict, &misfit_count));
  CHECK(misfit_count == 0); /* it does not say what it changes */
  FAILS(cimhare_apply(ds, &change, 1, &how, &applied), FORMAT);
  OK(cimhare_difference_conflicts(&conflict, &misfit_count));
  CHECK(misfit_count == 1 && is(conflict->kind, "missing") && is(conflict->file, "d.xml"));
  CHECK(is(conflict->property, "Line.r") && is(conflict->value, "7") && is(conflict->found, "600"));
  FAILS(cimhare_apply(ds, &change, 1, &how, NULL), ARGUMENT);
  OK(cimhare_difference_conflicts(&conflict, &misfit_count));
  CHECK(misfit_count == 0); /* not those of the call before */
  how.ignore_conflicts = true;
  OK(cimhare_apply(ds, &change, 1, &how, &applied));
  CHECK(applied.instances.len == 1 && applied.instances.ptr[0] == 0 && applied.conflict_count == 1);
  CHECK(is(applied.conflicts->object, "_1"));
  OK(cimhare_get(ds, line_1, r_id, &v));
  CHECK(v.number == 8);

  /* written differences: from a file to the changed dataset, and since a checkpoint */
  cimhare_dataset *old;
  cimhare_write_options one = {.check = CIMHARE_CHECK_OFF};
  cimhare_write_report made;
  char dir[4100], back[4200];
  OK(cimhare_read(sets, 1, &(cimhare_input){.name = out}, 1, NULL, &old));
  snprintf(dir, sizeof dir, "%s-diff", argv[3]);
  OK(cimhare_write_differences(ds, str(dir), NULL, old, &one, &made));
  CHECK(made.file_count == 1 && made.files[0].supersedes.ptr != NULL);
  snprintf(back, sizeof back, "%s/%.*s", dir, (int)made.files[0].name.len, made.files[0].name.ptr);
  change = (cimhare_input){.name = str(back)};
  OK(cimhare_apply(old, &change, 1, NULL, &applied));
  OK(cimhare_object_find(old, str("_1"), &line_1));
  OK(cimhare_get(old, line_1, r_id, &v));
  CHECK(v.number == 8);
  cimhare_checkpoint *since;
  OK(cimhare_checkpoint_new(ds, none, &since));
  snprintf(dir, sizeof dir, "%s-diff2", argv[3]);
  OK(cimhare_write_differences(ds, str(dir), since, NULL, &one, &made));
  CHECK(made.file_count == 0); /* nothing changed */
  FAILS(cimhare_write_differences(ds, str(dir), since, old, &one, &made), FORMAT);
  FAILS(cimhare_write_differences(ds, str(dir), NULL, NULL, NULL, NULL), FORMAT);
  FAILS(cimhare_write_differences(ds, str(dir), NULL, ds, NULL, NULL), FORMAT);
  FAILS(cimhare_write_differences(old, str(dir), since, NULL, NULL, NULL), ARGUMENT);
  one.format = CIMHARE_FORMAT_TURTLE;
  FAILS(cimhare_write_differences(ds, str(dir), since, NULL, &one, NULL), FORMAT);
  cimhare_checkpoint_free(since);
  cimhare_dataset_free(old);
  free(name);
  cimhare_dataset_free(ds);
  cimhare_profiles_free(p);
  cimhare_profiles_free(NULL);
  cimhare_dataset_free(NULL);
  cimhare_edit_free(NULL);
  cimhare_table_free(NULL);
  puts("ok");
  return 0;
}
