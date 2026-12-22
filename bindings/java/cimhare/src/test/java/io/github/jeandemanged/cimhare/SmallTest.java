// SPDX-FileCopyrightText: 2026 Damien Jeandemange <damien.jeandemange@gmail.com>
// SPDX-License-Identifier: Apache-2.0
package io.github.jeandemanged.cimhare;

import org.junit.jupiter.api.AfterAll;
import org.junit.jupiter.api.BeforeAll;
import org.junit.jupiter.api.Test;
import org.junit.jupiter.api.io.TempDir;

import java.nio.file.Files;
import java.nio.file.Path;
import java.util.ArrayList;
import java.util.List;
import java.util.NoSuchElementException;

import static org.junit.jupiter.api.Assertions.*;

/** The small hand-written files of the repository: every part of the API. */
class SmallTest {
    static final Path DATA = Path.of(System.getProperty("user.dir"), "../../../tests/data");
    static ProfileSet profiles;

    @BeforeAll
    static void load() {
        profiles = ProfileSet.load(DATA.resolve("rdfs"));
    }
    @AfterAll
    static void free() {
        profiles.close();
    }
    static Dataset read() {
        return Dataset.read(profiles, DATA.resolve("cimxml/forms.xml"));
    }

    @Test
    void profileModel() {
        var eq = profiles.profile("EQ");
        assertSame(eq, profiles.profiles().get(0));
        assertEquals("Equipment", eq.title());
        assertSame(eq, profiles.profile(eq.uris().get(0)));
        var thing = profiles.classInfo("Thing");
        var line = profiles.classInfo("Line");
        assertSame(line, profiles.classInfo(line.iri()));
        assertEquals("Root of everything.", thing.documentation());
        assertTrue(thing.subclasses().contains(line));
        assertEquals(List.of(thing), line.superclasses());
        assertEquals(List.of(thing), line.directSuperclasses());
        assertTrue(line.isA(thing) && !thing.isA(line) && !line.isCompound());
        assertEquals(ClassUsage.CONCRETE, eq.usage(line));
        assertTrue(eq.classes().contains(line) && line.profiles().contains(eq));
        assertTrue(profiles.classInfos().contains(line));

        var r = line.property("r");
        assertSame(r, profiles.property("Line", "r"));
        assertEquals("ohm", r.unit());
        assertSame(line, r.declaringClass());
        assertTrue(line.ownProperties().contains(r) && !line.ownProperties().contains(line.property("name")));
        assertTrue(line.properties().contains(line.property("name")));
        assertNull(r.enumeration());
        assertNull(r.inverse());
        assertEquals(List.of(eq), r.profiles());
        assertNull(r.multiplicity(profiles.profile("SSH")));
        try (var other = ProfileSet.load(DATA.resolve("rdfs"))) { // not the same set
            assertNull(r.multiplicity(other.profile("EQ")));
            assertNotEquals(line, other.classInfo("Line"));
        }

        var color = line.property("color").enumeration();
        assertSame(color, profiles.enumeration("Color"));
        assertTrue(profiles.enumerations().contains(color));
        assertEquals(List.of("red", "blue"), color.literals().stream().map(LiteralInfo::name).toList());
        assertSame(color, color.literals().get(1).enumeration());
        assertNull(color.literals().get(1).documentation());
        var many = line.property("color").multiplicity(eq);
        assertEquals(new Multiplicity(0, Multiplicity.UNBOUNDED), many);
        assertTrue(many.isMany() && !many.isMandatory());

        var pins = line.property("Pins");
        assertEquals(ValueType.OBJECT, pins.valueType());
        assertTrue(pins.isAssociation() && pins.isMany() && !pins.isExchanged());
        assertSame(profiles.classInfo("Pin"), pins.target());
        assertSame(pins, pins.inverse().inverse());
        var one = pins.inverse().multiplicity(eq);
        assertTrue(one.isMandatory() && !one.isMany());

        assertThrows(NoSuchElementException.class, () -> profiles.enumeration("Colour"));
        assertThrows(NoSuchElementException.class, () -> profiles.profile("XX"));
        assertThrows(NoSuchElementException.class, () -> line.property("rr"));
    }

