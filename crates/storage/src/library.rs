use std::{
    fs,
    path::{Path, PathBuf},
    sync::{Mutex, MutexGuard, PoisonError},
};

use metabiblos_model::*;
use metabiblos_renderer::Theme;
use rusqlite::{Connection, OptionalExtension, Row, params};
use serde::Serialize;

use crate::{Project, StoreError};

/// Projects under one data directory. The directories are the truth; SQLite is an index that is
/// rebuilt from them on every start.
pub struct Library {
    root: PathBuf,
    db: Mutex<Connection>,
    /// Keeps a second server from sharing the directory.
    _lock: fs::File,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectSummary {
    pub id: String,
    pub title: String,
    pub authors: String,
    pub source_kind: String,
    pub chapters: u32,
    pub warnings: u32,
    pub revision: String,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct JobRecord {
    pub id: String,
    pub kind: String,
    pub state: String,
    pub project_id: Option<String>,
    pub error_code: Option<String>,
    pub error_message: Option<String>,
}

impl Library {
    pub fn open(root: &Path) -> Result<Self, StoreError> {
        for dir in ["projects", "exports", "tmp"] {
            fs::create_dir_all(root.join(dir))?;
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(root, fs::Permissions::from_mode(0o700))?;
        }
        let lock = fs::File::options().create(true).truncate(false).write(true).open(root.join(".lock"))?;
        lock.try_lock().map_err(|_| {
            StoreError::Io(std::io::Error::other("another METABIBLOS server is using this data directory"))
        })?;
        let db = Connection::open(root.join("library.sqlite"))?;
        db.execute_batch(
            "PRAGMA journal_mode=WAL;
             CREATE TABLE IF NOT EXISTS projects(
               id TEXT PRIMARY KEY, title TEXT NOT NULL, authors TEXT NOT NULL, source_kind TEXT NOT NULL,
               chapters INTEGER NOT NULL, warnings INTEGER NOT NULL, revision TEXT NOT NULL,
               created_at TEXT NOT NULL, updated_at TEXT NOT NULL);
             CREATE TABLE IF NOT EXISTS jobs(
               id TEXT PRIMARY KEY, kind TEXT NOT NULL, state TEXT NOT NULL, project_id TEXT,
               error_code TEXT, error_message TEXT, created_at TEXT NOT NULL);",
        )?;
        let library = Self { root: root.into(), db: Mutex::new(db), _lock: lock };
        library.recover()?;
        Ok(library)
    }

    /// Clears leftovers of a crash or shutdown and rebuilds the index.
    fn recover(&self) -> Result<(), StoreError> {
        for dir in ["exports", "tmp"] {
            for entry in fs::read_dir(self.root.join(dir))?.flatten() {
                let is_dir = entry.file_type()?.is_dir();
                if is_dir { fs::remove_dir_all(entry.path())? } else { fs::remove_file(entry.path())? }
            }
        }
        self.db().execute("DELETE FROM projects", [])?;
        self.db().execute(
            "UPDATE jobs SET state='failed', error_code='INTERRUPTED',
               error_message='The server stopped before this finished. Please try again.'
             WHERE state IN ('queued','running')",
            [],
        )?;
        self.db().execute(
            "DELETE FROM jobs WHERE id NOT IN (SELECT id FROM jobs ORDER BY created_at DESC LIMIT 200)",
            [],
        )?;
        for entry in fs::read_dir(self.root.join("projects"))?.flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            if name.starts_with(".staging-") || name.starts_with(".deleted-") {
                let _ = fs::remove_dir_all(entry.path());
            } else if let Ok(project) = Project::open(&entry.path()) {
                // A damaged project is left on disk but not listed.
                let _ = self.index(&project);
            }
        }
        Ok(())
    }

    fn db(&self) -> MutexGuard<'_, Connection> {
        self.db.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn tmp(&self) -> PathBuf {
        self.root.join("tmp")
    }

    pub fn exports(&self) -> PathBuf {
        self.root.join("exports")
    }

    pub fn add(
        &self,
        book: &Book,
        converted: &Path,
        source: &Path,
        theme: Theme,
    ) -> Result<Project, StoreError> {
        let project =
            Project::create(&self.root.join("projects").join(&book.id), book, converted, source, theme)?;
        self.index(&project)?;
        Ok(project)
    }

    pub fn project(&self, id: &str) -> Result<Project, StoreError> {
        if !is_valid_id(id) {
            return Err(StoreError::NotFound);
        }
        Project::open(&self.root.join("projects").join(id))
    }

    /// Refreshes the index entry after a commit.
    pub fn index(&self, project: &Project) -> Result<(), StoreError> {
        let manifest = project.manifest()?;
        let book = project.document(&project.current()?)?;
        let kind = book.sources.first().and_then(|s| serde_json::to_value(s.kind).ok());
        let warnings = book.diagnostics.iter().filter(|d| d.severity >= Severity::Warning).count();
        self.db().execute(
            "INSERT OR REPLACE INTO projects VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9)",
            params![
                manifest.id,
                manifest.title,
                book.metadata.authors.join(", "),
                kind.as_ref().and_then(|k| k.as_str()).unwrap_or_default(),
                book.chapters.len() as u32,
                warnings as u32,
                manifest.current_revision,
                manifest.created_at,
                manifest.updated_at
            ],
        )?;
        Ok(())
    }

    /// Most recently changed first, with the total count.
    pub fn list(&self, limit: u32, offset: u32) -> Result<(Vec<ProjectSummary>, u32), StoreError> {
        let db = self.db();
        let total = db.query_row("SELECT count(*) FROM projects", [], |r| r.get(0))?;
        let mut query =
            db.prepare("SELECT * FROM projects ORDER BY updated_at DESC, id LIMIT ?1 OFFSET ?2")?;
        let rows = query.query_map(params![limit, offset], |r| {
            Ok(ProjectSummary {
                id: r.get(0)?,
                title: r.get(1)?,
                authors: r.get(2)?,
                source_kind: r.get(3)?,
                chapters: r.get(4)?,
                warnings: r.get(5)?,
                revision: r.get(6)?,
                created_at: r.get(7)?,
                updated_at: r.get(8)?,
            })
        })?;
        Ok((rows.collect::<Result<_, _>>()?, total))
    }

    /// Removes a project with its source, images and revisions. There is no undo.
    pub fn delete(&self, id: &str) -> Result<(), StoreError> {
        let project = self.project(id)?;
        let trash = self.root.join("projects").join(format!(".deleted-{}", new_id()));
        fs::rename(project.root(), &trash)?;
        self.db().execute("DELETE FROM projects WHERE id=?1", [id])?;
        // If this is interrupted, the next start finishes it.
        fs::remove_dir_all(trash)?;
        Ok(())
    }

    pub fn save_job(&self, job: &JobRecord) -> Result<(), StoreError> {
        self.db().execute(
            "INSERT INTO jobs VALUES(?1,?2,?3,?4,?5,?6,?7) ON CONFLICT(id) DO UPDATE SET
               state=?3, project_id=?4, error_code=?5, error_message=?6",
            params![
                job.id,
                job.kind,
                job.state,
                job.project_id,
                job.error_code,
                job.error_message,
                now_iso()
            ],
        )?;
        Ok(())
    }

    pub fn job(&self, id: &str) -> Result<JobRecord, StoreError> {
        let read = |r: &Row| {
            Ok(JobRecord {
                id: r.get(0)?,
                kind: r.get(1)?,
                state: r.get(2)?,
                project_id: r.get(3)?,
                error_code: r.get(4)?,
                error_message: r.get(5)?,
            })
        };
        self.db()
            .query_row("SELECT * FROM jobs WHERE id=?1", [id], read)
            .optional()?
            .ok_or(StoreError::NotFound)
    }
}
