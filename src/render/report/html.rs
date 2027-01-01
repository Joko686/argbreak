//! One self-contained page: no scripts, nothing loaded from anywhere.
//!
//! All text goes through [`esc`].

use super::super::clean::clean;
use super::super::phrase;
use super::entry::Entry;
use super::{Doc, Item, Line};
use crate::report::Severity;

pub(super) const MARKER: &str = "<!doctype html>\n<!-- argbreak report -->\n";
const STYLE: &str = include_str!("style.css");

pub(super) fn render(doc: &Doc) -> String {
    let mut out = String::from(MARKER);
    let versions = doc.versions.as_ref().map_or_else(String::new, |v| format!(" {v}"));
    let title = format!("{}{versions}: {}", doc.program, doc.verdict());
    out.push_str(&format!(
        "<html lang=\"en\">\n<head>\n<meta charset=\"utf-8\">\n\
         <meta http-equiv=\"Content-Security-Policy\" content=\"default-src 'none'; style-src 'unsafe-inline'\">\n\
         <meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">\n\
         <title>{}</title>\n<style>\n{STYLE}</style>\n</head>\n<body>\n",
        esc(&title)
    ));
    header(&mut out, doc, &versions);
    out.push_str("<main>\n");
    index(&mut out, doc);
    for (number, item) in (1..).zip(&doc.items) {
        finding(&mut out, doc, number, item);
    }
    unresolved(&mut out, doc);
    doubts(&mut out, doc);
    out.push_str("</main>\n</body>\n</html>\n");
    out
}

/// `text` with nothing hidden and nothing read as markup.
fn esc(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in clean(text).chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            _ => out.push(c),
        }
    }
    out
}

fn badge(severity: Severity) -> String {
    let name = phrase::severity(severity);
    format!("<span class=\"badge {name}\">{name}</span>")
}

fn header(out: &mut String, doc: &Doc, versions: &str) {
    out.push_str(&format!(
        "<header>\n<p class=\"kind\">argbreak report</p>\n<h1><code>{}</code>{}</h1>\n\
         <p class=\"verdict\">{}</p>\n",
        esc(&doc.program),
        esc(versions),
        esc(&doc.verdict())
    ));
    out.push_str("<dl class=\"counts\">\n");
    let lines = doc.scan.as_ref().map(|s| ("affected script lines", s.lines.to_string()));
    let unscanned = ("affected script lines", "not scanned".to_owned());
    let counts = ["breaking", "risky", "compatible"].into_iter().zip(doc.counts);
    let released = doc.released.map(|r| ("released as", r.to_owned()));
    let rows = counts
        .map(|(name, count)| (name, count.to_string()))
        .chain([lines.unwrap_or(unscanned), ("suggested bump", doc.bump.to_owned())])
        .chain(released);
    for (name, value) in rows {
        out.push_str(&format!("<div><dt>{name}</dt><dd>{value}</dd></div>\n"));
    }
    out.push_str("</dl>\n");
    for text in [&doc.understated, &doc.unchanged].into_iter().flatten() {
        out.push_str(&format!("<p><strong>{}</strong></p>\n", esc(text)));
    }
    out.push_str(&format!("<p>{}</p>\n", esc(&doc.searched())));
    out.push_str(&format!("<p class=\"limits\">{}", esc(&doc.limits())));
    if !doc.doubts.is_empty() {
        out.push_str(" <a href=\"#unread\">What could not be read</a>.");
    }
    out.push_str("</p>\n</header>\n");
}

fn index(out: &mut String, doc: &Doc) {
    if doc.items.is_empty() {
        out.push_str(&format!("<p>{}</p>\n", esc(&doc.compatible())));
        return;
    }
    out.push_str("<nav aria-labelledby=\"findings\">\n<h2 id=\"findings\">Findings</h2>\n");
    let hit = doc.items.iter().filter(|i| !i.lines.is_empty()).count();
    let (first, rest) = doc.items.split_at_checked(hit).unwrap_or((&doc.items, &[]));
    let mut number = 1;
    for (title, items) in [("In your scripts", first), ("Not found in the scanned scripts", rest)] {
        if items.is_empty() {
            continue;
        }
        if doc.scan.is_some() {
            out.push_str(&format!("<h3>{title}</h3>\n"));
        }
        out.push_str(&format!("<ol start=\"{number}\">\n"));
        for item in items {
            let lines = match item.lines.len() {
                0 => String::new(),
                n => format!(" <span class=\"muted\">{}</span>", phrase::plural(n, "line")),
            };
            out.push_str(&format!(
                "<li><a href=\"#f{number}\">{} <code>{}</code> {}</a>{lines}</li>\n",
                badge(item.severity),
                esc(&item.command),
                esc(&item.sentence)
            ));
            number += 1;
        }
        out.push_str("</ol>\n");
    }
    out.push_str(&format!("<p class=\"muted\">{}</p>\n</nav>\n", esc(&doc.compatible())));
}

