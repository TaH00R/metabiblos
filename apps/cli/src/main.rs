use std::{
    io::Write,
    net::SocketAddr,
    path::{Path, PathBuf},
    process::ExitCode,
    sync::Arc,
    time::Duration,
};

use clap::{Args, Parser, Subcommand, ValueEnum};
use metabiblos_core::{FailureKind, ImportOptions, Pictures, WORKER_ARG, import, worker_main};
use metabiblos_model::{Book, Severity, new_id, walk_blocks};
use metabiblos_renderer::{AssetReader, Format, Theme, export, theme, themes};
use metabiblos_storage::{Project, StoreError};

/// Turn books you have the right to use into responsive, offline-ready websites.
#[derive(Parser)]
#[command(name = "metabiblos", version)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Convert a file into an editable project directory
    Import {
        file: PathBuf,
        /// Project directory to create
        #[arg(long)]
        project: PathBuf,
        #[command(flatten)]
        limits: LimitArgs,
    },
    /// Check a project's files and document rules
    Validate { project: PathBuf },
    /// Show what a project contains
    Inspect {
        project: PathBuf,
        /// Print the full document as JSON
        #[arg(long)]
        json: bool,
    },
    /// Write a project as a web page or site
    Export {
        project: PathBuf,
        #[command(flatten)]
        output: OutputArgs,
    },
    /// Convert a file straight to a web page or site
    Convert {
        file: PathBuf,
        #[command(flatten)]
        output: OutputArgs,
        #[command(flatten)]
        limits: LimitArgs,
    },
    /// List the built-in themes
    Themes,
    /// Run the Studio on this computer
    Serve {
        #[arg(long, default_value = "127.0.0.1:8080")]
        bind: SocketAddr,
        /// Built Studio files [default: beside the program, or apps/studio/dist]
        #[arg(long, env = "METABIBLOS_STUDIO_DIR")]
        studio_dir: Option<PathBuf>,
        #[command(flatten)]
        limits: LimitArgs,
    },
}

#[derive(Args)]
struct OutputArgs {
    #[arg(long, value_enum, default_value = "html")]
    format: FormatArg,
    /// Theme name; defaults to the project's own theme, or paper
    #[arg(long)]
    theme: Option<String>,
    #[arg(long)]
    out: PathBuf,
}

#[derive(Args)]
struct LimitArgs {
    /// Seconds a conversion may take
    #[arg(long, default_value_t = 60, value_parser = clap::value_parser!(u64).range(1..=3600))]
    timeout: u64,
}

#[derive(Clone, Copy, ValueEnum)]
enum FormatArg {
    /// One self-contained HTML file
    Html,
    /// A ZIP with one page per chapter
    Site,
}

struct Failure(u8, String);

const BAD_ARGUMENTS: u8 = 2;
const BAD_INPUT: u8 = 3;
const PROCESSING: u8 = 4;
const EXPORT: u8 = 5;

impl From<StoreError> for Failure {
    fn from(e: StoreError) -> Self {
        let code = match e {
            StoreError::Exists(_) => BAD_ARGUMENTS,
            StoreError::NotFound | StoreError::Corrupt(_) | StoreError::Invalid(_) => BAD_INPUT,
            _ => PROCESSING,
        };
        Self(code, e.to_string())
    }
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().collect();
    if args.get(1).is_some_and(|a| a == WORKER_ARG) {
        return ExitCode::from(worker_main(&args[2..]) as u8);
    }
    match run(Cli::parse().command) {
        Ok(()) => ExitCode::SUCCESS,
        Err(Failure(code, message)) => {
            eprintln!("error: {message}");
            ExitCode::from(code)
        }
    }
}

