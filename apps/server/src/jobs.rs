use std::{
    collections::HashMap,
    path::PathBuf,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
};

use axum::http::StatusCode;
use metabiblos_core::{FailureKind, import};
use metabiblos_model::{Diagnostic, new_id};
use metabiblos_renderer::{Format, Theme, export, file_name, theme};
use serde::Serialize;
use tokio::sync::Semaphore;

use crate::{
    Shared,
    error::{ApiError, ApiResult},
    lock,
    session::Open,
};

const WORKERS: usize = 2;
const MAX_ACTIVE: usize = 16;
const KEEP_EXPORTS: usize = 20;
const KEEP_JOBS: usize = 200;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum State {
    Queued,
    Running,
    Succeeded,
    Failed,
    Canceled,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct JobError {
    pub code: String,
    pub message: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Artifact {
    pub export_id: String,
    pub filename: String,
    pub size: u64,
    #[serde(skip)]
    pub path: PathBuf,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Job {
    pub id: String,
    pub kind: &'static str,
    pub state: State,
    pub phase: String,
    pub progress: f32,
    pub project_id: Option<String>,
    pub diagnostics: Vec<Diagnostic>,
    pub artifact: Option<Artifact>,
    pub error: Option<JobError>,
    #[serde(skip)]
    cancel: Arc<AtomicBool>,
    #[serde(skip)]
    order: u64,
}

pub(crate) struct Jobs {
    all: Mutex<(u64, HashMap<String, Job>)>,
    slots: Arc<Semaphore>,
}

impl Default for Jobs {
    fn default() -> Self {
        Self { all: Mutex::default(), slots: Arc::new(Semaphore::new(WORKERS)) }
    }
}

struct Failure {
    error: JobError,
    canceled: bool,
}

impl From<ApiError> for Failure {
    fn from(e: ApiError) -> Self {
        Self { error: JobError { code: e.code, message: e.message }, canceled: false }
    }
}

impl Jobs {
    pub fn get(&self, id: &str) -> Option<Job> {
        lock(&self.all).1.get(id).cloned()
    }

    fn update(&self, id: &str, change: impl FnOnce(&mut Job)) {
        if let Some(job) = lock(&self.all).1.get_mut(id) {
            change(job);
        }
    }

    /// Reserves a queue place, or refuses when too much is already waiting.
    pub fn start(&self, kind: &'static str, project_id: Option<String>) -> ApiResult<Job> {
        let mut all = lock(&self.all);
        let active = all.1.values().filter(|j| matches!(j.state, State::Queued | State::Running)).count();
        if active >= MAX_ACTIVE {
            let message = "Too many jobs are waiting. Try again when some have finished.";
            return Err(ApiError::new(StatusCode::TOO_MANY_REQUESTS, "QUEUE_FULL", message).retryable());
        }
        all.0 += 1;
        let job = Job {
            id: new_id(),
            kind,
            state: State::Queued,
            phase: "queued".into(),
            progress: 0.0,
            project_id,
            diagnostics: vec![],
            artifact: None,
            error: None,
            cancel: Arc::default(),
            order: all.0,
        };
        if all.1.len() >= KEEP_JOBS {
            let done = |j: &&Job| !matches!(j.state, State::Queued | State::Running) && j.artifact.is_none();
            if let Some(id) = all.1.values().filter(done).min_by_key(|j| j.order).map(|j| j.id.clone()) {
                all.1.remove(&id);
            }
        }
        all.1.insert(job.id.clone(), job.clone());
        Ok(job)
    }

    /// Drops a job that never got as far as running, such as a refused upload.
    pub fn forget(&self, id: &str) {
        lock(&self.all).1.remove(id);
    }

    pub fn cancel(&self, id: &str) -> Option<Job> {
        let job = self.get(id)?;
        job.cancel.store(true, Ordering::Relaxed);
        Some(job)
    }

    pub fn cancel_all(&self) {
        lock(&self.all).1.values().for_each(|j| j.cancel.store(true, Ordering::Relaxed));
    }

    /// Stops a closed book's jobs and returns its artifacts for removal.
    pub fn detach_project(&self, project: &str) -> Vec<PathBuf> {
        let mut all = lock(&self.all);
        let jobs = all.1.values_mut().filter(|j| j.project_id.as_deref() == Some(project));
        jobs.filter_map(|j| {
            j.cancel.store(true, Ordering::Relaxed);
            j.artifact.take().map(|a| a.path)
        })
        .collect()
    }

    fn expire_exports(&self) -> Vec<PathBuf> {
        let mut all = lock(&self.all);
        let mut held: Vec<&mut Job> = all.1.values_mut().filter(|j| j.artifact.is_some()).collect();
        held.sort_by_key(|j| std::cmp::Reverse(j.order));
        held.into_iter().skip(KEEP_EXPORTS).filter_map(|j| j.artifact.take().map(|a| a.path)).collect()
    }
}

/// Runs `work` on a blocking thread once a slot is free.
fn run(app: Shared, job: Job, work: impl FnOnce(&Shared, &Job) -> Result<(), Failure> + Send + 'static) {
    tokio::spawn(async move {
        let slots = app.jobs.slots.clone();
        let _slot = slots.acquire_owned().await;
        let done = tokio::task::spawn_blocking(move || {
            let started = std::time::Instant::now();
            app.jobs.update(&job.id, |j| (j.state, j.phase) = (State::Running, "starting".into()));
            let result = work(&app, &job);
            app.jobs.update(&job.id, |j| match &result {
                Ok(()) => (j.state, j.phase, j.progress) = (State::Succeeded, "done".into(), 1.0),
                Err(f) => {
                    j.state = if f.canceled { State::Canceled } else { State::Failed };
                    j.phase = "stopped".into();
                    j.error = Some(f.error.clone());
                }
            });
            let outcome = result.map_or_else(|f| f.error.code, |()| "ok".into());
            eprintln!(
                "{}",
                serde_json::json!({"level": "info", "job": job.id, "kind": job.kind, "outcome": outcome,
                    "ms": started.elapsed().as_millis() as u64})
            );
        });
        if let Err(e) = done.await {
            eprintln!("{}", serde_json::json!({"level": "error", "message": e.to_string()}));
        }
    });
}

/// Converts `dir/input` and opens the result. `dir` is removed if that fails.
pub(crate) fn start_import(app: Shared, job: Job, dir: PathBuf, filename: String) {
    run(app, job, move |app, job| {
        let result = import_job(app, job, &dir, &filename);
        if result.is_err() {
            let _ = std::fs::remove_dir_all(&dir);
        }
        result
    });
}

fn import_job(app: &Shared, job: &Job, dir: &std::path::Path, filename: &str) -> Result<(), Failure> {
    let (input, out) = (dir.join("input"), dir.join("out"));
    std::fs::create_dir(&out).map_err(ApiError::internal)?;
    let mut progress = |phase: &str, fraction: f32| {
        app.jobs.update(&job.id, |j| (j.phase, j.progress) = (phase.into(), fraction));
    };
    let book =
        import(&app.import, &input, filename, &out, &job.cancel, &mut progress).map_err(|e| Failure {
            canceled: e.kind == FailureKind::Canceled,
            error: JobError { code: e.code, message: e.message },
        })?;
    let paper = theme("paper").ok_or_else(|| ApiError::internal("missing default theme"))?;
    // The uploaded file is not needed again.
    let _ = std::fs::remove_file(&input);
    let (id, diagnostics) = (book.id.clone(), book.diagnostics.clone());
    for closed in app.session.add(book, paper, dir.into()) {
        for path in app.jobs.detach_project(&closed) {
            let _ = std::fs::remove_file(path);
        }
    }
    app.jobs.update(&job.id, |j| {
        j.project_id = Some(id);
        j.diagnostics = diagnostics;
    });
    Ok(())
}

pub(crate) struct ExportRequest {
    pub open: Open,
    pub format: Format,
    pub theme: Option<Theme>,
}

pub(crate) fn start_export(app: Shared, job: Job, request: ExportRequest) {
    run(app, job, move |app, job| {
        let canceled = || Failure {
            canceled: true,
            error: JobError { code: "CANCELED".into(), message: "The export was canceled.".into() },
        };
        app.jobs.update(&job.id, |j| (j.phase, j.progress) = ("render".into(), 0.2));
        let open = &request.open;
        if job.cancel.load(Ordering::Relaxed) {
            return Err(canceled());
        }
        let theme = request.theme.as_ref().unwrap_or(&open.theme);
        let read = open.pictures.open().map_err(ApiError::internal)?;
        let bytes = export(&open.book, theme, request.format, &read).map_err(ApiError::from)?;
        app.jobs.update(&job.id, |j| (j.phase, j.progress) = ("write".into(), 0.9));
        let path = app.session.exports().join(format!("{}.{}", job.id, request.format.extension()));
        let partial = path.with_extension("partial");
        std::fs::write(&partial, &bytes)
            .and_then(|()| std::fs::rename(&partial, &path))
            .map_err(ApiError::internal)?;
        app.jobs.update(&job.id, |j| {
            j.artifact = Some(Artifact {
                export_id: j.id.clone(),
                filename: file_name(&open.book, request.format),
                size: bytes.len() as u64,
                path: path.clone(),
            });
        });
        // Checked last so that closing the book mid-export cannot leave its text behind.
        if job.cancel.load(Ordering::Relaxed) {
            app.jobs.update(&job.id, |j| j.artifact = None);
            let _ = std::fs::remove_file(&path);
            return Err(canceled());
        }
        for old in app.jobs.expire_exports() {
            let _ = std::fs::remove_file(old);
        }
        Ok(())
    });
}
