//! Statement inspection for the editor connection: a tiny lexer (strings, comments and quoted
//! identifiers are skipped) feeding the read-only guard, transaction tracking and the table
//! viewer's filter validation.
//!
//! The server-side read-only setting stays in place; this guard exists because a user can
//! switch that setting off with a plain SET, so every statement of a read-only connection is
//! checked against an allow-list before it is sent.

use super::split::Dialect;

/// Prefix of every refusal; the Tauri layer turns it into the `read_only` error code.
pub const READ_ONLY_PREFIX: &str = "read-only connection:";

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Tok {
    /// Unquoted word or number, upper-cased.
    Word(String),
    /// A string literal or other quoted text whose content is irrelevant here.
    Quoted,
    /// A double-quoted (Postgres/SQLite) or backtick-quoted identifier: the unquoted text,
    /// upper-cased, so `"default_transaction_read_only"` is seen as the setting it names.
    Ident(String),
    Punct(char),
}

/// Lexed statement plus whether a string or comment was left open.
pub(crate) struct Lexed {
    pub toks: Vec<Tok>,
    pub unterminated: bool,
}

fn is_word_start(c: u8) -> bool {
    c.is_ascii_alphanumeric() || c == b'_' || c >= 0x80
}

fn is_word(c: u8) -> bool {
    is_word_start(c) || c == b'$'
}

pub(crate) fn lex(sql: &str, dialect: Dialect) -> Lexed {
    let b = sql.as_bytes();
    let n = b.len();
    let mut i = 0;
    let mut toks = Vec::new();
    let mut unterminated = false;
    // Depth of MySQL executable comments (/*! ... */), whose content the server runs.
    let mut exec_depth = 0u32;
    while i < n {
        let c = b[i];
        if c.is_ascii_whitespace() {
            i += 1;
            continue;
        }
        let next = b.get(i + 1).copied();
        match c {
            b'-' if next == Some(b'-')
                && (dialect != Dialect::Mysql
                    || b.get(i + 2)
                        .is_none_or(|x| x.is_ascii_whitespace() || *x < 0x20)) =>
            {
                while i < n && b[i] != b'\n' {
                    i += 1;
                }
            }
            b'#' if dialect == Dialect::Mysql => {
                while i < n && b[i] != b'\n' {
                    i += 1;
                }
            }
            b'/' if next == Some(b'*') => {
                let exec = dialect == Dialect::Mysql
                    && (b.get(i + 2) == Some(&b'!')
                        || (b.get(i + 2) == Some(&b'M') && b.get(i + 3) == Some(&b'!')));
                if exec {
                    i += if b[i + 2] == b'!' { 3 } else { 4 };
                    while i < n && b[i].is_ascii_digit() {
                        i += 1;
                    }
                    exec_depth += 1;
                } else {
                    i += 2;
                    let mut depth = 1u32;
                    while i < n && depth > 0 {
                        if b[i] == b'*' && b.get(i + 1) == Some(&b'/') {
                            depth -= 1;
                            i += 2;
                        } else if dialect == Dialect::Postgres
                            && b[i] == b'/'
                            && b.get(i + 1) == Some(&b'*')
                        {
                            depth += 1;
                            i += 2;
                        } else {
                            i += 1;
                        }
                    }
                    if depth > 0 {
                        unterminated = true;
                    }
                }
            }
            b'*' if exec_depth > 0 && next == Some(b'/') => {
                exec_depth -= 1;
                i += 2;
            }
            b'\'' | b'"' | b'`' => {
                let backslash = match c {
                    b'\'' | b'"' => {
                        dialect == Dialect::Mysql
                            || (dialect == Dialect::Postgres
                                && c == b'\''
                                && matches!(toks.last(), Some(Tok::Word(w)) if w == "E")
                                && i > 0
                                && b[i - 1].eq_ignore_ascii_case(&b'e'))
                    }
                    _ => false,
                };
                // The E prefix belongs to the literal, not to a word of its own.
                if backslash && dialect == Dialect::Postgres {
                    toks.pop();
                }
                i += 1;
                let content_start = i;
                let mut closed = false;
                let mut content_end = n;
                while i < n {
                    if backslash && b[i] == b'\\' {
                        i += 2;
                        continue;
                    }
                    if b[i] == c {
                        if b.get(i + 1) == Some(&c) {
                            i += 2;
                            continue;
                        }
                        content_end = i;
                        i += 1;
                        closed = true;
                        break;
                    }
                    i += 1;
                }
                if !closed {
                    unterminated = true;
                }
                // MySQL double quotes may be strings or (ANSI_QUOTES) identifiers: keeping their
                // text is the conservative choice, it only matters next to SET / set_config.
                let ident = c == b'`' || c == b'"';
                if ident && closed {
                    let raw = &sql[content_start..content_end];
                    let doubled = (c as char).to_string().repeat(2);
                    let text = raw.replace(&doubled, &(c as char).to_string());
                    toks.push(Tok::Ident(text.to_ascii_uppercase()));
                } else {
                    toks.push(Tok::Quoted);
                }
            }
            b'[' if dialect == Dialect::Sqlite => {
                i += 1;
                while i < n && b[i] != b']' {
                    i += 1;
                }
                if i >= n {
                    unterminated = true;
                }
                i += 1;
                toks.push(Tok::Quoted);
            }
            b'$' if dialect == Dialect::Postgres => {
                // $tag$ ... $tag$ (the tag may be empty); $1 is a parameter.
                let mut j = i + 1;
                while j < n && (b[j].is_ascii_alphanumeric() || b[j] == b'_' || b[j] >= 0x80) {
                    j += 1;
                }
                let tag_ok =
                    j < n && b[j] == b'$' && !b.get(i + 1).is_some_and(|x| x.is_ascii_digit());
                if tag_ok {
                    let tag = &b[i..=j];
                    i = j + 1;
                    match find(&b[i..], tag) {
                        Some(off) => i += off + tag.len(),
                        None => {
                            i = n;
                            unterminated = true;
                        }
                    }
                    toks.push(Tok::Quoted);
                } else {
                    toks.push(Tok::Punct('$'));
                    i += 1;
                }
            }
            c if is_word_start(c) => {
                let start = i;
                while i < n && is_word(b[i]) {
                    i += 1;
                }
                toks.push(Tok::Word(sql[start..i].to_ascii_uppercase()));
            }
            c => {
                toks.push(Tok::Punct(c as char));
                i += 1;
            }
        }
    }
    Lexed { toks, unterminated }
}

