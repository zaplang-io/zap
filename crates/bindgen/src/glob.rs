//! A tiny, dependency-free name allowlist for `--only`.
//!
//! The design note called this `--only <regex>`, but the toolchain ships no
//! `regex` crate and adds no external dependency, so v1 uses shell-style globs
//! (`*` = any run, `?` = one char), comma-separated — enough to say
//! `--only 'deflate*,z_stream,Z_*'`. A name is kept if it matches any pattern.
//! (The ADR records the regex→glob choice.)

/// A set of glob patterns; empty means "match everything".
#[derive(Clone, Debug, Default)]
pub struct GlobSet {
    patterns: Vec<String>,
}

impl GlobSet {
    /// An empty set — [`GlobSet::is_empty`] is true, so everything is kept.
    pub fn empty() -> GlobSet {
        GlobSet {
            patterns: Vec::new(),
        }
    }

    /// Parse a comma-separated list of patterns. Blank entries are dropped.
    pub fn parse(spec: &str) -> GlobSet {
        let patterns = spec
            .split(',')
            .map(|s| s.trim())
            .filter(|s| !s.is_empty())
            .map(|s| s.to_string())
            .collect();
        GlobSet { patterns }
    }

    /// Parse an allowlist **file** body (FFI-10e / #2277): one pattern per line,
    /// `#` line comments and blank lines ignored. A trailing `# …` comment on a
    /// pattern line is stripped. Lets a large surface be selected from a checked-in
    /// file instead of a long `--only` string.
    pub fn parse_lines(body: &str) -> GlobSet {
        let patterns = body
            .lines()
            .map(|l| l.split('#').next().unwrap_or("").trim())
            .filter(|s| !s.is_empty())
            .map(|s| s.to_string())
            .collect();
        GlobSet { patterns }
    }

    /// Merge another set's patterns into this one (union of allowlists).
    pub fn extend(&mut self, other: GlobSet) {
        self.patterns.extend(other.patterns);
    }

    pub fn is_empty(&self) -> bool {
        self.patterns.is_empty()
    }

    /// True if `name` matches any pattern (always false for an empty name).
    pub fn matches(&self, name: &str) -> bool {
        if name.is_empty() {
            return false;
        }
        self.patterns.iter().any(|p| glob_match(p, name))
    }
}

/// Classic `*`/`?` glob match (no character classes), iterative with
/// backtracking so `*` is linear-ish and never recurses unbounded.
fn glob_match(pattern: &str, text: &str) -> bool {
    let p: Vec<char> = pattern.chars().collect();
    let t: Vec<char> = text.chars().collect();
    let (mut pi, mut ti) = (0usize, 0usize);
    let (mut star, mut mark) = (usize::MAX, 0usize);

    while ti < t.len() {
        if pi < p.len() && (p[pi] == '?' || p[pi] == t[ti]) {
            pi += 1;
            ti += 1;
        } else if pi < p.len() && p[pi] == '*' {
            star = pi;
            mark = ti;
            pi += 1;
        } else if star != usize::MAX {
            pi = star + 1;
            mark += 1;
            ti = mark;
        } else {
            return false;
        }
    }
    while pi < p.len() && p[pi] == '*' {
        pi += 1;
    }
    pi == p.len()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_matches_everything_via_is_empty() {
        assert!(GlobSet::empty().is_empty());
    }

    #[test]
    fn literal_and_wildcards() {
        let g = GlobSet::parse("deflate*, z_stream, Z_?");
        assert!(g.matches("deflate"));
        assert!(g.matches("deflateInit"));
        assert!(g.matches("z_stream"));
        assert!(g.matches("Z_1"));
        assert!(!g.matches("Z_12")); // `?` is exactly one char
        assert!(!g.matches("inflate"));
        assert!(!g.matches(""));
    }

    #[test]
    fn allowlist_file_lines_and_comments() {
        let g = GlobSet::parse_lines(
            "# an allowlist file\nSSL_*\n\n  ssl_ctx_new  # trailing comment\n# bare comment\n",
        );
        assert!(g.matches("SSL_connect"));
        assert!(g.matches("ssl_ctx_new"));
        assert!(!g.matches("BIO_new"));
    }

    #[test]
    fn extend_unions_patterns() {
        let mut g = GlobSet::parse("foo*");
        g.extend(GlobSet::parse("bar"));
        assert!(g.matches("foobar"));
        assert!(g.matches("bar"));
        assert!(!g.matches("baz"));
    }

    #[test]
    fn star_backtracks() {
        assert!(glob_match("a*b*c", "axxbyyc"));
        assert!(!glob_match("a*b*c", "axxbyy"));
        assert!(glob_match("*", "anything"));
        assert!(glob_match("*foo", "barfoo"));
        assert!(!glob_match("*foo", "foobar"));
    }
}
