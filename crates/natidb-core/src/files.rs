//! Scripts directory, recent list and workspace session state (T6).
//!
//! Scripts live in `scripts_dir/<connection folder>/Script-N.sql`. Reads and writes are confined to
//! `scripts_dir` plus files the user opened explicitly (kept in a small allowlist file). The recent
//! list is our own write-time index (`recent.json`), so it does not depend on filesystem mtimes.

use std::collections::{HashMap, HashSet};
use std::path::{Component, Path, PathBuf};
use std::sync::{Arc, Mutex};

use chrono::{SecondsFormat, TimeZone, Utc};
use serde::{Deserialize, Serialize};

use crate::error::{CoreError, CoreResult};
use crate::model::{ScriptFile, WorkspaceState};
use crate::paths::AppPaths;
use crate::Core;

const UNBOUND: &str = "_unbound";

/// An open export destination, returned to the UI as an opaque handle.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExportHandle {
    pub id: String,
    pub path: String,
}

struct ExportFile {
    path: PathBuf,
    file: std::fs::File,
}

/// Folder name for a connection's scripts: keeps letters, digits, space, dash, underscore and dot.
/// Leading and trailing dot runs become one underscore so the name can never hide or traverse.
pub fn safe_folder_name(name: &str) -> String {
    let mapped: String = name
        .trim()
        .chars()
        .map(|c| {
            if c.is_alphanumeric() || matches!(c, ' ' | '-' | '_' | '.') {
                c
            } else {
                '_'
            }
        })
        .collect();
    let body = mapped.trim_matches('.');
    if body.is_empty() && mapped.is_empty() {
        return UNBOUND.to_string();
    }
    let mut out = String::new();
    if mapped.starts_with('.') {
        out.push('_');
    }
    out.push_str(body);
    if mapped.ends_with('.') && !body.is_empty() {
        out.push('_');
    }
    out
}

/// One row of the recent index.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct RecentEntry {
    path: String,
    connection_id: Option<String>,
    /// Database or schema binding; absent in older recent.json files.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    database: Option<String>,
    /// Our own write time, strictly increasing across writes (ms since epoch).
    written_at_ms: i64,
}

#[derive(Clone)]
pub struct FileService {
    pub scripts_dir: PathBuf,
    pub workspace_file: PathBuf,
    recent_file: PathBuf,
    allowlist_file: PathBuf,
    /// Serializes read-modify-write cycles on the index files.
    lock: Arc<Mutex<()>>,
    /// Open exports by handle id. Only paths picked in a native save dialog get in here.
    exports: Arc<Mutex<HashMap<String, Arc<Mutex<ExportFile>>>>>,
}

impl FileService {
    pub fn new(paths: &AppPaths) -> Self {
        FileService {
            scripts_dir: paths.scripts_dir.clone(),
            workspace_file: paths.workspace_file(),
            recent_file: paths.data_dir.join("recent.json"),
            allowlist_file: paths.data_dir.join("external_scripts.json"),
            lock: Arc::new(Mutex::new(())),
            exports: Arc::new(Mutex::new(HashMap::new())),
        }
    }

