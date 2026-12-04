//! Assembling a field value out of a source's own parts.
//!
//! Shared by both structured paths: XML dumps look values up by element name, JSON
//! responses by dotted path, and both then need the same assembly rules, because a
//! Czech address is built from four or five separate fields and any of them can be
//! absent.

use fp_core::Attribute;

/// One subject-looking record pulled out of a structured source.
#[derive(Debug)]
pub struct Hit {
    pub attrs: Vec<Attribute>,
    pub locator: Option<String>,
    /// Another person in the same subject carried a surname the user recorded. A
    /// boolean, because nothing about who it was may travel further.
    pub corroborated: bool,
}

/// A field value: placeholders substituted, then tidied, because a missing part should
/// collapse rather than leave a hole. An address without its house number reads
/// `Nuselská 123`, not `Nuselská 123/,  , 14000`.
pub fn render_field(template: &str, value_of: impl Fn(&str) -> Option<String>) -> String {
    tidy(&render(template, value_of))
}

/// Plain substitution, no tidying. Used for the locator, where `https://` must survive.
pub fn render(template: &str, value_of: impl Fn(&str) -> Option<String>) -> String {
    let mut out = String::with_capacity(template.len());
    let mut rest = template;

    while let Some(start) = rest.find('{') {
        out.push_str(&rest[..start]);
        let after = &rest[start + 1..];
        let Some(end) = after.find('}') else {
            out.push_str(&rest[start..]);
            return out;
        };
        if let Some(value) = value_of(&after[..end]) {
            out.push_str(&value);
        }
        rest = &after[end + 1..];
    }
    out.push_str(rest);
    out
}

fn tidy(s: &str) -> String {
    s.split(',')
        .map(|segment| {
            segment
                .split_whitespace()
                .collect::<Vec<_>>()
                .join(" ")
                .trim_matches('/')
                .replace("//", "/")
        })
        .filter(|segment| !segment.is_empty())
        .collect::<Vec<_>>()
        .join(", ")
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use super::*;

    fn values(pairs: &[(&str, &str)]) -> HashMap<String, String> {
        pairs
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect()
    }

    #[test]
    fn a_missing_part_collapses_instead_of_leaving_holes() {
        let template = "{ULICE} {CISLO_PO}/{CISLO_OR}, {MESTO}, {PSC}";
        let full = values(&[
            ("ULICE", "Nuselská"),
            ("CISLO_PO", "123"),
            ("CISLO_OR", "45"),
            ("MESTO", "Praha 4"),
            ("PSC", "140 00"),
        ]);
        assert_eq!(
            render_field(template, |k| full.get(k).cloned()),
            "Nuselská 123/45, Praha 4, 140 00"
        );

        let no_orientation = values(&[
            ("ULICE", "Nuselská"),
            ("CISLO_PO", "123"),
            ("MESTO", "Brno"),
        ]);
        assert_eq!(
            render_field(template, |k| no_orientation.get(k).cloned()),
            "Nuselská 123, Brno"
        );

        let town_only = values(&[("MESTO", "Brno")]);
        assert_eq!(
            render_field(template, |k| town_only.get(k).cloned()),
            "Brno"
        );
    }

    #[test]
    fn a_locator_keeps_its_double_slash() {
        let subject = values(&[("ICO", "00000019")]);
        assert_eq!(
            render("https://ares.gov.cz/ekonomicke-subjekty?ico={ICO}", |k| {
                subject.get(k).cloned()
            }),
            "https://ares.gov.cz/ekonomicke-subjekty?ico=00000019"
        );
    }
}
