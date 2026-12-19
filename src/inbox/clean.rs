use rmcp::schemars;
use serde_json::{Value, json};

#[derive(clap::Args, serde::Deserialize, schemars::JsonSchema, Default)]
pub struct ReadView {
    /// List untrusted HTTP(S) links in the selected text without opening them.
    #[arg(long)]
    #[serde(default)]
    pub links: bool,
    /// Remove a short signature after a standard dash-space separator.
    #[arg(long)]
    #[serde(default)]
    pub strip_signature: bool,
    /// Omit trailing quoted replies when recognizable.
    #[arg(long)]
    #[serde(default)]
    pub latest_only: bool,
    /// Normalize line endings, trailing spaces and repeated blank lines.
    #[arg(long)]
    #[serde(default)]
    pub clean: bool,
    /// Limit body characters after processing (positive, default 4000).
    #[arg(long, allow_negative_numbers = true)]
    pub max_chars: Option<std::num::NonZeroUsize>,
}

// Scan backwards so an inline answer stops removal of earlier quotations.
fn latest(text: &str) -> &str {
    let mut end = text.len();
    let mut quoted = false;
    for raw in text.split_inclusive('\n').rev() {
        let line = raw.trim();
        if line.starts_with('>') {
            quoted = true;
        } else if !line.is_empty() {
            if quoted && line.starts_with("On ") && line.ends_with(" wrote:") {
                end -= raw.len();
            }
            break;
        }
        end -= raw.len();
    }
    let prefix = text[..end].trim_end();
    if quoted && !prefix.is_empty() {
        prefix
    } else {
        text
    }
}

fn unsigned(text: &str) -> &str {
    let Some((prefix, tail)) = text.rsplit_once("\n-- ") else {
        return text;
    };
    let prefix = prefix.trim_end();
    if !prefix.is_empty()
        && tail.starts_with(['\r', '\n'])
        && tail.lines().take(10).count() <= 9
        && tail.len() <= 1024
    {
        prefix
    } else {
        text
    }
}

fn normalize(text: &str) -> String {
    let mut out = String::new();
    for line in text.lines() {
        let line = if line == "-- " { line } else { line.trim_end() };
        if line.is_empty() && out.ends_with("\n\n") {
            continue;
        }
        out.push_str(line);
        out.push('\n');
    }
    out.pop();
    out
}

fn links(text: &str) -> Vec<Value> {
    let mut seen = std::collections::HashSet::new();
    text.split(|c: char| c.is_whitespace() || "<>\"'()[]".contains(c))
        .map(|s| s.trim_end_matches(['.', ',', ';', ':', '!', '?']))
        .filter(|s| {
            s.len() <= 2048
                && (s.starts_with("https://") || s.starts_with("http://"))
                && !s.contains('\\')
                && !s.chars().any(char::is_control)
        })
        .filter(|s| {
            url::Url::parse(s)
                .is_ok_and(|u| u.has_host() && u.username().is_empty() && u.password().is_none())
        })
        .filter(|s| seen.insert(*s))
        .take(50)
        .map(|s| json!({"url":s,"untrusted":true}))
        .collect()
}

impl ReadView {
    pub fn apply(&self, out: &mut Value, text: &str, full: bool) {
        let text = if self.latest_only { latest(text) } else { text };
        let text = if self.strip_signature {
            unsigned(text)
        } else {
            text
        };
        let normalized = self.clean.then(|| normalize(text));
        let text = normalized.as_deref().unwrap_or(text);
        let limit = self
            .max_chars
            .map_or(if full { usize::MAX } else { 4000 }, |n| n.get());
        if self.links {
            out["links"] = json!(links(text));
        }
        let preview: String = text.chars().take(limit).collect();
        out["truncated"] = json!(preview.len() < text.len());
        out["body"] = json!(preview);
    }
}
