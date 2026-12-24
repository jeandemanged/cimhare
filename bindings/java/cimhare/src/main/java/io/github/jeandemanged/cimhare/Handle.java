// SPDX-FileCopyrightText: 2026 Damien Jeandemange <damien.jeandemange@gmail.com>
// SPDX-License-Identifier: Apache-2.0
package io.github.jeandemanged.cimhare;

import java.lang.foreign.Arena;
import java.lang.foreign.MemorySegment;
import java.lang.invoke.MethodHandle;
import java.util.concurrent.atomic.AtomicReference;

/**
 * A pointer to C memory, freed once: by close, or by the garbage collector if it is forgotten. The latter waits for
 * running calls: {@link #get} gives a segment of an automatic arena, which a call keeps alive until it returns, even if
 * the object that holds this handle is not used any more.
 */
final class Handle {
    private final MemorySegment pointer;
    private final Memory memory;

    /** What frees it. The arena refers to this, so it must not refer to a segment of the arena. */
    private record Memory(AtomicReference<MemorySegment> address, MethodHandle free) {
        void clear() {
            var p = address.getAndSet(null);
            if (p != null) Native.raw(free, p);
        }
    }

    Handle(MemorySegment pointer, MethodHandle free) {
        var m = new Memory(new AtomicReference<>(pointer), free);
        this.memory = m;
        this.pointer = pointer.reinterpret(Arena.ofAuto(), s -> m.clear());
    }

    MemorySegment get() {
        if (!isOpen()) throw new IllegalStateException("cimhare: used after close");
        return pointer;
    }
    boolean isOpen() {
        return memory.address.get() != null;
    }
    void close() {
        memory.clear();
    }
    /** Gives the pointer up without freeing it, for calls that free it themselves. */
    MemorySegment release() {
        var p = memory.address.getAndSet(null);
        if (p == null) throw new IllegalStateException("cimhare: used after close");
        return p;
    }
}
