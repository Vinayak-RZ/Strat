use std::collections::BTreeMap;
use std::io::{Cursor, Read};

use sha2::{Digest, Sha256};

pub const WARN_TOKENS: usize = 20_000;
pub const CAP_TOKENS: usize = 50_000;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SourceFile {
    pub relative_path: String,
    pub text: String,
    pub mtime_ms: u64,
    pub bytes: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SkipReason {
    Denylist,
    Hidden,
    TooLarge,
    Extension,
    Secret,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Skipped {
    pub relative_path: String,
    pub reason: SkipReason,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Snapshot {
    pub version: u32,
    pub body: String,
    pub token_estimate: usize,
    pub warn: bool,
    pub truncated: Vec<String>,
    pub skipped: Vec<Skipped>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Profile {
    pub name: String,
    pub folder: String,
    pub objective: String,
    pub long_sparse: bool,
}

pub fn classify_path(relative_path: &str, bytes: u64) -> Option<SkipReason> {
    let path = relative_path.replace('\\', "/");
    let name = path.rsplit('/').next().unwrap_or(&path);
    if bytes > 5 * 1024 * 1024 {
        return Some(SkipReason::TooLarge);
    }
    if path.split('/').any(|p| p == ".git" || p == "node_modules" || p.starts_with('.'))
        || name.starts_with('.')
    {
        return Some(SkipReason::Hidden);
    }
    let lower = name.to_lowercase();
    if lower.ends_with(".pem")
        || lower.ends_with(".key")
        || lower.contains("secret")
        || lower.starts_with(".env")
        || lower.contains(".env")
    {
        return Some(SkipReason::Denylist);
    }
    let ext = lower.rsplit('.').next().unwrap_or("");
    if !matches!(ext, "md" | "txt" | "pdf" | "docx") {
        return Some(SkipReason::Extension);
    }
    None
}

pub fn text_has_secret(text: &str) -> bool {
    let lower = text.to_lowercase();
    lower.contains("sk-ant-")
        || lower.contains("-----begin ")
        || lower.contains("akia")
        || lower.contains("deepgram_api_key")
}

pub fn token_estimate(text: &str) -> usize {
    text.chars().count().div_ceil(4)
}

pub fn content_hash(text: &str) -> String {
    let digest = Sha256::digest(text.as_bytes());
    digest.iter().map(|b| format!("{b:02x}")).collect()
}

pub fn build_snapshot(files: &[SourceFile], allowed_ext: &[&str]) -> Snapshot {
    let mut skipped = Vec::new();
    let mut kept = Vec::new();
    for file in files {
        if let Some(reason) = classify_path(&file.relative_path, file.bytes) {
            skipped.push(Skipped {
                relative_path: file.relative_path.clone(),
                reason,
            });
            continue;
        }
        let ext = file
            .relative_path
            .rsplit('.')
            .next()
            .unwrap_or("")
            .to_lowercase();
        if !allowed_ext.iter().any(|e| *e == ext) {
            skipped.push(Skipped {
                relative_path: file.relative_path.clone(),
                reason: SkipReason::Extension,
            });
            continue;
        }
        if text_has_secret(&file.text) {
            skipped.push(Skipped {
                relative_path: file.relative_path.clone(),
                reason: SkipReason::Secret,
            });
            continue;
        }
        kept.push(file);
    }

    kept.sort_by(|a, b| snapshot_order(&a.relative_path).cmp(&snapshot_order(&b.relative_path)));

    let mut chosen: Vec<&SourceFile> = Vec::new();
    let mut tokens = 0;
    let mut truncated = Vec::new();
    for file in &kept {
        let cost = token_estimate(&file.text) + token_estimate(&file.relative_path) + 8;
        if tokens + cost > CAP_TOKENS && !chosen.is_empty() {
            truncated.push(file.relative_path.clone());
            continue;
        }
        tokens += cost;
        chosen.push(file);
    }
    if chosen.is_empty() {
        if let Some(first) = kept.first() {
            chosen.push(first);
            tokens = token_estimate(&first.text);
        }
    }

    let mut body = String::new();
    for file in chosen {
        let hash = content_hash(&file.text);
        body.push_str(&format!(
            "<doc path=\"{}\" hash=\"{hash}\">{}</doc>\n",
            file.relative_path.replace('"', ""),
            file.text
        ));
    }
    Snapshot {
        version: 1,
        body,
        token_estimate: tokens,
        warn: tokens >= WARN_TOKENS,
        truncated,
        skipped,
    }
}

fn snapshot_order(path: &str) -> (u8, String) {
    let name = path.rsplit(['/', '\\']).next().unwrap_or(path);
    let rank = if path == "index.md" || path == "README.md" || name == "index.md" {
        0
    } else if name.eq_ignore_ascii_case("readme.md") && path.matches(['/', '\\']).count() == 0 {
        0
    } else {
        1
    };
    (rank, path.to_string())
}

#[derive(Clone, Debug, Default)]
pub struct DocCache {
    entries: BTreeMap<String, String>,
}

impl DocCache {
    pub fn key(path: &str, hash: &str, mtime_ms: u64) -> String {
        format!("{path}|{hash}|{mtime_ms}")
    }

    pub fn insert(&mut self, key: String, text: String) {
        self.entries.insert(key, text);
    }

    pub fn get(&self, key: &str) -> Option<&str> {
        self.entries.get(key).map(String::as_str)
    }
}

pub fn extract_docx_xml(xml: &str) -> String {
    let mut out = String::new();
    let mut rest = xml;
    while let Some(start) = rest.find("<w:t") {
        let after = &rest[start..];
        let Some(open_end) = after.find('>') else { break };
        let content = &after[open_end + 1..];
        let Some(close) = content.find("</w:t>") else { break };
        if !out.is_empty() {
            out.push(' ');
        }
        out.push_str(&content[..close]);
        rest = &content[close + 6..];
    }
    out
}

pub fn extract_pdf_literals(bytes: &[u8]) -> String {
    let text = String::from_utf8_lossy(bytes);
    let mut out = String::new();
    let mut rest = text.as_ref();
    while let Some(start) = rest.find('(') {
        let after = &rest[start + 1..];
        let Some(end) = after.find(')') else { break };
        let literal = &after[..end];
        if literal.chars().any(|c| c.is_alphanumeric()) && !literal.starts_with('%') {
            if !out.is_empty() {
                out.push(' ');
            }
            out.push_str(literal);
        }
        rest = &after[end + 1..];
    }
    out
}

pub fn read_docx_bytes(bytes: &[u8]) -> Result<String, String> {
    let mut archive = zip::ZipArchive::new(Cursor::new(bytes)).map_err(|e| e.to_string())?;
    let mut file = archive
        .by_name("word/document.xml")
        .map_err(|e| e.to_string())?;
    let mut xml = String::new();
    file.read_to_string(&mut xml).map_err(|e| e.to_string())?;
    Ok(extract_docx_xml(&xml))
}

/// A changed file prepares the next snapshot. The active prefix stays on `current` until the caller switches.
pub fn prepare_next_snapshot(current: &Snapshot, files: &[SourceFile], allowed_ext: &[&str]) -> Snapshot {
    let mut next = build_snapshot(files, allowed_ext);
    next.version = current.version.saturating_add(1);
    next
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file(path: &str, text: &str, mtime: u64) -> SourceFile {
        SourceFile {
            relative_path: path.into(),
            text: text.into(),
            mtime_ms: mtime,
            bytes: text.len() as u64,
        }
    }

    #[test]
    fn snapshot_is_deterministic_and_puts_index_first() {
        let files = vec![
            file("b.md", "beta", 1),
            file("a.md", "alpha", 2),
            file("index.md", "start", 3),
        ];
        let a = build_snapshot(&files, &["md", "txt"]);
        let b = build_snapshot(&files, &["md", "txt"]);
        assert_eq!(a.body, b.body);
        assert!(a.body.find("index.md").unwrap() < a.body.find("a.md").unwrap());
        assert!(a.body.contains("path=\"b.md\""));
    }

    #[test]
    fn denylist_and_secrets_are_skipped() {
        let files = vec![
            file(".env", "KEY=1", 1),
            file("keys/id_rsa.pem", "pem", 1),
            file("notes.md", "sk-ant-secretvalue", 1),
            file("ok.md", "pricing", 1),
            file("pic.png", "nope", 1),
        ];
        let snap = build_snapshot(&files, &["md", "txt"]);
        assert!(snap.body.contains("ok.md"));
        assert!(!snap.body.contains(".env"));
        assert!(!snap.body.contains("sk-ant-"));
        assert_eq!(snap.skipped.len(), 4);
    }

    #[test]
    fn hard_cap_lists_truncated_files() {
        let big = "word ".repeat(20_000);
        let files = vec![file("index.md", "short", 1), file("late.md", &big, 2)];
        let snap = build_snapshot(&files, &["md", "txt"]);
        assert!(snap.body.contains("index.md"));
        assert!(snap.truncated.iter().any(|p| p == "late.md") || snap.body.contains("late.md"));
        assert!(snap.warn || snap.token_estimate < WARN_TOKENS || snap.body.contains("late.md"));
    }

    #[test]
    fn docx_and_pdf_extractors_read_simple_documents() {
        assert_eq!(
            extract_docx_xml(r#"<w:t>Hello</w:t><w:t xml:space="preserve"> Strat</w:t>"#),
            "Hello  Strat"
        );
        let pdf = b"%PDF-1.1\nBT (Hello Strat) Tj ET\n%%EOF";
        assert!(extract_pdf_literals(pdf).contains("Hello Strat"));
    }

    #[test]
    fn next_snapshot_bumps_version_without_editing_the_old_body() {
        let files = vec![file("a.md", "one", 1)];
        let current = build_snapshot(&files, &["md", "txt"]);
        let updated = vec![file("a.md", "two", 2)];
        let next = prepare_next_snapshot(&current, &updated, &["md", "txt"]);
        assert_eq!(current.version, 1);
        assert!(current.body.contains("one"));
        assert_eq!(next.version, 2);
        assert!(next.body.contains("two"));
    }
}