    fn guard(&self) -> std::sync::MutexGuard<'_, ()> {
        self.lock.lock().unwrap_or_else(|e| e.into_inner())
    }

    // ---- path guard ----

    /// Resolves symlinks of the deepest existing ancestor and appends the rest lexically.
    /// Rejects relative paths and any `..` component.
    fn resolve(path: &str) -> CoreResult<PathBuf> {
        let p = Path::new(path);
        if !p.is_absolute() {
            return Err(CoreError::Invalid(format!("path must be absolute: {path}")));
        }
        if p.components().any(|c| c == Component::ParentDir) {
            return Err(CoreError::Invalid(format!(
                "path must not contain '..': {path}"
            )));
        }
        let mut tail: Vec<std::ffi::OsString> = Vec::new();
        let mut cur = p;
        loop {
            if let Ok(real) = cur.canonicalize() {
                let mut out = real;
                for part in tail.iter().rev() {
                    out.push(part);
                }
                return Ok(out);
            }
            match (cur.parent(), cur.file_name()) {
                (Some(parent), Some(name)) => {
                    tail.push(name.to_os_string());
                    cur = parent;
                }
                _ => return Ok(p.to_path_buf()),
            }
        }
    }

    fn scripts_root(&self) -> PathBuf {
        self.scripts_dir
            .canonicalize()
            .unwrap_or_else(|_| self.scripts_dir.clone())
    }

    fn read_allowlist(&self) -> HashSet<String> {
        std::fs::read_to_string(&self.allowlist_file)
            .ok()
            .and_then(|t| serde_json::from_str::<Vec<String>>(&t).ok())
            .unwrap_or_default()
            .into_iter()
            .collect()
    }

    /// Returns the resolved path when it is inside scripts_dir or was opened explicitly.
    fn allowed(&self, path: &str) -> CoreResult<PathBuf> {
        let real = Self::resolve(path)?;
        if real.starts_with(self.scripts_root()) {
            return Ok(real);
        }
        if self
            .read_allowlist()
            .contains(&real.to_string_lossy().to_string())
        {
            return Ok(real);
        }
        Err(CoreError::Invalid(format!(
            "path is outside the scripts folder and was not opened explicitly: {path}"
        )))
    }

    // ---- index ----

    fn read_recent(&self) -> Vec<RecentEntry> {
        std::fs::read_to_string(&self.recent_file)
            .ok()
            .and_then(|t| serde_json::from_str(&t).ok())
            .unwrap_or_default()
    }

    fn write_recent(&self, entries: &[RecentEntry]) -> CoreResult<()> {
        atomic_write(&self.recent_file, &serde_json::to_vec(entries)?)
    }

    /// Records a write of `path`, keeping its connection binding unless a new one is given.
    fn touch(&self, path: &str, connection_id: Option<Option<String>>) -> CoreResult<RecentEntry> {
        let mut entries = self.read_recent();
        let last = entries.iter().map(|e| e.written_at_ms).max().unwrap_or(0);
        let now = Utc::now().timestamp_millis().max(last + 1);
        let existing = entries.iter().position(|e| e.path == path);
        let bound = match (&connection_id, existing) {
            (Some(c), _) => c.clone(),
            (None, Some(i)) => entries[i].connection_id.clone(),
            (None, None) => None,
        };
        let entry = RecentEntry {
            path: path.to_string(),
            connection_id: bound,
            database: existing.and_then(|i| entries[i].database.clone()),
            written_at_ms: now,
        };
        match existing {
            Some(i) => entries[i] = entry.clone(),
            None => entries.push(entry.clone()),
        }
        self.write_recent(&entries)?;
        Ok(entry)
    }

    /// Replaces the connection and database binding of `path` (the recent list is the record).
    fn bind(
        &self,
        path: &str,
        connection_id: Option<String>,
        database: Option<String>,
    ) -> CoreResult<RecentEntry> {
        let mut entry = self.touch(path, Some(connection_id))?;
        let mut entries = self.read_recent();
        if let Some(e) = entries.iter_mut().find(|e| e.path == path) {
            e.database = database.clone();
        }
        self.write_recent(&entries)?;
        entry.database = database;
        Ok(entry)
    }

    /// Remembers which connection and database a script runs against.
    pub fn set_script_context(
        &self,
        path: &str,
        connection_id: Option<String>,
        database: Option<String>,
    ) -> CoreResult<ScriptFile> {
        let _g = self.guard();
        self.allowed(path)?;
        let entry = self.bind(path, connection_id, database)?;
        Ok(Self::to_script(&entry))
    }

    fn to_script(entry: &RecentEntry) -> ScriptFile {
        let name = Path::new(&entry.path)
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_default();
        let modified_at = Utc
            .timestamp_millis_opt(entry.written_at_ms)
            .single()
            .unwrap_or_else(Utc::now)
            .to_rfc3339_opts(SecondsFormat::Millis, true);
        ScriptFile {
            path: entry.path.clone(),
            name,
            connection_id: entry.connection_id.clone(),
            database: entry.database.clone(),
            modified_at,
        }
    }

    // ---- operations ----

    pub fn list_recent(&self, limit: u32) -> CoreResult<Vec<ScriptFile>> {
        let _g = self.guard();
        let mut entries = self.read_recent();
        let before = entries.len();
        entries.retain(|e| Path::new(&e.path).is_file());
        if entries.len() != before {
            self.write_recent(&entries)?;
        }
        entries.sort_by_key(|e| std::cmp::Reverse(e.written_at_ms));
        Ok(entries
            .iter()
            .take(limit as usize)
            .map(Self::to_script)
            .collect())
    }

    /// Creates the next free `Script-N.sql` inside `folder` (a connection folder name).
    pub fn new_script(
        &self,
        folder: Option<&str>,
        connection_id: Option<String>,
        database: Option<String>,
    ) -> CoreResult<ScriptFile> {
        let _g = self.guard();
        let dir = self
            .scripts_dir
            .join(folder.map_or(UNBOUND.to_string(), safe_folder_name));
        std::fs::create_dir_all(&dir)?;
        // Numbers are unique across every connection folder, so two open tabs never share a name.
        let mut n = next_script_number(&self.scripts_dir);
        loop {
            let file = dir.join(format!("Script-{n}.sql"));
            match std::fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&file)
            {
                Ok(_) => {
                    let path = file.to_string_lossy().to_string();
                    let mut entry = self.touch(&path, Some(connection_id))?;
                    if database.is_some() {
                        entry = self.bind(&path, entry.connection_id.clone(), database)?;
                    }
                    return Ok(Self::to_script(&entry));
                }
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => n += 1,
                Err(e) => return Err(e.into()),
            }
        }
    }

    pub fn read_script(&self, path: &str) -> CoreResult<String> {
        let real = self.allowed(path)?;
        match std::fs::read_to_string(&real) {
            Ok(t) => Ok(t),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                Err(CoreError::NotFound(path.to_string()))
            }
            Err(e) => Err(e.into()),
        }
    }

    pub fn write_script(&self, path: &str, content: &str) -> CoreResult<ScriptFile> {
        let _g = self.guard();
        let real = self.allowed(path)?;
        atomic_write(&real, content.as_bytes())?;
        let entry = self.touch(path, None)?;
        Ok(Self::to_script(&entry))
    }

    pub fn rename_script(&self, path: &str, new_name: &str) -> CoreResult<ScriptFile> {
        let _g = self.guard();
        let real = self.allowed(path)?;
        let stem = new_name.trim();
        let stem = stem.strip_suffix(".sql").unwrap_or(stem);
        if stem.is_empty() || stem.contains(['/', '\\']) || stem.starts_with('.') {
            return Err(CoreError::Invalid(format!(
                "invalid script name: {new_name}"
            )));
        }
        let target = real.with_file_name(format!("{stem}.sql"));
        if target.exists() {
            return Err(CoreError::Invalid(format!("{stem}.sql already exists")));
        }
        std::fs::rename(&real, &target)?;
        let mut entries = self.read_recent();
        let target_s = target.to_string_lossy().to_string();
        if let Some(e) = entries.iter_mut().find(|e| e.path == path) {
            e.path = target_s.clone();
        }
        self.write_recent(&entries)?;
        let entry = entries
            .into_iter()
            .find(|e| e.path == target_s)
            .unwrap_or(RecentEntry {
                path: target_s,
                connection_id: None,
                database: None,
                written_at_ms: Utc::now().timestamp_millis(),
            });
        Ok(Self::to_script(&entry))
    }

    pub fn delete_script(&self, path: &str) -> CoreResult<()> {
        let _g = self.guard();
        let real = self.allowed(path)?;
        match std::fs::remove_file(&real) {
            Ok(()) => {}
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return Err(e.into()),
        }
        let mut entries = self.read_recent();
        entries.retain(|e| e.path != path);
        self.write_recent(&entries)
    }

    /// Allowlists a script the user picked in the native open dialog. The command layer calls this
    /// only with the dialog's result, never with a path that came from the webview.
    pub fn register_picked(&self, path: &str) -> CoreResult<ScriptFile> {
        let _g = self.guard();
        let real = Self::resolve(path)?;
        if !real.is_file() {
            return Err(CoreError::NotFound(path.to_string()));
        }
        let mut allow = self.read_allowlist();
        if allow.insert(real.to_string_lossy().to_string()) {
            let mut list: Vec<_> = allow.into_iter().collect();
            list.sort();
            atomic_write(&self.allowlist_file, &serde_json::to_vec(&list)?)?;
        }
        let entry = self.touch(path, None)?;
        Ok(Self::to_script(&entry))
    }

    // ---- exports ----

    fn export_entry(&self, id: &str) -> CoreResult<Arc<Mutex<ExportFile>>> {
        self.exports
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(id)
            .cloned()
            .ok_or_else(|| CoreError::NotFound(format!("export {id}")))
    }

    /// Opens (truncating) the destination chosen in the native save dialog and returns a handle.
    pub fn export_begin(&self, path: &str) -> CoreResult<ExportHandle> {
        let real = Self::resolve(path)?;
        if real.is_dir() {
            return Err(CoreError::Invalid(format!("{path} is a directory")));
        }
        let file = std::fs::File::create(&real)?;
        let id = uuid::Uuid::new_v4().to_string();
        self.exports
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(
                id.clone(),
                Arc::new(Mutex::new(ExportFile {
                    path: real.clone(),
                    file,
                })),
            );
        Ok(ExportHandle {
            id,
            path: real.to_string_lossy().to_string(),
        })
    }

    pub fn export_append(&self, id: &str, chunk: &str) -> CoreResult<()> {
        use std::io::Write;
        let entry = self.export_entry(id)?;
        let mut e = entry.lock().unwrap_or_else(|e| e.into_inner());
        Ok(e.file.write_all(chunk.as_bytes())?)
    }

    /// Flushes to disk and closes the handle.
    pub fn export_finish(&self, id: &str) -> CoreResult<()> {
        let entry = self.export_entry(id)?;
        self.exports
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(id);
        let e = entry.lock().unwrap_or_else(|e| e.into_inner());
        Ok(e.file.sync_all()?)
    }

    /// Closes the handle and deletes the partial file.
    pub fn export_abort(&self, id: &str) -> CoreResult<()> {
        let entry = self.export_entry(id)?;
        self.exports
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(id);
        let e = entry.lock().unwrap_or_else(|e| e.into_inner());
        match std::fs::remove_file(&e.path) {
            Ok(()) => Ok(()),
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(err) => Err(err.into()),
        }
    }

    pub fn load_workspace(&self) -> CoreResult<WorkspaceState> {
        let default = WorkspaceState {
            tabs: Vec::new(),
            active_tab: None,
            sidebar_width: 280,
            theme: "natidb-dark".to_string(),
        };
        match std::fs::read_to_string(&self.workspace_file) {
            Ok(text) => Ok(serde_json::from_str(&text).unwrap_or_else(|_| {
                // Keep the unreadable file for inspection and start clean.
                let _ = std::fs::rename(
                    &self.workspace_file,
                    self.workspace_file.with_extension("json.corrupt"),
                );
                default
            })),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(default),
            Err(e) => Err(e.into()),
        }
    }

    pub fn save_workspace(&self, state: &WorkspaceState) -> CoreResult<()> {
        let _g = self.guard();
        atomic_write(&self.workspace_file, &serde_json::to_vec_pretty(state)?)
    }
}

