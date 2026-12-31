//! Single-user HTTP server for the Studio. Loopback only: there is no account system, so exposing
//! it to a network would expose every open book. Books are open until the server stops; nothing is kept.

mod api;
mod error;
mod guard;
mod jobs;
mod session;
mod studio;

use std::{
    collections::VecDeque,
    net::SocketAddr,
    path::PathBuf,
    sync::{Arc, Mutex, MutexGuard, PoisonError},
    time::Duration,
};

use metabiblos_core::ImportOptions;

pub struct Config {
    pub bind: SocketAddr,
    /// Folder for this session's temporary files.
    pub temp_dir: PathBuf,
    /// Built Studio files.
    pub studio_dir: PathBuf,
    pub import: ImportOptions,
    /// Per-launch secret; whoever knows it can use the open books.
    pub token: String,
}

pub(crate) struct App {
    pub session: session::Session,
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
    pub html: String,
    pub open: session::Open,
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
    let session = session::Session::start(&config.temp_dir)
        .map_err(|e| format!("Could not create a temporary folder: {e}"))?;
    let listener = tokio::net::TcpListener::bind(config.bind)
        .await
        .map_err(|e| format!("Could not listen on {}: {e}", config.bind))?;
    let address = listener.local_addr().map_err(|e| e.to_string())?;
    let app = Arc::new(App {
        session,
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