fn run(command: Command) -> Result<(), Failure> {
    match command {
        Command::Import { file, project, limits } => {
            if project.exists() {
                return Err(Failure(BAD_ARGUMENTS, format!("{} already exists", project.display())));
            }
            let book = import_to(&file, &project, &limits)?;
            println!(
                "Imported \"{}\" ({} chapters) into {}",
                book.metadata.title,
                book.chapters.len(),
                project.display()
            );
            Ok(())
        }
        Command::Validate { project } => {
            let project = Project::open(&project)?;
            let revision = project.current()?;
            let book = project.document(&revision)?;
            if let Some(issue) = metabiblos_model::validate(&book).first() {
                return Err(Failure(BAD_INPUT, issue.to_string()));
            }
            for asset in &book.assets {
                let bytes = project
                    .read_asset(asset)
                    .map_err(|_| Failure(BAD_INPUT, format!("image {} is missing", asset.path)))?;
                if metabiblos_model::sha256_hex(&bytes) != asset.sha256 {
                    return Err(Failure(BAD_INPUT, format!("image {} is damaged", asset.path)));
                }
            }
            println!("Valid: revision {}", revision.id);
            Ok(())
        }
        Command::Inspect { project, json } => {
            let project = Project::open(&project)?;
            let revision = project.current()?;
            let book = project.document(&revision)?;
            if json {
                let text =
                    serde_json::to_string_pretty(&book).map_err(|e| Failure(PROCESSING, e.to_string()))?;
                // A closed pipe (such as `| head`) is not an error.
                let _ = writeln!(std::io::stdout(), "{text}");
                return Ok(());
            }
            println!(
                "{}\nTheme: {}\nImages: {}",
                book.metadata.title,
                revision.theme.name,
                book.assets.len()
            );
            for (i, chapter) in book.chapters.iter().enumerate() {
                let mut blocks = 0;
                walk_blocks(&chapter.blocks, &mut |_| blocks += 1);
                println!("{:>4}. {} ({blocks} blocks)", i + 1, chapter.title);
            }
            print_diagnostics(&book);
            Ok(())
        }
        Command::Export { project, output } => write_export(&Project::open(&project)?, &output),
        Command::Convert { file, output, limits } => {
            find_theme(&output)?;
            let (temp, book) = convert(&file, &limits)?;
            let pictures = Pictures::new(temp.path(), &book);
            let read = pictures.open().map_err(|e| Failure(PROCESSING, e.to_string()))?;
            write_book(&book, &default_theme()?, &output, &read)
        }
        Command::Themes => {
            for theme in themes() {
                println!("{}", theme.id);
            }
            Ok(())
        }
        Command::Serve { bind, studio_dir, limits } => serve(bind, studio_dir, &limits),
    }
}

fn options(limits: &LimitArgs) -> Result<ImportOptions, Failure> {
    let worker = std::env::current_exe().map_err(|e| Failure(PROCESSING, e.to_string()))?;
    Ok(ImportOptions { timeout: Duration::from_secs(limits.timeout), ..ImportOptions::new(worker) })
}

/// Runs the converter. The folder holds the pictures and disappears when dropped.
fn convert(file: &Path, limits: &LimitArgs) -> Result<(tempfile::TempDir, Book), Failure> {
    if !file.is_file() {
        return Err(Failure(BAD_ARGUMENTS, format!("{} is not a file", file.display())));
    }
    let filename = file.file_name().unwrap_or_default().to_string_lossy();
    let folder = match file.parent() {
        Some(p) if !p.as_os_str().is_empty() => p,
        _ => Path::new("."),
    };
    let options = ImportOptions { image_root: Some(folder.into()), ..options(limits)? };
    let temp = tempfile::tempdir().map_err(|e| Failure(PROCESSING, e.to_string()))?;
    let book =
        import(&options, file, &filename, temp.path(), &Arc::default(), &mut |_, _| {}).map_err(|e| {
            let code = if e.kind == FailureKind::Input { BAD_INPUT } else { PROCESSING };
            Failure(code, format!("{} [{}]", e.message, e.code))
        })?;
    print_diagnostics(&book);
    Ok((temp, book))
}

fn import_to(file: &Path, target: &Path, limits: &LimitArgs) -> Result<Book, Failure> {
    let (temp, book) = convert(file, limits)?;
    let pictures = Pictures::new(temp.path(), &book);
    let read = pictures.open().map_err(|e| Failure(PROCESSING, e.to_string()))?;
    Project::create(target, &book, &read, file, default_theme()?)?;
    Ok(book)
}

fn default_theme() -> Result<Theme, Failure> {
    theme("paper").ok_or_else(|| Failure(PROCESSING, "missing default theme".into()))
}

fn print_diagnostics(book: &Book) {
    for d in &book.diagnostics {
        let level = match d.severity {
            Severity::Info => "note",
            Severity::Warning => "warning",
            Severity::Error => "error",
        };
        eprintln!("{level}: {} [{}]", d.message, d.code);
        if let Some(s) = &d.suggestion {
            eprintln!("  {s}");
        }
    }
}

