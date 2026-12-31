// SPDX-FileCopyrightText: 2026 Damien Jeandemange <damien.jeandemange@gmail.com>
// SPDX-License-Identifier: Apache-2.0
//! Names in each language: style, reserved words, collisions.

/// A target language.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
#[non_exhaustive]
pub enum Lang {
    /// Python 3.11 or newer.
    Python,
    /// Java 25 or newer.
    Java,
}

/// Java keywords, literals and contextual words that cannot be used everywhere.
const JAVA_KEYWORDS: &[&str] = &[
    "abstract",
    "assert",
    "boolean",
    "break",
    "byte",
    "case",
    "catch",
    "char",
    "class",
    "const",
    "continue",
    "default",
    "do",
    "double",
    "else",
    "enum",
    "extends",
    "final",
    "finally",
    "float",
    "for",
    "goto",
    "if",
    "implements",
    "import",
    "instanceof",
    "int",
    "interface",
    "long",
    "native",
    "new",
    "package",
    "private",
    "protected",
    "public",
    "return",
    "short",
    "static",
    "strictfp",
    "super",
    "switch",
    "synchronized",
    "this",
    "throw",
    "throws",
    "transient",
    "try",
    "void",
    "volatile",
    "while",
    "true",
    "false",
    "null",
    "var",
    "record",
    "yield",
    "sealed",
    "permits",
    "when",
    "exports",
    "module",
    "_",
];
/// Methods of `io.github.jeandemanged.cimhare.CimObject` and `java.lang.Object`.
const JAVA_OBJECT: &[&str] = &[
    "info",
    "dataset",
    "iri",
    "mrid",
    "classInfo",
    "className",
    "isResolved",
    "isA",
    "toMap",
    "property",
    "get",
    "has",
    "getDouble",
    "getLong",
    "getBoolean",
    "target",
    "targets",
    "instances",
    "getAll",
    "referrers",
    "set",
    "setDouble",
    "unset",
    "link",
    "unlink",
    "equals",
    "hashCode",
    "toString",
    "getClass",
    "wait",
    "notify",
    "notifyAll",
    "clone",
    "finalize",
];
/// Methods of `io.github.jeandemanged.cimhare.Dataset` and of the generated dataset.
const JAVA_DATASET: &[&str] = &[
    "read",
    "add",
    "profiles",
    "warnings",
    "instances",
    "instance",
    "instancesOf",
    "get",
    "objects",
    "object",
    "edit",
    "create",
    "delete",
    "deletion",
    "newFile",
    "conflicts",
    "unresolved",
    "undefined",
    "write",
    "toArrow",
    "checkpoint",
    "undo",
    "redo",
    "undoTo",
    "history",
    "changes",
    "subscribe",
    "shapes",
    "validate",
    "close",
    "isOpen",
    "equals",
    "hashCode",
    "toString",
    "getClass",
    "wait",
    "notify",
    "notifyAll",
    "clone",
    "finalize",
    "wrap",
    "check",
    "profileSet",
];

/// How names look in a language.
#[derive(Clone, Copy)]
pub(crate) struct Style(pub(crate) Lang);
impl Style {
    /// A member from a snake name: `rated_u` or `ratedU`.
    pub(crate) fn member(self, snake: &str) -> String {
        match self.0 {
            Lang::Python => snake.to_owned(),
            Lang::Java => camel(snake),
        }
    }
    /// The helpers a property gets besides its own name.
    pub(crate) fn helpers(self, name: &str) -> Vec<String> {
        match self.0 {
            Lang::Python => ["has_", "set_", "unset_"]
                .iter()
                .map(|h| format!("{h}{name}"))
                .collect(),
            Lang::Java => {
                let cap = upper_first(name);
                vec![
                    format!("has{cap}"),
                    format!("set{cap}"),
                    format!("unset{cap}"),
                    format!("add{cap}"),
                    format!("remove{cap}"),
                    format!("{name}Or"),
                ]
            }
        }
    }
    /// Words a member cannot be.
    pub(crate) fn members(self) -> Vec<&'static str> {
        match self.0 {
            Lang::Python => reserved(Lang::Python).to_vec(),
            Lang::Java => JAVA_KEYWORDS.iter().chain(JAVA_OBJECT).copied().collect(),
        }
    }
    /// Words a class or enumeration cannot be.
    pub(crate) fn classes(self) -> Vec<&'static str> {
        match self.0 {
            Lang::Python => reserved(Lang::Python).to_vec(),
            // `java` and `org` would hide the packages that generated code names in full
            Lang::Java => JAVA_KEYWORDS
                .iter()
                .chain(&["java", "javax", "org", "Profiles"])
                .copied()
                .collect(),
        }
    }
    /// Words an enumeration literal cannot be.
    pub(crate) fn literals(self) -> Vec<&'static str> {
        match self.0 {
            Lang::Python => reserved(Lang::Python)
                .iter()
                .chain(PYTHON_ENUM)
                .copied()
                .collect(),
            Lang::Java => JAVA_KEYWORDS.to_vec(),
        }
    }
    /// Members of the dataset, which typed collections must not hide.
    pub(crate) fn dataset(self) -> &'static [&'static str] {
        match self.0 {
            Lang::Python => PYTHON_DATASET,
            Lang::Java => JAVA_DATASET,
        }
    }
}

/// `ac_line_segment` gives `acLineSegment`.
pub(crate) fn camel(snake: &str) -> String {
    let mut out = String::new();
    let mut up = false;
    for c in snake.chars() {
        if c == '_' {
            up = !out.is_empty();
        } else if up {
            out.extend(c.to_uppercase());
            up = false;
        } else {
            out.push(c);
        }
    }
    out
}
/// `r` gives `R`.
pub(crate) fn upper_first(s: &str) -> String {
    let mut c = s.chars();
    c.next()
        .map(|f| f.to_uppercase().chain(c).collect())
        .unwrap_or_default()
}

