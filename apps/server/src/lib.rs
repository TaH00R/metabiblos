//! Single-user HTTP server for the Studio. Loopback only: there is no account system, so exposing
//! it to a network would expose every book.

mod api;
mod error;
mod guard;
mod jobs;
mod studio;

use std::{
    collections::VecDeque,
    net::SocketAddr,
    path::PathBuf,
    sync::{Arc, Mutex, MutexGuard, PoisonError},
    time::Duration,
};

use metabiblos_core::ImportOptions;
use metabiblos_storage::Library;

pub struct Config {
    pub bind: SocketAddr,
    pub data_dir: PathBuf,
    /// Built Studio files.
    pub studio_dir: PathBuf,
    pub import: ImportOptions,
    /// Per-launch secret; whoever knows it can use the library.
    pub token: String,
}

pub(crate) struct App {
    pub library: Library,
    pub import: ImportOptions,
    pub studio_dir: PathBuf,
    pub token: String,
    pub port: u16,
    pub jobs: jobs::Jobs,
    /// Rendered previews, newest last.
    pub previews: Mutex<VecDeque<Preview>>,
}

/// A rendered book, kept until newer ones push it out.
pub(crate) struct Preview {
    pub id: String,
    pub project: String,
    pub html: String,
    pub assets: Vec<metabiblos_model::Asset>,
}

pub(crate) type Shared = Arc<App>;

pub(crate) fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Serves until `shutdown` resolves. `ready` receives the address actually bound.
pub async fn serve(
    config: Config,
    ready: impl FnOnce(SocketAddr),
    shutdown: impl Future<Output = ()> + Send + 'static,
) -> Result<(), String> {
    if !config.bind.ip().is_loopback() {
        return Err("METABIBLOS has no user accounts yet, so it only listens on 127.0.0.1 or ::1.".into());
    }
    let data_dir = config.data_dir.clone();
    let library = tokio::task::spawn_blocking(move || Library::open(&data_dir))
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| format!("Could not open the library: {e}"))?;
    let listener = tokio::net::TcpListener::bind(config.bind)
        .await
        .map_err(|e| format!("Could not listen on {}: {e}", config.bind))?;
    let address = listener.local_addr().map_err(|e| e.to_string())?;
    let app = Arc::new(App {
        library,
        import: config.import,
        studio_dir: config.studio_dir,
        token: config.token,
        port: address.port(),
        jobs: jobs::Jobs::default(),
        previews: Mutex::default(),
    });
    let router = api::router(app.clone());
    let (stop, mut stopped) = tokio::sync::watch::channel(false);
    let stopping = app.clone();
    let server = axum::serve(listener, router).with_graceful_shutdown(async move {
        shutdown.await;
        stopping.jobs.cancel_all();
        let _ = stop.send(true);
    });
    ready(address);
    let server = async { server.await.map_err(|e| e.to_string()) };
    let deadline = async {
        // Idle keep-alive connections must not hold the process open.
        let _ = stopped.changed().await;
        tokio::time::sleep(Duration::from_secs(2)).await;
    };
    tokio::select! {
        result = server => result,
        () = deadline => Ok(()),
    }
}
