// SPDX-FileCopyrightText: 2026 Damien Jeandemange <damien.jeandemange@gmail.com>
// SPDX-License-Identifier: Apache-2.0
package io.github.jeandemanged.cimhare.cgmes3.tutorial;

import io.github.jeandemanged.cimhare.*;
import io.github.jeandemanged.cimhare.cgmes3.*;
import org.junit.jupiter.api.Test;

import static org.junit.jupiter.api.Assertions.*;

/** Tutorial, chapter 10: docs/pages/tutorial/formats.md. */
class FormatsTest extends MicroGrid {
    @Test
    void trig() {
        try (var ds = belgium()) {
            // --8<-- [start:trig]
            ds.write(out.resolve("trig"), WriteOptions.defaults().withFormat(WriteOptions.Format.TRIG)); // or TURTLE

            try (var again = Cgmes3Dataset.read(out.resolve("trig"))) {
                assertEquals(7, again.acLineSegments().size());
            }
            // --8<-- [end:trig]
        }
    }

    @Test
    void binary() {
        try (var ds = belgium()) {
            // --8<-- [start:binary]
            ds.write(out.resolve("grid.chb"));

            try (var again = Cgmes3Dataset.read(out.resolve("grid.chb"))) {
                assertEquals(7, again.acLineSegments().size());
            }
            // --8<-- [end:binary]
        }
    }
}
