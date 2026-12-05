//! The agent loop: the model asks for metadata tools, the host answers, and the loop ends when
//! the model submits its queries. Submitted SQL goes through the read-only gate and is never run.

use std::sync::Arc;

use serde::Deserialize;

use super::format::render;
use super::providers::{Conversation, ToolResult};
use super::tools::HostTools;
use super::validate::{dialect_for, validate};
use crate::error::{CoreError, CoreResult};
use crate::model::{AiGenerateRequest, AiProgress, AiQuery, AiRejectedQuery, AiResult, Engine};
use crate::sql::SqlClient;

pub(crate) const MAX_TURNS: usize = 16;

#[derive(Deserialize)]
struct Submit {
    queries: Vec<Submitted>,
    notes: Option<String>,
}

#[derive(Deserialize)]
struct Submitted {
    #[serde(default)]
    title: String,
    #[serde(default)]
    description: String,
    sql: String,
    #[serde(default)]
    tables: Vec<String>,
    #[serde(default)]
    assumptions: Vec<String>,
}

fn dialect_label(engine: Engine) -> &'static str {
    match engine {
        Engine::Postgres => "PostgreSQL",
        Engine::Sqlite => "SQLite",
        Engine::Mariadb => "MariaDB",
        _ => "MySQL",
    }
}

pub(crate) fn system_prompt(engine: Engine, database: Option<&str>) -> String {
    let db = database.unwrap_or("(the connection's default)");
    format!(
        "You write SQL for the {} database \"{db}\" for a person who will read and run it themselves. \
Never invent tables or columns: ground every one of them with the tools (list_tables, find_columns, describe_table). \
Write read-only queries (SELECT, WITH, SHOW, EXPLAIN) unless the request asks to change data. \
When it does, write the INSERT, UPDATE or DELETE it asks for, each limited by a WHERE clause to the rows the request names, \
and submit before it a SELECT that previews those rows. \
Never write schema or permission changes (CREATE, ALTER, DROP, TRUNCATE, GRANT). You cannot run anything: the person runs the SQL. \
Write titles, descriptions and assumptions in the language of the request. \
When a value is unknown (an enum label, a name such as a challenge title), say so in the assumptions and use a LIKE/ILIKE pattern or a clearly named placeholder. \
Finish by calling submit_queries.",
        dialect_label(engine)
    )
}

/// Validates the submitted queries; the accepted ones are the only ones that reach the text.
fn finish(prompt: &str, engine: Engine, submit: Submit) -> AiResult {
    let dialect = dialect_for(engine);
    let mut queries = Vec::new();
    let mut rejected = Vec::new();
    for q in submit.queries {
        match validate(&q.sql, dialect) {
            Ok(checked) => queries.push(AiQuery {
                title: q.title,
                description: q.description,
                sql: checked.sql,
                tables: q.tables,
                assumptions: q.assumptions,
                writes: checked.writes,
            }),
            Err(reason) => rejected.push(AiRejectedQuery {
                title: q.title,
                reason,
            }),
        }
    }
    AiResult {
        text: render(prompt, &queries),
        queries,
        rejected,
        notes: submit.notes.filter(|n| !n.trim().is_empty()),
    }
}

pub(crate) async fn run(
    client: Arc<SqlClient>,
    req: &AiGenerateRequest,
    mut convo: Conversation,
    progress: &(dyn Fn(AiProgress) + Send + Sync),
) -> CoreResult<AiResult> {
    let engine = client.engine;
    let tools = HostTools::new(client, req.database.clone(), req.allow_samples);
    let say = |message: String| {
        progress(AiProgress {
            request_id: req.request_id.clone(),
            message,
        })
    };
    let mut nudged = false;
    for _ in 0..MAX_TURNS {
        let calls = convo.step().await?;
        if calls.is_empty() {
            if nudged {
                return Err(CoreError::Other(
                    "The assistant finished without submitting any queries. Try again or rephrase the request.".into(),
                ));
            }
            nudged = true;
            convo.push_user_text("Finish by calling submit_queries with your final queries.");
            continue;
        }
        let mut results = Vec::new();
        for call in calls {
            let input = match call.input {
                Ok(v) => v,
                Err(e) => {
                    results.push(ToolResult {
                        id: call.id,
                        content: format!("Error: invalid tool input: {e}"),
                        is_error: true,
                    });
                    continue;
                }
            };
            say(HostTools::progress_line(&call.name, &input));
            if call.name == "submit_queries" {
                match serde_json::from_value::<Submit>(input) {
                    Ok(s) if !s.queries.is_empty() => return Ok(finish(&req.prompt, engine, s)),
                    Ok(_) => results.push(ToolResult {
                        id: call.id,
                        content: "Error: queries must not be empty".into(),
                        is_error: true,
                    }),
                    Err(e) => results.push(ToolResult {
                        id: call.id,
                        content: format!("Error: invalid tool input: {e}"),
                        is_error: true,
                    }),
                }
                continue;
            }
            let r = tools.call(&call.name, &input).await;
            results.push(match r {
                Ok(content) => ToolResult {
                    id: call.id,
                    content: cap(content),
                    is_error: false,
                },
                Err(e) => ToolResult {
                    id: call.id,
                    content: format!("Error: {e}"),
                    is_error: true,
                },
            });
        }
        convo.push_results(results);
    }
    Err(CoreError::Other(format!(
        "The assistant did not finish within {MAX_TURNS} steps. Try a narrower request."
    )))
}

fn cap(mut s: String) -> String {
    const MAX: usize = 60_000;
    if s.len() > MAX {
        let mut cut = MAX;
        while !s.is_char_boundary(cut) {
            cut -= 1;
        }
        s.truncate(cut);
        s.push_str(" ...[truncated]");
    }
    s
}
