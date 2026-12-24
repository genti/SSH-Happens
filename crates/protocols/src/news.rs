//! Vulnerabilities being used in attacks, from the public catalogue of the United States
//! agency CISA (KEV). The whole list is downloaded and read here: nothing about this computer
//! or its hosts is sent.

use std::fs;

use serde_json::Value;

use crate::{Error, Result, update};

const CATALOGUE: &str =
    "https://www.cisa.gov/sites/default/files/feeds/known_exploited_vulnerabilities.json";
/// Several times its size today: what is larger is not the catalogue.
const MAX_BYTES: u64 = 16 * 1024 * 1024;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Vulnerability {
    pub id: String,
    /// `YYYY-MM-DD`, when it entered the catalogue.
    pub added: String,
    pub product: String,
    pub title: String,
    pub summary: String,
}

/// Text from the network: one line, without control characters, not longer than `max`.
fn text(value: &Value, max: usize) -> String {
    let found = value.as_str().unwrap_or_default();
    found
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .take(max)
        .collect::<String>()
        .trim()
        .to_owned()
}

/// Whether `id` has the form `CVE-year-number`: it becomes part of an address.
pub fn is_cve(id: &str) -> bool {
    let digits = |s: &str, at_least| s.len() >= at_least && s.bytes().all(|b| b.is_ascii_digit());
    id.strip_prefix("CVE-")
        .and_then(|rest| rest.split_once('-'))
        .is_some_and(|(year, number)| year.len() == 4 && digits(year, 4) && digits(number, 4))
}

/// The `count` entries added last.
fn parse(json: &str, count: usize) -> Result<Vec<Vulnerability>> {
    let unreadable = || Error::Other("the list of vulnerabilities cannot be read".into());
    let all: Value = serde_json::from_str(json).map_err(|_| unreadable())?;
    let mut found: Vec<Vulnerability> = all["vulnerabilities"]
        .as_array()
        .ok_or_else(unreadable)?
        .iter()
        .filter_map(|v| {
            let id = v["cveID"].as_str().filter(|id| is_cve(id))?;
            let vendor = text(&v["vendorProject"], 60);
            let product = text(&v["product"], 60);
            let product = format!("{vendor} {product}").trim().to_owned();
            // The catalogue starts most titles with the product, shown beside them already.
            let title = text(&v["vulnerabilityName"], 160);
            let title = title.strip_prefix(&product).unwrap_or(&title).trim();
            Some(Vulnerability {
                id: id.to_owned(),
                added: text(&v["dateAdded"], 10),
                title: title.to_owned(),
                product,
                summary: text(&v["shortDescription"], 400),
            })
        })
        .collect();
    found.sort_by(|a, b| b.added.cmp(&a.added).then_with(|| b.id.cmp(&a.id)));
    found.truncate(count);
    Ok(found)
}

pub fn latest(count: usize) -> Result<Vec<Vulnerability>> {
    let dir = tempfile::tempdir()?;
    let file = dir.path().join("kev.json");
    update::fetch(CATALOGUE, &file)?;
    if fs::metadata(&file)?.len() > MAX_BYTES {
        return Err(Error::Other(
            "the list of vulnerabilities is too large".into(),
        ));
    }
    parse(&fs::read_to_string(&file)?, count)
}

/// The page of the national database about `id`, in the user's browser.
pub fn open(id: &str) -> Result<()> {
    if !is_cve(id) {
        return Err(Error::Other("not a CVE identifier".into()));
    }
    update::browse(&format!("https://nvd.nist.gov/vuln/detail/{id}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_latest_entries_come_first_and_their_text_is_cleaned() {
        let json = r#"{"vulnerabilities":[
            {"cveID":"CVE-2026-0001","dateAdded":"2026-01-02","vendorProject":"Old","product":"Thing"},
            {"cveID":"CVE-2026-12345","dateAdded":"2026-03-04","vendorProject":"Acme","product":"Router",
             "vulnerabilityName":"Acme Router Bad\u001b[31m","shortDescription":"Two\nlines"},
            {"cveID":"../../etc","dateAdded":"2026-09-09"}
        ]}"#;
        let found = parse(json, 1).unwrap();
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].id, "CVE-2026-12345");
        assert_eq!(found[0].product, "Acme Router");
        assert_eq!(found[0].title, "Bad [31m");
        assert_eq!(found[0].summary, "Two lines");
        assert!(parse("<html>", 1).is_err());
        assert!(parse("{}", 1).is_err());
    }

    #[test]
    fn only_identifiers_reach_the_browser() {
        assert!(is_cve("CVE-2026-1234"));
        for id in [
            "CVE-2026-12",
            "CVE-26-1234",
            "CVE-2026-1234/x",
            "https://elsewhere",
        ] {
            assert!(!is_cve(id), "{id}");
        }
    }

    #[test]
    #[ignore = "downloads the real catalogue"]
    fn reads_the_published_catalogue() {
        assert_eq!(latest(5).unwrap().len(), 5);
    }
}