fn find_theme(output: &OutputArgs) -> Result<Option<Theme>, Failure> {
    let Some(name) = &output.theme else { return Ok(None) };
    theme(name).map(Some).ok_or_else(|| {
        let names: Vec<String> = themes().into_iter().map(|t| t.id).collect();
        Failure(BAD_ARGUMENTS, format!("unknown theme {name:?}; choose one of {}", names.join(", ")))
    })
}

fn write_export(project: &Project, output: &OutputArgs) -> Result<(), Failure> {
    let revision = project.current()?;
    write_book(&project.document(&revision)?, &revision.theme, output, &|a| project.read_asset(a))
}

fn write_book(book: &Book, default: &Theme, output: &OutputArgs, read: &AssetReader) -> Result<(), Failure> {
    let chosen = find_theme(output)?;
    let format = match output.format {
        FormatArg::Html => Format::Html,
        FormatArg::Site => Format::Site,
    };
    let failed = |m: String| Failure(EXPORT, m);
    let bytes =
        export(book, chosen.as_ref().unwrap_or(default), format, read).map_err(|e| failed(e.to_string()))?;
    let folder = match output.out.parent() {
        Some(p) if !p.as_os_str().is_empty() => p,
        _ => Path::new("."),
    };
    // Written beside the target and renamed, so a failure never leaves half a file.
    let mut file = tempfile::Builder::new()
        .prefix(".metabiblos-")
        .tempfile_in(folder)
        .map_err(|e| failed(format!("cannot write to {}: {e}", folder.display())))?;
    file.write_all(&bytes).map_err(|e| failed(e.to_string()))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = file.as_file().set_permissions(std::fs::Permissions::from_mode(0o644));
    }
    file.persist(&output.out).map_err(|e| failed(e.to_string()))?;
    println!("Wrote {} ({} KiB)", output.out.display(), bytes.len().div_ceil(1024));
    Ok(())
}

/// Resolves on Ctrl+C and, on Unix, when asked to stop or when the terminal closes, so that open books
/// are always deleted.
async fn stop_signal() {
    #[cfg(unix)]
    {
        use tokio::signal::unix::{SignalKind, signal};
        if let (Ok(mut stop), Ok(mut closed)) =
            (signal(SignalKind::terminate()), signal(SignalKind::hangup()))
        {
            tokio::select! {
                _ = tokio::signal::ctrl_c() => {}
                _ = stop.recv() => {}
                _ = closed.recv() => {}
            }
            return;
        }
    }
    let _ = tokio::signal::ctrl_c().await;
}

fn serve(bind: SocketAddr, studio: Option<PathBuf>, limits: &LimitArgs) -> Result<(), Failure> {
    let beside = std::env::current_exe().ok().and_then(|p| Some(p.parent()?.join("studio")));
    let studio_dir = studio
        .or_else(|| beside.filter(|p| p.join("index.html").is_file()))
        .unwrap_or_else(|| "apps/studio/dist".into());
    if !studio_dir.join("index.html").is_file() {
        eprintln!("warning: the Studio is not built. Run: cd apps/studio && npm ci && npm run build");
    }
    // For automated tests only; normal launches always use a fresh random key.
    let token = std::env::var("METABIBLOS_TOKEN").ok().filter(|t| t.len() >= 16);
    let token = token.unwrap_or_else(|| format!("{}{}", new_id(), new_id()).replace('-', ""));
    let config = metabiblos_server::Config {
        bind,
        temp_dir: std::env::temp_dir(),
        studio_dir,
        import: options(limits)?,
        token: token.clone(),
    };
    let runtime = tokio::runtime::Runtime::new().map_err(|e| Failure(PROCESSING, e.to_string()))?;
    let ready = |address| {
        println!(
            "METABIBLOS Studio is running. Open this private link:\n\n  http://{address}/?key={token}\n\nBooks stay open until you press Ctrl+C. Download what you want to keep."
        );
    };
    let result = runtime.block_on(metabiblos_server::serve(config, ready, stop_signal()));
    runtime.shutdown_timeout(Duration::from_secs(3));
    result.map_err(|e| Failure(PROCESSING, e))
}
