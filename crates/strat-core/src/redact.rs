/// Drop transcript bodies, document text, and key-shaped strings before a line is written.
pub fn redact_log_line(line: &str) -> String {
    let mut out = String::with_capacity(line.len());
    let chars: Vec<char> = line.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        if starts_with_ignore_ascii(&chars[i..], "sk-ant-") {
            out.push_str("[redacted-key]");
            i += skip_token(&chars[i..]);
            continue;
        }
        if starts_with_ignore_ascii(&chars[i..], "dg_") {
            out.push_str("[redacted-key]");
            i += skip_token(&chars[i..]);
            continue;
        }
        out.push(chars[i]);
        i += 1;
    }
    strip_field(&out, "transcript")
}

fn starts_with_ignore_ascii(chars: &[char], prefix: &str) -> bool {
    let p: Vec<char> = prefix.chars().collect();
    if chars.len() < p.len() {
        return false;
    }
    chars[..p.len()]
        .iter()
        .zip(p.iter())
        .all(|(a, b)| a.eq_ignore_ascii_case(b))
}

fn skip_token(chars: &[char]) -> usize {
    chars
        .iter()
        .position(|c| c.is_whitespace() || *c == '"' || *c == ',')
        .unwrap_or(chars.len())
}

fn strip_field(line: &str, field: &str) -> String {
    let needle = format!("\"{field}\"");
    let Some(start) = line.find(&needle) else {
        return line.to_string();
    };
    let Some(colon) = line[start..].find(':') else {
        return line.to_string();
    };
    let value_start = start + colon + 1;
    let rest = line[value_start..].trim_start();
    let consumed = line[value_start..].len() - rest.len();
    let end_rel = if rest.starts_with('"') {
        rest[1..]
            .find('"')
            .map(|i| i + 2)
            .unwrap_or(rest.len())
    } else {
        rest.find([',', '}']).unwrap_or(rest.len())
    };
    let mut rewritten = String::new();
    rewritten.push_str(&line[..value_start + consumed]);
    rewritten.push_str("\"[redacted]\"");
    rewritten.push_str(&rest[end_rel..]);
    rewritten
}

pub fn log_allows(line: &str) -> bool {
    let redacted = redact_log_line(line);
    !redacted.contains("sk-ant-") && !redacted.contains("dg_") && !redacted.contains("BEGIN ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_and_transcript_fields_do_not_survive() {
        let line = r#"{"transcript":"the secret objection","key":"sk-ant-abc123","ok":1}"#;
        let clean = redact_log_line(line);
        assert!(!clean.contains("secret objection"));
        assert!(!clean.contains("sk-ant-abc123"));
        assert!(clean.contains("[redacted-key]"));
        assert!(log_allows(&clean));
    }
}
