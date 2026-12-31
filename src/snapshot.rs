//! Reads and writes interface snapshots.

use std::fs;
use std::path::Path;

use crate::model::{Interface, SCHEMA};

/// Pretty JSON with a final newline, ready to commit.
pub fn to_json(interface: &Interface) -> Result<String, String> {
    let mut json = serde_json::to_string_pretty(interface).map_err(|e| e.to_string())?;
    json.push('\n');
    Ok(json)
}

pub fn from_json(json: &str) -> Result<Interface, String> {
    let value: serde_json::Value = serde_json::from_str(json).map_err(|e| format!("not a snapshot: {e}"))?;
    match value.get("schema").and_then(serde_json::Value::as_u64) {
        Some(schema) if schema == u64::from(SCHEMA) => {}
        Some(schema) => {
            return Err(format!(
                "snapshot format {schema} is not supported by this version, which reads format {SCHEMA}"
            ));
        }
        None => return Err("not a snapshot: `schema` is missing".into()),
    }
    serde_json::from_value(value).map_err(|e| format!("not a snapshot: {e}"))
}

pub fn load(path: &Path) -> Result<Interface, String> {
    let shown = path.display();
    let json = fs::read_to_string(path).map_err(|e| format!("cannot read {shown}: {e}"))?;
    from_json(&json).map_err(|e| format!("{shown}: {e}"))
}

pub fn save(path: &Path, interface: &Interface) -> Result<(), String> {
    fs::write(path, to_json(interface)?).map_err(|e| format!("cannot write {}: {e}", path.display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn foreign_json_is_refused_with_a_reason() {
        for (json, reason) in [
            ("{", "not a snapshot"),
            ("[]", "`schema` is missing"),
            ("{\"schema\": 99}", "format 99"),
            ("{\"schema\": 1}", "missing field"),
        ] {
            let error = from_json(json).unwrap_err();
            assert!(error.contains(reason), "{error}");
        }
    }
}
