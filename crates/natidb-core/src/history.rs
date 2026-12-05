//! Query history, JSON lines per connection (T8).
//!
//! One file per connection id under `history_dir`. Entries are appended with a single write; a
//! file is compacted to its newest `KEEP` entries once it passes `COMPACT_AT`. Recording never
//! fails a query: callers ignore the result of `record`.

use std::collections::{HashMap, VecDeque};
use std::fs::{self, File, OpenOptions};
use std::io::{BufRead, BufReader, Write};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use crate::error::{CoreError, CoreResult};
use crate::model::{HistoryEntry, StatementResult};
use crate::paths::AppPaths;
use crate::Core;

/// Entries kept per connection after a compaction.
const KEEP: usize = 5_000;
/// A file with more entries than this is compacted.
const COMPACT_AT: usize = 6_000;
/// Longest SQL text stored per entry.
const MAX_SQL_BYTES: usize = 64 * 1024;

#[derive(Clone)]
pub struct HistoryService {
    pub dir: PathBuf,
    /// Serializes file access and remembers each file's entry count (counted on first use).
    state: Arc<Mutex<HashMap<String, usize>>>,
}

impl HistoryService {
    pub fn new(paths: &AppPaths) -> Self {
        HistoryService {
            dir: paths.history_dir(),
            state: Arc::new(Mutex::new(HashMap::new())),
        }
    }

    /// File name that is safe on every OS: anything outside [A-Za-z0-9_-] becomes %XX.
    fn file_for(&self, connection_id: &str) -> PathBuf {
        let mut name = String::new();
        for b in connection_id.bytes() {
            if b.is_ascii_alphanumeric() || b == b'_' || b == b'-' {
                name.push(b as char);
            } else {
                name.push_str(&format!("%{b:02X}"));
            }
        }
        if name.is_empty() {
            name.push_str("%00");
        }
        self.dir.join(format!("{name}.jsonl"))
    }

    /// Appends entries (already sanitized) to their connection files.
    pub fn record(&self, entries: Vec<HistoryEntry>) -> CoreResult<()> {
        let mut counts = self.state.lock().expect("history lock");
        fs::create_dir_all(&self.dir)?;
        for entry in entries {
            let path = self.file_for(&entry.connection_id);
            let count = match counts.get(&entry.connection_id) {
                Some(c) => *c,
                None => count_lines(&path),
            };
            let mut line =
                serde_json::to_string(&entry).map_err(|e| CoreError::Invalid(e.to_string()))?;
            line.push('\n');
            let mut f = OpenOptions::new().create(true).append(true).open(&path)?;
            f.write_all(line.as_bytes())?;
            let count = count + 1;
            counts.insert(entry.connection_id.clone(), count);
            if count > COMPACT_AT {
                let kept = compact(&path)?;
                counts.insert(entry.connection_id.clone(), kept);
            }
        }
        Ok(())
    }

    /// Newest first; `query` is a case-insensitive substring of the SQL.
    pub fn list(
        &self,
        connection_id: &str,
        limit: u32,
        query: Option<&str>,
    ) -> CoreResult<Vec<HistoryEntry>> {
        let _guard = self.state.lock().expect("history lock");
        let file = match File::open(self.file_for(connection_id)) {
            Ok(f) => f,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(e) => return Err(e.into()),
        };
        let needle = query.filter(|q| !q.is_empty()).map(str::to_lowercase);
        let limit = limit as usize;
        // Only the newest `limit` matches stay in memory.
        let mut newest: VecDeque<HistoryEntry> = VecDeque::new();
        for line in BufReader::new(file).lines() {
            let Ok(line) = line else { continue };
            let Ok(entry) = serde_json::from_str::<HistoryEntry>(&line) else {
                continue;
            };
            if let Some(n) = &needle {
                if !entry.sql.to_lowercase().contains(n) {
                    continue;
                }
            }
            newest.push_back(entry);
            if newest.len() > limit {
                newest.pop_front();
            }
        }
        Ok(newest.into_iter().rev().collect())
    }
}

fn count_lines(path: &PathBuf) -> usize {
    File::open(path)
        .map(|f| BufReader::new(f).lines().map_while(Result::ok).count())
        .unwrap_or(0)
}

/// Rewrites the file with its newest KEEP valid entries (temp file + rename).
fn compact(path: &PathBuf) -> CoreResult<usize> {
    let lines: Vec<String> = BufReader::new(File::open(path)?)
        .lines()
        .map_while(Result::ok)
        .filter(|l| serde_json::from_str::<HistoryEntry>(l).is_ok())
        .collect();
    let start = lines.len().saturating_sub(KEEP);
    let tmp = path.with_extension("jsonl.tmp");
    let mut out = File::create(&tmp)?;
    for l in &lines[start..] {
        out.write_all(l.as_bytes())?;
        out.write_all(b"\n")?;
    }
    out.sync_all()?;
    fs::rename(&tmp, path)?;
    Ok(lines.len() - start)
}

/// Trims, masks passwords and caps the text at MAX_SQL_BYTES (on a char boundary).
pub fn sanitize_sql(sql: &str) -> String {
    let mut text = mask_passwords(sql.trim());
    if text.len() > MAX_SQL_BYTES {
        let mut cut = MAX_SQL_BYTES;
        while !text.is_char_boundary(cut) {
            cut -= 1;
        }
        text.truncate(cut);
    }
    text
}