    @Test
    void reading() {
        try (var ds = read()) {
            var line = ds.get("_1");
            assertEquals("Line", line.className());
            // the classes of the dataset are those of the profile set it was read with
            assertEquals(profiles.classInfo("Line"), line.classInfo());
            assertTrue(line.classInfo().isA(profiles.classInfo("Thing")));
            assertEquals(profiles.property("Line", "r"), line.property("r"));
            assertEquals("_1", line.iri());
            assertEquals(1.5, line.get("r"));
            assertEquals(1.5, line.getDouble("r", Double.NaN));
            assertEquals("a <b> c", line.get("name"));
            assertEquals(new Literal("Color.red"), line.get("color"));
            assertEquals("red", ((Literal) line.get("color")).cimName());
            assertTrue(line.has("r"));
            assertNull(ds.get("nope"));
            var r = profiles.property("Line", "r");
            assertEquals("Float", r.type());
            assertEquals(ValueType.FLOAT, r.valueType());
            assertEquals(line.getDouble(r, 0), line.getDouble("Line.r", 0));
            assertEquals(42.0, ds.get("_2").getDouble(r, 42.0)); // absent
            assertThrows(IllegalArgumentException.class, () -> line.getDouble("name", 0));
            assertThrows(NoSuchElementException.class, () -> line.get("nothing"));
            assertInstanceOf(CimObject.Compound.class, ds.get("_2").get("address"));

            var lines = ds.objects("Line");
            assertTrue(lines.size() >= 5);
            assertEquals(lines.size() + 1, ds.objects().size());
            assertEquals(line, lines.get(0));
            var line5 = ds.get("_5");
            var pins = line5.targets("Pins");
            assertEquals(1, pins.size());
            assertEquals(line5, pins.get(0).target("Line"));
            assertTrue(line5.has("Pins"));
            assertFalse(line.has("Pins"));
            assertEquals(List.of(pins.get(0)), lines.follow("Pins").stream().filter(p -> p.equals(pins.get(0))).toList());
            assertEquals(1, ds.instances().size());
            var file = ds.instances().get(0);
            assertTrue(file.name().endsWith("forms.xml"), file.name());
            assertEquals(file, ds.instance(file.name()));
            assertThrows(NoSuchElementException.class, () -> ds.instance("nope"));
            assertFalse(ds.warnings().isEmpty());
        }
    }

    @Test
    void columns() {
        try (var ds = read()) {
            var t = ds.objects("Line").columns("r", "name");
            assertEquals(ValueType.FLOAT, t.type("r"));
            assertEquals(1.5, t.doubles("r")[0]);
            assertTrue(t.isPresent("r", 0));
            assertFalse(t.isPresent("r", 1));
            assertEquals("a <b> c", t.strings("name")[0]);
            assertThrows(IllegalArgumentException.class, () -> t.longs("r"));
            assertThrows(NoSuchElementException.class, () -> t.doubles("x"));
            assertThrows(IndexOutOfBoundsException.class, () -> t.isPresent("r", t.rows()));
            var pins = ds.objects("Pin").columns("Line").objects("Line");
            assertEquals(ds.get("_5"), pins[0]);
        }
    }

    @Test
    void editing() {
        try (var ds = read()) {
            var line = ds.get("_1");
            try (var e = ds.edit("first")) {
                e.set(line, "r", 7.0).set(line, "name", "new").set(line, "color", new Literal("Color.blue"));
                assertEquals(1.5, line.get("r")); // not before the commit
                e.commit();
            }
            assertEquals(7.0, line.get("r"));
            assertEquals("new", line.get("name"));
            try (var e = ds.edit()) {
                e.set(line, "r", 9.0); // closed without commit: dropped
            }
            assertEquals(7.0, line.get("r"));
            assertThrows(EditException.class, () -> line.set("r", "text"));
            line.setDouble(profiles.property("Line", "r"), 2.5);
            assertEquals(2.5, line.get("r"));
            line.unset("name");
            assertNull(line.get("name"));

            CimObject made;
            try (var e = ds.edit("create")) {
                made = e.create("Line", "_new");
                e.set(made, "r", 3.0);
                e.commit();
            }
            assertEquals(3.0, ds.get("_new").get("r"));
            var d = ds.deletion(List.of(made), false);
            assertEquals(List.of(made), d.deleted());
            assertTrue(d.refusing().isEmpty());
            try (var e = ds.edit()) {
                e.delete(List.of(made), false);
                e.commit();
            }
            assertNull(ds.get("_new"));
        }
    }

