//! Books opened since the server started. Edits are kept in memory and converted files in a private
//! temporary folder; both are gone when the server stops.

use std::{
    collections::HashMap,
    fs,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
};

use metabiblos_core::Pictures;
use metabiblos_model::{Book, new_id, validate};
use metabiblos_renderer::Theme;

use crate::{
    error::{ApiError, ApiResult},
    lock,
};

/// Opening more closes the one unused for longest.
const KEEP_BOOKS: usize = 20;
const PREFIX: &str = "metabiblos-session-";

/// One state of an open book. Changing it makes a new one, so readers never see a mix.
#[derive(Clone)]
pub(crate) struct Open {
    pub revision: String,
    pub book: Arc<Book>,
    pub theme: Theme,
    pub pictures: Arc<Pictures>,
    /// Holds the converter's output in `out`.
    dir: PathBuf,
}

#[derive(Default)]
struct Books {
    uses: u64,
    /// With the count of uses at the last use.
    open: HashMap<String, (u64, Open)>,
}

pub(crate) struct Session {
    root: PathBuf,
    books: Mutex<Books>,
    /// Shows other servers that the folder is in use.
    lock: Option<fs::File>,
}

impl Session {
    /// Starts empty, and clears what a killed server left behind.
    pub fn start(parent: &Path) -> std::io::Result<Self> {
        for entry in fs::read_dir(parent)?.flatten() {
            let ours = entry.file_name().to_string_lossy().starts_with(PREFIX);
            if ours && entry.file_type().is_ok_and(|t| t.is_dir()) && abandoned(&entry.path()) {
                let _ = fs::remove_dir_all(entry.path());
            }
        }
        let root = parent.join(format!("{PREFIX}{}", new_id()));
        fs::create_dir(&root)?;
        #[cfg(unix)]
        fs::set_permissions(&root, std::os::unix::fs::PermissionsExt::from_mode(0o700))?;
        let lock = fs::File::create(root.join(".lock"))?;
        lock.lock()?;
        fs::create_dir(root.join("exports"))?;
        Ok(Self { root, books: Mutex::default(), lock: Some(lock) })
    }

    /// A folder for one import. It belongs to the book once `add` succeeds.
    pub fn folder(&self, id: &str) -> PathBuf {
        self.root.join(id)
    }

    pub fn exports(&self) -> PathBuf {
        self.root.join("exports")
    }

    /// Takes over a converted book whose files are in `dir`. Returns the books closed to make room.
    pub fn add(&self, book: Book, theme: Theme, dir: PathBuf) -> Vec<String> {
        let mut books = lock(&self.books);
        books.uses += 1;
        let used = books.uses;
        let pictures = Arc::new(Pictures::new(&dir.join("out"), &book));
        books.open.insert(
            book.id.clone(),
            (used, Open { revision: new_id(), book: Arc::new(book), theme, pictures, dir }),
        );
        let mut closed = vec![];
        while books.open.len() > KEEP_BOOKS {
            let Some(oldest) = books.open.iter().min_by_key(|(_, b)| b.0).map(|(id, _)| id.clone()) else {
                break;
            };
            if let Some((_, open)) = books.open.remove(&oldest) {
                let _ = fs::remove_dir_all(open.dir);
            }
            closed.push(oldest);
        }
        closed
    }

    pub fn get(&self, id: &str) -> ApiResult<Open> {
        let mut books = lock(&self.books);
        books.uses += 1;
        let now = books.uses;
        let (used, open) = books.open.get_mut(id).ok_or_else(ApiError::closed)?;
        *used = now;
        Ok(open.clone())
    }

    /// ID and title of the open books, the last used first.
    pub fn list(&self) -> Vec<(String, String)> {
        let books = lock(&self.books);
        let mut open: Vec<_> = books.open.iter().collect();
        open.sort_by_key(|(_, (used, _))| std::cmp::Reverse(*used));
        open.into_iter().map(|(id, (_, open))| (id.clone(), open.book.metadata.title.clone())).collect()
    }

