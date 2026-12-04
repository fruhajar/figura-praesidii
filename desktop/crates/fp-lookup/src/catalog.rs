//! Sources as data, not code.
//!
//! Every URL template and label here is a guess until someone runs `fp verify-sources`
//! from a machine that can reach the site. `verified: false` is carried through to the
//! report rather than hidden, because a silently wrong selector looks exactly like a
//! clean result.

use std::fs;
use std::io;
use std::io::BufReader;
use std::path::Path;

use fp_core::{Attribute, Controller, Record, Source, SourceKind};
use serde::{Deserialize, Serialize};

use crate::html;
use crate::json;
use crate::query::{Query, encode};
use crate::xml;

#[derive(Debug)]
pub struct DumpOutcome {
    pub records: Vec<Record>,
    pub seen: usize,
    pub blocked: usize,
    pub truncated: bool,
    /// Record ids whose subject held a person carrying a surname the user recorded.
    /// Ids, never names.
    pub corroborated: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Catalog {
    pub sources: Vec<SourceEntry>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SourceEntry {
    pub id: String,
    pub title: String,
    pub kind: SourceKind,
    /// Has a human confirmed the URL template and the labels against the live site?
    #[serde(default)]
    pub verified: bool,
    /// Off for sources the fetcher cannot drive yet. Kept in the catalog so the gap
    /// stays visible.
    #[serde(default = "default_true")]
    pub enabled: bool,
    /// For sources queried over the network. Absent for a bulk dump.
    #[serde(default)]
    pub query: Option<QuerySpec>,
    /// For sources read from a file the user downloaded once.
    #[serde(default)]
    pub dump: Option<DumpSpec>,
    pub extract: ExtractSpec,
    #[serde(default)]
    pub controller: Option<Controller>,
    #[serde(default)]
    pub copies_from: Option<String>,
    #[serde(default)]
    pub notes: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct QuerySpec {
    /// Placeholders: `{name}`, `{surname}`, `{given}`, `{locality}`, `{year}`.
    pub url: String,
    /// Skip this source when the user gave no locality, rather than fetching the whole
    /// country.
    #[serde(default)]
    pub requires_locality: bool,
    /// Minimum gap between two requests to this host.
    #[serde(default = "default_interval")]
    pub min_interval_ms: u64,
}

fn default_interval() -> u64 {
    2_000
}

fn default_true() -> bool {
    true
}

/// Bulk open data, read from disk. No URL is fetched: these files are large, published
/// for exactly this use, and downloading one is the user's deliberate step.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DumpSpec {
    /// Where the user gets the file. Printed when no dump has been supplied.
    pub download_url: String,
    /// Shape of the filename, for the same message: `ks-actual-{court}-{year}.xml`.
    #[serde(default)]
    pub file_pattern: Option<String>,
    #[serde(default = "default_max_bytes")]
    pub max_bytes: u64,
    #[serde(default = "default_max_records")]
    pub max_records: usize,
}

fn default_max_bytes() -> u64 {
    // A court-year of the business register is far larger than this; the cap exists so
    // a truncated read is reported rather than a laptop swapping.
    4 * 1024 * 1024 * 1024
}

fn default_max_records() -> usize {
    10_000
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ExtractKind {
    /// Flattened HTML, matched on label text.
    #[default]
    Labels,
    /// Streamed XML from a downloaded dump, matched on element names.
    Xml,
    /// A JSON API response, matched on dotted paths.
    Json,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExtractSpec {
    #[serde(default)]
    pub kind: ExtractKind,
    /// A line that begins a new person on the page. Absent means the page is one record.
    #[serde(default)]
    pub record_split: Option<String>,
    /// XML only: the element enclosing one subject, and the element that is one person.
    #[serde(default)]
    pub subject_element: Option<String>,
    #[serde(default)]
    pub record_element: Option<String>,
    /// XML only: the register entry a dump record belongs to, rendered from the
    /// subject's own values, e.g. `https://ares.gov.cz/ekonomicke-subjekty?ico={ICO}`.
    #[serde(default)]
    pub locator_template: Option<String>,
    /// Fields belonging to the person.
    pub fields: Vec<FieldSpec>,
    /// Fields belonging to the page rather than to any one person: the company a full
    /// extract is about, its IČO. Read once and attached to every record on the page,
    /// which is what keeps one officer's company off the next officer's record.
    #[serde(default)]
    pub page_fields: Vec<FieldSpec>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FieldSpec {
    /// `name`, `birth_date`, `address`, `email`, `phone`, `ico`, or any label for a
    /// field that is reported but never scored.
    pub kind: String,
    /// Labels mode: the label text to read the value from.
    #[serde(default)]
    pub labels: Vec<String>,
    /// XML mode: `{ELEMENT}` placeholders assembled into the value.
    #[serde(default)]
    pub template: Option<String>,
}

impl Catalog {
    /// The shipped catalog. Deliberately small: a public register list plus the shape a
    /// mirror entry takes, so a user can add the mirrors that rank on their own name.
    pub fn builtin() -> Self {
        serde_json::from_str(include_str!("../sources.json")).expect("builtin catalog parses")
    }

    pub fn load(path: &Path) -> io::Result<Self> {
        let text = fs::read_to_string(path)?;
        serde_json::from_str(&text).map_err(io::Error::other)
    }

    pub fn get(&self, id: &str) -> Option<&SourceEntry> {
        self.sources.iter().find(|s| s.id == id)
    }
}

impl SourceEntry {
    pub fn source(&self) -> Source {
        Source {
            id: self.id.clone(),
            title: self.title.clone(),
            kind: self.kind,
            controller: self.controller.clone(),
            copies_from: self.copies_from.clone(),
        }
    }

    /// Every URL this source should be asked for one query. Empty when it cannot
    /// answer, which is not an error.
    ///
    /// `{ico}` expands to one URL per IČO the user asserted, since a registration
    /// number belongs to the person rather than to one of their names.
    pub fn urls_for(&self, q: &Query) -> Vec<String> {
        let Some(spec) = self.query.as_ref() else {
            return Vec::new();
        };
        if spec.requires_locality && q.locality.is_none() {
            return Vec::new();
        }

        let templates = if spec.url.contains("{ico}") {
            if q.icos.is_empty() {
                return Vec::new();
            }
            q.icos
                .iter()
                .map(|ico| spec.url.replace("{ico}", ico))
                .collect()
        } else {
            vec![spec.url.clone()]
        };

        let mut out = Vec::new();
        'template: for mut url in templates {
            // A missing name leaves nothing to search for; a missing locality or year
            // just widens the query, so those placeholders collapse to nothing.
            for (key, value, essential) in [
                ("{name}", Some(q.full_name.clone()), true),
                ("{surname}", q.surname.clone(), true),
                ("{given}", q.given.clone(), true),
                ("{locality}", q.locality.clone(), false),
                ("{year}", q.birth_year.map(|y| y.to_string()), false),
            ] {
                if !url.contains(key) {
                    continue;
                }
                match value {
                    Some(value) => url = url.replace(key, &encode(&value)),
                    None if essential => continue 'template,
                    None => url = url.replace(key, ""),
                }
            }
            out.push(url);
        }
        out
    }

    /// The first URL only, for callers that probe a source once.
    pub fn url_for(&self, q: &Query) -> Option<String> {
        self.urls_for(q).into_iter().next()
    }

    /// Records from one fetched page. Chunks without a name are dropped: a page of
    /// navigation furniture should produce nothing, not an empty record.
    pub fn records(&self, body: &str, locator: &str, observed: &str) -> Vec<Record> {
        let lines = html::to_lines(body);
        let page_attrs: Vec<Attribute> = self
            .extract
            .page_fields
            .iter()
            .filter_map(|field| {
                let value = html::label_value(&lines, &field.labels)?;
                Attribute::parse(&field.kind, &value, Some(field.kind.clone())).ok()
            })
            .collect();
        let mut out = Vec::new();

        for (i, chunk) in self.chunks(&lines).into_iter().enumerate() {
            let mut attrs = Vec::new();
            for field in &self.extract.fields {
                let Some(value) = html::label_value(&chunk, &field.labels) else {
                    continue;
                };
                match Attribute::parse(&field.kind, &value, Some(field.kind.clone())) {
                    Ok(attr) => attrs.push(attr),
                    // A label that matched the wrong text is normal on a guessed
                    // selector; drop the field, keep the record.
                    Err(_) => continue,
                }
            }
            if !attrs.iter().any(|a| matches!(a, Attribute::Name(_))) {
                continue;
            }
            attrs.extend(page_attrs.iter().cloned());
            out.push(Record {
                id: format!("{}-{}", self.id, i + 1),
                source: self.id.clone(),
                locator: Some(locator.to_string()),
                observed: Some(observed.to_string()),
                attrs,
            });
        }
        out
    }

    /// Records from one fetched body, whichever shape the source has. One dispatch
    /// point, so a new extract kind cannot reach the scan and miss `verify-sources`.
    pub fn records_by_kind(
        &self,
        body: &str,
        locator: &str,
        observed: &str,
    ) -> Result<Vec<Record>, String> {
        match self.extract.kind {
            ExtractKind::Labels => Ok(self.records(body, locator, observed)),
            ExtractKind::Json => self.json_records(body, locator, observed),
            ExtractKind::Xml => {
                Err("xml extraction expects a downloaded dump, not a fetched body".into())
            }
        }
    }

    /// Records from one JSON response.
    pub fn json_records(
        &self,
        body: &str,
        locator: &str,
        observed: &str,
    ) -> Result<Vec<Record>, String> {
        let plan = json::JsonPlan {
            record_path: self.extract.record_element.as_deref(),
            record_fields: &self.extract.fields,
            document_fields: &self.extract.page_fields,
            locator_template: self.extract.locator_template.as_deref(),
        };
        Ok(json::extract(body, &plan)?
            .into_iter()
            .enumerate()
            .map(|(i, hit)| Record {
                id: format!("{}-{}", self.id, i + 1),
                source: self.id.clone(),
                locator: hit.locator.or_else(|| Some(locator.to_string())),
                observed: Some(observed.to_string()),
                attrs: hit.attrs,
            })
            .collect())
    }

    pub fn min_interval_ms(&self) -> u64 {
        self.query
            .as_ref()
            .map(|q| q.min_interval_ms)
            .unwrap_or_else(default_interval)
    }

    /// Records from one downloaded dump. Streams the file, blocks on the surname before
    /// anything is kept, and reports what it had to drop.
    pub fn dump_records(
        &self,
        path: &Path,
        observed: &str,
        block: &xml::Block,
    ) -> Result<DumpOutcome, String> {
        self.dump_records_with(path, observed, block, None)
    }

    /// As `dump_records`, with a predicate asking whether a surname root is one the
    /// user recorded. Opt-in: `None` means corroboration is off, which is the default.
    pub fn dump_records_with(
        &self,
        path: &Path,
        observed: &str,
        block: &xml::Block,
        corroborates: Option<&dyn Fn(&str) -> bool>,
    ) -> Result<DumpOutcome, String> {
        let spec = self.dump.as_ref().ok_or("source has no dump spec")?;
        let record_element = self
            .extract
            .record_element
            .as_deref()
            .ok_or("xml extraction needs extract.record_element")?;

        let file = fs::File::open(path).map_err(|e| format!("{}: {e}", path.display()))?;
        let plan = xml::XmlPlan {
            subject_element: self.extract.subject_element.as_deref(),
            record_element,
            record_fields: &self.extract.fields,
            subject_fields: &self.extract.page_fields,
            locator_template: self.extract.locator_template.as_deref(),
            corroborates,
        };
        let limits = xml::Limits {
            max_bytes: spec.max_bytes,
            max_records: spec.max_records,
        };
        let extracted = xml::extract(BufReader::new(file), &plan, &limits, block)?;
        let mut corroborated = Vec::new();

        let records = extracted
            .hits
            .into_iter()
            .enumerate()
            .map(|(i, hit)| {
                if hit.corroborated {
                    corroborated.push(format!("{}-{}", self.id, i + 1));
                }
                Record {
                    id: format!("{}-{}", self.id, i + 1),
                    source: self.id.clone(),
                    locator: hit.locator.or_else(|| Some(path.display().to_string())),
                    observed: Some(observed.to_string()),
                    attrs: hit.attrs,
                }
            })
            .collect();

        Ok(DumpOutcome {
            records,
            seen: extracted.seen,
            blocked: extracted.blocked,
            truncated: extracted.truncated,
            corroborated,
        })
    }

    /// Where to get the file, for the message printed when none was supplied.
    pub fn dump_hint(&self) -> Option<String> {
        let spec = self.dump.as_ref()?;
        Some(match &spec.file_pattern {
            Some(pattern) => format!("{} (filenames look like {pattern})", spec.download_url),
            None => spec.download_url.clone(),
        })
    }

    fn chunks(&self, lines: &[String]) -> Vec<Vec<String>> {
        let Some(marker) = &self.extract.record_split else {
            return vec![lines.to_vec()];
        };
        let needle = fp_core::text::fold(marker);
        let starts: Vec<usize> = lines
            .iter()
            .enumerate()
            .filter(|(_, l)| fp_core::text::fold(l).contains(&needle))
            .map(|(i, _)| i)
            .collect();
        if starts.is_empty() {
            return vec![lines.to_vec()];
        }
        starts
            .iter()
            .enumerate()
            .map(|(n, &start)| {
                let end = starts.get(n + 1).copied().unwrap_or(lines.len());
                lines[start..end].to_vec()
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_builtin_catalog_parses() {
        let c = Catalog::builtin();
        assert!(c.get("or.justice.cz").is_some());
        // Nothing ships marked verified; the container that built it could not reach
        // any of these hosts.
        assert!(c.sources.iter().all(|s| !s.verified));
    }

    #[test]
    fn an_ico_template_expands_once_per_asserted_number() {
        let c = Catalog::builtin();
        let entry = c.get("ares.gov.cz").unwrap();
        let mut q = Query {
            full_name: "Jana Dvořáková".into(),
            surname: Some("dvorakova".into()),
            given: Some("jana".into()),
            locality: None,
            birth_year: None,
            icos: vec!["12345679".into(), "00000019".into()],
        };
        let urls = entry.urls_for(&q);
        assert_eq!(urls.len(), 2);
        assert!(urls[0].ends_with("/12345679"), "{urls:?}");

        // No IČO asserted means the source has nothing to answer, not an empty query
        // that would return someone else.
        q.icos.clear();
        assert!(entry.urls_for(&q).is_empty());
    }

    #[test]
    fn a_template_needing_a_missing_field_yields_no_url() {
        let c = Catalog::builtin();
        let entry = c.get("or.justice.cz").unwrap();
        let q = Query {
            full_name: "Jana Dvořáková".into(),
            surname: Some("dvorakova".into()),
            given: Some("jana".into()),
            locality: None,
            birth_year: None,
            icos: vec!["12345679".into()],
        };
        assert!(entry.url_for(&q).is_some());
        let locality_only = c
            .sources
            .iter()
            .find(|s| s.query.as_ref().is_some_and(|q| q.requires_locality));
        if let Some(entry) = locality_only {
            assert!(entry.url_for(&q).is_none());
        }
    }
}

#[cfg(test)]
mod kind_tests {
    use super::*;

    fn entry(kind: &str, extra: &str) -> SourceEntry {
        serde_json::from_str(&format!(
            r#"{{"id":"s","title":"t","kind":"public_register",
                 "query":{{"url":"https://s.test/x"}},
                 "extract":{{"kind":"{kind}",{extra}
                   "fields":[{{"kind":"name","labels":["Jméno:"],"template":"{{obchodniJmeno}}"}}]}}}}"#
        ))
        .unwrap()
    }

    #[test]
    fn each_extract_kind_reaches_its_own_reader() {
        let labels = entry("labels", "");
        let records = labels
            .records_by_kind(
                "<p>Jméno: Jana Dvořáková</p>",
                "https://s.test/x",
                "2026-12-04",
            )
            .unwrap();
        assert_eq!(records.len(), 1);

        let json = entry("json", "");
        let records = json
            .records_by_kind(
                r#"{"obchodniJmeno":"Jana Dvořáková"}"#,
                "https://s.test/x",
                "2026-12-04",
            )
            .unwrap();
        assert_eq!(records.len(), 1);

        // A dump is read from disk, so a fetched body is a configuration mistake and
        // has to say so rather than quietly parsing as nothing.
        let xml = entry("xml", r#""record_element":"OSOBA","#);
        let err = xml
            .records_by_kind("<OSOBA/>", "https://s.test/x", "2026-12-04")
            .unwrap_err();
        assert!(err.contains("dump"), "{err}");
    }
}
