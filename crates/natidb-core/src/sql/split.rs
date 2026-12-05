//! Hand-written script splitter. sqlparser rejects dialect syntax, so this only tracks what decides
//! where a statement ends: quotes, comments, Postgres dollar quoting and MySQL DELIMITER lines.

/// Which dialect rules apply while scanning (MariaDB uses MySQL's).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Dialect {
    Mysql,
    Postgres,
    Sqlite,
}

/// One statement of a script; offsets are byte positions of the trimmed text in the input.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SqlStatement {
    pub text: String,
    pub start: usize,
    pub end: usize,
}

pub fn split_statements(sql: &str, dialect: Dialect) -> Vec<SqlStatement> {
    Scanner::new(sql, dialect).run()
}

fn is_ident(c: u8) -> bool {
    c.is_ascii_alphanumeric() || c == b'_' || c >= 0x80
}

/// Scanner state for one script. Everything it splits on is ASCII, so byte slicing stays on
/// char boundaries.
struct Scanner<'a> {
    sql: &'a str,
    b: &'a [u8],
    dialect: Dialect,
    i: usize,
    stmt_start: usize,
    delim: Vec<u8>,
    /// A token (not just whitespace or comments) was seen in the current statement.
    has_content: bool,
    out: Vec<SqlStatement>,
    /// First words of the statement, to spot CREATE TRIGGER.
    head: Vec<String>,
    prev_word: String,
    case_depth: u32,
    /// Inside a BEGIN ... END body: a delimiter only ends the statement right after END.
    block_body: bool,
    last_was_block_end: bool,
}

impl<'a> Scanner<'a> {
    fn new(sql: &'a str, dialect: Dialect) -> Self {
        Scanner {
            sql,
            b: sql.as_bytes(),
            dialect,
            i: 0,
            stmt_start: 0,
            delim: b";".to_vec(),
            has_content: false,
            out: Vec::new(),
            head: Vec::new(),
            prev_word: String::new(),
            case_depth: 0,
            block_body: false,
            last_was_block_end: false,
        }
    }

    fn run(mut self) -> Vec<SqlStatement> {
        let n = self.b.len();
        while self.i < n {
            let c = self.b[self.i];
            if self.dialect == Dialect::Mysql && !self.has_content && self.try_delimiter_line() {
                continue;
            }
            if self.b[self.i..].starts_with(&self.delim) {
                if self.block_body && !self.last_was_block_end {
                    // Semicolon inside a trigger / ATOMIC body: part of the statement.
                    self.has_content = true;
                    self.i += self.delim.len();
                } else {
                    self.emit(self.i);
                    self.i += self.delim.len();
                    self.stmt_start = self.i;
                }
                continue;
            }
            match c {
                b'\'' => {
                    let backslash = self.dialect == Dialect::Mysql || self.is_escape_string();
                    self.has_content = true;
                    self.skip_quoted(b'\'', backslash);
                }
                b'"' => {
                    self.has_content = true;
                    self.skip_quoted(b'"', self.dialect == Dialect::Mysql);
                }
                b'`' => {
                    self.has_content = true;
                    self.skip_quoted(b'`', false);
                }
                b'-' if self.b.get(self.i + 1) == Some(&b'-') && self.dash_comment_starts() => {
                    self.skip_line();
                }
                b'#' if self.dialect == Dialect::Mysql => self.skip_line(),
                b'/' if self.b.get(self.i + 1) == Some(&b'*') => self.skip_block_comment(),
                b'$' if self.dialect == Dialect::Postgres && self.try_dollar_quote() => {
                    self.has_content = true;
                }
                c if c.is_ascii_whitespace() => self.i += 1,
                c if is_ident(c) => self.word(),
                _ => {
                    self.has_content = true;
                    self.i += 1;
                }
            }
        }
        self.emit(n);
        self.out
    }