    /// Changes a book if `expected` is still its revision. Whatever is `None` stays as it is.
    pub fn change(
        &self,
        id: &str,
        expected: &str,
        book: Option<Book>,
        theme: Option<Theme>,
    ) -> ApiResult<String> {
        // The slow checks run before the lock is taken.
        if let Some(issue) = book.as_ref().and_then(|b| validate(b).into_iter().next()) {
            return Err(ApiError::invalid(format!("The document is not valid: {issue}")));
        }
        if let Some(theme) = &theme {
            theme.validate()?;
        }
        let mut books = lock(&self.books);
        let (_, open) = books.open.get_mut(id).ok_or_else(ApiError::closed)?;
        if open.revision != expected {
            return Err(ApiError::stale());
        }
        if let Some(book) = book {
            if book.id != open.book.id || book.sources != open.book.sources || book.assets != open.book.assets
            {
                return Err(ApiError::invalid(
                    "The book's identity, sources and images cannot be changed by an edit.",
                ));
            }
            open.book = Arc::new(book);
        }
        if let Some(theme) = theme {
            open.theme = theme;
        }
        open.revision = new_id();
        Ok(open.revision.clone())
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        // Windows does not delete a file that is still open.
        self.lock = None;
        let _ = fs::remove_dir_all(&self.root);
    }
}

/// A running server holds the lock. A folder without one is only just being made.
fn abandoned(dir: &Path) -> bool {
    fs::File::options().write(true).open(dir.join(".lock")).is_ok_and(|f| f.try_lock().is_ok())
}

#[cfg(test)]
mod tests {
    use super::*;
    use metabiblos_model::{Chapter, Metadata, SCHEMA_VERSION};
    use metabiblos_renderer::theme;

    fn book(title: &str) -> Book {
        Book {
            schema_version: SCHEMA_VERSION.into(),
            id: new_id(),
            metadata: Metadata { title: title.into(), language: "en".into(), ..Default::default() },
            sources: vec![],
            chapters: vec![Chapter::new(new_id(), "One", vec![])],
            assets: vec![],
            diagnostics: vec![],
        }
    }

    fn open(session: &Session, title: &str) -> (String, Vec<String>) {
        let book = book(title);
        let (id, dir) = (book.id.clone(), session.folder(&book.id));
        fs::create_dir(&dir).unwrap();
        let closed = session.add(book, theme("paper").unwrap(), dir);
        (id, closed)
    }

    #[test]
    fn stale_and_invalid_changes_do_nothing() {
        let temp = tempfile::tempdir().unwrap();
        let session = Session::start(temp.path()).unwrap();
        let (id, _) = open(&session, "First");
        let first = session.get(&id).unwrap();
        let mut book = (*first.book).clone();
        book.metadata.title = "Second".into();
        let second = session.change(&id, &first.revision, Some(book.clone()), None).unwrap();
        let code = |r: ApiResult<String>| r.unwrap_err().code;
        assert_eq!(code(session.change(&id, &first.revision, Some(book.clone()), None)), "STALE_REVISION");
        let empty = Book { chapters: vec![], ..book.clone() };
        assert_eq!(code(session.change(&id, &second, Some(empty), None)), "INVALID_MODEL");
        let other = Book { id: new_id(), ..book };
        assert_eq!(code(session.change(&id, &second, Some(other), None)), "INVALID_MODEL");
        let now = session.get(&id).unwrap();
        assert_eq!((now.revision, now.book.metadata.title.as_str()), (second, "Second"));
        assert_eq!(code(session.change("nothing", "x", None, None)), "BOOK_CLOSED");
    }

    #[test]
    fn the_book_unused_longest_is_closed_with_its_files() {
        let temp = tempfile::tempdir().unwrap();
        let session = Session::start(temp.path()).unwrap();
        let ids: Vec<String> = (0..KEEP_BOOKS).map(|i| open(&session, &i.to_string()).0).collect();
        session.get(&ids[0]).unwrap();
        assert_eq!(open(&session, "one more").1, [ids[1].clone()]);
        assert!(session.get(&ids[0]).is_ok() && session.get(&ids[1]).is_err());
        assert!(!session.folder(&ids[1]).exists());
        let listed = session.list();
        assert_eq!((listed.len(), &listed[0].0, listed[1].1.as_str()), (KEEP_BOOKS, &ids[0], "one more"));
    }

    #[test]
    fn nothing_is_left_after_a_stop_or_a_crash() {
        let temp = tempfile::tempdir().unwrap();
        let crashed = temp.path().join(format!("{PREFIX}old"));
        fs::create_dir(&crashed).unwrap();
        fs::write(crashed.join(".lock"), b"").unwrap();
        let running = Session::start(temp.path()).unwrap();
        assert!(!crashed.exists());
        drop(Session::start(temp.path()).unwrap());
        assert!(running.exports().exists(), "another server's folder is left alone");
        drop(running);
        assert_eq!(fs::read_dir(temp.path()).unwrap().count(), 0);
    }
}
