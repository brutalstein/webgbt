//! The declarations of a source file, found by the shape of their lines. Fast
//! and dependency-free, but it does not parse: a code index can replace it.

use std::path::Path;
use std::sync::LazyLock;

use regex::Regex;
use webgbt_core::display;

static RULES: LazyLock<Vec<(&[&str], Regex)>> = LazyLock::new(|| {
    let rule = |endings: &'static [&'static str], pattern: &str| (endings, Regex::new(pattern).expect("valid rule"));
    vec![
        rule(
            &["rs"],
            r"^\s*(?:pub(?:\([^)]*\))?\s+)?(?:default\s+|unsafe\s+|async\s+|const\s+|extern\s+(?:\x22[^\x22]*\x22\s+)?)*(?:fn|struct|enum|trait|impl|mod|type|union|macro_rules!)\b",
        ),
        rule(&["py", "pyi"], r"^\s*(?:async\s+)?(?:def|class)\s+\w"),
        rule(
            &["js", "jsx", "ts", "tsx", "mjs", "cjs", "mts", "cts", "vue", "svelte"],
            r"^\s*(?:export\s+)?(?:default\s+)?(?:declare\s+)?(?:abstract\s+)?(?:async\s+)?(?:function\b|class\s|interface\s|enum\s|type\s+\w+.*=|namespace\s|(?:const|let|var)\s+\w+[^=]*=\s*(?:async\s*)?(?:function\b|\([^)]*\)\s*(?::[^=]+)?=>|\w+\s*=>))|^\s{2,4}(?:(?:public|private|protected|static|async|get|set|readonly|override)\s+)*[A-Za-z_$#][\w$]*\s*\([^;=]*\)\s*(?::\s*[^{;]+)?\{\s*$",
        ),
        rule(&["go"], r"^(?:func|type|const|var)\s"),
        rule(
            &["java", "kt", "kts", "cs", "scala", "swift", "dart"],
            r"^\s*(?:@\w+\s+)*(?:(?:public|private|protected|internal|static|final|abstract|sealed|open|override|data|partial|async|virtual|suspend|inline|fileprivate)\s+)*(?:(?:class|interface|enum|record|object|struct|protocol|extension|trait|namespace|fun|func|def)\s+\w|[\w<>\[\],.? ]+\s+\w+\s*\([^;]*\)\s*(?:throws [\w, .]+)?\{\s*$)",
        ),
        rule(
            &["php"],
            r"^\s*(?:(?:abstract|final|public|private|protected|static|readonly)\s+)*(?:function|class|interface|trait|enum)\s+\w",
        ),
        rule(&["rb"], r"^\s*(?:def|class|module)\s"),
        rule(
            &["c", "h", "cc", "cpp", "cxx", "hpp", "hh"],
            r"^(?:(?:struct|class|enum|union|namespace|typedef|template)\b|[A-Za-z_][\w\s*&:<>,~]*\([^;]*\)\s*(?:const\s*)?\{?\s*$|#define\s+\w+\()",
        ),
        rule(&["md", "mdx"], r"^#{1,6}\s"),
        rule(&["toml", "ini", "cfg"], r"^\s*\["),
        rule(&["sql"], r"(?i)^\s*create\s"),
        rule(&["sh", "bash", "zsh"], r"^\s*(?:function\s+\w+|\w+\s*\(\)\s*\{)"),
        rule(&["css", "scss", "less"], r"^[^\s@}/*][^{;]*\{|^@\w"),
        rule(&["yml", "yaml"], r"^[\w.-]+:"),
    ]
});

/// Words that begin a block and only look like a method.
static NOT_A_METHOD: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^\s*(?:\}?\s*else\s+)?(?:if|for|while|switch|catch|return|with|using|lock|foreach|function\s*\()\b").expect("valid")
});

pub fn supported(path: &Path) -> bool {
    rule_for(path).is_some()
}

fn rule_for(path: &Path) -> Option<&'static Regex> {
    let ending = path.extension()?.to_str()?.to_lowercase();
    RULES.iter().find(|(endings, _)| endings.contains(&ending.as_str())).map(|(_, rule)| rule)
}

/// Declarations with their line numbers, and whether some were left out.
pub fn outline(text: &str, path: &Path, max_bytes: usize) -> (String, bool) {
    let total = text.lines().count();
    let Some(rule) = rule_for(path) else {
        return (format!("[no outline for this kind of file; it has {total} lines]\n"), false);
    };
    let mut out = String::new();
    for (index, line) in text.lines().enumerate() {
        if line.len() > 2000 || !rule.is_match(line) || NOT_A_METHOD.is_match(line) {
            continue;
        }
        let shown = display::shorten(line.trim_end().trim_end_matches('{').trim_end(), 160);
        if out.len() + shown.len() + 60 > max_bytes {
            out.push_str("[more declarations follow]\n");
            return (out, true);
        }
        out.push_str(&format!("{}: {shown}\n", index + 1));
    }
    out.push_str(&format!("[{total} lines]\n"));
    (out, false)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lines(name: &str, text: &str) -> Vec<usize> {
        let (out, _) = outline(text, Path::new(name), 10_000);
        out.lines().filter_map(|l| l.split_once(": ")?.0.parse().ok()).collect()
    }

    #[test]
    fn finds_declarations_and_not_control_flow() {
        assert_eq!(
            lines("a.rs", "use x;\npub(crate) async fn a() {\n    if b {\n    let fn_ = 1;\nimpl X for Y {\n    fn c(&self);\n"),
            [2, 5, 6]
        );
        assert_eq!(lines("a.py", "import x\nclass A:\n    async def b(self):\n        define = 1\n"), [2, 3]);
        assert_eq!(
            lines(
                "a.ts",
                "import a\nexport async function b() {\nexport const c = async (x: number) => {\nclass D {\n  private e(x: string): void {\n    if (x) {\n    for (const y of x) {\n  }\nconst n = 5;\ninterface F {\n"
            ),
            [2, 3, 4, 5, 10]
        );
        assert_eq!(lines("a.go", "package a\nfunc (s *S) B() {\n\tif x {\ntype C struct {\n"), [2, 4]);
        assert_eq!(
            lines("A.java", "public class A {\n  public static void main(String[] a) {\n    while (x) {\n    int y = f(x);\n"),
            [1, 2]
        );
        assert_eq!(lines("a.c", "#include <x.h>\nstatic int f(int a)\n{\n  g(a);\n  if (a) {\nstruct s {\n"), [2, 6]);
        assert_eq!(lines("a.xyz", "fn a() {}"), Vec::<usize>::new());
    }
}
