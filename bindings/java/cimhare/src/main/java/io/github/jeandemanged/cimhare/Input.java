// SPDX-FileCopyrightText: 2026 Damien Jeandemange <damien.jeandemange@gmail.com>
// SPDX-License-Identifier: Apache-2.0
package io.github.jeandemanged.cimhare;

import java.lang.foreign.Arena;
import java.lang.foreign.MemorySegment;
import java.nio.file.Path;
import java.util.Arrays;
import java.util.List;

import static java.lang.foreign.ValueLayout.*;

/** Something to read: a file, a zip or a directory, or a file in memory. */
public final class Input {
    private final String name;
    private final byte[] data;

    private Input(String name, byte[] data) {
        this.name = name;
        this.data = data;
    }
    /** A model file, a zip (also nested), or a directory of these. */
    public static Input of(Path path) {
        return new Input(path.toString(), null);
    }
    /**
     * A model file or a zip in memory.
     *
     * @param name what {@link Instance#name} and messages call it; an extension helps to find the format
     * @param data the content, not to be changed until it is read
     */
    public static Input of(String name, byte[] data) {
        return new Input(name, data);
    }
    static List<Input> of(Path... paths) {
        return Arrays.stream(paths).map(Input::of).toList();
    }
    static MemorySegment segment(Arena arena, List<Input> inputs) {
        var all = arena.allocate(Native.INPUT * Math.max(inputs.size(), 1), 8);
        long at = 0;
        for (var i : inputs) {
            var s = all.asSlice(at, Native.INPUT);
            s.asSlice(0, 16).copyFrom(Native.str(arena, i.name));
            if (i.data != null) {
                var copy = arena.allocate(Math.max(i.data.length, 1));
                MemorySegment.copy(i.data, 0, copy, JAVA_BYTE, 0, i.data.length);
                s.set(ADDRESS, 16, copy);
                s.set(JAVA_LONG, 24, i.data.length);
            }
            at += Native.INPUT;
        }
        return all;
    }
    @Override
    public String toString() {
        return name;
    }
}
