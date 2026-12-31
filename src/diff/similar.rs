//! How alike two names or descriptions are, from 0.0 to 1.0.

/// Pairs that look alike but mean the opposite. Suggesting one for the other
/// would be worse than suggesting nothing.
const OPPOSITES: &[(&str, &str)] = &[
    ("include", "exclude"),
    ("enable", "disable"),
    ("allow", "deny"),
    ("allow", "disallow"),
    ("min", "max"),
    ("before", "after"),
    ("start", "stop"),
    ("start", "end"),
    ("add", "remove"),
    ("lock", "unlock"),
    ("up", "down"),
    ("in", "out"),
    ("input", "output"),
    ("old", "new"),
    ("install", "uninstall"),
    ("load", "unload"),
    ("mount", "unmount"),
    ("source", "target"),
    ("quiet", "verbose"),
    ("on", "off"),
    ("push", "pull"),
    ("import", "export"),
    ("create", "delete"),
];

/// Words that say nothing about the topic of a description.
const FILLER: &[&str] = &[
    "a", "an", "the", "to", "of", "for", "and", "or", "in", "on", "is", "be", "this", "that", "with", "from",
    "by", "it", "as", "if", "use", "set", "default", "file", "option",
];

pub fn names(a: &str, b: &str) -> f64 {
    let a = a.trim_start_matches('-').to_lowercase();
    let b = b.trim_start_matches('-').to_lowercase();
    if a.is_empty() || b.is_empty() || opposite(&a, &b) {
        return 0.0;
    }
    if a == b {
        return 1.0;
    }
    let squeezed = |s: &str| s.replace(['-', '_', '.'], "");
    if squeezed(&a) == squeezed(&b) {
        return 0.98;
    }
    let letters = letters(&a, &b);
    let words = dice(&parts(&a), &parts(&b));
    letters.max(words * 0.9)
}

pub fn descriptions(a: &str, b: &str) -> f64 {
    let words = |text: &str| {
        let lower = text.to_lowercase();
        let words = lower.split(|c: char| !c.is_alphanumeric());
        words.filter(|w| !w.is_empty() && !FILLER.contains(w)).map(str::to_owned).collect::<Vec<_>>()
    };
    dice(&words(a), &words(b))
}

/// Whether the names negate each other or stand for opposite things.
fn opposite(a: &str, b: &str) -> bool {
    let positive = |s: &str| {
        let prefixes = ["no-", "without-", "disable-", "skip-", "dont-"];
        prefixes.iter().find_map(|p| s.strip_prefix(p)).map(str::to_owned)
    };
    match (positive(a), positive(b)) {
        (None, Some(_)) | (Some(_), None) => return true,
        _ => {}
    }
    let (a, b) = (parts(a), parts(b));
    OPPOSITES.iter().any(|(x, y)| {
        let has = |words: &[String], word: &str| words.iter().any(|w| w == word);
        (has(&a, x) && has(&b, y) && !has(&a, y)) || (has(&a, y) && has(&b, x) && !has(&a, x))
    })
}

fn parts(name: &str) -> Vec<String> {
    name.split(['-', '_', '.', ' ']).filter(|p| !p.is_empty()).map(str::to_owned).collect()
}

/// Shared items, counted twice, over all items.
fn dice(a: &[String], b: &[String]) -> f64 {
    if a.is_empty() || b.is_empty() {
        return 0.0;
    }
    let mut left = b.to_vec();
    let shared =
        a.iter().filter(|w| left.iter().position(|l| l == *w).map(|at| left.swap_remove(at)).is_some());
    ratio(2 * shared.count(), a.len() + b.len())
}

/// One minus the edit distance relative to the longer name.
fn letters(a: &str, b: &str) -> f64 {
    // Names are short. Anything longer is no name and not worth the time.
    let a: Vec<char> = a.chars().take(64).collect();
    let b: Vec<char> = b.chars().take(64).collect();
    let mut row: Vec<usize> = (0..=b.len()).collect();
    for (i, x) in a.iter().enumerate() {
        let mut diagonal = i;
        let mut left = i + 1;
        if let Some(first) = row.first_mut() {
            *first = left;
        }
        for (cell, y) in row.iter_mut().skip(1).zip(&b) {
            let next = (*cell + 1).min(left + 1).min(diagonal + usize::from(x != y));
            diagonal = std::mem::replace(cell, next);
            left = next;
        }
    }
    let distance = row.last().copied().unwrap_or(0);
    1.0 - ratio(distance, a.len().max(b.len()))
}

fn ratio(part: usize, whole: usize) -> f64 {
    let number = |n: usize| f64::from(u32::try_from(n).unwrap_or(u32::MAX));
    if whole == 0 { 0.0 } else { number(part) / number(whole) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn alike_and_unlike_names() {
        for (a, b) in [("--colour", "--color"), ("--dry-run", "--dryrun"), ("--output-dir", "--out-dir")] {
            assert!(names(a, b) > 0.6, "{a} {b} {}", names(a, b));
        }
        for (a, b) in [("--region", "--force"), ("--config", "--settings"), ("", "--a"), ("--x", "--y")] {
            assert!(names(a, b) < 0.4, "{a} {b} {}", names(a, b));
        }
    }

    #[test]
    fn opposites_are_never_alike() {
        for (a, b) in [
            ("--include", "--exclude"),
            ("--color", "--no-color"),
            ("--max-depth", "--min-depth"),
            ("--no-tests", "--tests"),
            ("--install", "--uninstall"),
        ] {
            assert!(names(a, b) < f64::EPSILON, "{a} {b}");
        }
        assert!(names("--no-tests", "--no-test") > 0.6);
    }

    #[test]
    fn descriptions_ignore_filler() {
        assert!(descriptions("Path to the config file", "The path of a config") > 0.9);
        assert!(descriptions("Print more output", "Show version") < 0.1);
        assert!(descriptions("", "") < f64::EPSILON);
    }
}