    @Test
    void journal() {
        try (var ds = read(); var cp = ds.checkpoint("start")) {
            var line = ds.get("_1");
            var events = new ArrayList<Event>();
            var sub = ds.subscribe(events::add);
            try (sub) {
                line.set("r", 4.0);
                try (var e = ds.edit("two")) {
                    e.set(line, "r", 5.0);
                    e.commit();
                }
                assertEquals(2, events.size());
                assertEquals(Event.Kind.COMMIT, events.get(1).kind());
                assertEquals("two", events.get(1).message());
                assertEquals(Change.Kind.SET, events.get(1).changes().get(0).kind());
                assertEquals(5.0, events.get(1).changes().get(0).after());
                assertEquals(4.0, events.get(1).changes().get(0).before());

                var history = ds.history(cp);
                assertEquals(2, history.size());
                assertEquals("two", history.get(1).message());
                assertEquals(1, ds.changes(cp).size()); // net: one value changed

                assertTrue(ds.undo());
                assertEquals(4.0, line.get("r"));
                assertEquals(Event.Kind.UNDO, events.get(2).kind());
                assertTrue(ds.redo());
                assertEquals(5.0, line.get("r"));
                ds.undoTo(cp);
                assertEquals(1.5, line.get("r"));
                sub.close();
                int seen = events.size();
                line.set("r", 8.0);
                assertEquals(seen, events.size());
            }
            // a failing listener is logged, and the commit stays
            var failing = ds.subscribe(ev -> { throw new IllegalStateException("boom"); });
            line.set("r", 9.0);
            assertEquals(9.0, line.get("r"));
            failing.close();
        }
    }

    @Test
    void files() {
        try (var ds = read()) {
            var events = new ArrayList<Event>();
            try (var sub = ds.subscribe(events::add); var cp = ds.checkpoint(null)) {
                assertNotNull(sub);
                var file = ds.newFile("more.xml", List.of("EQ"), List.of(), null);
                assertEquals("more.xml", file.name());
                assertEquals(file, ds.instances().get(1));
                try (var e = ds.edit()) {
                    e.header(file, Edit.HeaderField.DESCRIPTION, "more");
                    e.set(e.create("Line", "_more", file), "r", 1.0);
                    e.commit();
                }
                var made = events.get(events.size() - 1).changes().stream().filter(c -> c.kind() == Change.Kind.CREATE)
                        .findFirst().orElseThrow();
                assertEquals(file, made.file());
                assertEquals(ds.get("_more").iri(), made.object().iri());
                ds.undoTo(cp);
                assertEquals(1, ds.instances().size());
                // the file is gone, and the change still names it
                var gone = events.stream().flatMap(e -> e.changes().stream())
                        .filter(c -> c.kind() == Change.Kind.REMOVE_FILE).findFirst().orElseThrow();
                assertEquals("more.xml", gone.file().name());
            }
        }
    }

    @Test
    void writing(@TempDir Path dir) throws Exception {
        try (var ds = read()) {
            ds.get("_1").set("r", 2.0);
            var report = ds.write(dir.resolve("out"));
            assertEquals(1, report.fileCount());
            assertFalse(report.missing().isEmpty()); // #_7#_8 is defined nowhere
            var ex = assertThrows(WriteException.class,
                    () -> ds.write(dir.resolve("strict"), WriteOptions.defaults().withCheck(WriteOptions.Check.FAIL)));
            assertEquals(report.missing(), ex.missing());
            var missing = ex.missing().get(0);
            assertEquals(ds.instances().get(0), missing.file());
            assertTrue(missing.object().isResolved() && !missing.target().isResolved());
            assertTrue(missing.property().isAssociation());
            ds.write(dir.resolve("one"), WriteOptions.defaults().withFiles(missing.file()));
            try (var stream = Files.list(dir.resolve("out"))) {
                var files = stream.toList();
                assertEquals(1, files.size());
                try (var again = Dataset.read(profiles, files.get(0))) {
                    assertEquals(2.0, again.get("_1").get("r"));
                }
            }
        }
    }

    @Test
    void closing() {
        var ds = read();
        var line = ds.get("_1");
        ds.close();
        ds.close(); // twice is fine
        assertFalse(ds.isOpen());
        assertThrows(IllegalStateException.class, line::iri);
    }
}