fn find(hay: &[u8], needle: &[u8]) -> Option<usize> {
    hay.windows(needle.len()).position(|w| w == needle)
}

fn word(t: &[Tok], i: usize) -> Option<&str> {
    match t.get(i) {
        Some(Tok::Word(w)) => Some(w),
        _ => None,
    }
}

fn has(t: &[Tok], w: &str) -> bool {
    t.iter().any(|x| matches!(x, Tok::Word(v) if v == w))
}

/// Like `has`, but a quoted identifier counts by its unquoted text (`"set_config"`).
fn has_name(t: &[Tok], w: &str) -> bool {
    t.iter()
        .any(|x| matches!(x, Tok::Word(v) | Tok::Ident(v) if v == w))
}

fn has_any(t: &[Tok], ws: &[&str]) -> bool {
    ws.iter().any(|w| has(t, w))
}

fn has_pair(t: &[Tok], a: &str, b: &str) -> bool {
    t.windows(2)
        .any(|p| matches!((&p[0], &p[1]), (Tok::Word(x), Tok::Word(y)) if x == a && y == b))
}

/// True when the tokens contain a write. REPLACE and TRUNCATE are also function names, so they
/// only count as statements (REPLACE INTO, TRUNCATE TABLE), never as a call followed by "(".
pub(crate) fn has_dml(t: &[Tok]) -> bool {
    t.iter().enumerate().any(|(i, x)| match x {
        Tok::Word(w) => match w.as_str() {
            "INSERT" | "UPDATE" | "DELETE" | "MERGE" => true,
            "REPLACE" | "TRUNCATE" => matches!(word(t, i + 1), Some("INTO" | "TABLE")),
            _ => false,
        },
        _ => false,
    })
}

