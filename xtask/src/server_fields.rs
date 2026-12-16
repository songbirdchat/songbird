//! What the server's databases may hold, field by field (D-0191).
//!
//! `docs/server-fields.toml` lists every table and field the schemas define, ties each table to
//! the rows of `docs/THREAT_MODEL.md` §1 that allow it, and says how precisely each time is kept.
//! This check reads every `DEFINE FIELD` in the schemas the file names and fails when the code
//! and the file disagree, so a field can't reach the server unnoticed, and the threat model
//! can't drift from what is stored.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use serde::Deserialize;

use crate::Result;

/// The list.
const FIELDS_FILE: &str = "docs/server-fields.toml";
/// The threat model, whose §1 the list's rows must be found in.
const THREAT_MODEL: &str = "docs/THREAT_MODEL.md";
/// What a `day` field's definition must contain.
const FLOOR_TO_DAY: &str = "time::floor($value, 1d)";

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct File {
    table: Vec<Table>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Table {
    name: String,
    schema: String,
    #[serde(default)]
    rows: Vec<String>,
    operational: Option<String>,
    fields: Vec<String>,
    #[serde(default)]
    day: Vec<String>,
    #[serde(default)]
    exact: Vec<String>,
}

/// A field as a schema defines it.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Defined {
    pub(crate) table: String,
    pub(crate) field: String,
    /// Everything after the table's name, up to the statement's end.
    pub(crate) rest: String,
}

impl Defined {
    fn is_time(&self) -> bool {
        self.rest.contains("datetime")
    }

    fn floors_to_day(&self) -> bool {
        self.rest.contains(FLOOR_TO_DAY)
    }
}

pub(crate) fn check(root: &Path) -> Result {
    let list = std::fs::read_to_string(root.join(FIELDS_FILE))
        .map_err(|e| format!("{FIELDS_FILE}: {e}"))?;
    let list: File = toml::from_str(&list).map_err(|e| format!("{FIELDS_FILE}: {e}"))?;
    let threat = std::fs::read_to_string(root.join(THREAT_MODEL))
        .map_err(|e| format!("{THREAT_MODEL}: {e}"))?;
    let section = section_one(&threat).ok_or("THREAT_MODEL.md has no §1")?;
    let mut defined = BTreeMap::new();
    for schema in list
        .table
        .iter()
        .map(|t| t.schema.as_str())
        .collect::<BTreeSet<_>>()
    {
        let text =
            std::fs::read_to_string(root.join(schema)).map_err(|e| format!("{schema}: {e}"))?;
        defined.insert(schema, definitions(&text));
    }
    let problems = compare(&list.table, &defined, section);
    if problems.is_empty() {
        Ok(())
    } else {
        Err(format!(
            "the schemas and {FIELDS_FILE} disagree (D-0191):\n  {}",
            problems.join("\n  ")
        ))
    }
}

/// `## 1.` up to the next `## `.
fn section_one(text: &str) -> Option<&str> {
    let start = text.find("\n## 1.")?;
    let rest = &text[start + 1..];
    let end = rest[3..].find("\n## ").map_or(rest.len(), |e| e + 3);
    Some(&rest[..end])
}

/// Every `DEFINE FIELD` statement in a schema's source.
pub(crate) fn definitions(text: &str) -> Vec<Defined> {
    let mut out = Vec::new();
    let mut at = 0;
    while let Some(i) = text[at..].find("DEFINE FIELD") {
        let start = at + i;
        let end = text[start..].find(';').map_or(text.len(), |e| start + e);
        at = end;
        let statement = &text[start..end];
        let mut words = statement.split_whitespace().skip(2).peekable();
        match words.peek() {
            Some(&"IF") => {
                words.nth(2); // IF NOT EXISTS
            }
            Some(&"OVERWRITE") => {
                words.next();
            }
            _ => {}
        }
        let Some(field) = words.next() else { continue };
        if words.next() != Some("ON") {
            continue;
        }
        if words.peek() == Some(&"TABLE") {
            words.next();
        }
        let Some(table) = words.next() else { continue };
        out.push(Defined {
            table: table.to_owned(),
            field: field.to_owned(),
            rest: words.collect::<Vec<_>>().join(" "),
        });
    }
    out
}