/// Highest existing `Script-N.sql` number in the scripts root and its connection folders, plus one.
fn next_script_number(root: &Path) -> u32 {
    let entries = |dir: &Path| {
        std::fs::read_dir(dir)
            .into_iter()
            .flatten()
            .flatten()
            .collect::<Vec<_>>()
    };
    let number = |e: &std::fs::DirEntry| {
        let name = e.file_name().to_string_lossy().to_string();
        name.strip_prefix("Script-")?
            .strip_suffix(".sql")?
            .parse::<u32>()
            .ok()
    };
    let mut max = 0;
    for e in entries(root) {
        if e.file_type().map(|t| t.is_dir()).unwrap_or(false) {
            max = entries(&e.path())
                .iter()
                .filter_map(number)
                .fold(max, u32::max);
        } else if let Some(n) = number(&e) {
            max = max.max(n);
        }
    }
    max + 1
}

/// Writes to a sibling temp file, then renames over the target.
fn atomic_write(path: &Path, bytes: &[u8]) -> CoreResult<()> {
    use std::io::Write;
    use std::sync::atomic::{AtomicU64, Ordering};
    static SEQ: AtomicU64 = AtomicU64::new(0);

    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_default();
    let tmp = path.with_file_name(format!(
        ".{name}.tmp-{}-{}",
        std::process::id(),
        SEQ.fetch_add(1, Ordering::Relaxed)
    ));
    let result = (|| -> std::io::Result<()> {
        let mut f = std::fs::File::create(&tmp)?;
        f.write_all(bytes)?;
        f.sync_all()?;
        std::fs::rename(&tmp, path)
    })();
    if result.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    Ok(result?)
}