    fn emit(&mut self, end: usize) {
        if self.has_content {
            let raw = &self.sql[self.stmt_start..end];
            let lead = raw.len() - raw.trim_start().len();
            let text = raw.trim();
            if !text.is_empty() {
                self.out.push(SqlStatement {
                    text: text.to_string(),
                    start: self.stmt_start + lead,
                    end: self.stmt_start + lead + text.len(),
                });
            }
        }
        self.has_content = false;
        self.head.clear();
        self.prev_word.clear();
        self.case_depth = 0;
        self.block_body = false;
        self.last_was_block_end = false;
    }

    /// MySQL client command: "DELIMITER <token>" alone on a line. Returns true when consumed.
    fn try_delimiter_line(&mut self) -> bool {
        let line_start = self.b[..self.i]
            .iter()
            .rposition(|&c| c == b'\n')
            .map_or(0, |p| p + 1);
        if !self.b[line_start..self.i]
            .iter()
            .all(|c| matches!(c, b' ' | b'\t'))
        {
            return false;
        }
        let rest = &self.b[self.i..];
        if rest.len() < 10
            || !rest[..9].eq_ignore_ascii_case(b"delimiter")
            || !rest[9].is_ascii_whitespace()
        {
            return false;
        }
        let line_end = rest
            .iter()
            .position(|&c| c == b'\n')
            .map_or(self.b.len(), |p| self.i + p);
        let arg = self.sql[self.i + 9..line_end].trim();
        if arg.is_empty() {
            return false;
        }
        self.delim = arg.as_bytes().to_vec();
        self.i = (line_end + 1).min(self.b.len());
        self.stmt_start = self.i;
        true
    }

    /// E'...' strings (Postgres) honour backslash escapes.
    fn is_escape_string(&self) -> bool {
        self.dialect == Dialect::Postgres
            && self.i > 0
            && matches!(self.b[self.i - 1], b'E' | b'e')
            && (self.i < 2 || !is_ident(self.b[self.i - 2]))
    }

    /// MySQL needs "-- " (a space or control char after the dashes); others accept "--".
    fn dash_comment_starts(&self) -> bool {
        if self.dialect != Dialect::Mysql {
            return true;
        }
        self.b
            .get(self.i + 2)
            .is_none_or(|c| c.is_ascii_whitespace() || c.is_ascii_control())
    }

    fn skip_quoted(&mut self, quote: u8, backslash: bool) {
        self.i += 1;
        while self.i < self.b.len() {
            let c = self.b[self.i];
            if backslash && c == b'\\' {
                self.i += 2;
            } else if c == quote {
                if self.b.get(self.i + 1) == Some(&quote) {
                    self.i += 2;
                } else {
                    self.i += 1;
                    return;
                }
            } else {
                self.i += 1;
            }
        }
        self.i = self.b.len();
    }

    fn skip_line(&mut self) {
        while self.i < self.b.len() && self.b[self.i] != b'\n' {
            self.i += 1;
        }
    }

    fn skip_block_comment(&mut self) {
        let nests = self.dialect == Dialect::Postgres;
        let mut depth = 1;
        self.i += 2;
        while self.i < self.b.len() {
            if self.b[self.i..].starts_with(b"*/") {
                depth -= 1;
                self.i += 2;
                if depth == 0 {
                    return;
                }
            } else if nests && self.b[self.i..].starts_with(b"/*") {
                depth += 1;
                self.i += 2;
            } else {
                self.i += 1;
            }
        }
    }

    /// $tag$ ... $tag$ (tag may be empty). Returns false for positional parameters like $1.
    fn try_dollar_quote(&mut self) -> bool {
        if self.i > 0 && is_ident(self.b[self.i - 1]) {
            return false;
        }
        let mut j = self.i + 1;
        if self.b.get(j).is_some_and(|c| c.is_ascii_digit()) {
            return false;
        }
        while self.b.get(j).is_some_and(|&c| is_ident(c)) {
            j += 1;
        }
        if self.b.get(j) != Some(&b'$') {
            return false;
        }
        let tag = &self.b[self.i..=j];
        let body = j + 1;
        self.i = match self.b[body..].windows(tag.len()).position(|w| w == tag) {
            Some(p) => body + p + tag.len(),
            None => self.b.len(),
        };
        true
    }

