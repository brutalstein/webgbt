//! Fit text into a byte budget, always on line borders, and say what is missing.

/// Largest index not above `max` that is a character border.
fn floor(text: &str, max: usize) -> usize {
    let mut index = max.min(text.len());
    while !text.is_char_boundary(index) {
        index -= 1;
    }
    index
}

pub struct Page {
    pub text: String,
    /// First line (from 1) that was not shown.
    pub next_line: Option<usize>,
    pub total_lines: usize,
}

/// Lines `from_line..`, at most `max_lines` and `max_bytes`.
pub fn page(text: &str, from_line: usize, max_lines: usize, max_bytes: usize) -> Page {
    let total_lines = text.lines().count();
    let from = from_line.max(1);
    let mut out = String::new();
    let mut shown = 0;
    for line in text.lines().skip(from - 1).take(max_lines) {
        if out.len() + line.len() + 1 > max_bytes {
            if shown == 0 {
                out.push_str(&line[..floor(line, max_bytes)]);
                out.push_str(" […line cut]\n");
                shown = 1;
            }
            break;
        }
        out.push_str(line);
        out.push('\n');
        shown += 1;
    }
    let next = from + shown;
    Page { text: out, next_line: (next <= total_lines).then_some(next), total_lines }
}

/// Keep the beginning and the end, where commands put what matters.
/// Returns the text and the first hidden line, if any.
pub fn head_tail(text: &str, max_bytes: usize) -> (String, Option<usize>) {
    if text.len() <= max_bytes {
        return (text.to_string(), None);
    }
    let lines: Vec<&str> = text.lines().collect();
    let head_budget = max_bytes / 4;
    let tail_budget = max_bytes - head_budget;
    let mut head = 0;
    let mut used = 0;
    while head < lines.len() && used + lines[head].len() < head_budget {
        used += lines[head].len() + 1;
        head += 1;
    }
    let mut tail = lines.len();
    used = 0;
    while tail > head && used + lines[tail - 1].len() < tail_budget {
        used += lines[tail - 1].len() + 1;
        tail -= 1;
    }
    if head == 0 && tail == lines.len() {
        // One enormous line.
        let cut = &text[..floor(text, max_bytes)];
        return (format!("{cut} […line cut]"), None);
    }
    let mut out = lines[..head].join("\n");
    out.push_str(&format!("\n[… {} lines hidden, from line {} …]\n", tail - head, head + 1));
    out.push_str(&lines[tail..].join("\n"));
    (out, Some(head + 1))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn numbered(n: usize) -> String {
        (1..=n).map(|i| format!("line {i}\n")).collect()
    }

    #[test]
    fn pages_join_up_without_loss_or_overlap() {
        let text = numbered(1000);
        let (mut from, mut joined) = (1, String::new());
        loop {
            let page = page(&text, from, usize::MAX, 500);
            assert!(page.text.len() <= 500);
            joined.push_str(&page.text);
            match page.next_line {
                Some(next) => from = next,
                None => break,
            }
        }
        assert_eq!(joined, text);
    }

    #[test]
    fn a_line_longer_than_the_budget_still_moves_forward() {
        let text = format!("{}\nend\n", "ğ".repeat(1000));
        let first = page(&text, 1, 10, 101);
        assert!(first.text.contains("line cut"));
        assert_eq!(first.next_line, Some(2));
    }

    #[test]
    fn head_and_tail_survive() {
        let (cut, hidden) = head_tail(&numbered(5000), 2000);
        assert!(cut.len() < 2100 && cut.starts_with("line 1\n") && cut.ends_with("line 5000"));
        assert!(hidden.is_some());
        assert_eq!(head_tail("short", 100), ("short".into(), None));
        assert!(head_tail(&"x".repeat(9000), 100).0.len() < 130);
    }
}