fn finding(out: &mut String, doc: &Doc, number: usize, item: &Item) {
    out.push_str(&format!(
        "<article id=\"f{number}\" aria-labelledby=\"h{number}\">\n\
         <h2 id=\"h{number}\">{number}. {} <code>{}</code></h2>\n<p class=\"sentence\">{}.</p>\n",
        badge(item.severity),
        esc(&item.command),
        esc(&item.sentence)
    ));
    if item.uncertain {
        out.push_str(
            "<p><strong>Uncertain:</strong> help text that could not be read may explain this away.</p>\n",
        );
    }
    if let Some(replacement) = &item.replacement {
        out.push_str(&format!("<p>Use instead: <code>{}</code></p>\n", esc(replacement)));
    }
    if !item.lines.is_empty() {
        out.push_str("<h3>Affected script lines</h3>\n<ul class=\"lines\">\n");
        for line in &item.lines {
            script_line(out, line);
        }
        out.push_str("</ul>\n");
    } else if doc.scan.is_some() {
        out.push_str("<p class=\"muted\">No scanned script line uses this.</p>\n");
    }
    out.push_str("<h3>Help entry, as argbreak read it</h3>\n<div class=\"sides\">\n");
    for (title, entry) in [(&doc.old, &item.old), (&doc.new, &item.new)] {
        side(out, title, entry);
    }
    out.push_str("</div>\n");
    if let Some(probe) = &item.probe {
        out.push_str(&format!("<h3>Answer of the program</h3>\n<p>{}</p>\n", esc(probe.answer)));
        if !probe.detail.is_empty() {
            let lines: Vec<String> = probe.detail.iter().map(|l| esc(l)).collect();
            out.push_str(&format!("<pre>{}</pre>\n", lines.join("\n")));
        }
    }
    out.push_str(&format!(
        "<h3>Reproduce with the new version</h3>\n<pre><code>{}</code></pre>\n\
         <p class=\"back\"><a href=\"#findings\">Back to the findings</a></p>\n</article>\n",
        esc(&item.reproduce)
    ));
}

fn script_line(out: &mut String, line: &Line) {
    out.push_str(&format!(
        "<li><code class=\"place\">{}</code>\n<pre><code>{}<mark>{}</mark>{}</code></pre></li>\n",
        esc(&line.place),
        esc(&line.before),
        esc(&line.word),
        esc(&line.after)
    ));
}

fn side(out: &mut String, title: &str, entry: &Entry) {
    out.push_str(&format!("<section>\n<h4>{}</h4>\n", esc(title)));
    match entry {
        Entry::Shown { head, facts } => {
            out.push_str(&format!("<p class=\"head\"><code>{}</code></p>\n", esc(head)));
            if !facts.is_empty() {
                out.push_str("<dl>\n");
                for (name, value) in facts {
                    out.push_str(&format!("<dt>{name}</dt><dd>{}</dd>\n", esc(value)));
                }
                out.push_str("</dl>\n");
            }
        }
        Entry::Absent(why) => out.push_str(&format!("<p class=\"muted\">{}</p>\n", esc(why))),
    }
    out.push_str("</section>\n");
}

fn unresolved(out: &mut String, doc: &Doc) {
    let Some(scan) = doc.scan.as_ref().filter(|s| !s.unresolved.is_empty()) else { return };
    out.push_str(
        "<section>\n<h2>Calls that could not be followed</h2>\n\
         <p>They may or may not be affected.</p>\n<ul class=\"lines\">\n",
    );
    for call in &scan.unresolved {
        out.push_str(&format!(
            "<li><code class=\"place\">{}</code> <span class=\"muted\">{}</span>\n<pre><code>{}</code></pre></li>\n",
            esc(&call.place),
            esc(&call.reason),
            esc(&call.text)
        ));
    }
    out.push_str("</ul>\n</section>\n");
}

fn doubts(out: &mut String, doc: &Doc) {
    if doc.doubts.is_empty() {
        return;
    }
    out.push_str("<section>\n<h2 id=\"unread\">What could not be read</h2>\n<ul class=\"lines\">\n");
    for doubt in &doc.doubts {
        let line = doubt.line.map_or_else(String::new, |l| format!(", help line {l}"));
        out.push_str(&format!(
            "<li>{} version, <code>{}</code>{line}: {}",
            doubt.version,
            esc(&doubt.command),
            esc(&doubt.why)
        ));
        if !doubt.text.is_empty() {
            out.push_str(&format!("\n<pre><code>{}</code></pre>", esc(&doubt.text)));
        }
        out.push_str("</li>\n");
    }
    out.push_str("</ul>\n</section>\n");
}
