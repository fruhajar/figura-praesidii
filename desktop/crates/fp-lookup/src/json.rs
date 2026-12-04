//! Extraction from a JSON API response.
//!
//! ARES, the Ministry of Finance's register of economic entities, answers in JSON over
//! a documented REST interface. For a sole trader the entity *is* the person: the
//! entity name is their name and the registered address is usually their home, which is
//! exactly the RŽP exposure this project is about.
//!
//! Paths come from the catalog, like every other source shape, because the response
//! fields could not be checked from the machine this was written on.

use fp_core::Attribute;
use serde_json::Value;

use crate::catalog::FieldSpec;
use crate::extract::{Hit, render, render_field};

pub struct JsonPlan<'a> {
    /// Dotted path to the array of records. Absent means the whole document is one.
    pub record_path: Option<&'a str>,
    pub record_fields: &'a [FieldSpec],
    /// Fields read from the document rather than from one record.
    pub document_fields: &'a [FieldSpec],
    /// Rendered from the record, so a request cites the entity's own register page.
    pub locator_template: Option<&'a str>,
}

pub fn extract(body: &str, plan: &JsonPlan<'_>) -> Result<Vec<Hit>, String> {
    let root: Value = serde_json::from_str(body).map_err(|e| format!("JSON: {e}"))?;

    let records: Vec<&Value> = match plan.record_path {
        Some(path) => match at(&root, path) {
            Some(Value::Array(items)) => items.iter().collect(),
            Some(one) => vec![one],
            // A search that matched nothing is an empty result, not an error.
            None => Vec::new(),
        },
        None => vec![&root],
    };

    let mut hits = Vec::new();
    for record in records {
        let mut attrs = Vec::new();
        let mut has_name = false;

        for field in plan.record_fields {
            let Some(template) = &field.template else {
                continue;
            };
            let rendered = render_field(template, |path| lookup(record, path));
            if rendered.is_empty() {
                continue;
            }
            if field.kind == "name" {
                has_name = true;
            }
            if let Ok(attr) = Attribute::parse(&field.kind, &rendered, Some(field.kind.clone())) {
                attrs.push(attr);
            }
        }
        if !has_name {
            continue;
        }
        for field in plan.document_fields {
            let Some(template) = &field.template else {
                continue;
            };
            let rendered = render_field(template, |path| lookup(&root, path));
            if rendered.is_empty() {
                continue;
            }
            if let Ok(attr) = Attribute::parse(&field.kind, &rendered, Some(field.kind.clone())) {
                attrs.push(attr);
            }
        }

        let locator = plan
            .locator_template
            .map(|t| render(t, |path| lookup(record, path)))
            .filter(|l| !l.is_empty() && !l.contains('{'));

        hits.push(Hit {
            attrs,
            locator,
            corroborated: false,
        });
    }
    Ok(hits)
}

/// Dotted path, with numeric segments indexing arrays: `sidlo.nazevUlice`,
/// `ekonomickeSubjekty.0.ico`.
pub fn lookup(value: &Value, path: &str) -> Option<String> {
    scalar(at(value, path)?)
}

fn at<'v>(value: &'v Value, path: &str) -> Option<&'v Value> {
    let mut current = value;
    for segment in path.split('.') {
        current = match current {
            Value::Object(map) => map.get(segment)?,
            Value::Array(items) => items.get(segment.parse::<usize>().ok()?)?,
            _ => return None,
        };
    }
    Some(current)
}

/// Objects and arrays are not values: a template asking for one is a catalog mistake,
/// and rendering `{...}` into a letter would be worse than rendering nothing.
fn scalar(value: &Value) -> Option<String> {
    match value {
        Value::String(s) => Some(s.clone()),
        Value::Number(n) => Some(n.to_string()),
        Value::Bool(b) => Some(b.to_string()),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const BODY: &str = r#"{
        "ekonomickeSubjekty": [
            {
                "ico": "12345679",
                "obchodniJmeno": "Jana Dvořáková",
                "sidlo": {
                    "nazevUlice": "Nuselská",
                    "cisloDomovni": 123,
                    "cisloOrientacni": "45",
                    "nazevObce": "Praha 4",
                    "psc": 14000
                },
                "pravniForma": "101"
            }
        ],
        "pocetCelkem": 1
    }"#;

    #[test]
    fn dotted_paths_reach_into_objects_and_arrays() {
        let root: Value = serde_json::from_str(BODY).unwrap();
        assert_eq!(lookup(&root, "pocetCelkem").as_deref(), Some("1"));
        assert_eq!(
            lookup(&root, "ekonomickeSubjekty.0.obchodniJmeno").as_deref(),
            Some("Jana Dvořáková")
        );
        assert_eq!(
            lookup(&root, "ekonomickeSubjekty.0.sidlo.psc").as_deref(),
            Some("14000")
        );
        assert_eq!(lookup(&root, "ekonomickeSubjekty.0.sidlo").as_deref(), None);
        assert_eq!(lookup(&root, "nothing.here").as_deref(), None);
    }

    #[test]
    fn a_sole_trader_entity_becomes_a_record() {
        let fields = vec![
            FieldSpec {
                kind: "name".into(),
                labels: vec![],
                template: Some("{obchodniJmeno}".into()),
            },
            FieldSpec {
                kind: "address".into(),
                labels: vec![],
                template: Some(
                    "{sidlo.nazevUlice} {sidlo.cisloDomovni}/{sidlo.cisloOrientacni}, \
                     {sidlo.nazevObce}, {sidlo.psc}"
                        .into(),
                ),
            },
            FieldSpec {
                kind: "ico".into(),
                labels: vec![],
                template: Some("{ico}".into()),
            },
        ];
        let plan = JsonPlan {
            record_path: Some("ekonomickeSubjekty"),
            record_fields: &fields,
            document_fields: &[],
            locator_template: Some("https://ares.gov.cz/ekonomicke-subjekty?ico={ico}"),
        };

        let hits = extract(BODY, &plan).unwrap();
        assert_eq!(hits.len(), 1);
        let raws: Vec<&str> = hits[0].attrs.iter().map(|a| a.raw()).collect();
        assert_eq!(raws[0], "Jana Dvořáková");
        assert_eq!(raws[1], "Nuselská 123/45, Praha 4, 14000");
        assert_eq!(raws[2], "12345679");
        assert_eq!(
            hits[0].locator.as_deref(),
            Some("https://ares.gov.cz/ekonomicke-subjekty?ico=12345679")
        );
    }

    #[test]
    fn a_record_without_a_name_is_dropped_and_an_empty_result_is_not_an_error() {
        let fields = vec![FieldSpec {
            kind: "name".into(),
            labels: vec![],
            template: Some("{jmenoKtereNeexistuje}".into()),
        }];
        let plan = JsonPlan {
            record_path: Some("ekonomickeSubjekty"),
            record_fields: &fields,
            document_fields: &[],
            locator_template: None,
        };
        assert!(extract(BODY, &plan).unwrap().is_empty());

        let plan = JsonPlan {
            record_path: Some("nic"),
            ..plan
        };
        assert!(extract(BODY, &plan).unwrap().is_empty());
    }
}
