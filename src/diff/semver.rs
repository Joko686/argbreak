//! Suggests a version bump and compares it with the one that was made.

use crate::report::{Bump, Finding, Semver, Severity};

pub fn judge(findings: &[Finding], old: Option<&str>, new: Option<&str>) -> Semver {
    let old = old.and_then(parse);
    let new = new.and_then(parse);
    let worst = findings.iter().map(|f| f.severity).min();
    let suggested = match worst {
        // Before 1.0 the minor number announces breaking changes.
        Some(Severity::Breaking) if old.is_some_and(|v| v.0 == 0) => Bump::Minor,
        Some(Severity::Breaking) => Bump::Major,
        Some(_) => Bump::Minor,
        None => Bump::Patch,
    };
    let actual = old.zip(new).and_then(|(old, new)| {
        if new < old {
            None
        } else if new.0 != old.0 {
            Some(Bump::Major)
        } else if new.1 != old.1 {
            Some(Bump::Minor)
        } else {
            Some(Bump::Patch)
        }
    });
    Semver { suggested, actual }
}

/// `v1.2.3-rc.1+build` is `(1, 2, 3)`. Missing numbers are zero.
fn parse(version: &str) -> Option<(u64, u64, u64)> {
    let version = version.trim().trim_start_matches(['v', 'V']);
    let core = version.split(['-', '+', ' ']).next()?;
    let mut numbers = core.split('.').map(|n| {
        let digits: String = n.chars().take_while(char::is_ascii_digit).collect();
        digits.parse().ok()
    });
    let major = numbers.next()??;
    let mut more = || numbers.next().flatten().unwrap_or(0);
    Some((major, more(), more()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions() {
        assert_eq!(parse("v1.2.3-rc.1+b7"), Some((1, 2, 3)));
        assert_eq!(parse("25.3"), Some((25, 3, 0)));
        assert_eq!(parse("1.2.3b1"), Some((1, 2, 3)));
        assert_eq!(parse("nightly"), None);
        assert_eq!(parse("99999999999999999999.1"), None);
    }

    #[test]
    fn the_bump_that_was_made() {
        let actual = |old, new| judge(&[], Some(old), Some(new)).actual;
        assert_eq!(actual("1.2.3", "2.0.0"), Some(Bump::Major));
        assert_eq!(actual("1.2.3", "1.3.0-rc1"), Some(Bump::Minor));
        assert_eq!(actual("1.2.3", "1.2.4"), Some(Bump::Patch));
        assert_eq!(actual("1.2.3", "1.2.2"), None);
        assert_eq!(judge(&[], None, Some("1.0")).actual, None);
    }
}