/// True when the statement is a SELECT-like query that cannot write (WITH needs the DML check).
pub(crate) fn pure_query(t: &[Tok]) -> bool {
    let mut i = 0;
    while matches!(t.get(i), Some(Tok::Punct('('))) {
        i += 1;
    }
    match word(t, i) {
        Some("SELECT" | "VALUES" | "TABLE") => !has(t, "INTO"),
        Some("WITH") => !has_dml(t) && !has(t, "INTO"),
        _ => false,
    }
}

/// The statement an EXPLAIN wraps: the tokens from the first statement keyword on.
pub(crate) fn explain_target(toks: &[Tok]) -> Option<&[Tok]> {
    const STARTERS: &[&str] = &[
        "SELECT", "WITH", "VALUES", "TABLE", "INSERT", "UPDATE", "DELETE", "MERGE", "REPLACE",
        "CREATE", "DROP", "ALTER", "TRUNCATE", "CALL", "EXECUTE",
    ];
    toks.iter()
        .position(|t| matches!(t, Tok::Word(w) if STARTERS.contains(&w.as_str())))
        .map(|p| &toks[p..])
}

/// Whether a read-only connection may send this statement.
pub(crate) fn read_only_allows(toks: &[Tok]) -> bool {
    // Functions that flip the session's transaction mode from inside a SELECT.
    if has_name(toks, "SET_CONFIG") {
        return false;
    }
    let mut i = 0;
    while matches!(toks.get(i), Some(Tok::Punct('('))) {
        i += 1;
    }
    let Some(first) = word(toks, i) else {
        return toks.is_empty();
    };
    match first {
        "SELECT" | "VALUES" | "TABLE" | "WITH" => pure_query(toks),
        "SHOW" | "DESCRIBE" | "DESC" | "USE" | "COMMIT" | "ROLLBACK" | "END" | "ABORT" => true,
        "EXPLAIN" => {
            // A quoted option name ("analyze") counts like the bare word.
            if !toks.iter().any(
                |x| matches!(x, Tok::Word(v) | Tok::Ident(v) if v == "ANALYZE" || v == "ANALYSE"),
            ) {
                return true;
            }
            // EXPLAIN ANALYZE runs the statement: only when it is a plain query.
            match explain_target(toks) {
                Some(inner) => pure_query(inner),
                None => false,
            }
        }
        "PRAGMA" => !toks.contains(&Tok::Punct('=')),
        "BEGIN" | "START" => !has_pair(toks, "READ", "WRITE"),
        "SET" => {
            !has_pair(toks, "READ", "WRITE")
                && !has_pair(toks, "SESSION", "CHARACTERISTICS")
                && !toks
                    .iter()
                    .any(|t| matches!(t, Tok::Word(w) | Tok::Ident(w) if w.contains("READ_ONLY")))
        }
        _ => false,
    }
}

/// Checks every statement; returns the first one that is not allowed with the refusal message.
pub(crate) fn check_read_only(
    statements: &[String],
    dialect: Dialect,
) -> Result<(), (String, String)> {
    for st in statements {
        let lexed = lex(st, dialect);
        if dialect == Dialect::Postgres && has_unicode_escape(&lexed.toks) {
            return Err((
                st.clone(),
                format!(
                    "{READ_ONLY_PREFIX} blocked a Unicode escape (U&\"...\" or U&'...'); \
                     write the name or text directly"
                ),
            ));
        }
        if lexed.unterminated || !read_only_allows(&lexed.toks) {
            let mut shown: String = st.split_whitespace().collect::<Vec<_>>().join(" ");
            if shown.chars().count() > 60 {
                shown = shown.chars().take(60).collect::<String>() + "...";
            }
            return Err((
                st.clone(),
                format!(
                    "{READ_ONLY_PREFIX} blocked statement `{shown}`; only queries, \
                     SHOW/EXPLAIN/DESCRIBE, USE and read-only transaction control are allowed"
                ),
            ));
        }
    }
    Ok(())
}

/// What a statement does to the connection's explicit transaction.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum TxEffect {
    Begin,
    End,
    None,
}

/// First keyword of a statement, upper-cased, read with the lexer so leading comments are
/// skipped; None when it starts with something else (a quoted identifier, a parenthesis).
pub(crate) fn first_word(statement: &str, dialect: Dialect) -> Option<String> {
    let toks = lex(statement, dialect).toks;
    word(&toks, 0).map(str::to_string)
}

