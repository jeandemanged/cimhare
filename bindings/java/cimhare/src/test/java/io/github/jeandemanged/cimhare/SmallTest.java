// SPDX-FileCopyrightText: 2026 Damien Jeandemange <damien.jeandemange@gmail.com>
// SPDX-License-Identifier: Apache-2.0
package io.github.jeandemanged.cimhare;

import org.junit.jupiter.api.AfterAll;
import org.junit.jupiter.api.BeforeAll;
import org.junit.jupiter.api.Test;
import org.junit.jupiter.api.io.TempDir;

import java.nio.file.Files;
import java.nio.file.Path;
import java.time.Duration;
import java.util.ArrayList;
import java.util.List;
import java.util.Map;
import java.util.NoSuchElementException;
import java.util.Set;

import static java.nio.charset.StandardCharsets.UTF_8;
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
            var address = assertInstanceOf(CimObject.Compound.class, ds.get("_2").get("address"));
            assertEquals("Address", address.className());
            assertFalse(address.values().isEmpty());
            assertThrows(NoSuchElementException.class, () -> address.get("nothing"));
            assertEquals(new LangString("spät", "de"), ds.get("_4").get("name"));
            assertTrue(line.isA("Line") && line.isA("Thing") && !line.isA("Pin"));

            var all = line.toMap();
            assertEquals(1.5, all.get("r"));
            assertEquals("a <b> c", all.get("name"));
            assertEquals(ds.get("_5"), ds.get("_5").targets("Pins").get(0).toMap().get("Line"));

            var lines = ds.objects("Line");
            assertTrue(lines.size() >= 5);
            assertEquals(lines.size() + 1, ds.objects().size());
            assertEquals(line, lines.get(0));
            var line5 = ds.get("_5");
            var pins = line5.targets("Pins");
            assertEquals(1, pins.size());
            assertEquals(line5, pins.get(0).target("Line"));
            // with the file that says it, from both sides
            var given = line5.getAll("Pins");
            assertEquals(pins.size(), given.size());
            assertEquals(pins.get(0).getAll("Line"), List.of(new CimObject.Given(given.getFirst().file(), line5)));
            assertTrue(line5.has("Pins"));
            assertFalse(line.has("Pins"));
            assertEquals(List.of(pins.get(0)), lines.follow("Pins").stream().filter(p -> p.equals(pins.get(0))).toList());
            assertEquals(1, ds.instances().size());
            var file = ds.instances().get(0);
            assertTrue(file.name().endsWith("forms.xml"), file.name());
            assertEquals(file, ds.named(file.name()));
            assertThrows(NoSuchElementException.class, () -> ds.named("nope"));
            assertEquals(file, ds.instance("EQ"));
            assertEquals(List.of(file), ds.instancesOf("EQ"));
            assertThrows(NoSuchElementException.class, () -> ds.instance("nope"));
            assertThrows(NoSuchElementException.class, () -> ds.instancesOf("nope"));
            var more = ds.newFile("EQ");
            assertEquals(List.of(file, more), ds.instancesOf("EQ"));
            var several = assertThrows(IllegalArgumentException.class, () -> ds.instance("EQ"));
            assertTrue(several.getMessage().contains(more.name()), several.getMessage());
            assertFalse(ds.warnings().isEmpty());
        }
    }

    @Test
    void readingFromMemory() throws Exception {
        var file = DATA.resolve("cimxml/forms.xml");
        var text = Files.readString(file);
        var wrong = text.replace("http://example.org/cim#", "http://wrong.example/cim#");
        assertNotEquals(text, wrong);
        var options = ReadOptions.defaults().withNamespaceAliases(Map.of("http://wrong.example/cim#", "http://example.org/cim#"));
        try (var other = ProfileSet.load("nc", false, DATA.resolve("rdfs/old-ssh.rdf"));
                var ds = Dataset.read(List.of(other, profiles), options, List.of(Input.of("memory.xml", wrong.getBytes(UTF_8))))) {
            assertEquals("nc", other.name());
            assertNotNull(other.diagnostics());
            assertEquals("memory.xml", ds.instances().get(0).name());
            // the header says which profile set
            assertEquals(profiles.classInfo("Line"), ds.get("_1").classInfo());
            assertEquals(profiles.name(), ds.profiles().name());
            assertEquals(1.5, ds.get("_1").get("r"));
            try (var _ = ds.checkpoint(null)) {
                ds.add(ReadOptions.defaults().withRecord(true), List.of(Input.of(file)));
                var load = ds.history().get(0);
                assertTrue(load.isLoad());
                assertEquals(2, ds.instances().size());
            }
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
            assertEquals(ds.objects("Line"), t.objects());
            assertEquals("_1", t.iris().get(0));
            assertTrue(t.invalid().values().stream().allMatch(n -> n > 0));

            var lines = ds.objects("Line");
            var pairs = lines.followPairs("Pins");
            assertEquals(pairs.sources().length, pairs.targets().size());
            for (int i = 0; i < pairs.sources().length; i++)
                assertTrue(lines.get(pairs.sources()[i]).targets("Pins").contains(pairs.targets().get(i)));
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
            assertEquals(List.of(made), d.objects());
            assertTrue(d.unlinked().isEmpty() && d.neededBy().isEmpty());
            // a pin needs its line
            var five = ds.get("_5");
            var pin = five.targets("Pins").get(0);
            var refused = ds.deletion(List.of(five), false);
            assertEquals(List.of(new Link(pin, pin.property("Line"), five)), refused.neededBy());
            assertEquals(refused.neededBy(), five.referrers());
            var ex = assertThrows(DeleteRefusedException.class, () -> ds.delete(five));
            assertEquals(refused.neededBy(), ex.neededBy());
            assertThrows(EditException.class, () -> pin.unset("Line"));

            var whole = ds.create("Line", Map.of("r", 4.0, "name", "neu"));
            assertEquals(4.0, whole.get("r"));
            assertEquals("neu", whole.get("name"));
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
    void checkpointsAndCommits() {
        try (var ds = read()) {
            assertTrue(ds.checkpoints().isEmpty() && ds.history().isEmpty() && ds.changes().isEmpty());
            var line = ds.get("_1");
            var five = ds.get("_5");
            var pin = five.targets("Pins").get(0);
            try (var first = ds.checkpoint("first")) {
                line.set("r", 4.0);
                var second = ds.checkpoint("second");
                pin.set("Line", line);
                assertEquals(List.of(first, second), ds.checkpoints());
                assertEquals(2, ds.history().size());
                assertEquals(1, second.history().size());

                // what each commit changed
                var r = ds.history().get(0).changes();
                assertEquals(4.0, r.get(0).after());
                assertEquals(List.of(line), r.changed());
                assertTrue(r.touches("Line") && r.touches("Thing") && !r.touches("Line", "name") && !r.touches("Pin"));
                var link = ds.history().get(1).changes();
                assertTrue(link.touches("Pin", "Line") && link.touches("Line", "Pins") && !link.touches("Line", "r"));

                // a new change after an undo drops what the second one needs
                ds.undo();
                ds.undo();
                assertTrue(second.isValid());
                try (var e = ds.edit("delete")) {
                    e.delete(List.of(five), true);
                    e.create("Line", "_made");
                    e.commit();
                }
                assertTrue(first.isValid() && !second.isValid());
                assertThrows(EditException.class, second::history);
                var deleted = ds.changes();
                assertEquals(List.of(ds.get("_made")), deleted.created());
                assertEquals(java.util.Set.of("_5", pin.iri()), java.util.Set.copyOf(deleted.deleted()));
                assertTrue(deleted.touches("Pin")); // it has no class any more, but had one

                second.close();
                assertFalse(second.isValid());
                assertEquals(List.of(first), ds.checkpoints());

                ds.instances().get(0).header().setDescription("changed");
                var header = ds.history().get(1).changes().get(0);
                assertEquals(Change.Kind.HEADER, header.kind());
                assertEquals(ds.instances().get(0), header.file());
                assertNull(header.object());
            }
            assertTrue(ds.checkpoints().isEmpty());
        }
    }

    @Test
    void changesOfSeveralValues() throws Exception {
        var red = "<x:Thing.color rdf:resource=\"http://example.org/cim#Color.red\"/>";
        var text = Files.readString(DATA.resolve("cimxml/forms.xml"));
        var two = text.replace(red, red + red.replace("Color.red", "Color.blue"));
        assertNotEquals(text, two);
        try (var ds = Dataset.read(List.of(profiles), ReadOptions.defaults(), List.of(Input.of("two.xml", two.getBytes(UTF_8))));
                var cp = ds.checkpoint(null)) {
            ds.get("_1").set("color", new Literal("Color.blue"));
            var change = cp.changes().get(0);
            assertEquals(List.of(new Literal("Color.red"), new Literal("Color.blue")), change.before());
            assertEquals(new Literal("Color.blue"), change.after());
            ds.undo();
            assertEquals(2, ds.get("_1").getAll("color").size());
        }
    }

    @Test
    void aFileIsNotTheWholeObject() {
        try (var ds = read(); var _ = ds.checkpoint(null)) {
            var line = ds.get("_1");
            var ssh = ds.newFile("SSH");
            var events = new ArrayList<Event>();
            try (var _ = ds.subscribe(events::add)) {
                line.set("name", "far", ssh);
                assertEquals(2, line.getAll("name").size());
                // one more file describes the line, which is not new
                assertTrue(ds.changes().stream().anyMatch(c -> c.kind() == Change.Kind.CREATE));
                assertTrue(ds.changes().created().isEmpty() && events.get(0).changes().created().isEmpty());
                ds.undo();
                assertTrue(events.get(1).changes().deleted().isEmpty());
                ds.redo();
                line.set("name", null, ssh); // from this file only
                assertEquals(List.of("a <b> c"), line.getAll("name").stream().map(CimObject.Given::value).toList());
                ds.delete(line);
                assertEquals(List.of("_1"), ds.changes().deleted());
                assertEquals(List.of("_1"), events.getLast().changes().deleted());
            }
        }
    }

    @Test
    void editsThatFail() {
        try (var ds = read(); var other = read()) {
            var line = ds.get("_1");
            var foreign = other.get("_1");
            assertThrows(IllegalArgumentException.class, () -> ds.delete(foreign));
            assertThrows(IllegalArgumentException.class, () -> ds.deletion(List.of(foreign), false));
            assertThrows(IllegalArgumentException.class, () -> ds.get("_5").targets("Pins").get(0).set("Line", foreign));
            assertThrows(IllegalArgumentException.class, () -> line.set("name", "x", other.instances().get(0)));
            assertThrows(NullPointerException.class, () -> line.set("name", null, null)); // not from every file
            assertThrows(IllegalArgumentException.class, () -> ds.create("Line", null, other.instances().get(0)));
            try (var e = ds.edit()) {
                assertThrows(IllegalArgumentException.class, () -> e.set(foreign, "r", 1.0));
                // nothing of a creation that fails stays in the edit
                line.set("r", 3.0);
                assertThrows(CimhareException.class, () -> ds.create("Line", "_half", null, Map.of("r", "bad")));
                e.commit();
            }
            assertNull(ds.get("_half"));
            assertEquals(3.0, line.get("r"));
            ds.objects("Line").setEach("r", ds.objects("Line").stream().map(x -> Double.NaN).toList());
            assertEquals(3.0, line.get("r"));
        }
    }

    @Test
    void listenersAreNotPartOfAnEdit() {
        try (var ds = read()) {
            var line = ds.get("_1");
            try (var _ = ds.subscribe(ev -> {
                if (ev.changes().get(0).kind() == Change.Kind.FILE) line.set("r", 7.0);
            }); var e = ds.edit()) {
                line.set("name", "dropped");
                ds.newFile("SSH"); // calls the listener
                assertEquals(7.0, line.get("r"));
                assertSame(e, ds.openEdit());
            }
            assertEquals("a <b> c", line.get("name"));
        }
    }

    @Test
    void aListenerCanEndTheEdit() {
        try (var ds = read(); var e = ds.edit()) {
            var line = ds.get("_1");
            line.set("r", 3.0);
            try (var _ = ds.subscribe(ev -> {
                if (ev.changes().get(0).kind() == Change.Kind.FILE) e.commit();
            })) {
                ds.newFile("SSH");
            }
            assertEquals(3.0, line.get("r"));
            assertNull(ds.openEdit());
            line.set("r", 4.0);
            assertEquals(4.0, line.get("r"));
        }
    }

    @Test
    void anObjectThatChangesClass() {
        var events = new ArrayList<Event>();
        try (var ds = read(); var _ = ds.subscribe(events::add)) {
            var file = ds.instances().get(0);
            try (var e = ds.edit()) {
                ds.delete(List.of(ds.get("_1")), true);
                ds.create("Pin", "_1", file);
                e.commit();
            }
            ds.delete(ds.get("_1"));
            var changes = events.get(0).changes();
            assertTrue(changes.touches("Line") && changes.touches("Pin"));
        }
    }

    @Test
    void classAtTheTime() {
        try (var ds = read(); var cp = ds.checkpoint(null)) {
            var file = ds.instances().get(0);
            var line = ds.create("Line", "_new", file);
            line.set("r", 1.0);
            ds.delete(line);
            ds.create("Pin", "_new", file);
            var history = cp.history().stream().map(Commit::changes).toList();
            assertEquals(4, history.size());
            for (var c : history.subList(0, 3)) assertTrue(c.touches("Line") && !c.touches("Pin"));
            assertTrue(history.get(1).touches("Line", "r"));
            assertTrue(history.get(3).touches("Pin") && !history.get(3).touches("Line"));
            assertTrue(cp.changes().touches("Pin"));
        }
    }

    /** A call holds the pointer, not the object that it came from. */
    @Test
    void aPointerInUseIsNotFreed() throws Exception {
        try (var ds = read()) {
            var pointer = forgottenCheckpoint(ds);
            for (int i = 0; i < 10; i++) {
                System.gc();
                Thread.sleep(20);
            }
            assertEquals(1, ds.held().size());
            java.lang.ref.Reference.reachabilityFence(pointer);
            pointer = null;
            for (int i = 0; i < 100 && !ds.held().isEmpty(); i++) {
                System.gc();
                Thread.sleep(20);
            }
            assertEquals(0, ds.held().size());
        }
    }
    @SuppressWarnings("resource") // on purpose
    private static java.lang.foreign.MemorySegment forgottenCheckpoint(Dataset ds) {
        return ds.checkpoint("forgotten").pointer();
    }
    @Test
    void aForgottenEditEnds() throws Exception {
        try (var ds = read()) {
            forget(ds);
            for (int i = 0; i < 100 && ds.openEdit() != null; i++) {
                System.gc();
                Thread.sleep(20);
            }
            assertNull(ds.openEdit());
            // its changes are lost: the next change says so once, and is not made alone
            assertThrows(IllegalStateException.class, () -> ds.get("_1").set("r", 4.0));
            assertEquals(1.5, ds.get("_1").get("r"));
            ds.get("_1").set("r", 4.0);
            assertEquals(4.0, ds.get("_1").get("r"));
        }
    }
    @SuppressWarnings("resource") // on purpose
    private static void forget(Dataset ds) {
        assertNotNull(ds.edit());
        ds.get("_1").set("name", "lost");
    }

    @Test
    void files() {
        try (var ds = read()) {
            var events = new ArrayList<Event>();
            try (var sub = ds.subscribe(events::add); var cp = ds.checkpoint(null)) {
                assertNotNull(sub);
                var file = ds.newFile(NewFile.of("EQ").withName("more.xml"));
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
    void removeAFile() {
        try (var ds = read()) {
            var eq = ds.instances().get(0);
            var ssh = ds.newFile("SSH");
            ssh.describe("_far", "Line").set("name", "far");
            try (var start = ds.checkpoint("before")) {
                ds.remove(ssh);
                assertEquals(List.of(eq), ds.instances());
                assertTrue(ssh.isRemoved());
                assertFalse(eq.isRemoved());
                assertNull(ds.get("_far"));
                assertEquals("new-2-SSH.xml", ssh.name());
                assertNotNull(ssh.header().id());
                var changes = start.changes();
                assertEquals(Change.Kind.REMOVE_FILE, changes.get(changes.size() - 1).kind());
                assertEquals(ssh, changes.get(changes.size() - 1).file());
                assertThrows(EditException.class, () -> ds.remove(ssh));
                assertThrows(EditException.class, () -> ssh.describe("_far", "Line"));
                assertThrows(EditException.class, () -> ssh.header().setVersion("2"));
                assertNotEquals(ssh, ds.newFile("SSH"));
                ds.undo();
                ds.undo();
            }
            assertEquals(List.of(eq, ssh), ds.instances());
            assertFalse(ssh.isRemoved());

            // as part of an edit
            try (var edit = ds.edit()) {
                ds.get("_1").set("name", "alone");
                edit.remove(ssh);
                edit.commit();
            }
            assertEquals(List.of(eq), ds.instances());
        }
    }

    @Test
    void headersAndWhatFilesSay() {
        try (var ds = read()) {
            var eq = ds.instances().get(0);
            assertEquals(List.of(profiles.profile("EQ")), eq.profiles());
            assertNull(eq.header().description());
            var ssh = ds.newFile(NewFile.of("SSH").withDependentOn(eq.header().id()).withVersion("3")
                    .withScenarioTime("2026-01-01T00:00:00Z"));
            assertEquals("new-2-SSH.xml", ssh.name());
            assertEquals(List.of(profiles.profile("SSH")), ssh.profiles());
            var h = ssh.header();
            assertEquals("3", h.version());
            assertEquals("2026-01-01T00:00:00Z", h.scenarioTime());
            assertEquals(List.of(eq.header().id()), h.dependentOn());
            assertTrue(h.id().startsWith("urn:uuid:") && h.created() != null && h.supersedes().isEmpty());
            assertFalse(h.profiles().isEmpty());

            // changes to a header join the edit
            try (var e = ds.edit()) {
                h.setDescription("a day");
                h.setVersion(null);
                assertNull(h.description());
                e.commit();
            }
            assertEquals("a day", h.description());
            assertNull(h.version());

            // an object that another file defines, and one that no loaded file does
            var line = ds.get("_1");
            assertEquals(List.of(eq), line.instances());
            try (var e = ds.edit()) {
                ssh.describe("_1", "Line");
                ssh.describe("_far", "Line").set("name", "far");
                e.commit();
            }
            assertEquals(List.of(eq, ssh), line.instances());
            assertTrue(ds.undefined().contains(ds.get("_far")));
            assertFalse(ds.unresolved().isEmpty());
            assertTrue(ds.unresolved().stream().noneMatch(CimObject::isResolved));

            // files that disagree
            assertTrue(ds.conflicts().isEmpty());
            line.set("name", "ours", eq);
            line.set("name", "theirs", ssh);
            assertEquals(List.of(new CimObject.Given(eq, "ours"), new CimObject.Given(ssh, "theirs")), line.getAll("name"));
            assertEquals(List.of(new Conflict(line, line.property("name"), List.of(eq, ssh))), ds.conflicts());
        }
    }

    @Test
    void manyObjects() {
        try (var ds = read(); var cp = ds.checkpoint("start")) {
            var lines = ds.objects("Line");
            lines.set("r", 2.0);
            assertEquals(1, ds.history(cp).size()); // one commit for all
            assertTrue(lines.stream().allMatch(l -> l.get("r").equals(2.0)));

            var numbers = new double[lines.size()];
            java.util.Arrays.fill(numbers, Double.NaN);
            numbers[0] = 5;
            var names = new ArrayList<String>(java.util.Collections.nCopies(lines.size(), null));
            names.set(1, "second");
            try (var e = ds.edit("two attributes")) {
                lines.setEach("r", numbers);
                lines.setEach("name", names);
                e.commit();
            }
            assertEquals(2, ds.history(cp).size());
            assertEquals(5.0, lines.get(0).get("r"));
            assertEquals(2.0, lines.get(1).get("r"));
            assertEquals("second", lines.get(1).get("name"));
            assertNotEquals("second", lines.get(0).get("name"));
            assertThrows(IllegalArgumentException.class, () -> lines.setEach("r", new double[] {1}));
            assertThrows(IllegalArgumentException.class, () -> lines.set("r", null));
            assertThrows(NoSuchElementException.class, () -> lines.set("nothing", 1.0));
        }
    }

    @Test
    void writing(@TempDir Path dir) throws Exception {
        try (var ds = read()) {
            ds.get("_1").set("r", 2.0);
            var report = ds.write(dir.resolve("out"));
            assertEquals(1, report.files().size());
            var written = report.files().get(0);
            assertEquals(ds.instances().get(0), written.file());
            assertEquals("forms.xml", written.name());
            assertTrue(written.newHeader() && written.supersedes().startsWith("urn:uuid:"));
            assertEquals(written.id(), written.file().header().id());
            assertEquals(List.of(written.supersedes()), written.file().header().supersedes());
            assertTrue(report.notLoaded().isEmpty());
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

    private static final String XML = """
            <rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#" xmlns:c="http://example.org/cim#"
                xmlns:md="http://iec.ch/TC57/61970-552/ModelDescription/1#"
                xmlns:dm="http://iec.ch/TC57/61970-552/DifferenceModel/1#">%s</rdf:RDF>""";
    private static Input difference(String id, String supersedes, String from, String to) {
        String line = "<rdf:Description rdf:about=\"#_1\"><c:Line.r>%s</c:Line.r></rdf:Description>";
        String body = """
                <dm:DifferenceModel rdf:about="urn:uuid:%s"><md:Model.Supersedes rdf:resource="urn:uuid:%s"/>
                <md:Model.profile>http://example.org/EQ/1.2</md:Model.profile>
                <dm:reverseDifferences rdf:parseType="Statements">%s</dm:reverseDifferences>
                <dm:forwardDifferences rdf:parseType="Statements">%s</dm:forwardDifferences></dm:DifferenceModel>"""
                .formatted(id, supersedes, line.formatted(from), line.formatted(to));
        return Input.of(id + ".xml", XML.formatted(body).getBytes(UTF_8));
    }

    @Test
    void differences() {
        var model = Input.of("a.xml", XML.formatted("""
                <md:FullModel rdf:about="urn:uuid:a"><md:Model.profile>http://example.org/EQ/1.2</md:Model.profile>
                </md:FullModel><c:Line rdf:ID="_1"><c:Line.r>1.5</c:Line.r></c:Line>""").getBytes(UTF_8));
        var first = difference("d1", "a", "1.5", "2.5");
        var second = difference("d2", "d1", "2.5", "3.5");
        var defaults = ReadOptions.defaults();
        try (var ds = Dataset.read(List.of(profiles), defaults, List.of(model)); var cp = ds.checkpoint("start")) {
            var line = ds.get("_1");
            var done = ds.apply(defaults.withMessage("Two at once"), List.of(second, first));
            assertEquals(3.5, line.getDouble("r", 0));
            assertEquals(List.of("a.xml"), done.instances().stream().map(Instance::name).toList());
            assertEquals(List.of(), done.conflicts());
            assertEquals("urn:uuid:d2", ds.instances().get(0).header().id());
            assertEquals("Two at once", cp.history().get(0).message());
            ds.undo();

            var wrong = difference("d3", "a", "7", "8");
            var e = assertThrows(DifferenceException.class, () -> ds.apply(defaults, List.of(wrong)));
            var conflict = new DifferenceConflict(DifferenceConflict.Kind.MISSING, "d3.xml", "_1", "Line.r", "7", "1.5");
            assertEquals(List.of(conflict), e.conflicts());
            assertThrows(DifferenceException.class, () -> ds.add(defaults, List.of(wrong)));
            assertEquals(1.5, line.getDouble("r", 0));
            var ignore = defaults.withIgnoreConflicts(true).withTo("a.xml");
            assertEquals(List.of(conflict), ds.apply(ignore, List.of(wrong)).conflicts());
            assertEquals(8, line.getDouble("r", 0));
            var other = assertThrows(FormatException.class, () -> ds.apply(defaults.withTo("b.xml"), List.of(first)));
            assertFalse(other instanceof DifferenceException);
        }
        try (var ds = Dataset.read(List.of(profiles), defaults, List.of(second, model, first))) {
            assertEquals(3.5, ds.get("_1").getDouble("r", 0));
            assertEquals(1, ds.instances().size());
        }
    }

    @Test
    void writeDifferences(@TempDir Path dir) {
        var model = Input.of("a.xml", XML.formatted("""
                <md:FullModel rdf:about="urn:uuid:a"><md:Model.profile>http://example.org/EQ/1.2</md:Model.profile>
                </md:FullModel><c:Line rdf:ID="_1"><c:Line.r>1.5</c:Line.r></c:Line>""").getBytes(UTF_8));
        var defaults = ReadOptions.defaults();
        try (var ds = Dataset.read(List.of(profiles), defaults, List.of(model));
                var old = Dataset.read(List.of(profiles), defaults, List.of(model));
                var before = ds.checkpoint("before")) {
            ds.get("_1").set("r", 2.5);
            var file = ds.writeDifferences(dir.resolve("since"), before).files().get(0);
            assertEquals("a_diff.xml", file.name());
            assertEquals("urn:uuid:a", file.supersedes());
            assertEquals(ds.instances().get(0).header().id(), file.id());

            var other = ds.writeDifferences(dir.resolve("base.zip"), old).files().get(0);
            assertEquals(file.id(), other.id());
            old.apply(dir.resolve("base.zip"));
            assertEquals(2.5, old.get("_1").getDouble("r", 0));
            assertEquals(List.of(), ds.writeDifferences(dir.resolve("none"), old).files());

            assertThrows(IllegalArgumentException.class, () -> old.writeDifferences(dir.resolve("x"), before));
            assertThrows(FormatException.class, () -> ds.writeDifferences(dir.resolve("x"), ds));
            var turtle = WriteOptions.defaults().withFormat(WriteOptions.Format.TURTLE);
            assertThrows(FormatException.class, () -> ds.writeDifferences(dir.resolve("x"), before, turtle));
        }
    }

    @Test
    void query() {
        try (var ds = read()) {
            var found = ds.query("""
                    SELECT ?l ?r ?c ?n (STRLEN(STR(?c)) AS ?i) (BOUND(?r) AS ?b)
                    { ?l a ex:Line OPTIONAL { ?l ex:Line.r ?r } OPTIONAL { ?l ext:Thing.color ?c } OPTIONAL { ?l ex:Thing.name ?n } }
                    ORDER BY ?l""");
            assertEquals(List.of("l", "r", "c", "n", "i", "b"), found.names());
            assertEquals(List.of(), found.warnings());
            assertEquals(ds.objects("Line").size(), found.size());
            assertThrows(IllegalStateException.class, found::answer);

            var row = found.stream().filter(r -> r.getString("l").equals("_1")).findFirst().orElseThrow();
            assertEquals(ds.get("_1"), row.object("l"));
            assertEquals(row.object("?l"), row.get(0));
            assertEquals(1.5, row.getDouble("r", 0));
            assertEquals(new Literal("Color.red"), row.get("c"));
            assertEquals("Color.red", row.getString("c"));
            var kinds = ds.query("SELECT ?c (STR(?c) AS ?t) ?class { ?l ext:Thing.color ?c ; a ?class }").get(0);
            assertEquals(kinds.get("t"), assertInstanceOf(Literal.class, kinds.get("c")).iri());
            assertEquals(kinds.get("t"), assertInstanceOf(Literal.class, ds.get("_1").get("color")).iri());
            assertEquals(new Iri("http://example.org/cim#Line"), kinds.get("class"));
            assertEquals("http://example.org/cim#Line", kinds.getString("class"));
            assertEquals("a <b> c", row.getString("n"));
            assertEquals((long) "http://example.org/cim#Color.red".length(), row.getLong("i", 0));
            assertTrue(row.getBoolean("b", false) && row.has("r"));
            assertEquals(found.names(), List.copyOf(row.toMap().keySet()));
            assertThrows(ClassCastException.class, () -> row.object("r"));
            assertThrows(NoSuchElementException.class, () -> row.get("x"));
            assertThrows(IndexOutOfBoundsException.class, () -> row.get(6));

            var other = found.stream().filter(r -> r.getString("l").equals("_4")).findFirst().orElseThrow();
            assertEquals(new LangString("spät", "de"), other.get("n"));
            assertEquals("spät", other.getString("n"));
            assertFalse(other.has("r"));
            assertNull(other.object("r"));
            assertEquals(-1, other.getDouble("r", -1));

            var yes = ds.query("ASK {}");
            assertEquals(yes, ds.query("ASK {}"));
            assertNotEquals(yes, ds.query("ASK { FILTER(false) }"));
            assertNotEquals(yes, List.of());

            // rows are equal by their names and values
            assertEquals(row, found.get(found.indexOf(row)));
            assertNotEquals(row, other);
            var lines = ds.query("SELECT ?l { ?l a ex:Line }");
            assertEquals(Set.copyOf(lines), Set.copyOf(ds.query("SELECT ?l { ?l a ex:Line } ORDER BY DESC(?l)")));
            assertFalse(ds.query("SELECT (?x AS ?m) { ?x a ex:Line }").contains(lines.get(0)));

            // complete: later changes do not matter
            ds.get("_1").set("r", 7);
            assertEquals(1.5, row.getDouble("r", 0));
            assertTrue(ds.query("ASK { <#_1> ex:Line.r ?r FILTER(?r = 7) }").answer());
        }
    }

    @Test
    void queryOptions() {
        try (var ds = read(); var other = read()) {
            var defaults = QueryOptions.defaults();
            var text = "ASK { ?l ex:Line.r '1.5' }";
            assertFalse(ds.query(text).answer());
            assertTrue(ds.query(text).warnings().get(0).contains("FILTER"));
            assertTrue(ds.query(text, defaults.withValues(QueryOptions.Values.TEXT)).answer());

            var lines = "SELECT ?l { ?l a ex:Line }";
            var file = ds.instances().get(0);
            var graphs = "SELECT DISTINCT ?g { GRAPH ?g { ?l a ex:Line } }";
            assertTrue(ds.query(graphs).stream().anyMatch(r -> r.getString("g").equals(file.graphName().value())));
            var name = file.graphName(QueryOptions.Graphs.FILES);
            assertTrue(name.value().startsWith("file:"), name.value());
            var byFile = ds.query(graphs, defaults.withGraphs(QueryOptions.Graphs.FILES));
            assertTrue(byFile.stream().anyMatch(r -> r.get("g").equals(name)));
            assertEquals(ds.query(lines).size(), ds.query(lines, defaults.withFiles(file)).size());
            assertEquals(List.of(), ds.query(lines, defaults.withFiles()));
            assertThrows(IllegalArgumentException.class, () -> other.query(lines, defaults.withFiles(file)));

            var slow = """
                    SELECT (COUNT(*) AS ?n) { ?a ?b ?c . ?d ?e ?f . ?g ?h ?i . ?j ?k ?l . ?m ?o ?p . ?q ?r ?s . ?t ?u ?v
                    FILTER(?a != ?d) }""";
            assertThrows(QueryTimeoutException.class, () -> ds.query(slow, defaults.withTimeout(Duration.ofMillis(50))));
            assertThrows(QueryException.class, () -> ds.query("SELECT"));
            assertThrows(QueryException.class, () -> ds.query("DESCRIBE <#_1>"));
            assertThrows(IllegalArgumentException.class, () -> defaults.withTimeout(Duration.ZERO));
        }
    }

    private static final String SHAPES = """
            @prefix sh: <http://www.w3.org/ns/shacl#> . @prefix c: <http://example.org/cim#> . @prefix s: <http://s#> .
            s:R a sh:PropertyShape ; sh:targetClass c:Line ; sh:path c:Line.r ; sh:maxInclusive 1.0 ;
                sh:message "too much" ; sh:name "R" ; sh:severity sh:Warning .
            """;
    private static Shapes shapes(String text) {
        return Shapes.load(List.of(Input.of("r.ttl", text.getBytes(UTF_8))));
    }

    @Test
    void validate(@TempDir Path dir) throws Exception {
        var together = ValidateOptions.defaults().withScope(ValidateOptions.Scope.TOGETHER);
        try (var ds = read(); var shapes = shapes(SHAPES)) {
            assertEquals(List.of(new ShapeFile("r.ttl", null, null)), shapes.files());
            assertEquals(List.of(), shapes.problems());

            var report = ds.validate(shapes, together);
            assertFalse(report.conforms());
            assertEquals(List.of(), report.notRun());
            var result = report.results().stream().filter(r -> r.iri().equals("_1")).findFirst().orElseThrow();
            assertEquals(new ValidationResult(ds.get("_1"), "_1", "Line", "Line.r", "http://example.org/cim#Line.r", 1.5,
                    "Warning", "too much", "must be at most 1.0", "MaxInclusive", "http://s#R", "R", "r.ttl",
                    ds.instances().get(0)), result);
            var run = new ShapeRun("r.ttl", "together", ds.instances(), report.results().size());
            assertEquals(List.of(run), report.runs());

            var target = dir.resolve("report.ttl");
            report.writeTurtle(target);
            assertTrue(java.nio.file.Files.readString(target).contains("sh:conforms false"));
            assertThrows(java.io.UncheckedIOException.class, () -> report.writeTurtle(target));

            assertEquals(List.of(), ds.validate(shapes, together.withFiles()).results());
            assertEquals(report.results(), ds.validate(shapes, together.withThreads(1)).results());
            assertEquals(report.results(), ds.validate(shapes, together.withTimeout(Duration.ofMinutes(1))).results());
            assertThrows(IllegalArgumentException.class, () -> together.withTimeout(Duration.ZERO));
            assertTrue(ds.validate(shapes, together.withSeverity(ValidateOptions.Severity.VIOLATION)).conforms());
            var first = ds.validate(shapes, together.withSeverity(ValidateOptions.Severity.WARNING).withLimit(1));
            assertEquals(report.results().subList(0, 1), first.results());
            assertEquals("http://s#R", first.notRun().get(0).shape());
            assertThrows(IllegalArgumentException.class, () -> together.withLimit(-1));
            try (var other = read()) {
                var foreign = together.withFiles(other.instances().get(0));
                assertThrows(IllegalArgumentException.class, () -> ds.validate(shapes, foreign));
            }
        }
    }

    @Test
    void shapesWithProblems() {
        var text = SHAPES + "s:P a sh:PropertyShape ; sh:targetClass c:Line ; sh:path c:Line.r ; sh:js 'x' .";
        try (var ds = read(); var shapes = shapes(text)) {
            var problem = shapes.problems().get(0);
            assertEquals(new ShapeProblem("r.ttl", "http://s#P", "sh:js is not supported"), problem);
            var options = ValidateOptions.defaults().withScope(ValidateOptions.Scope.INSTANCE);
            var notRun = ds.validate(shapes, options).notRun();
            assertEquals(List.of(new NotRun("r.ttl", problem.shape(), null, problem.reason())), notRun);
        }
        assertThrows(java.io.UncheckedIOException.class, () -> Shapes.load(Path.of("no/such.ttl")));
        assertThrows(FormatException.class, () -> Shapes.load(DATA.resolve("rdfs")));
        assertThrows(IllegalArgumentException.class, () -> ValidateOptions.defaults().withThreads(-1));
    }
}
