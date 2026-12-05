//! Gate for generated SQL (S3): one statement, either a query that passes the SQL lexer guard or a
//! data change (INSERT/UPDATE/DELETE) that is marked as a write. Schema and permission changes are
//! refused. Nothing here runs the statement.

use crate::model::Engine;
use crate::sql::guard::{self, Tok};
use crate::sql::split::{split_statements, Dialect};

const ALLOWED_FIRST: [&str; 6] = ["SELECT", "WITH", "SHOW", "EXPLAIN", "DESCRIBE", "DESC"];
const WRITE_FIRST: [&str; 4] = ["INSERT", "UPDATE", "DELETE", "REPLACE"];

/// A statement that passed the gate. `writes` marks a data change the person runs at their own risk.
#[derive(Debug)]
pub(crate) struct Checked {
    pub sql: String,
    pub writes: bool,
}

pub(crate) fn dialect_for(engine: Engine) -> Dialect {
    match engine {
        Engine::Postgres => Dialect::Postgres,
        Engine::Sqlite => Dialect::Sqlite,
        _ => Dialect::Mysql,
    }
}

/// The statement without its trailing semicolon, or the reason it was refused.
pub(crate) fn validate(sql: &str, dialect: Dialect) -> Result<Checked, String> {
    let statements: Vec<String> = split_statements(sql, dialect)
        .into_iter()
        .map(|s| s.text)
        .filter(|t| !t.trim().is_empty())
        .collect();
    let [only] = statements.as_slice() else {
        return Err(if statements.is_empty() {
            "the query is empty".to_string()
        } else {
            "a query must hold exactly one statement".to_string()
        });
    };
    let text = only.trim().trim_end_matches(';').trim_end().to_string();
    let lexed = guard::lex(&text, dialect);
    // A live statement boundary the splitter did not see (MySQL executable comments).
    if lexed.toks.contains(&Tok::Punct(';')) {
        return Err("a query must hold exactly one statement".into());
    }
    if dialect == Dialect::Mysql && (text.contains("/*!") || text.contains("/*M!")) {
        return Err("MySQL executable comments (/*! ... */) are not allowed".into());
    }
    let first = lexed.toks.first();
    let writes = match first {
        Some(Tok::Word(w)) if WRITE_FIRST.contains(&w.as_str()) => true,
        // A data-modifying CTE (`WITH d AS (DELETE ...) SELECT ...`, `WITH a AS (...) UPDATE ...`).
        Some(Tok::Word(w)) if w == "WITH" => guard::has_dml(&lexed.toks),
        _ => false,
    };
    if writes {
        return Ok(Checked { sql: text, writes });
    }
    guard::check_read_only(std::slice::from_ref(&text), dialect).map_err(|(_, why)| why)?;
    if matches!(first, Some(Tok::Word(w)) if matches!(w.as_str(), "SELECT" | "EXPLAIN"))
        && guard::has_dml(&lexed.toks)
    {
        return Err("the query contains a statement that can modify data".into());
    }
    // EXPLAIN may wrap only a plain query, whatever its options say.
    if matches!(first, Some(Tok::Word(w)) if w == "EXPLAIN") {
        if let Some(inner) = guard::explain_target(&lexed.toks) {
            if !guard::pure_query(inner) {
                return Err("EXPLAIN may only wrap a read-only query".into());
            }
        }
    }
    match first {
        Some(Tok::Word(w)) if ALLOWED_FIRST.contains(&w.as_str()) => Ok(Checked {
            sql: text,
            writes: false,
        }),
        Some(Tok::Word(w)) => Err(format!(
            "only queries (SELECT, WITH, SHOW, EXPLAIN, DESCRIBE) and data changes (INSERT, UPDATE, DELETE) are allowed (found {w})"
        )),
        _ => Err("the statement must start with SELECT, WITH, SHOW, EXPLAIN, DESCRIBE, INSERT, UPDATE or DELETE".into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ok(sql: &str) -> bool {
        [Dialect::Mysql, Dialect::Postgres, Dialect::Sqlite]
            .iter()
            .all(|d| validate(sql, *d).is_ok())
    }

    #[test]
    fn accepts_reads() {
        assert!(ok("SELECT 1"));
        assert!(ok("-- note\nselect * from t where a = 'x;y';"));
        assert!(ok("WITH a AS (SELECT 1) SELECT * FROM a"));
        assert!(ok("EXPLAIN SELECT 1"));
        assert!(validate("SHOW TABLES", Dialect::Mysql).is_ok());
    }

    fn writes(sql: &str, d: Dialect) -> bool {
        validate(sql, d)
            .unwrap_or_else(|e| panic!("{sql}: {e}"))
            .writes
    }

    #[test]
    fn reads_are_not_marked_as_writes() {
        assert!(!writes("SELECT 1", Dialect::Postgres));
        assert!(!writes(
            "WITH a AS (SELECT 1) SELECT * FROM a",
            Dialect::Mysql
        ));
    }

    #[test]
    fn accepts_data_changes_marked_as_writes() {
        for d in [Dialect::Mysql, Dialect::Postgres, Dialect::Sqlite] {
            for sql in [
                "UPDATE orders SET status = 'paid' WHERE status = 'cancelled'",
                "DELETE FROM orders WHERE status = 'cancelled';",
                "INSERT INTO t (a) VALUES (1)",
                "WITH a AS (SELECT 1) DELETE FROM t WHERE id IN (SELECT * FROM a)",
            ] {
                assert!(writes(sql, d), "{sql}");
            }
        }
        assert!(writes(
            "WITH d AS (DELETE FROM t RETURNING *) SELECT * FROM d",
            Dialect::Postgres
        ));
        assert!(writes("REPLACE INTO t (a) VALUES (1)", Dialect::Mysql));
    }

    #[test]
    fn refuses_schema_changes_and_multiple_statements() {
        for sql in [
            "DROP TABLE t",
            "TRUNCATE TABLE t",
            "ALTER TABLE t ADD COLUMN b int",
            "CREATE TABLE t (a int)",
            "GRANT SELECT ON t TO bob",
            "UPDATE t SET a = 1; DROP TABLE t",
            "DELETE FROM t WHERE a = 1; DELETE FROM u",
            "SELECT 1; DELETE FROM t",
            "SELECT 1; SELECT 2",
            "SET @a = 1",
            "SELECT * INTO OUTFILE '/tmp/x' FROM t",
            "EXPLAIN (\"analyze\") DELETE FROM users",
            "EXPLAIN (\"analyze\", format json) UPDATE t SET a = 1",
            "EXPLAIN DELETE FROM users",
            "",
        ] {
            assert!(validate(sql, Dialect::Postgres).is_err(), "{sql}");
            assert!(validate(sql, Dialect::Mysql).is_err(), "{sql}");
        }
    }

    #[test]
    fn refuses_mysql_executable_comments_hiding_a_second_statement() {
        for sql in [
            "UPDATE users SET a = 1 /*!; DROP TABLE users; */",
            "SELECT 1 /*!; DELETE FROM users; */",
            "SELECT 1 /*M!; DELETE FROM users; */",
            "SELECT 1 /*!50000 ; DELETE FROM users */",
        ] {
            assert!(validate(sql, Dialect::Mysql).is_err(), "{sql}");
        }
        // Outside MySQL the same text is a plain comment.
        assert!(validate("SELECT 1 /*! note */", Dialect::Postgres).is_ok());
    }
}
