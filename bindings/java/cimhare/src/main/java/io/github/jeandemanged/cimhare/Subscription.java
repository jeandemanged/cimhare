// SPDX-FileCopyrightText: 2026 Damien Jeandemange <damien.jeandemange@gmail.com>
// SPDX-License-Identifier: Apache-2.0
package io.github.jeandemanged.cimhare;

/** A listener in place, made by {@link Dataset#subscribe}. */
public interface Subscription extends AutoCloseable {
    /** Stops the calls to the listener. */
    @Override
    void close();
}
