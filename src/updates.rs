//! New versions, checked once when the interface opens: one anonymous request to the
//! public release repository of the program and one to Modbus-Maps.  Failures are
//! silent (offline use is normal); nothing is downloaded or installed.
use crate::{catalog, VERSION};
use serde_json::{json, Value};
use std::{env, time::Duration};

/// API address of the public repository with the program releases.
const RELEASES: &str = "https://api.github.com/repos/somotechsrl/Fieldbus-Toolkit-Releases";

/// Numeric parts of a version or tag (`v0.1.12` -> [0, 1, 12]); None if not numeric.
fn parts(version: &str) -> Option<Vec<u64>> {
    version.trim_start_matches('v').split('.').map(|part| part.parse().ok()).collect()
}

/// A release newer than the running program.
fn newer(current: &str, latest: &str) -> bool {
    matches!((parts(current), parts(latest)), (Some(current), Some(latest)) if latest > current)
}

/// `{version, app, app_url, maps, maps_url}`: `app` and `maps` are null when up to date or unknown.
pub fn check(active_maps: &Value) -> Value {
    let agent = catalog::github(Duration::from_secs(10));
    let releases = env::var("FIELDBUS_RELEASES_REPOSITORY").unwrap_or_else(|_| RELEASES.into());
    let app = catalog::latest_release(&agent, &releases).ok()
        .filter(|release| newer(VERSION, catalog::release_text(release, "tag_name")));
    // Maps: a release other than the imported one (always, with the embedded maps).
    let maps = catalog::latest_release(&agent, &catalog::repository()).ok()
        .filter(|release| { let tag = catalog::release_text(release, "tag_name"); !tag.is_empty() && active_maps["tag"] != tag });
    let field = |release: &Option<Value>, key: &str| release.as_ref().map_or(Value::Null, |release| json!(catalog::release_text(release, key)));
    json!({"version":VERSION,"app":field(&app, "tag_name").as_str().map(|tag| tag.trim_start_matches('v')),"app_url":field(&app, "html_url"),
        "maps":field(&maps, "tag_name"),"maps_url":field(&maps, "html_url")})
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_higher_numeric_versions_are_new() {
        assert!(newer("0.1.11", "v0.1.12") && newer("0.1.11", "0.2.0") && newer("0.1.9", "v0.1.10"));
        for latest in ["v0.1.11", "0.1.10", "v0.1", "latest", ""] {
            assert!(!newer("0.1.11", latest), "{latest}");
        }
    }
}