pub(crate) fn tx_effect(statement: &str, dialect: Dialect) -> TxEffect {
    let toks = lex(statement, dialect).toks;
    match word(&toks, 0) {
        Some("BEGIN") => TxEffect::Begin,
        Some("START") if word(&toks, 1) == Some("TRANSACTION") => TxEffect::Begin,
        // AND CHAIN starts the next transaction at once, so one stays open.
        Some("COMMIT" | "END" | "ABORT" | "ROLLBACK") if has_pair(&toks, "AND", "CHAIN") => {
            TxEffect::None
        }
        Some("COMMIT" | "END" | "ABORT") => TxEffect::End,
        // ROLLBACK TO [SAVEPOINT] x keeps the transaction open.
        Some("ROLLBACK") if word(&toks, 1) != Some("TO") && !has(&toks, "TO") => TxEffect::End,
        _ => TxEffect::None,
    }
}

/// Validates the table viewer's WHERE text: one expression, no statement terminator, balanced
/// parentheses and nothing left open.
pub(crate) fn check_filter(filter: &str, dialect: Dialect) -> Result<(), String> {
    let lexed = lex(filter, dialect);
    if lexed.unterminated {
        return Err("the filter has an unterminated string or comment".into());
    }
    let mut depth = 0i32;
    for t in &lexed.toks {
        match t {
            Tok::Punct(';') => {
                return Err("the filter must be a single expression without ';'".into())
            }
            Tok::Punct('(') => depth += 1,
            Tok::Punct(')') => {
                depth -= 1;
                if depth < 0 {
                    return Err("the filter has an unbalanced ')'".into());
                }
            }
            _ => {}
        }
    }
    if depth != 0 {
        return Err("the filter has an unbalanced '('".into());
    }
    Ok(())
}

/// A Postgres Unicode-escaped identifier or string (`U&"..."`, `U&'...'`) outside comments. The
/// escapes can spell a keyword or setting name the lexer would not recognise, so read-only
/// connections refuse the syntax instead of decoding it. Deliberately loose (also matches `U & 'x'`).
fn has_unicode_escape(t: &[Tok]) -> bool {
    t.windows(3).any(|w| {
        matches!(&w[0], Tok::Word(x) if x == "U")
            && w[1] == Tok::Punct('&')
            && matches!(w[2], Tok::Quoted | Tok::Ident(_))
    })
}