/// Words that cannot be names of members or classes in a language, or would hide something.
pub(crate) fn reserved(lang: Lang) -> &'static [&'static str] {
    match lang {
        Lang::Java => JAVA_KEYWORDS,
        Lang::Python => &[
            // keywords, also soft ones
            "False",
            "None",
            "True",
            "and",
            "as",
            "assert",
            "async",
            "await",
            "break",
            "class",
            "continue",
            "def",
            "del",
            "elif",
            "else",
            "except",
            "finally",
            "for",
            "from",
            "global",
            "if",
            "import",
            "in",
            "is",
            "lambda",
            "nonlocal",
            "not",
            "or",
            "pass",
            "raise",
            "return",
            "try",
            "while",
            "with",
            "yield",
            "match",
            "case",
            "type",
            "_",
            // members of cimhare.Object
            "iri",
            "mrid",
            "info",
            "class_name",
            "class_info",
            "is_resolved",
            "instances",
            "is_a",
            "get_all",
            "set_in",
            "to_dict",
            "referrers",
            // what the generated module defines
            "IRI",
            "Dataset",
            "Profiles",
            "read",
            "wrap",
            "check",
            "profiles",
            "enum",
            "cimhare",
            "annotations",
            "Any",
            "Optional",
        ],
    }
}
/// Members of `cimhare.Dataset`, which typed collections must not hide.
pub(crate) const PYTHON_DATASET: &[&str] = &[
    "profiles",
    "instances",
    "instance",
    "instances_of",
    "add",
    "objects",
    "get",
    "create",
    "delete",
    "new_file",
    "undefined",
    "unresolved",
    "conflicts",
    "edit",
    "checkpoint",
    "checkpoints",
    "history",
    "changes",
    "undo",
    "redo",
    "undo_to",
    "subscribe",
    "validate",
    "write",
    "warnings",
    "deletion",
];
/// Members of `enum.Enum`.
pub(crate) const PYTHON_ENUM: &[&str] = &["name", "value", "mro"];

/// `ACLineSegment` gives `ac_line_segment`, `ratedU` gives `rated_u`. `mRID` stays: everyone knows it
/// by that name, and `mrid` is a member of every object.
pub(crate) fn snake(name: &str) -> String {
    if name == "mRID" {
        return name.to_owned();
    }
    let chars: Vec<char> = name.chars().collect();
    let mut out = String::new();
    for (i, &c) in chars.iter().enumerate() {
        if c.is_uppercase() {
            let prev = i.checked_sub(1).map(|j| chars[j]);
            let next = chars.get(i + 1);
            let lower_before = prev.is_some_and(|p| p.is_lowercase() || p.is_ascii_digit());
            let word_starts =
                prev.is_some_and(|p| p.is_uppercase()) && next.is_some_and(|n| n.is_lowercase());
            if (lower_before || word_starts) && !out.ends_with('_') {
                out.push('_');
            }
            out.extend(c.to_lowercase());
        } else if c.is_alphanumeric() {
            out.push(c);
        } else if !out.ends_with('_') {
            out.push('_');
        }
    }
    out
}

/// English plural of a snake name: `switch` gives `switches`, `entity` gives `entities`.
pub(crate) fn plural(name: &str) -> String {
    let consonant_y = name.ends_with('y')
        && !name.ends_with("ay")
        && !name.ends_with("ey")
        && !name.ends_with("oy")
        && !name.ends_with("uy");
    if consonant_y {
        format!("{}ies", &name[..name.len() - 1])
    } else if ["s", "x", "z", "ch", "sh"]
        .iter()
        .any(|e| name.ends_with(e))
    {
        format!("{name}es")
    } else {
        format!("{name}s")
    }
}

/// A name that is an identifier and not reserved: a trailing underscore for reserved words, a leading
/// one before a digit.
pub(crate) fn safe(name: &str, reserved: &[&str]) -> String {
    let mut n: String = name
        .chars()
        .map(|c| {
            if c.is_alphanumeric() || c == '_' {
                c
            } else {
                '_'
            }
        })
        .collect();
    if n.is_empty() || n.starts_with(|c: char| c.is_ascii_digit()) {
        n.insert(0, '_');
    }
    if reserved.contains(&n.as_str()) {
        n.push('_');
    }
    n
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn styles() {
        assert_eq!(snake("ACLineSegment"), "ac_line_segment");
        assert_eq!(snake("ratedU"), "rated_u");
        assert_eq!(snake("BaseVoltage"), "base_voltage");
        assert_eq!(snake("ACDCTerminals"), "acdc_terminals");
        assert_eq!(snake("x0"), "x0");
        assert_eq!(snake("mRID"), "mRID");
        assert_eq!(snake("SvPowerFlow"), "sv_power_flow");
        assert_eq!(plural("switch"), "switches");
        assert_eq!(plural("entity"), "entities");
        assert_eq!(plural("bay"), "bays");
        assert_eq!(plural("ac_line_segment"), "ac_line_segments");
        let r = reserved(Lang::Python);
        assert_eq!(safe("type", r), "type_");
        assert_eq!(safe("3", r), "_3");
        assert_eq!(safe("Switch", r), "Switch");
        assert_eq!(camel("ac_line_segment"), "acLineSegment");
        assert_eq!(camel("r"), "r");
        assert_eq!(
            Style(Lang::Java).helpers("r"),
            ["hasR", "setR", "unsetR", "addR", "removeR", "rOr"]
        );
        assert_eq!(safe("switch", &Style(Lang::Java).members()), "switch_");
    }
}
