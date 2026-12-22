// SPDX-FileCopyrightText: 2026 Damien Jeandemange <damien.jeandemange@gmail.com>
// SPDX-License-Identifier: Apache-2.0
package io.github.jeandemanged.cimhare;

import java.util.List;

/**
 * The model header of a file, with text as in the file. A change to it is part of the open {@link Dataset#edit edit} of
 * the thread, or a commit of its own; the file then gets a new header when written. The id and the creation time are
 * for {@link Dataset#write} to set. Get it from {@link Instance#header}.
 */
public final class Header {
    private final Instance file;

    Header(Instance file) {
        this.file = file;
    }
    private String text(long at) {
        return file.describe(s -> Native.textAt(s, at));
    }
    private List<String> texts(long at) {
        return file.describe(s -> Native.textsAt(s, at));
    }
    private void set(Edit.HeaderField field, String... values) {
        file.dataset().change(e -> e.header(file, field, values));
    }
    private void setOne(Edit.HeaderField field, String value) {
        if (value == null) set(field);
        else set(field, value);
    }

    /** The file. */
    public Instance file() {
        return file;
    }
    /** Model id, such as {@code urn:uuid:…}. */
    public String id() {
        return text(32);
    }
    /** When the model was made; null if not given. */
    public String created() {
        return text(48);
    }
    /** The time the model is for; null if not given. */
    public String scenarioTime() {
        return text(64);
    }
    /** Sets the time the model is for; null removes it. */
    public void setScenarioTime(String time) {
        setOne(Edit.HeaderField.SCENARIO_TIME, time);
    }
    /** Version of the model; null if not given. */
    public String version() {
        return text(80);
    }
    /** Sets the version; null removes it. */
    public void setVersion(String version) {
        setOne(Edit.HeaderField.VERSION, version);
    }
    /** Description of the model; null if not given. */
    public String description() {
        return text(96);
    }
    /** Sets the description; null removes it. */
    public void setDescription(String description) {
        setOne(Edit.HeaderField.DESCRIPTION, description);
    }
    /** IRI of the modelling authority; null if not given. */
    public String modelingAuthoritySet() {
        return text(112);
    }
    /** Sets the modelling authority, an IRI; null removes it. */
    public void setModelingAuthoritySet(String iri) {
        setOne(Edit.HeaderField.MODELING_AUTHORITY_SET, iri);
    }
    /** URIs of the profiles the file conforms to; {@link Instance#profiles} gives the profiles. */
    public List<String> profiles() {
        return texts(128);
    }
    /** Ids of the models it needs. */
    public List<String> dependentOn() {
        return texts(144);
    }
    /** Sets the ids of the models it needs. */
    public void setDependentOn(List<String> ids) {
        set(Edit.HeaderField.DEPENDENT_ON, ids.toArray(String[]::new));
    }
    /** Ids of the models it replaces. */
    public List<String> supersedes() {
        return texts(160);
    }
    /** Sets the ids of the models it replaces. */
    public void setSupersedes(List<String> ids) {
        set(Edit.HeaderField.SUPERSEDES, ids.toArray(String[]::new));
    }
    @Override
    public boolean equals(Object o) {
        return o instanceof Header h && h.file.equals(file);
    }
    @Override
    public int hashCode() {
        return file.hashCode();
    }
    @Override
    public String toString() {
        return "Header of " + file.name();
    }
}
