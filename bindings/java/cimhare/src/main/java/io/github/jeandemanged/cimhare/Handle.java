// SPDX-FileCopyrightText: 2026 Damien Jeandemange <damien.jeandemange@gmail.com>
// SPDX-License-Identifier: Apache-2.0
package io.github.jeandemanged.cimhare;

import java.lang.foreign.MemorySegment;
import java.lang.invoke.MethodHandle;
import java.lang.ref.Cleaner;
import java.util.concurrent.atomic.AtomicReference;

/** A pointer to C memory, freed once: by close, or by the cleaner if it is forgotten. */
final class Handle implements Runnable {
    private static final Cleaner CLEANER = Cleaner.create();
    private final AtomicReference<MemorySegment> pointer;
    private final MethodHandle free;
    private final Cleaner.Cleanable cleanable;

    private Handle(MemorySegment pointer, MethodHandle free) {
        this.pointer = new AtomicReference<>(pointer);
        this.free = free;
        this.cleanable = null;
    }
    /** Registers the owner, which must not be reachable from this object. */
    static Handle of(Object owner, MemorySegment pointer, MethodHandle free) {
        var h = new Handle(pointer, free);
        return h.register(owner);
    }
    private Handle(Handle h, Object owner) {
        this.pointer = h.pointer;
        this.free = h.free;
        this.cleanable = CLEANER.register(owner, h);
    }
    private Handle register(Object owner) {
        return new Handle(this, owner);
    }

    MemorySegment get() {
        var p = pointer.get();
        if (p == null) throw new IllegalStateException("cimhare: used after close");
        return p;
    }
    boolean isOpen() {
        return pointer.get() != null;
    }
    void close() {
        if (cleanable != null) cleanable.clean();
        else run();
    }
    /** Gives the pointer up without freeing it, for calls that free it themselves. */
    MemorySegment release() {
        var p = pointer.getAndSet(null);
        if (p == null) throw new IllegalStateException("cimhare: used after close");
        if (cleanable != null) cleanable.clean(); // nothing left to free
        return p;
    }
    @Override
    public void run() {
        var p = pointer.getAndSet(null);
        if (p != null) Native.raw(free, p);
    }
}
