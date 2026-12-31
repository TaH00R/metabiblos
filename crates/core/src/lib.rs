//! Runs parsers in a disposable subprocess with hard limits, for both the CLI and the server.

use std::{
    cell::RefCell,
    collections::HashMap,
    fs::File,
    io::{BufRead, BufReader, BufWriter, ErrorKind, Read, Seek, SeekFrom, Write},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    time::{Duration, Instant},
};

use metabiblos_model::{Asset, Book, validate};
use metabiblos_parsers::{AssetResolver, Limits, ParseError, ParseRequest, parse};
use serde::{Deserialize, Serialize};

/// First argument that turns the `metabiblos` executable into a worker.
pub const WORKER_ARG: &str = "__worker";

const PICTURES: &str = "pictures.bin";

#[derive(Debug, Clone)]
pub struct ImportOptions {
    /// Executable that understands [`WORKER_ARG`].
    pub worker: PathBuf,
    pub timeout: Duration,
    pub memory_bytes: u64,
    /// Directory relative images may be read from; `None` disables them.
    pub image_root: Option<PathBuf>,
}

impl ImportOptions {
    pub fn new(worker: PathBuf) -> Self {
        Self { worker, timeout: Duration::from_secs(60), memory_bytes: 1 << 30, image_root: None }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FailureKind {
    /// The file itself is the problem.
    Input,
    Processing,
    Canceled,
}

#[derive(Debug, Clone, thiserror::Error)]
#[error("{message}")]
pub struct ImportError {
    pub code: String,
    pub message: String,
    pub kind: FailureKind,
}

impl ImportError {
    fn processing(code: &str, message: impl Into<String>) -> Self {
        Self { code: code.into(), message: message.into(), kind: FailureKind::Processing }
    }
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
enum Message {
    Progress { phase: String, fraction: f32 },
    Failed { code: String, message: String },
    Done,
}

/// Converts `input` into `out/document.json` and the file behind [`Pictures`]. `out` must exist and be empty.
/// Blocks until the worker finishes, fails, times out or `cancel` is set; the worker is always
/// gone when this returns.
pub fn import(
    options: &ImportOptions,
    input: &Path,
    filename: &str,
    out: &Path,
    cancel: &Arc<AtomicBool>,
    on_progress: &mut dyn FnMut(&str, f32),
) -> Result<Book, ImportError> {
    let absolute = |p: &Path| {
        std::path::absolute(p).map_err(|e| ImportError::processing("WORKER_FAILED", e.to_string()))
    };
    let mut command = Command::new(&options.worker);
    command
        .arg(WORKER_ARG)
        .arg(absolute(input)?)
        .arg(absolute(out)?)
        .arg(options.memory_bytes.to_string())
        .arg(options.timeout.as_secs().max(1).to_string())
        .arg(filename)
        .args(options.image_root.as_deref().map(absolute).transpose()?)
        .env_clear()
        .current_dir(out)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    let mut child = command.spawn().map_err(|e| {
        ImportError::processing("WORKER_FAILED", format!("The import worker did not start: {e}"))
    })?;
    let (send, receive) = mpsc::channel();
    let reader = child.stdout.take().map(|stdout| {
        std::thread::spawn(move || {
            for line in BufReader::new(stdout).lines().map_while(Result::ok) {
                if let Ok(message) = serde_json::from_str::<Message>(&line)
                    && send.send(message).is_err()
                {
                    break;
                }
            }
        })
    });
    let deadline = Instant::now() + options.timeout;
    let outcome = loop {
        if cancel.load(Ordering::Relaxed) {
            break Err(ImportError {
                code: "CANCELED".into(),
                message: "The import was canceled.".into(),
                kind: FailureKind::Canceled,
            });
        }
        if Instant::now() >= deadline {
            break Err(ImportError::processing(
                "IMPORT_TIMEOUT",
                format!("The file took longer than {} seconds to convert.", options.timeout.as_secs()),
            ));
        }
        match receive.recv_timeout(Duration::from_millis(40)) {
            Ok(Message::Progress { phase, fraction }) => on_progress(&phase, fraction),
            Ok(Message::Failed { code, message }) => {
                break Err(ImportError { code, message, kind: FailureKind::Input });
            }
            Ok(Message::Done) => break Ok(()),
            Err(mpsc::RecvTimeoutError::Timeout) => {}
            Err(mpsc::RecvTimeoutError::Disconnected) => {
                break Err(ImportError::processing(
                    "WORKER_CRASHED",
                    "The converter ran out of memory or crashed on this file.",
                ));
            }
        }
    };
    let _ = child.kill();
    let _ = child.wait();
    if let Some(reader) = reader {
        let _ = reader.join();
    }
    outcome?;
    // The worker handled hostile input, so its output is checked again on this side.
    let bytes = std::fs::read(out.join("document.json"))
        .map_err(|_| ImportError::processing("WORKER_FAILED", "The converter produced no document."))?;
    let book: Book = serde_json::from_slice(&bytes).map_err(|_| {
        ImportError::processing("INVALID_MODEL", "The converter produced an invalid document.")
    })?;
    if let Some(issue) = validate(&book).first() {
        return Err(ImportError::processing("INVALID_MODEL", issue.to_string()));
    }
    Ok(book)
}

/// The pictures of one import. They share a single file, one after another in the order of the book's
/// list: hundreds of small files are slow to write, read and delete, above all on Windows.
pub struct Pictures {
    file: PathBuf,
    /// Start and length by asset path.
    places: HashMap<String, (u64, u64)>,
}

impl Pictures {
    /// Describes what `import` wrote to `out`.
    pub fn new(out: &Path, book: &Book) -> Self {
        let mut at = 0u64;
        let mut places = HashMap::new();
        for asset in &book.assets {
            places.insert(asset.path.clone(), (at, asset.size));
            at = at.saturating_add(asset.size);
        }
        Self { file: out.join(PICTURES), places }
    }

    /// Opens the file once for any number of reads.
    pub fn open(&self) -> std::io::Result<impl Fn(&Asset) -> std::io::Result<Vec<u8>> + '_> {
        let file = RefCell::new(File::open(&self.file)?);
        let length = file.borrow().metadata()?.len();
        Ok(move |asset: &Asset| {
            let (at, size) = *self.places.get(&asset.path).ok_or(ErrorKind::NotFound)?;
            // Sizes come from the worker, which handled hostile input.
            if at.saturating_add(size) > length {
                return Err(ErrorKind::UnexpectedEof.into());
            }
            let mut file = file.borrow_mut();
            file.seek(SeekFrom::Start(at))?;
            let mut bytes = vec![0; size as usize];
            file.read_exact(&mut bytes)?;
            Ok(bytes)
        })
    }
}

struct DirectoryImages(PathBuf);

impl AssetResolver for DirectoryImages {
    fn load(&self, relative: &str, max_bytes: u64) -> Result<Vec<u8>, String> {
        let root = self.0.canonicalize().map_err(|_| "its folder is not readable")?;
        let path = root.join(relative).canonicalize().map_err(|_| "file not found")?;
        if !path.starts_with(&root) {
            return Err("it is outside the document's folder".into());
        }
        let meta = path.metadata().map_err(|_| "file not readable")?;
        if !meta.is_file() || meta.len() > max_bytes {
            return Err("it is not a file or is too large".into());
        }
        std::fs::read(path).map_err(|_| "file not readable".into())
    }
}

fn say(message: &Message) {
    let mut out = std::io::stdout().lock();
    if let Ok(line) = serde_json::to_string(message) {
        let _ = writeln!(out, "{line}");
        let _ = out.flush();
    }
}

/// Entry point of the worker process. `args` are those after [`WORKER_ARG`].
pub fn worker_main(args: &[String]) -> i32 {
    // Parser panics are caught and reported; the default hook would print book text.
    std::panic::set_hook(Box::new(|_| {}));
    let result = std::panic::catch_unwind(|| work(args));
    let message = match result {
        Ok(Ok(())) => Message::Done,
        Ok(Err(e)) => Message::Failed { code: e.code.into(), message: e.message },
        Err(_) => Message::Failed {
            code: "PARSER_FAILURE".into(),
            message: "The converter could not process this file.".into(),
        },
    };
    say(&message);
    i32::from(!matches!(message, Message::Done))
}

fn work(args: &[String]) -> Result<(), ParseError> {
    let internal = |m: &str| ParseError::new("WORKER_FAILED", m);
    let [input, out, memory, seconds, filename, rest @ ..] = args else {
        return Err(internal("bad worker arguments"));
    };
    let seconds = seconds.parse().unwrap_or(60);
    restrict(memory.parse().unwrap_or(1 << 30), seconds)?;
    let limits = Limits { time: Duration::from_secs(seconds), ..Limits::default() };
    let size = std::fs::metadata(input).map_err(|_| internal("The file is not readable."))?.len();
    if size > limits.input_bytes {
        return Err(ParseError::new(
            "INPUT_TOO_LARGE",
            format!("The file is larger than the {} MiB limit.", limits.input_bytes >> 20),
        ));
    }
    let bytes = std::fs::read(input).map_err(|_| internal("The file is not readable."))?;
    let images = rest.first().map(|root| DirectoryImages(root.into()));
    let request = ParseRequest {
        bytes: &bytes,
        filename,
        limits,
        resolver: images.as_ref().map(|i| i as &dyn AssetResolver),
    };
    let output =
        parse(&request, &mut |phase, fraction| say(&Message::Progress { phase: phase.into(), fraction }))?;
    let out = Path::new(out);
    let write = || -> std::io::Result<()> {
        let mut pictures = BufWriter::new(File::create(out.join(PICTURES))?);
        for (_, bytes) in &output.assets {
            pictures.write_all(bytes)?;
        }
        pictures.flush()?;
        std::fs::write(out.join("document.json"), serde_json::to_vec(&output.book)?)
    };
    write().map_err(|_| internal("The converted book could not be written to disk."))
}

/// Applies resource limits, and drops network access where the kernel lets an ordinary user do so.
fn restrict(memory: u64, seconds: u64) -> Result<(), ParseError> {
    #[cfg(target_os = "linux")]
    {
        use rustix::process::{Resource, Rlimit, setrlimit};
        let set = |resource, value| {
            setrlimit(resource, Rlimit { current: Some(value), maximum: Some(value) })
                .map_err(|_| ParseError::new("WORKER_FAILED", "Resource limits could not be applied."))
        };
        set(Resource::As, memory)?;
        // Counted over all threads, so that using several does not shorten the time allowed.
        set(Resource::Cpu, seconds.saturating_mul(metabiblos_parsers::MAX_THREADS as u64))?;
        set(Resource::Fsize, 1 << 30)?;
        set(Resource::Core, 0)?;
        drop_network();
    }
    #[cfg(not(target_os = "linux"))]
    let _ = (memory, seconds);
    Ok(())
}

/// Best effort: some distributions disable unprivileged user namespaces. The parsers contain no
/// networking code either way.
#[cfg(target_os = "linux")]
#[allow(unsafe_code)]
fn drop_network() {
    use rustix::thread::{UnshareFlags, unshare_unsafe};
    // SAFETY: the worker is still single-threaded and holds no shared file-descriptor table.
    let _ = unsafe { unshare_unsafe(UnshareFlags::NEWUSER | UnshareFlags::NEWNET) };
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pictures_are_found_in_the_shared_file() {
        let asset = |name: &str, size| Asset {
            id: name.into(),
            sha256: name.into(),
            mime: "image/png".into(),
            size,
            path: name.into(),
            width: None,
            height: None,
        };
        let assets = vec![asset("a", 3), asset("b", 2), asset("lies about its size", u64::MAX)];
        let book = Book {
            schema_version: String::new(),
            id: String::new(),
            metadata: Default::default(),
            sources: vec![],
            chapters: vec![],
            assets,
            diagnostics: vec![],
        };
        let out = tempfile::tempdir().unwrap();
        std::fs::write(out.path().join(PICTURES), b"onetwo").unwrap();
        let pictures = Pictures::new(out.path(), &book);
        let read = pictures.open().unwrap();
        assert_eq!(read(&book.assets[1]).unwrap(), b"tw");
        assert_eq!(read(&book.assets[0]).unwrap(), b"one");
        assert!(read(&book.assets[2]).is_err() && read(&asset("unknown", 1)).is_err());
    }
}
