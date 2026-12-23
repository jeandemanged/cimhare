// SPDX-FileCopyrightText: 2026 Damien Jeandemange <damien.jeandemange@gmail.com>
// SPDX-License-Identifier: Apache-2.0
package io.github.jeandemanged.cimhare.cgmes3.tutorial;

import io.github.jeandemanged.cimhare.*;
import io.github.jeandemanged.cimhare.cgmes3.*;
import org.junit.jupiter.api.Test;

import java.util.Arrays;
import java.util.List;

import static org.junit.jupiter.api.Assertions.*;

/** Tutorial, chapter 5: docs/pages/tutorial/edit.md. */
class EditTest extends MicroGrid {
    @Test
    void set() {
        try (var ds = belgium()) {
            // --8<-- [start:set]
            ACLineSegment line = ds.acLineSegment("17086487-56ba-4979-b8de-064025a6b4da");

            line.setR(2.5);
            assertEquals(2.5, line.r());

            line.unsetDescription();
            assertFalse(line.hasDescription());
            // --8<-- [end:set]
        }
    }

    @Test
    void block() {
        try (var ds = belgium()) {
            var line = ds.acLineSegment("17086487-56ba-4979-b8de-064025a6b4da");
            // --8<-- [start:block]
            try (var edit = ds.edit("New impedance of BE-Line_1")) {
                line.setR(2.5);
                line.setX(70);
                assertEquals(2.2, line.r()); // not applied yet
                edit.commit();
            }

            assertEquals(2.5, line.r());
            // --8<-- [end:block]
        }
    }

    @Test
    void refused() {
        try (var ds = belgium()) {
            var line = ds.acLineSegment("17086487-56ba-4979-b8de-064025a6b4da");
            // --8<-- [start:refused]
            assertThrows(EditException.class, () -> {
                try (var edit = ds.edit()) {
                    line.setR(2.5);
                    line.set("x", "much"); // not a number
                    edit.commit();
                }
            });

            assertEquals(2.2, line.r()); // nothing of the block is applied
            // --8<-- [end:refused]
        }
    }

    @Test
    void many() {
        try (var ds = belgium()) {
            // --8<-- [start:many]
            CimObjects<ConformLoad> loads = ds.conformLoads();

            double[] p = loads.columns("p").doubles("p");
            loads.setEach("p", Arrays.stream(p).map(x -> x * 2).toArray()); // one value each, one commit
            assertEquals(List.of(2.0, 400.0, 400.0), loads.stream().map(ConformLoad::p).toList());
            // --8<-- [end:many]
        }
    }

    @Test
    void create() {
        try (var ds = belgium()) {
            // --8<-- [start:create]
            ACLineSegment old = ds.acLineSegment("17086487-56ba-4979-b8de-064025a6b4da");
            Instance eq = ds.instance(Profiles.EQ); // the EQ file of Belgium

            ACLineSegment line;
            try (var edit = ds.edit("Add BE-Line_8, parallel to BE-Line_1")) {
                line = ds.createACLineSegment();
                line.setName("BE-Line_8");
                line.setR(2.2);
                line.setX(68.2);
                line.setBaseVoltage(old.baseVoltage());
                for (Terminal end : old.terminals()) {
                    Terminal terminal = ds.createTerminal(null, eq);
                    terminal.setConnectivityNode(end.connectivityNode());
                    terminal.setConductingEquipment(line);
                }
                edit.commit();
            }

            assertEquals(2, line.terminals().size()); // filled in from the other side
            assertEquals(line.mrid(), line.mRID()); // and so is the mRID
            // --8<-- [end:create]
        }
    }

    @Test
    void delete() {
        try (var ds = belgium()) {
            // --8<-- [start:delete]
            ACLineSegment line = ds.acLineSegment("17086487-56ba-4979-b8de-064025a6b4da");

            assertThrows(DeleteRefusedException.class, () -> ds.delete(line)); // its terminals need it

            Deletion preview = ds.deletion(List.of(line), true); // changes nothing
            assertEquals(16, preview.objects().size());

            ds.delete(List.of(line), true);
            assertEquals(6, ds.acLineSegments().size());
            // --8<-- [end:delete]
        }
    }
}