fn compare(tables: &[Table], defined: &BTreeMap<&str, Vec<Defined>>, section: &str) -> Vec<String> {
    let mut problems = Vec::new();
    let mut listed = BTreeSet::new();
    for t in tables {
        let at = format!("{} ({})", t.name, t.schema);
        match (t.rows.is_empty(), &t.operational) {
            (true, None) => problems.push(format!("{at}: neither `rows` nor `operational`")),
            (false, Some(_)) => problems.push(format!("{at}: both `rows` and `operational`")),
            _ => {}
        }
        for row in &t.rows {
            if !section.contains(&format!("| {row}")) {
                problems.push(format!("{at}: no §1 row starts with {row:?}"));
            }
        }
        let schema = defined
            .get(t.schema.as_str())
            .map_or(&[][..], Vec::as_slice);
        for f in &t.fields {
            if !listed.insert((t.schema.as_str(), t.name.as_str(), f.as_str())) {
                problems.push(format!("{at}: `{f}` listed twice"));
            }
            let found: Vec<&Defined> = schema
                .iter()
                .filter(|d| d.table == t.name && d.field == *f)
                .collect();
            let Some(d) = found.first() else {
                problems.push(format!("{at}: `{f}` is listed but not defined"));
                continue;
            };
            let day = t.day.contains(f);
            let exact = t.exact.contains(f);
            match (d.is_time(), day, exact) {
                (true, false, false) => {
                    problems.push(format!("{at}: time `{f}` is in neither `day` nor `exact`"));
                }
                (true, true, true) => {
                    problems.push(format!("{at}: `{f}` is in both `day` and `exact`"));
                }
                (false, true, _) | (false, _, true) => {
                    problems.push(format!("{at}: `{f}` is not a time"));
                }
                _ => {}
            }
            if day && found.iter().any(|d| !d.floors_to_day()) {
                problems.push(format!(
                    "{at}: `{f}` is kept to the day but its definition lacks `VALUE {FLOOR_TO_DAY}`"
                ));
            }
            if exact && found.iter().any(|d| d.floors_to_day()) {
                problems.push(format!(
                    "{at}: `{f}` floors to the day; list it under `day`"
                ));
            }
        }
        for f in t.day.iter().chain(&t.exact) {
            if !t.fields.contains(f) {
                problems.push(format!(
                    "{at}: `{f}` has a precision but is not in `fields`"
                ));
            }
        }
    }
    for (schema, defs) in defined {
        for d in defs {
            if !listed.contains(&(*schema, d.table.as_str(), d.field.as_str())) {
                problems.push(format!(
                    "{} ({schema}): `{}` is defined but not listed in {FIELDS_FILE}",
                    d.table, d.field
                ));
            }
        }
    }
    problems
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::indexing_slicing, reason = "tests")]

    use super::*;

    const SECTION: &str = "## 1. What the server may see\n\n| Data | Why |\n| --- | --- |\n\
                           | Device ID | addressing |\n| Per account: last use (a day) | x |\n";

    fn table(fields: &[&str], day: &[&str], exact: &[&str]) -> Table {
        Table {
            name: "account".into(),
            schema: "s.rs".into(),
            rows: vec!["Per account: last use".into()],
            operational: None,
            fields: fields.iter().map(|s| (*s).to_owned()).collect(),
            day: day.iter().map(|s| (*s).to_owned()).collect(),
            exact: exact.iter().map(|s| (*s).to_owned()).collect(),
        }
    }

    fn run(schema: &str, t: &Table) -> Vec<String> {
        let mut defined = BTreeMap::new();
        defined.insert("s.rs", definitions(schema));
        compare(std::slice::from_ref(t), &defined, SECTION)
    }

    #[test]
    fn reads_every_form_of_definition() {
        let d = definitions(
            "DEFINE FIELD IF NOT EXISTS a ON account TYPE bytes;\n\
             DEFINE FIELD OVERWRITE at ON TABLE account TYPE datetime\n  VALUE time::floor($value, 1d);\n\
             DEFINE FIELD b ON account TYPE option<datetime>;\n\
             REMOVE FIELD IF EXISTS gone ON account;",
        );
        let names: Vec<(&str, &str, bool, bool)> = d
            .iter()
            .map(|d| {
                (
                    d.table.as_str(),
                    d.field.as_str(),
                    d.is_time(),
                    d.floors_to_day(),
                )
            })
            .collect();
        assert_eq!(
            names,
            vec![
                ("account", "a", false, false),
                ("account", "at", true, true),
                ("account", "b", true, false),
            ]
        );
    }

    #[test]
    fn a_matching_list_passes() {
        let schema = "DEFINE FIELD IF NOT EXISTS k ON account TYPE bytes;\n\
                      DEFINE FIELD OVERWRITE at ON account TYPE datetime VALUE time::floor($value, 1d);\n\
                      DEFINE FIELD IF NOT EXISTS lock ON account TYPE option<datetime>;";
        assert_eq!(
            run(schema, &table(&["k", "at", "lock"], &["at"], &["lock"])),
            Vec::<String>::new()
        );
    }

    #[test]
    fn every_disagreement_is_named() {
        let schema = "DEFINE FIELD IF NOT EXISTS k ON account TYPE bytes;\n\
                      DEFINE FIELD IF NOT EXISTS new ON account TYPE bytes;\n\
                      DEFINE FIELD IF NOT EXISTS at ON account TYPE datetime;\n\
                      DEFINE FIELD IF NOT EXISTS t ON account TYPE datetime;";
        let mut t = table(&["k", "at", "t", "gone"], &["at", "k"], &[]);
        t.rows.push("Nothing like this".into());
        let p = run(schema, &t).join("\n");
        for expected in [
            "no §1 row starts with \"Nothing like this\"",
            "`gone` is listed but not defined",
            "`new` is defined but not listed",
            "`at` is kept to the day but its definition lacks",
            "time `t` is in neither `day` nor `exact`",
            "`k` is not a time",
        ] {
            assert!(p.contains(expected), "missing {expected:?} in:\n{p}");
        }
    }

    #[test]
    fn a_table_needs_rows_or_a_reason() {
        let mut t = table(&["k"], &[], &[]);
        t.rows.clear();
        let p = run("DEFINE FIELD k ON account TYPE bytes;", &t);
        assert_eq!(p.len(), 1);
        assert!(p[0].contains("neither `rows` nor `operational`"));
    }

    #[test]
    fn the_repository_passes() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
        check(root).unwrap();
    }
}
