//! Remove values that look like credentials before text leaves the computer.
//! A second line of defence: it knows formats, not meaning.

use std::borrow::Cow;
use std::sync::LazyLock;

use regex::{Captures, Regex};

struct Rule {
    kind: &'static str,
    pattern: Regex,
    /// Replace only this capture group, or the whole match when 0.
    group: usize,
}

static RULES: LazyLock<Vec<Rule>> = LazyLock::new(|| {
    let rule = |kind, pattern: &str, group| Rule { kind, pattern: Regex::new(pattern).expect("valid rule"), group };
    vec![
        rule("private-key", r"(?s)-----BEGIN [A-Z0-9 ]*PRIVATE KEY(?: BLOCK)?-----.*?(?:-----END [A-Z0-9 ]*PRIVATE KEY(?: BLOCK)?-----|\z)", 0),
        rule("anthropic-key", r"\bsk-ant-[A-Za-z0-9_-]{16,}", 0),
        rule("api-key", r"\bsk-[A-Za-z0-9_-]{20,}", 0),
        rule("github-token", r"\b(?:gh[pousr]_[A-Za-z0-9]{30,}|github_pat_[A-Za-z0-9_]{40,})", 0),
        rule("gitlab-token", r"\bglpat-[A-Za-z0-9_-]{20,}", 0),
        rule("aws-key-id", r"\b(?:AKIA|ASIA)[A-Z0-9]{16}\b", 0),
        rule("google-key", r"\bAIza[A-Za-z0-9_-]{35}", 0),
        rule("slack-token", r"\bxox[abeoprs]-[A-Za-z0-9-]{10,}", 0),
        rule("stripe-key", r"\b[rs]k_live_[A-Za-z0-9]{16,}", 0),
        rule("npm-token", r"\bnpm_[A-Za-z0-9]{36}\b", 0),
        rule("jwt", r"\beyJ[A-Za-z0-9_-]{8,}\.eyJ[A-Za-z0-9_-]{8,}\.[A-Za-z0-9_-]{8,}", 0),
        rule("url-password", r"\b[a-z][a-z0-9+.-]*://[^\s/:@]+:([^\s/@]{3,})@", 1),
        rule(
            "secret-value",
            r#"(?i)\b[a-z0-9_.-]*(?:password|passwd|secret|api_?key|access_?key|auth_?token|access_?token|client_?secret|private_?key)["']?\s*[:=]\s*["']([^"'\s]{8,})["']"#,
            1,
        ),
        rule(
            "secret-value",
            r"(?m)^\s*(?:export\s+)?[A-Z0-9_]*(?:PASSWORD|PASSWD|SECRET|API_KEY|APIKEY|ACCESS_KEY|TOKEN|PRIVATE_KEY)[A-Z0-9_]*=([^\s\x22'\[]{8,})",
            1,
        ),
    ]
});

/// Returns the cleaned text and the number of values removed. The number of
/// lines never changes, so line numbers stay valid.
pub fn redact(text: &str) -> (Cow<'_, str>, u32) {
    let mut current = Cow::Borrowed(text);
    let mut count = 0;
    for rule in RULES.iter() {
        if !rule.pattern.is_match(&current) {
            continue;
        }
        let replaced = rule
            .pattern
            .replace_all(&current, |found: &Captures<'_>| {
                let whole = &found[0];
                let Some(secret) = found.get(rule.group) else { return whole.to_string() };
                if secret.as_str().starts_with("[redacted:") {
                    return whole.to_string();
                }
                count += 1;
                let start = secret.start() - found.get(0).map_or(0, |m| m.start());
                let lines = secret.as_str().matches('\n').count();
                format!(
                    "{}[redacted:{}]{}{}",
                    &whole[..start],
                    rule.kind,
                    "\n".repeat(lines),
                    &whole[start + secret.len()..]
                )
            })
            .into_owned();
        current = Cow::Owned(replaced);
    }
    (current, count)
}

#[cfg(test)]
mod tests {
    use super::*;

    // Built at run time so that the repository itself holds no key-shaped text.
    fn samples() -> Vec<(String, &'static str)> {
        let run = |c: &str, n: usize| c.repeat(n);
        vec![
            (format!("ghp_{}", run("a1", 18)), "github-token"),
            (format!("sk-{}", run("Ab3", 10)), "api-key"),
            (format!("sk-ant-{}", run("Ab3", 10)), "anthropic-key"),
            (format!("AKIA{}", run("A", 16)), "aws-key-id"),
            (format!("AIza{}", run("b", 35)), "google-key"),
            (format!("xoxb-{}", run("1", 12)), "slack-token"),
            (format!("eyJ{0}.eyJ{0}.{0}", run("a", 12)), "jwt"),
        ]
    }

    #[test]
    fn known_formats_are_removed() {
        for (secret, kind) in samples() {
            let text = format!("before {secret} after");
            let (clean, count) = redact(&text);
            assert_eq!(clean, format!("before [redacted:{kind}] after"));
            assert_eq!(count, 1, "{kind}");
        }
    }

    #[test]
    fn assignments_and_urls_lose_only_the_value() {
        assert_eq!(redact("DB_PASSWORD=hunter2hunter2").0, "DB_PASSWORD=[redacted:secret-value]");
        assert_eq!(redact(r#""client_secret": "abcdefgh12""#).0, r#""client_secret": "[redacted:secret-value]""#);
        assert_eq!(redact("postgres://me:pa55word@db/x").0, "postgres://me:[redacted:url-password]@db/x");
    }

    #[test]
    fn ordinary_code_is_untouched() {
        let code = "let token = next_token();\nfn password_field(id: &str) {}\nif password == other {}\nhttps://example.com:8080/a@b";
        assert_eq!(redact(code), (Cow::Borrowed(code), 0));
    }

    #[test]
    fn line_numbers_survive_and_a_second_pass_changes_nothing() {
        let text = format!("a\n-----BEGIN {0} KEY-----\nxx\nyy\n-----END {0} KEY-----\nb\n", "PRIVATE");
        let once = redact(&text).0.into_owned();
        assert_eq!(once.lines().count(), text.lines().count());
        assert!(!once.contains("xx"));
        assert_eq!(redact(&once), (Cow::Borrowed(once.as_str()), 0));
    }

    #[test]
    fn a_key_cut_off_before_its_end_is_still_removed() {
        let text = format!("-----BEGIN RSA {} KEY-----\nMIIabc", "PRIVATE");
        assert!(!redact(&text).0.contains("MIIabc"));
    }
}