/// Whether the filter text could write through a read-only connection (INTO / set_config).
pub(crate) fn filter_writes(filter: &str, dialect: Dialect) -> bool {
    let t = lex(filter, dialect).toks;
    (dialect == Dialect::Postgres && has_unicode_escape(&t))
        || has_name(&t, "SET_CONFIG")
        || has_any(&t, &["INTO", "INSERT", "UPDATE", "DELETE", "MERGE"])
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ro(sql: &str, d: Dialect) -> bool {
        check_read_only(&[sql.to_string()], d).is_ok()
    }

    #[test]
    fn allows_queries_and_transaction_control() {
        for d in [Dialect::Mysql, Dialect::Postgres, Dialect::Sqlite] {
            for ok in [
                "SELECT 1",
                "  -- note\n select * from t",
                "/* c */ SELECT 1",
                "(SELECT 1) UNION (SELECT 2)",
                "SHOW TABLES",
                "EXPLAIN SELECT 1",
                "EXPLAIN INSERT INTO t VALUES (1)",
                "EXPLAIN ANALYZE SELECT 1",
                "EXPLAIN (ANALYZE, FORMAT JSON) SELECT 1",
                "DESCRIBE t",
                "DESC t",
                "VALUES (1)",
                "TABLE t",
                "WITH x AS (SELECT 1) SELECT * FROM x",
                "SELECT 'insert update delete' AS s",
                "SELECT \"update\" FROM t",
                "USE db",
                "COMMIT",
                "ROLLBACK",
                "ROLLBACK TO SAVEPOINT s",
                "BEGIN",
                "START TRANSACTION",
                "START TRANSACTION READ ONLY",
                "BEGIN READ ONLY",
                "SET search_path = public",
                "WITH x AS (SELECT replace('a', 'b', 'c') AS r) SELECT * FROM x",
                "WITH x AS (SELECT truncate(1.5, 0) AS t) SELECT * FROM x",
                "SET NAMES utf8mb4",
                "PRAGMA table_info(t)",
            ] {
                assert!(ro(ok, d), "{d:?}: {ok}");
            }
        }
    }

    #[test]
    fn blocks_writes_and_mode_switches() {
        for d in [Dialect::Mysql, Dialect::Postgres, Dialect::Sqlite] {
            for bad in [
                "INSERT INTO t VALUES (1)",
                "UPDATE t SET a = 1",
                "DELETE FROM t",
                "CREATE TABLE x (a int)",
                "DROP TABLE t",
                "TRUNCATE t",
                "REPLACE INTO t VALUES (1)",
                "CALL p()",
                "DO 1",
                "COPY t FROM STDIN",
                "GRANT ALL ON t TO u",
                "RESET default_transaction_read_only",
                "EXPLAIN ANALYZE INSERT INTO t VALUES (1)",
                "EXPLAIN (ANALYZE) DELETE FROM t",
                "WITH d AS (DELETE FROM t RETURNING *) SELECT * FROM d",
                "WITH u AS (UPDATE t SET a = 1 RETURNING *) SELECT 1",
                "SELECT * INTO copy FROM t",
                "SELECT 1 INTO OUTFILE '/tmp/x'",
                "SELECT set_config('transaction_read_only', 'off', false)",
                "SELECT \"set_config\"('transaction_read_only', 'off', false)",
                "SELECT `set_config`('transaction_read_only', 'off', false)",
                "SET \"default_transaction_read_only\" = off",
                "SET `tx_read_only` = 0",
                "SET @@session.`tx_read_only` = 0",
                "WITH x AS (SELECT 1) REPLACE INTO t SELECT * FROM x",
                "WITH x AS (SELECT 1) TRUNCATE TABLE t",
                "SET default_transaction_read_only = off",
                "SET transaction_read_only TO off",
                "SET SESSION TRANSACTION READ WRITE",
                "SET TRANSACTION READ WRITE",
                "SET SESSION CHARACTERISTICS AS TRANSACTION ISOLATION LEVEL READ COMMITTED",
                "SET @@session.tx_read_only = 0",
                "START TRANSACTION READ WRITE",
                "BEGIN READ WRITE",
                "BEGIN ISOLATION LEVEL SERIALIZABLE READ WRITE",
                "PRAGMA query_only = 0",
                "PRAGMA journal_mode=WAL",
            ] {
                assert!(!ro(bad, d), "{d:?}: {bad}");
            }
        }
    }

    #[test]
    fn strings_and_comments_do_not_hide_or_fake_keywords() {
        // A write after a comment is still a write.
        assert!(!ro("/* SELECT */ DELETE FROM t", Dialect::Postgres));
        assert!(!ro("-- SELECT 1\nDELETE FROM t", Dialect::Sqlite));
        assert!(!ro("# x\nDELETE FROM t", Dialect::Mysql));
        // MySQL runs the body of executable comments.
        assert!(!ro(
            "SELECT 1 /*!50000 INTO OUTFILE '/tmp/x' */",
            Dialect::Mysql
        ));
        assert!(!ro("/*!50000 DELETE FROM t */", Dialect::Mysql));
        // Dollar quotes and E'' strings hide their content only in Postgres.
        assert!(ro("SELECT $$ DELETE ; INSERT $$", Dialect::Postgres));
        assert!(ro("SELECT E'it\\'s INSERT' AS x", Dialect::Postgres));
        assert!(!ro("SELECT 'unterminated", Dialect::Postgres));
        // An unterminated comment is refused rather than guessed.
        assert!(!ro("SELECT 1 /* open", Dialect::Mysql));
    }

    #[test]
    fn quoted_explain_options_do_not_hide_analyze() {
        for sql in [
            "EXPLAIN (\"analyze\") DELETE FROM users",
            "EXPLAIN (\"analyse\", format json) UPDATE t SET a = 1",
        ] {
            assert!(!ro(sql, Dialect::Postgres), "{sql}");
        }
        assert!(ro("EXPLAIN (\"analyze\") SELECT 1", Dialect::Postgres));
    }

    #[test]
    fn postgres_unicode_escapes_are_refused_on_read_only_connections() {
        for sql in [
            "SELECT U&'d\\0061t\\+000061' AS x",
            "select u&\"d\\0061ta\" from t",
            "SELECT 1 FROM t WHERE a = U & 'x'",
            "SELECT 1; SELECT U&'\\0041'",
        ] {
            let e = check_read_only(&[sql.to_string()], Dialect::Postgres).expect_err(sql);
            assert!(e.1.starts_with(READ_ONLY_PREFIX), "{}", e.1);
            assert!(e.1.contains("Unicode escape"), "{}", e.1);
        }
        // Inside a comment or a string it is plain text.
        assert!(ro("SELECT 1 -- U&'x'", Dialect::Postgres));
        assert!(ro("SELECT 'U&''x''' AS s", Dialect::Postgres));
        // Other engines do not have the syntax.
        assert!(ro("SELECT 1 AS u FROM t WHERE a & 1", Dialect::Mysql));
        assert!(filter_writes("name = U&'\\0041'", Dialect::Postgres));
        assert!(!filter_writes("name = 'a'", Dialect::Postgres));
    }

    #[test]
    fn names_the_blocked_statement() {
        let e = check_read_only(
            &["SELECT 1".into(), "DELETE FROM   orders".into()],
            Dialect::Postgres,
        )
        .unwrap_err();
        assert_eq!(e.0, "DELETE FROM   orders");
        assert!(e.1.starts_with(READ_ONLY_PREFIX), "{}", e.1);
        assert!(e.1.contains("DELETE FROM orders"), "{}", e.1);
    }

    #[test]
    fn tracks_transaction_boundaries() {
        let d = Dialect::Postgres;
        assert_eq!(tx_effect("begin", d), TxEffect::Begin);
        assert_eq!(
            tx_effect("START TRANSACTION ISOLATION LEVEL X", d),
            TxEffect::Begin
        );
        assert_eq!(tx_effect("/* c */ COMMIT", d), TxEffect::End);
        assert_eq!(tx_effect("END", d), TxEffect::End);
        assert_eq!(tx_effect("ABORT", d), TxEffect::End);
        assert_eq!(tx_effect("ROLLBACK", d), TxEffect::End);
        assert_eq!(tx_effect("ROLLBACK TO SAVEPOINT a", d), TxEffect::None);
        // AND CHAIN starts the next transaction right away; AND NO CHAIN does not.
        for chained in [
            "COMMIT AND CHAIN",
            "commit work and chain",
            "END AND CHAIN",
            "ROLLBACK AND CHAIN",
            "ROLLBACK TRANSACTION AND CHAIN",
        ] {
            assert_eq!(tx_effect(chained, d), TxEffect::None, "{chained}");
        }
        assert_eq!(tx_effect("COMMIT AND NO CHAIN", d), TxEffect::End);
        assert_eq!(tx_effect("ROLLBACK AND NO CHAIN", d), TxEffect::End);
        assert_eq!(tx_effect("SELECT 1", d), TxEffect::None);
        assert_eq!(tx_effect("START SLAVE", Dialect::Mysql), TxEffect::None);
    }

    #[test]
    fn filter_validation() {
        let d = Dialect::Postgres;
        assert!(check_filter("a = 1 AND b = ';'", d).is_ok());
        assert!(check_filter("a = 1 -- trailing; comment", d).is_ok());
        assert!(check_filter("a = $$;$$", d).is_ok());
        assert!(check_filter("a = 1; DROP TABLE t", d).is_err());
        assert!(check_filter("a = 1;", d).is_err());
        assert!(check_filter("a = 1) OR (b = 2", d).is_err());
        assert!(check_filter("(a = 1", d).is_err());
        assert!(check_filter("a = 'open", d).is_err());
        assert!(check_filter("a = 1 /* open", d).is_err());
        assert!(check_filter("a = \"x;y\"", Dialect::Mysql).is_ok());
        assert!(check_filter("a = '\\\\'; x", Dialect::Mysql).is_err());
        assert!(check_filter("a = '\\''", Dialect::Mysql).is_ok());
        assert!(filter_writes("a IN (SELECT 1 INTO x)", d));
        assert!(!filter_writes("a = 1", d));
    }
}