/// Runs blocking file work off the async runtime threads.
async fn blocking<T: Send + 'static>(
    fs: &FileService,
    f: impl FnOnce(FileService) -> CoreResult<T> + Send + 'static,
) -> CoreResult<T> {
    let fs = fs.clone();
    tokio::task::spawn_blocking(move || f(fs))
        .await
        .map_err(|e| CoreError::Other(format!("file task failed: {e}")))?
}

impl Core {
    pub async fn list_recent_scripts(&self, limit: u32) -> CoreResult<Vec<ScriptFile>> {
        blocking(&self.files, move |fs| fs.list_recent(limit)).await
    }

    /// Creates scripts_dir/<conn-name>/Script-N.sql. An unknown connection falls back to its id.
    pub async fn new_script(&self, connection_id: Option<String>) -> CoreResult<ScriptFile> {
        self.new_script_in(connection_id, None).await
    }

    /// `new_script` bound to a database (MySQL/MariaDB) or schema (Postgres) as well.
    pub async fn new_script_in(
        &self,
        connection_id: Option<String>,
        database: Option<String>,
    ) -> CoreResult<ScriptFile> {
        let folder = match connection_id.clone() {
            Some(id) => Some(
                self.store
                    .run({
                        let id = id.clone();
                        move |s| s.get(&id)
                    })
                    .await
                    .map(|c| c.name)
                    .unwrap_or(id),
            ),
            None => None,
        };
        blocking(&self.files, move |fs| {
            fs.new_script(folder.as_deref(), connection_id, database)
        })
        .await
    }

