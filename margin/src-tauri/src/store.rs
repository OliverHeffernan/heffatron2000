use crate::model::{AppState, Settings, Task};
use rusqlite::{params, Connection, OptionalExtension};
use std::path::Path;

pub struct Store {
    conn: Connection,
}
impl Store {
    pub fn open(path: &Path) -> Result<Self, String> {
        let conn = Connection::open(path).map_err(|e| e.to_string())?;
        conn.execute_batch("PRAGMA journal_mode=WAL; CREATE TABLE IF NOT EXISTS tasks (id TEXT PRIMARY KEY, body TEXT NOT NULL); CREATE TABLE IF NOT EXISTS settings (id INTEGER PRIMARY KEY CHECK(id=1), body TEXT NOT NULL);").map_err(|e| e.to_string())?;
        let store = Self { conn };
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
        for mut task in store.state()?.tasks {
            if ["running", "reviewing", "asking", "needsApproval"].contains(&task.status.as_str()) {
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
        Ok(Self { conn })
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
        let body: String = self
            .conn
            .query_row("SELECT body FROM tasks WHERE id=?1", [id], |r| r.get(0))
            .map_err(|_| "Task not found".to_string())?;
        serde_json::from_str(&body).map_err(|e| e.to_string())
    }
    pub fn save(&self, task: &Task) -> Result<(), String> {
        self.conn
            .execute(
                "INSERT OR REPLACE INTO tasks VALUES (?1, ?2)",
                params![
                    task.id,
                    serde_json::to_string(task).map_err(|e| e.to_string())?
                ],
            )
            .map_err(|e| e.to_string())?;
        Ok(())
    }
    pub fn state(&self) -> Result<AppState, String> {
        let mut statement = self
            .conn
            .prepare("SELECT body FROM tasks")
            .map_err(|e| e.to_string())?;
        let mut tasks = Vec::new();
        for row in statement
            .query_map([], |r| r.get::<_, String>(0))
            .map_err(|e| e.to_string())?
        {
            tasks.push(
                serde_json::from_str::<Task>(&row.map_err(|e| e.to_string())?)
                    .map_err(|e| e.to_string())?,
            );
        }
        tasks.sort_by(|a, b| b.created_at.cmp(&a.created_at));
        Ok(AppState {
            tasks,
            settings: self.settings()?,
        })
    }
}
