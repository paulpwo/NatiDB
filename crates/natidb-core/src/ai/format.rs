//! The text inserted into the script: each accepted query under a header comment block.

use crate::model::AiQuery;

const RULE: &str = "-- ============================================================";
/// Header lines of a data change: NatiDB never runs it, the person does, at their own risk.
const WARNING: &str = "-- WARNING: this statement changes data. NatiDB never runs it; running it is your responsibility.\n\
-- Check the rows it touches first (run the preview query, or try it inside a transaction you can roll back).";
const WRAP: usize = 100;
const REQUEST_CHARS: usize = 200;

/// One line of comment text: whitespace (newlines included) collapsed, control characters
/// dropped, and comment delimiters defused so the text can never leave the comment.
pub(crate) fn comment_text(s: &str) -> String {
    let flat: String = s
        .chars()
        .filter(|c| !c.is_control() || c.is_whitespace())
        .collect();
    flat.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .replace("*/", "* /")
        .replace("/*", "/ *")
}

fn wrap(text: &str) -> Vec<String> {
    let mut lines: Vec<String> = Vec::new();
    let mut cur = String::new();
    for word in text.split(' ').filter(|w| !w.is_empty()) {
        if !cur.is_empty() && cur.chars().count() + 1 + word.chars().count() > WRAP {
            lines.push(std::mem::take(&mut cur));
        }
        if !cur.is_empty() {
            cur.push(' ');
        }
        cur.push_str(word);
    }
    if !cur.is_empty() {
        lines.push(cur);
    }
    lines
}

fn statement(sql: &str) -> String {
    // A trailing line comment would swallow the semicolon on the same line.
    let last = sql.lines().last().unwrap_or("");
    if last.contains("--") || last.contains('#') {
        format!("{sql}\n;")
    } else {
        format!("{sql};")
    }
}

pub(crate) fn render(prompt: &str, queries: &[AiQuery]) -> String {
    let request: String = comment_text(prompt).chars().take(REQUEST_CHARS).collect();
    let blocks: Vec<String> = queries
        .iter()
        .map(|q| {
            let mut out = vec![RULE.to_string()];
            let title = comment_text(&q.title);
            out.push(format!(
                "-- {}",
                if title.is_empty() {
                    "(untitled)"
                } else {
                    &title
                }
            ));
            if q.writes {
                out.push(WARNING.to_string());
            }
            out.push(format!("-- Request: {request}"));
            for l in wrap(&comment_text(&q.description)) {
                out.push(format!("-- {l}"));
            }
            let tables: Vec<String> = q
                .tables
                .iter()
                .map(|t| comment_text(t))
                .filter(|t| !t.is_empty())
                .collect();
            if !tables.is_empty() {
                out.push(format!("-- Tables: {}", tables.join(", ")));
            }
            let assumptions: Vec<String> = q
                .assumptions
                .iter()
                .map(|a| comment_text(a))
                .filter(|a| !a.is_empty())
                .collect();
            if !assumptions.is_empty() {
                out.push("-- Assumptions:".to_string());
                out.extend(assumptions.iter().map(|a| format!("--   - {a}")));
            }
            out.push(RULE.to_string());
            out.push(statement(&q.sql));
            out.join("\n")
        })
        .collect();
    blocks.join("\n\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn q(sql: &str) -> AiQuery {
        AiQuery {
            title: "Recent users".into(),
            description: "word ".repeat(60),
            sql: sql.into(),
            tables: vec!["users".into(), "videos".into()],
            assumptions: vec!["type 'resumen' is a label".into()],
            writes: false,
        }
    }

    #[test]
    fn data_changes_carry_a_warning_and_reads_do_not() {
        let mut update = q("UPDATE orders SET status = 'paid' WHERE id = 1");
        update.writes = true;
        let t = render("mark order 1 paid", &[q("SELECT 1"), update]);
        let (read, write) = t
            .split_once(
                "

",
            )
            .unwrap();
        assert!(!read.contains("WARNING"));
        assert!(
            write.starts_with(&format!(
                "{RULE}
-- Recent users
{WARNING}
-- Request: "
            )),
            "{write}"
        );
        assert!(write.ends_with("UPDATE orders SET status = 'paid' WHERE id = 1;"));
    }

    #[test]
    fn renders_header_and_statement() {
        let t = render("last users\nwith videos", &[q("SELECT 1"), q("SELECT 2")]);
        assert!(t.starts_with(&format!(
            "{RULE}\n-- Recent users\n-- Request: last users with videos\n"
        )));
        assert!(t.contains(
            "-- Tables: users, videos\n-- Assumptions:\n--   - type 'resumen' is a label\n"
        ));
        assert!(t.contains(&format!("{RULE}\nSELECT 1;\n\n{RULE}")));
        assert!(t.ends_with("SELECT 2;"));
        assert!(t.lines().all(|l| l.chars().count() < 120));
    }

    #[test]
    fn comments_cannot_break_out() {
        let mut query = q("SELECT 1 -- tail");
        query.title = "a\n*/ DROP TABLE x; /*".into();
        let t = render("x\r\n*/\nDROP TABLE y;", &[query]);
        let header: Vec<&str> = t.lines().take_while(|l| !l.starts_with("SELECT")).collect();
        assert!(header.iter().all(|l| l.starts_with("--")), "{t}");
        assert!(!header.join("\n").contains("*/"));
        assert!(t.ends_with("SELECT 1 -- tail\n;"));
    }
}