    /// Stores the connection and database a script is bound to (recent list).
    pub async fn set_script_context(
        &self,
        path: &str,
        connection_id: Option<String>,
        database: Option<String>,
    ) -> CoreResult<ScriptFile> {
        let path = path.to_string();
        blocking(&self.files, move |fs| {
            fs.set_script_context(&path, connection_id, database)
        })
        .await
    }

    pub async fn read_script(&self, path: &str) -> CoreResult<String> {
        let path = path.to_string();
        blocking(&self.files, move |fs| fs.read_script(&path)).await
    }

    /// Atomic write (tmp + rename).
    pub async fn write_script(&self, path: &str, content: &str) -> CoreResult<ScriptFile> {
        let (path, content) = (path.to_string(), content.to_string());
        blocking(&self.files, move |fs| fs.write_script(&path, &content)).await
    }

    pub async fn rename_script(&self, path: &str, new_name: &str) -> CoreResult<ScriptFile> {
        let (path, name) = (path.to_string(), new_name.to_string());
        blocking(&self.files, move |fs| fs.rename_script(&path, &name)).await
    }

    pub async fn delete_script(&self, path: &str) -> CoreResult<()> {
        let path = path.to_string();
        blocking(&self.files, move |fs| fs.delete_script(&path)).await
    }

    /// Allowlists a file picked in the native open dialog so it can be read and written.
    pub async fn register_picked_script(&self, path: &str) -> CoreResult<ScriptFile> {
        let path = path.to_string();
        blocking(&self.files, move |fs| fs.register_picked(&path)).await
    }

    /// Starts an export to a path chosen in the native save dialog.
    pub async fn export_begin_at(&self, path: &str) -> CoreResult<ExportHandle> {
        let path = path.to_string();
        blocking(&self.files, move |fs| fs.export_begin(&path)).await
    }

    pub async fn export_append(&self, id: &str, chunk: &str) -> CoreResult<()> {
        let (id, chunk) = (id.to_string(), chunk.to_string());
        blocking(&self.files, move |fs| fs.export_append(&id, &chunk)).await
    }

    pub async fn export_finish(&self, id: &str) -> CoreResult<()> {
        let id = id.to_string();
        blocking(&self.files, move |fs| fs.export_finish(&id)).await
    }

    pub async fn export_abort(&self, id: &str) -> CoreResult<()> {
        let id = id.to_string();
        blocking(&self.files, move |fs| fs.export_abort(&id)).await
    }

    pub async fn load_workspace(&self) -> CoreResult<WorkspaceState> {
        blocking(&self.files, |fs| fs.load_workspace()).await
    }

    pub async fn save_workspace(&self, state: WorkspaceState) -> CoreResult<()> {
        blocking(&self.files, move |fs| fs.save_workspace(&state)).await
    }
}
