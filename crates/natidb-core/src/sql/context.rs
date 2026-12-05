//! Per-run database context: the statement that points the shared editor connection at the
//! database (MySQL/MariaDB) or schema (PostgreSQL) a script was bound to.

use super::guard::first_word;
use super::split::Dialect;

/// Quotes an identifier for the dialect, doubling the quote character inside it.
fn quote(dialect: Dialect, name: &str) -> String {
    match dialect {
        Dialect::Mysql => format!("`{}`", name.replace('`', "``")),
        _ => format!("\"{}\"", name.replace('"', "\"\"")),
    }
}

/// The statement that moves the editor connection from `current` to `wanted`, or None when
/// nothing has to be sent: no wanted context, it is already current, or the engine (SQLite)
/// has no such concept.
pub(crate) fn switch_statement(
    dialect: Dialect,
    current: Option<&str>,
    wanted: Option<&str>,
) -> Option<String> {
    let wanted = wanted.filter(|w| !w.is_empty())?;
    if current == Some(wanted) {
        return None;
    }
    match dialect {
        Dialect::Mysql => Some(format!("USE {}", quote(dialect, wanted))),
        // Keep public after the chosen schema: extensions and shared functions usually live there.
        Dialect::Postgres if wanted == "public" => {
            Some("SET search_path TO \"public\"".to_string())
        }
        Dialect::Postgres => Some(format!(
            "SET search_path TO {}, public",
            quote(dialect, wanted)
        )),
        Dialect::Sqlite => None,
    }
}

/// The statement that undoes a previous switch for a script bound to no database, and the
/// context to remember once it ran. Postgres goes back to the default search_path; MySQL and
/// MariaDB return to the connection's configured database. A MySQL connection without one
/// cannot unselect a database (the server has no such statement), so it keeps the current one.
pub(crate) fn reset_statement(
    dialect: Dialect,
    current: Option<&str>,
    default_db: Option<&str>,
) -> Option<(String, Option<String>)> {
    current?;
    match dialect {
        Dialect::Postgres => Some(("SET search_path TO DEFAULT".to_string(), None)),
        Dialect::Mysql => {
            let default_db = default_db.filter(|d| !d.is_empty())?;
            if current == Some(default_db) {
                return None;
            }
            Some((
                format!("USE {}", quote(dialect, default_db)),
                Some(default_db.to_string()),
            ))
        }
        Dialect::Sqlite => None,
    }
}

/// Whether a statement ends a transaction or rolls back to a savepoint: the ones that must
/// still run first inside an aborted Postgres transaction, so the context switch waits.
pub(crate) fn is_tx_exit(dialect: Dialect, statement: &str) -> bool {
    matches!(
        first_word(statement, dialect).as_deref(),
        Some("COMMIT" | "END" | "ABORT" | "ROLLBACK")
    )
}

/// Whether a user statement may change the connection's database or schema behind our back, so
/// the remembered context can no longer be trusted.
pub(crate) fn may_change_context(dialect: Dialect, statement: &str) -> bool {
    // The lexer skips leading comments: `-- c\nUSE x` is still a USE.
    let head = first_word(statement, dialect).unwrap_or_default();
    match dialect {
        Dialect::Mysql => head == "USE",
        Dialect::Postgres => {
            matches!(head.as_str(), "SET" | "RESET" | "DISCARD")
                || statement.to_ascii_lowercase().contains("set_config")
        }
        Dialect::Sqlite => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mysql_uses_backticks_and_doubles_them() {
        assert_eq!(
            switch_statement(Dialect::Mysql, None, Some("shop")).as_deref(),
            Some("USE `shop`")
        );
        assert_eq!(
            switch_statement(Dialect::Mysql, Some("a"), Some("we`ird")).as_deref(),
            Some("USE `we``ird`")
        );
    }

    #[test]
    fn postgres_uses_double_quotes_and_doubles_them() {
        assert_eq!(
            switch_statement(Dialect::Postgres, None, Some("sales")).as_deref(),
            Some("SET search_path TO \"sales\", public")
        );
        assert_eq!(
            switch_statement(Dialect::Postgres, None, Some("a\"; DROP TABLE x; --")).as_deref(),
            Some("SET search_path TO \"a\"\"; DROP TABLE x; --\", public")
        );
    }

    #[test]
    fn skips_when_already_current_or_nothing_wanted() {
        assert_eq!(
            switch_statement(Dialect::Mysql, Some("shop"), Some("shop")),
            None
        );
        assert_eq!(
            switch_statement(Dialect::Postgres, Some("s"), Some("s")),
            None
        );
        assert_eq!(switch_statement(Dialect::Mysql, Some("shop"), None), None);
        assert_eq!(switch_statement(Dialect::Mysql, None, Some("")), None);
    }

    #[test]
    fn switches_when_different() {
        assert!(switch_statement(Dialect::Mysql, Some("a"), Some("b")).is_some());
        assert!(switch_statement(Dialect::Postgres, Some("a"), Some("b")).is_some());
    }

    #[test]
    fn never_issued_for_sqlite() {
        assert_eq!(switch_statement(Dialect::Sqlite, None, Some("main")), None);
    }

    #[test]
    fn detects_user_statements_that_move_the_context() {
        assert!(may_change_context(Dialect::Mysql, "  use other"));
        assert!(!may_change_context(Dialect::Mysql, "SELECT 1"));
        assert!(may_change_context(
            Dialect::Postgres,
            "SET search_path TO x"
        ));
        assert!(may_change_context(
            Dialect::Postgres,
            "SELECT set_config('search_path','x',false)"
        ));
        assert!(!may_change_context(Dialect::Postgres, "SELECT 1"));
        assert!(!may_change_context(Dialect::Sqlite, "SET x"));
    }

    #[test]
    fn leading_comments_do_not_hide_a_context_change() {
        assert!(may_change_context(Dialect::Mysql, "-- c\nUSE x"));
        assert!(may_change_context(Dialect::Mysql, "/* c */ use x"));
        assert!(may_change_context(
            Dialect::Postgres,
            "/* c */ SET search_path TO y"
        ));
        assert!(!may_change_context(Dialect::Mysql, "-- USE x\nSELECT 1"));
    }

    #[test]
    fn reset_goes_back_to_the_default() {
        assert_eq!(
            reset_statement(Dialect::Postgres, Some("sales"), None),
            Some(("SET search_path TO DEFAULT".to_string(), None))
        );
        assert_eq!(reset_statement(Dialect::Postgres, None, None), None);
        assert_eq!(
            reset_statement(Dialect::Mysql, Some("dev"), Some("main")),
            Some(("USE `main`".to_string(), Some("main".to_string())))
        );
        // Already on the default, nothing remembered, no default, SQLite: nothing to send.
        assert_eq!(
            reset_statement(Dialect::Mysql, Some("main"), Some("main")),
            None
        );
        assert_eq!(reset_statement(Dialect::Mysql, None, Some("main")), None);
        assert_eq!(reset_statement(Dialect::Mysql, Some("dev"), None), None);
        assert_eq!(reset_statement(Dialect::Sqlite, Some("x"), None), None);
    }

    #[test]
    fn transaction_exits_are_found_behind_comments() {
        assert!(is_tx_exit(Dialect::Postgres, "/* x */ ROLLBACK"));
        assert!(is_tx_exit(Dialect::Postgres, "commit"));
        assert!(!is_tx_exit(Dialect::Postgres, "BEGIN"));
        assert!(!is_tx_exit(Dialect::Postgres, "SELECT 1"));
    }
}
