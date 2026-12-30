//! Make untrusted text safe to show on an approval card.

/// Replace characters that are invisible or that change the reading order, so
/// that what a person reads is what will run.
pub fn visible(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        if c == '\n' || c == '\t' || !is_deceptive(c) { out.push(c) } else { out.push_str(&format!("<U+{:04X}>", c as u32)) }
    }
    out
}

fn is_deceptive(c: char) -> bool {
    c.is_control()
        || matches!(c,
            '\u{00AD}' | '\u{034F}' | '\u{061C}' | '\u{115F}' | '\u{1160}' | '\u{17B4}' | '\u{17B5}'
            | '\u{180B}'..='\u{180F}' | '\u{200B}'..='\u{200F}' | '\u{2028}'..='\u{202E}'
            | '\u{2060}'..='\u{206F}' | '\u{3164}' | '\u{FE00}'..='\u{FE0F}' | '\u{FEFF}' | '\u{FFA0}'
            | '\u{FFF0}'..='\u{FFFB}' | '\u{E0000}'..='\u{E0FFF}')
        // Spaces that look like an ordinary space but split arguments differently.
        || (c.is_whitespace() && c != ' ')
}

/// Show one command-line argument so that its limits are unambiguous.
pub fn argument(text: &str) -> String {
    let plain = !text.is_empty()
        && text.chars().all(|c| c.is_ascii_alphanumeric() || "-_./=:@%+,\\".contains(c));
    if plain {
        return text.to_string();
    }
    let shown = visible(text).replace('\n', "<U+000A>").replace('\t', "<U+0009>").replace('"', "\\\"");
    format!("\"{shown}\"")
}

pub fn shorten(text: &str, max: usize) -> String {
    if text.chars().count() <= max { text.to_string() } else { text.chars().take(max).chain(['…']).collect() }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hidden_and_reordering_characters_become_visible() {
        assert_eq!(visible("a\u{202E}b\u{200B}c\u{1b}[2K\rd"), "a<U+202E>b<U+200B>c<U+001B>[2K<U+000D>d");
        assert_eq!(visible("çığ 日本 é\n\tx"), "çığ 日本 é\n\tx");
        assert_eq!(visible("a\u{00A0}b"), "a<U+00A0>b");
    }

    #[test]
    fn arguments_keep_their_borders() {
        assert_eq!(argument("--flag=1"), "--flag=1");
        assert_eq!(argument(""), "\"\"");
        assert_eq!(argument("a b"), "\"a b\"");
        assert_eq!(argument("a\nrm -rf"), "\"a<U+000A>rm -rf\"");
    }
}