/// Replaces the literal after PASSWORD, or after IDENTIFIED [WITH plugin] BY, with `***`.
fn mask_passwords(sql: &str) -> String {
    let bytes = sql.as_bytes();
    // Words as (start, end) byte ranges.
    let mut words: Vec<(usize, usize)> = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_' {
            let s = i;
            while i < bytes.len() && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_') {
                i += 1;
            }
            words.push((s, i));
        } else {
            i += 1;
        }
    }
    let word = |k: usize| sql[words[k].0..words[k].1].to_ascii_lowercase();
    let mut out = String::with_capacity(sql.len());
    let mut copied = 0;
    for k in 0..words.len() {
        let w = word(k);
        let after_identified = w == "by"
            && ((k >= 1 && word(k - 1) == "identified")
                || (k >= 3 && word(k - 2) == "with" && word(k - 3) == "identified"));
        if w != "password" && !after_identified {
            continue;
        }
        let mut p = words[k].1;
        if p < copied {
            continue;
        }
        // SET PASSWORD FOR user[@host] = 'x': the literal follows the "=".
        if w == "password" && k + 1 < words.len() && word(k + 1) == "for" {
            match sql[p..].find(['=', ';']) {
                Some(off) if bytes[p + off] == b'=' => p += off,
                _ => continue,
            }
        }
        // Skip spaces, an optional "=" and an optional "(" before the literal.
        while p < bytes.len()
            && (bytes[p].is_ascii_whitespace() || bytes[p] == b'=' || bytes[p] == b'(')
        {
            p += 1;
        }
        if p >= bytes.len() || (bytes[p] != b'\'' && bytes[p] != b'"') {
            continue;
        }
        let quote = bytes[p];
        let mut q = p + 1;
        while q < bytes.len() {
            if bytes[q] == b'\\' && quote == b'\'' || bytes[q] == b'\\' && quote == b'"' {
                q += 2;
                continue;
            }
            if bytes[q] == quote {
                if q + 1 < bytes.len() && bytes[q + 1] == quote {
                    q += 2;
                    continue;
                }
                break;
            }
            q += 1;
        }
        let end = q.min(bytes.len());
        out.push_str(&sql[copied..p + 1]);
        out.push_str("***");
        copied = end;
    }
    out.push_str(&sql[copied..]);
    out
}

/// One entry per executed statement, built from a script's results.
pub(crate) fn entries_for(connection_id: &str, results: &[StatementResult]) -> Vec<HistoryEntry> {
    results
        .iter()
        .map(|r| {
            let (sql, elapsed_ms, ok, rows) = match r {
                StatementResult::Rows {
                    sql,
                    first_page,
                    elapsed_ms,
                    ..
                } => (sql, *elapsed_ms, true, Some(first_page.rows.len() as u64)),
                StatementResult::Affected {
                    sql,
                    rows_affected,
                    elapsed_ms,
                } => (sql, *elapsed_ms, true, Some(*rows_affected)),
                StatementResult::Error { sql, .. } => (sql, 0, false, None),
            };
            new_entry(connection_id, sql, elapsed_ms, ok, rows)
        })
        .collect()
}

fn new_entry(
    connection_id: &str,
    sql: &str,
    elapsed_ms: u64,
    ok: bool,
    rows: Option<u64>,
) -> HistoryEntry {
    HistoryEntry {
        id: uuid::Uuid::new_v4().to_string(),
        connection_id: connection_id.to_string(),
        sql: sanitize_sql(sql),
        executed_at: chrono::Utc::now().to_rfc3339(),
        elapsed_ms,
        ok,
        rows,
    }
}

impl Core {
    /// Newest first. `query` filters by case-insensitive substring of the SQL.
    pub async fn history_list(
        &self,
        connection_id: &str,
        limit: u32,
        query: Option<String>,
    ) -> CoreResult<Vec<HistoryEntry>> {
        let svc = self.history.clone();
        let id = connection_id.to_string();
        tokio::task::spawn_blocking(move || svc.list(&id, limit, query.as_deref()))
            .await
            .map_err(|e| CoreError::Invalid(e.to_string()))?
    }

    pub async fn history_add(&self, entry: HistoryEntry) -> CoreResult<()> {
        let mut e = entry;
        if e.id.is_empty() {
            e.id = uuid::Uuid::new_v4().to_string();
        }
        if e.executed_at.is_empty() {
            e.executed_at = chrono::Utc::now().to_rfc3339();
        }
        e.sql = sanitize_sql(&e.sql);
        let svc = self.history.clone();
        tokio::task::spawn_blocking(move || svc.record(vec![e]))
            .await
            .map_err(|e| CoreError::Invalid(e.to_string()))?
    }

    /// Fire-and-forget: the result path never waits for, or fails because of, the history file.
    pub(crate) fn record_history(&self, connection_id: String, results: &[StatementResult]) {
        let entries = entries_for(&connection_id, results);
        if entries.is_empty() {
            return;
        }
        let svc = self.history.clone();
        tokio::task::spawn_blocking(move || {
            if let Err(e) = svc.record(entries) {
                tracing::warn!("could not record query history: {e}");
            }
        });
    }
}
