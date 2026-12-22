// SPDX-FileCopyrightText: 2026 Damien Jeandemange <damien.jeandemange@gmail.com>
// SPDX-License-Identifier: Apache-2.0
package io.github.jeandemanged.cimhare;

import java.util.Objects;

/**
 * Text with a language. {@link CimObject#get} gives one where the file names a language, and plain {@code String}s
 * otherwise. It can be set where the profiles declare text with a language.
 *
 * @param text the text
 * @param language language tag, such as {@code en}
 */
public record LangString(String text, String language) {
    /** Checks that both are there. */
    public LangString {
        Objects.requireNonNull(text);
        Objects.requireNonNull(language);
    }
    /** The text alone. */
    @Override
    public String toString() {
        return text;
    }
}
