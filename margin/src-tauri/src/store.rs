use crate::model::{AppState, Settings, Task};
use rusqlite::{params, Connection, OptionalExtension};
use std::{cell::RefCell, collections::HashMap, path::Path};

/// Threads, saved as JSON. A thread's saved diffs (`snapshots`) and command records
/// (`evidence`) can be large and rarely change while it streams, so they are kept in
/// their own columns and rewritten only when they change. Rows from older versions have
/// them inside `body` instead, until they are next saved.
pub struct Store {
    conn: Connection,
    /// Whether `tasks` has the `snapshots` and `evidence` columns. A read-only store
    /// may open a database an older version made.
    split: bool,
    /// Threads as last read or saved, so a save does not parse its thread again and
    /// can tell which columns changed. Only this store writes the database while the
    /// app runs; the CLI opens it read-only.
    cache: RefCell<HashMap<String, Cached>>,
}
struct Cached {
    task: Task,
    /// Whether the row's own columns hold its snapshots and evidence.
    split: bool,
}
impl Store {
    pub fn open(path: &Path) -> Result<Self, String> {
        let conn = Connection::open(path).map_err(|e| e.to_string())?;
        conn.execute_batch("PRAGMA journal_mode=WAL; CREATE TABLE IF NOT EXISTS tasks (id TEXT PRIMARY KEY, body TEXT NOT NULL); CREATE TABLE IF NOT EXISTS settings (id INTEGER PRIMARY KEY CHECK(id=1), body TEXT NOT NULL);").map_err(|e| e.to_string())?;
        if !has_split_columns(&conn)? {
            conn.execute_batch(
                "ALTER TABLE tasks ADD COLUMN snapshots TEXT; ALTER TABLE tasks ADD COLUMN evidence TEXT;",
            )
            .map_err(|e| e.to_string())?;
        }
        let store = Self::new(conn, true);
        // Older tasks used the global model. Freeze that choice once when upgrading,
        // while leaving an explicit null (CLI default) on newer tasks untouched.
        let legacy_model = store
            .settings()?
            .model
            .map(|m| m.trim().to_owned())
            .filter(|m| !m.is_empty());
        store.conn.execute(
            "UPDATE tasks SET body = json_insert(body, '$.model', json(?1)) WHERE json_type(body, '$.model') IS NULL",
            [serde_json::to_string(&legacy_model).map_err(|e| e.to_string())?],
        ).map_err(|e| e.to_string())?;
        // Never replay a possibly side-effecting turn after a crash or app quit.
        // "reviewing" is the status older versions gave threads writing a change brief.
        // "asking" threads finished their turn with a question, so they keep waiting.
        let heff = store.task(crate::model::HEFF_ID).ok();
        for mut task in store.state()?.tasks.into_iter().chain(heff) {
            if ["running", "reviewing", "needsApproval"].contains(&task.status.as_str()) {
                task.status = "interrupted".into();
                task.approvals.clear();
                task.error = Some("The app closed while this task was active. Inspect its working folder before continuing; no request was replayed.".into());
                store.save(&task)?;
            }
        }
        Ok(store)
    }
    /// Reads the history without migrating it or interrupting active tasks, so it
    /// is safe to use while the app is running.
    pub fn open_read_only(path: &Path) -> Result<Self, String> {
        let conn = Connection::open_with_flags(path, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)
            .map_err(|e| e.to_string())?;
        let split = has_split_columns(&conn)?;
        Ok(Self::new(conn, split))
    }
    fn new(conn: Connection, split: bool) -> Self {
        Self {
            conn,
            split,
            cache: RefCell::new(HashMap::new()),
        }
    }
    /// The columns a thread is read from.
    fn columns(&self) -> &'static str {
        if self.split {
            "body, snapshots, evidence"
        } else {
            "body, NULL, NULL"
        }
    }
    pub fn settings(&self) -> Result<Settings, String> {
        let value: Option<String> = self
            .conn
            .query_row("SELECT body FROM settings WHERE id=1", [], |r| r.get(0))
            .optional()
            .map_err(|e| e.to_string())?;
        value
            .map(|v| serde_json::from_str(&v).map_err(|e| e.to_string()))
            .unwrap_or_else(|| Ok(Settings::default()))
    }
    pub fn save_settings(&self, settings: &Settings) -> Result<(), String> {
        self.conn
            .execute(
                "INSERT OR REPLACE INTO settings VALUES (1, ?1)",
                [serde_json::to_string(settings).map_err(|e| e.to_string())?],
            )
            .map_err(|e| e.to_string())?;
        Ok(())
    }
    pub fn task(&self, id: &str) -> Result<Task, String> {
        if let Some(cached) = self.cache.borrow().get(id) {
            return Ok(cached.task.clone());
        }
        let row: Row = self
            .conn
            .query_row(
                &format!("SELECT {} FROM tasks WHERE id=?1", self.columns()),
                [id],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .map_err(|_| "Task not found".to_string())?;
        let split = row.1.is_some() && row.2.is_some();
        let task = read(row)?;
        self.cache.borrow_mut().insert(
            id.into(),
            Cached {
                task: task.clone(),
                split,
            },
        );
        Ok(task)
    }
    pub fn save(&self, task: &Task) -> Result<(), String> {
        let mut cache = self.cache.borrow_mut();
        let previous = cache.get(&task.id).filter(|cached| cached.split);
        // Unchanged columns are left as they are (NULL keeps the saved value).
        let snapshots = match previous {
            Some(cached) if cached.task.snapshots == task.snapshots => None,
            _ => Some(json(&task.snapshots)?),
        };
        let evidence = match previous {
            Some(cached) if cached.task.evidence == task.evidence => None,
            _ => Some(json(&task.evidence)?),
        };
        // The body keeps empty lists, so older versions can still read the thread.
        let mut stored = task.clone();
        let history = (
            std::mem::take(&mut stored.snapshots),
            std::mem::take(&mut stored.evidence),
        );
        let body = json(&stored)?;
        (stored.snapshots, stored.evidence) = history;
        self.conn
            .execute(
                "INSERT INTO tasks (id, body, snapshots, evidence) VALUES (?1, ?2, ?3, ?4)
                 ON CONFLICT(id) DO UPDATE SET body = excluded.body,
                   snapshots = coalesce(excluded.snapshots, tasks.snapshots),
                   evidence = coalesce(excluded.evidence, tasks.evidence)",
                params![task.id, body, snapshots, evidence],
            )
            .map_err(|e| e.to_string())?;
        cache.insert(
            task.id.clone(),
            Cached {
                task: stored,
                split: true,
            },
        );
        Ok(())
    }
    pub fn state(&self) -> Result<AppState, String> {
        let mut statement = self
            .conn
            .prepare(&format!("SELECT {} FROM tasks", self.columns()))
            .map_err(|e| e.to_string())?;
        let mut tasks = Vec::new();
        for row in statement
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
            .map_err(|e| e.to_string())?
        {
            let task = read(row.map_err(|e| e.to_string())?)?;
            // Heff is never listed with the threads; it is read by its ID.
            if !task.is_heff() {
                tasks.push(task);
            }
        }
        tasks.sort_by(|a, b| b.created_at.cmp(&a.created_at));
        Ok(AppState {
            tasks,
            settings: self.settings()?,
        })
    }
}

/// A thread's row: its body, and its snapshots and evidence when saved apart from it.
type Row = (String, Option<String>, Option<String>);

fn read((body, snapshots, evidence): Row) -> Result<Task, String> {
    let mut task: Task = serde_json::from_str(&body).map_err(|e| e.to_string())?;
    if let Some(snapshots) = snapshots {
        task.snapshots = serde_json::from_str(&snapshots).map_err(|e| e.to_string())?;
    }
    if let Some(evidence) = evidence {
        task.evidence = serde_json::from_str(&evidence).map_err(|e| e.to_string())?;
    }
    Ok(task)
}

fn has_split_columns(conn: &Connection) -> Result<bool, String> {
    let mut statement = conn
        .prepare("SELECT name FROM pragma_table_info('tasks')")
        .map_err(|e| e.to_string())?;
    let names = statement
        .query_map([], |r| r.get::<_, String>(0))
        .map_err(|e| e.to_string())?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| e.to_string())?;
    Ok(["snapshots", "evidence"]
        .iter()
        .all(|column| names.iter().any(|name| name == column)))
}

fn json(value: &impl serde::Serialize) -> Result<String, String> {
    serde_json::to_string(value).map_err(|e| e.to_string())
}
