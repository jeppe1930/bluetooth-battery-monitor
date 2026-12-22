//! Avgör om det finns en nyare version och när det är dags att fråga.

use serde_json::Value;

const DAY: u64 = 24 * 60 * 60;

/// "v2.1.0" eller "2.1.0". Annat, t.ex. förhandsversioner, ger None.
fn parse(version: &str) -> Option<[u32; 3]> {
    let parts = version.strip_prefix('v').unwrap_or(version).split('.');
    let numbers: Option<Vec<u32>> = parts.map(|p| p.parse().ok()).collect();
    numbers?.try_into().ok()
}

/// Versionsnumret utan "v" om det är nyare än `current`.
pub fn newer(version: &str, current: &str) -> Option<String> {
    let (found, current) = (parse(version)?, parse(current)?);
    (found > current).then(|| found.map(|n| n.to_string()).join("."))
}

/// En gång per dygn. En klocka som ställts tillbaka får inte stoppa kontrollen.
pub fn is_due(last_check: Option<u64>, now: u64) -> bool {
    last_check.is_none_or(|last| now < last || now - last >= DAY)
}

/// Taggen i GitHubs svar om den senaste versionen.
pub fn tag(response: &str) -> Option<String> {
    let release: Value = serde_json::from_str(response).ok()?;
    release["tag_name"].as_str().map(str::to_owned)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions_are_compared_as_numbers() {
        assert_eq!(newer("v2.10.0", "2.9.9").as_deref(), Some("2.10.0"));
        assert_eq!(newer("3.0.0", "2.9.9").as_deref(), Some("3.0.0"));
        for version in [
            "v2.9.9",
            "v2.9.8",
            "v1.99.0",
            "v3.0.0-beta",
            "v3.0",
            "v3.0.0.1",
            "nyast",
            "",
        ] {
            assert_eq!(newer(version, "2.9.9"), None, "{version}");
        }
    }

    #[test]
    fn checks_once_a_day() {
        assert!(is_due(None, 1_000_000));
        assert!(!is_due(Some(1_000_000), 1_000_000 + DAY - 1));
        assert!(is_due(Some(1_000_000), 1_000_000 + DAY));
        assert!(is_due(Some(1_000_000), 999_999), "klockan har ställts tillbaka");
    }

    #[test]
    fn tag_is_read_from_the_response() {
        assert_eq!(tag(r#"{"id": 1, "tag_name": "v2.1.0"}"#).as_deref(), Some("v2.1.0"));
        for response in ["", "<html>", "{}", r#"{"tag_name": null}"#] {
            assert_eq!(tag(response), None);
        }
    }
}