    /// Reads an identifier/keyword and keeps the little state needed for BEGIN ... END bodies.
    fn word(&mut self) {
        let start = self.i;
        while self.i < self.b.len() && is_ident(self.b[self.i]) {
            self.i += 1;
        }
        self.has_content = true;
        let w = self.sql[start..self.i].to_ascii_lowercase();
        if self.head.len() < 3 {
            self.head.push(w.clone());
        }
        let is_trigger = self.dialect == Dialect::Sqlite
            && self.head.first().is_some_and(|f| f == "create")
            && self.head.iter().any(|h| h == "trigger");
        if is_trigger && w == "begin" {
            self.block_body = true;
        }
        if self.dialect == Dialect::Postgres && self.prev_word == "begin" && w == "atomic" {
            self.block_body = true;
        }
        self.last_was_block_end = false;
        match w.as_str() {
            "case" => self.case_depth += 1,
            "end" if self.case_depth > 0 => self.case_depth -= 1,
            "end" => self.last_was_block_end = true,
            _ => {}
        }
        self.prev_word = w;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn texts(sql: &str, d: Dialect) -> Vec<String> {
        split_statements(sql, d)
            .into_iter()
            .map(|s| s.text)
            .collect()
    }

    #[test]
    fn splits_on_semicolons_and_trims() {
        assert_eq!(
            texts("select 1;  select 2 ;\nselect 3", Dialect::Mysql),
            vec!["select 1", "select 2", "select 3"]
        );
    }

    #[test]
    fn ignores_empty_and_comment_only_statements() {
        assert!(texts(";;  ;", Dialect::Postgres).is_empty());
        assert!(texts("-- nothing\n/* still nothing */", Dialect::Sqlite).is_empty());
        assert_eq!(
            texts("select 1;;\n-- tail", Dialect::Postgres),
            vec!["select 1"]
        );
    }

    #[test]
    fn respects_quotes() {
        assert_eq!(
            texts("select 'a;b', \"c;d\", `e;f`; select 2", Dialect::Mysql),
            vec!["select 'a;b', \"c;d\", `e;f`", "select 2"]
        );
        // Doubled quotes stay inside the literal.
        assert_eq!(
            texts("select 'it''s;ok'; select 2", Dialect::Postgres),
            vec!["select 'it''s;ok'", "select 2"]
        );
        assert_eq!(
            texts("select \"a\"\";b\"; select 2", Dialect::Sqlite),
            vec!["select \"a\"\";b\"", "select 2"]
        );
    }

    #[test]
    fn mysql_backslash_escapes_quotes() {
        assert_eq!(
            texts(r"select 'a\';b'; select 2", Dialect::Mysql),
            vec![r"select 'a\';b'", "select 2"]
        );
        // In standard strings (Postgres) a backslash is a plain character.
        assert_eq!(
            texts(r"select 'a\'; select 2", Dialect::Postgres),
            vec![r"select 'a\'", "select 2"]
        );
        // E'' strings do honour backslashes in Postgres.
        assert_eq!(
            texts(r"select E'a\';b'; select 2", Dialect::Postgres),
            vec![r"select E'a\';b'", "select 2"]
        );
    }

    #[test]
    fn respects_comments() {
        assert_eq!(
            texts("select 1 -- a;b\n; select 2 /* c;d */;", Dialect::Postgres),
            vec!["select 1 -- a;b", "select 2 /* c;d */"]
        );
        assert_eq!(
            texts("select 1 # a;b\n; select 2", Dialect::Mysql),
            vec!["select 1 # a;b", "select 2"]
        );
        // # is not a comment outside MySQL (Postgres uses it as an operator).
        assert_eq!(
            texts("select 1 # 2; select 3", Dialect::Postgres),
            vec!["select 1 # 2", "select 3"]
        );
    }

    #[test]
    fn mysql_double_dash_needs_a_space() {
        // "--1" is minus minus one in MySQL, not a comment.
        assert_eq!(
            texts("select 5--1; select 2", Dialect::Mysql),
            vec!["select 5--1", "select 2"]
        );
        assert_eq!(
            texts("select 5-- c;x\n; select 2", Dialect::Postgres),
            vec!["select 5-- c;x", "select 2"]
        );
    }

    #[test]
    fn postgres_block_comments_nest() {
        assert_eq!(
            texts("select 1 /* a /* b; */ c; */; select 2", Dialect::Postgres),
            vec!["select 1 /* a /* b; */ c; */", "select 2"]
        );
    }

    #[test]
    fn postgres_dollar_quoting() {
        let f = "create function f() returns int as $$ begin select 1; return 2; end $$ language plpgsql; select 3";
        assert_eq!(
            texts(f, Dialect::Postgres),
            vec![
                "create function f() returns int as $$ begin select 1; return 2; end $$ language plpgsql",
                "select 3"
            ]
        );
        let tagged = "select $tag$ a; $$ b; $tag$; select 2";
        assert_eq!(
            texts(tagged, Dialect::Postgres),
            vec!["select $tag$ a; $$ b; $tag$", "select 2"]
        );
        // Positional parameters are not dollar quotes.
        assert_eq!(
            texts("select $1; select $2", Dialect::Postgres),
            vec!["select $1", "select $2"]
        );
        // Other dialects do not treat $$ specially.
        assert_eq!(texts("select '$$'; select 1", Dialect::Mysql).len(), 2);
    }

    #[test]
    fn mysql_delimiter_lines() {
        let script = "DELIMITER //\ncreate procedure p() begin select 1; select 2; end//\nDELIMITER ;\nselect 3;";
        assert_eq!(
            texts(script, Dialect::Mysql),
            vec![
                "create procedure p() begin select 1; select 2; end",
                "select 3"
            ]
        );
        let dollars = "delimiter $$\nselect 1;$$\nselect 2$$\ndelimiter ;\nselect 3";
        assert_eq!(
            texts(dollars, Dialect::Mysql),
            vec!["select 1;", "select 2", "select 3"]
        );
        // DELIMITER is only a client command in MySQL scripts.
        assert_eq!(
            texts("delimiter //\nselect 1;", Dialect::Postgres),
            vec!["delimiter //\nselect 1"]
        );
    }

    #[test]
    fn sqlite_trigger_bodies_stay_whole() {
        let sql = "create trigger t after insert on a begin insert into b values (1); select case when 1 then 2 end; end; select 5";
        assert_eq!(
            texts(sql, Dialect::Sqlite),
            vec![
                "create trigger t after insert on a begin insert into b values (1); select case when 1 then 2 end; end",
                "select 5"
            ]
        );
    }

    #[test]
    fn postgres_begin_atomic_bodies_stay_whole() {
        let sql = "create function f() returns int language sql begin atomic select 1; select 2; end; select 3";
        assert_eq!(
            texts(sql, Dialect::Postgres),
            vec![
                "create function f() returns int language sql begin atomic select 1; select 2; end",
                "select 3"
            ]
        );
        // A plain BEGIN is a transaction statement and splits normally.
        assert_eq!(
            texts("begin; select 1; commit", Dialect::Postgres),
            vec!["begin", "select 1", "commit"]
        );
    }

    #[test]
    fn offsets_point_at_the_trimmed_statement() {
        let sql = "  select 1 ;\n  select 2";
        let parts = split_statements(sql, Dialect::Postgres);
        assert_eq!(&sql[parts[0].start..parts[0].end], "select 1");
        assert_eq!(&sql[parts[1].start..parts[1].end], "select 2");
    }

    #[test]
    fn handles_multibyte_text() {
        assert_eq!(
            texts("select 'añ;ñ', 'ü'; select 'é'", Dialect::Mysql),
            vec!["select 'añ;ñ', 'ü'", "select 'é'"]
        );
    }

    #[test]
    fn unterminated_literals_run_to_the_end() {
        assert_eq!(
            texts("select 'abc; select 2", Dialect::Postgres),
            vec!["select 'abc; select 2"]
        );
        assert_eq!(
            texts("select 1 /* open; select 2", Dialect::Mysql),
            vec!["select 1 /* open; select 2"]
        );
    }
}
