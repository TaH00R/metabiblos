use std::{
    collections::HashSet,
    fs::{self, File},
    io::Write,
    path::{Path, PathBuf},
};

use metabiblos_model::*;
use metabiblos_renderer::Theme;
use serde::{Deserialize, Serialize, de::DeserializeOwned};

use crate::StoreError;

const FORMAT_VERSION: u32 = 1;
/// Older revisions are removed as new ones are saved. The first (as imported) is always kept.
pub const KEEP_REVISIONS: usize = 50;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Manifest {
    pub format_version: u32,
    pub id: String,
    pub title: String,
    pub created_at: String,
    pub updated_at: String,
    pub current_revision: String,
    /// Oldest first.
    pub revisions: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Revision {
    pub id: String,
    pub parent: Option<String>,
    pub author: String,
    pub timestamp: String,
    pub reason: String,
    pub document_sha256: String,
    pub theme: Theme,
}

#[derive(Debug, Clone)]
pub struct Project {
    root: PathBuf,
}

/// Holds the project's advisory lock until dropped.
struct Lock(#[allow(dead_code)] File);

fn write_synced(path: &Path, bytes: &[u8]) -> Result<(), StoreError> {
    let mut file = File::create(path)?;
    file.write_all(bytes)?;
    file.sync_all()?;
    Ok(())
}

fn sync_dir(path: &Path) -> Result<(), StoreError> {
    #[cfg(unix)]
    File::open(path)?.sync_all()?;
    let _ = path;
    Ok(())
}

/// Replaces `path` so that readers and crashes see the old or the new content, never a mix.
fn write_atomic(path: &Path, bytes: &[u8]) -> Result<(), StoreError> {
    let temp = path.with_extension(format!("tmp-{}", new_id()));
    let result = write_synced(&temp, bytes).and_then(|()| Ok(fs::rename(&temp, path)?));
    if result.is_err() {
        let _ = fs::remove_file(&temp);
    }
    result?;
    path.parent().map_or(Ok(()), sync_dir)
}

fn read_json<T: DeserializeOwned>(path: &Path) -> Result<T, StoreError> {
    let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
    let bytes = fs::read(path).map_err(|e| match e.kind() {
        std::io::ErrorKind::NotFound => StoreError::Corrupt(format!("{name} is missing")),
        _ => e.into(),
    })?;
    serde_json::from_slice(&bytes).map_err(|_| StoreError::Corrupt(format!("{name} is not readable")))
}

fn to_json(value: &impl Serialize) -> Result<Vec<u8>, StoreError> {
    serde_json::to_vec_pretty(value).map_err(|e| StoreError::Corrupt(e.to_string()))
}

impl Project {
    /// Builds a project from converter output, then moves it into place in one step.
    pub fn create(
        root: &Path,
        book: &Book,
        converted: &Path,
        source: &Path,
        theme: Theme,
    ) -> Result<Self, StoreError> {
        if root.exists() {
            return Err(StoreError::Exists(root.display().to_string()));
        }
        let parent = match root.parent() {
            Some(p) if !p.as_os_str().is_empty() => p,
            _ => Path::new("."),
        };
        fs::create_dir_all(parent)?;
        let staging = parent.join(format!(".staging-{}", new_id()));
        let result = Self::stage(&staging, book, converted, source, theme)
            .and_then(|()| Ok(fs::rename(&staging, root)?))
            .and_then(|()| sync_dir(parent));
        if let Err(e) = result {
            let _ = fs::remove_dir_all(&staging);
            return Err(e);
        }
        Ok(Self { root: root.into() })
    }

    fn stage(
        dir: &Path,
        book: &Book,
        converted: &Path,
        source: &Path,
        theme: Theme,
    ) -> Result<(), StoreError> {
        check_document(book)?;
        for sub in ["assets", "source", "documents", "revisions"] {
            fs::create_dir_all(dir.join(sub))?;
        }
        for asset in &book.assets {
            let bytes = fs::read(converted.join(&asset.path))?;
            if sha256_hex(&bytes) != asset.sha256 {
                return Err(StoreError::Corrupt("a converted image does not match its hash".into()));
            }
            write_synced(&dir.join(&asset.path), &bytes)?;
        }
        if let Some(record) = book.sources.first() {
            let bytes = fs::read(source)?;
            if sha256_hex(&bytes) != record.sha256 {
                return Err(StoreError::Corrupt("the source file changed during import".into()));
            }
            write_synced(&dir.join("source").join(&record.sha256), &bytes)?;
        }
        let document = to_json(book)?;
        let hash = sha256_hex(&document);
        write_synced(&dir.join("documents").join(format!("{hash}.json")), &document)?;
        let revision = Revision {
            id: new_id(),
            parent: None,
            author: "importer".into(),
            timestamp: now_iso(),
            reason: "Imported".into(),
            document_sha256: hash,
            theme,
        };
        write_synced(&dir.join("revisions").join(format!("{}.json", revision.id)), &to_json(&revision)?)?;
        let manifest = Manifest {
            format_version: FORMAT_VERSION,
            id: book.id.clone(),
            title: book.metadata.title.clone(),
            created_at: revision.timestamp.clone(),
            updated_at: revision.timestamp,
            current_revision: revision.id.clone(),
            revisions: vec![revision.id],
        };
        write_synced(&dir.join("manifest.json"), &to_json(&manifest)?)
    }

    pub fn open(root: &Path) -> Result<Self, StoreError> {
        if !root.join("manifest.json").is_file() {
            return Err(StoreError::NotFound);
        }
        let project = Self { root: root.into() };
        project.manifest()?;
        Ok(project)
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn manifest(&self) -> Result<Manifest, StoreError> {
        let manifest: Manifest = read_json(&self.root.join("manifest.json"))?;
        if manifest.format_version != FORMAT_VERSION {
            return Err(StoreError::Corrupt(format!(
                "project format {} is not supported by this version",
                manifest.format_version
            )));
        }
        Ok(manifest)
    }

    pub fn revision(&self, id: &str) -> Result<Revision, StoreError> {
        if !is_valid_id(id) || !self.manifest()?.revisions.iter().any(|r| r == id) {
            return Err(StoreError::NotFound);
        }
        read_json(&self.root.join("revisions").join(format!("{id}.json")))
    }

    pub fn current(&self) -> Result<Revision, StoreError> {
        self.revision(&self.manifest()?.current_revision)
    }

    pub fn document(&self, revision: &Revision) -> Result<Book, StoreError> {
        let hash = &revision.document_sha256;
        let path = self.root.join("documents").join(format!("{hash}.json"));
        let bytes = fs::read(path).map_err(|_| StoreError::Corrupt("a document is missing".into()))?;
        if sha256_hex(&bytes) != *hash {
            return Err(StoreError::Corrupt("a document does not match its recorded hash".into()));
        }
        serde_json::from_slice(&bytes).map_err(|e| StoreError::Corrupt(e.to_string()))
    }

    pub fn read_asset(&self, asset: &Asset) -> std::io::Result<Vec<u8>> {
        // Descriptors come from validated documents, but never trust a path with the filesystem.
        let safe = extension_for(&asset.mime)
            .is_some_and(|ext| asset.path == format!("assets/{}.{ext}", asset.sha256))
            && asset.sha256.bytes().all(|b| b.is_ascii_hexdigit());
        if !safe {
            return Err(std::io::ErrorKind::InvalidInput.into());
        }
        fs::read(self.root.join(&asset.path))
    }

    fn lock(&self) -> Result<Lock, StoreError> {
        let file = File::options().create(true).truncate(false).write(true).open(self.root.join(".lock"))?;
        file.lock()?;
        Ok(Lock(file))
    }

    /// Saves a new revision if `expected` is still current. Whatever is `None` carries over.
    pub fn commit(
        &self,
        expected: &str,
        book: Option<&Book>,
        theme: Option<&Theme>,
        reason: &str,
    ) -> Result<Revision, StoreError> {
        let _lock = self.lock()?;
        let mut manifest = self.manifest()?;
        if manifest.current_revision != expected {
            return Err(StoreError::Stale { current: manifest.current_revision });
        }
        let parent = self.current()?;
        let mut document_sha256 = parent.document_sha256.clone();
        if let Some(book) = book {
            check_document(book)?;
            let before = self.document(&parent)?;
            if book.id != before.id || book.sources != before.sources || book.assets != before.assets {
                return Err(StoreError::Invalid(
                    "the book's identity, sources and images cannot be changed by an edit".into(),
                ));
            }
            let bytes = to_json(book)?;
            document_sha256 = sha256_hex(&bytes);
            let path = self.root.join("documents").join(format!("{document_sha256}.json"));
            if !path.exists() {
                write_atomic(&path, &bytes)?;
            }
            manifest.title = book.metadata.title.clone();
        }
        let theme = match theme {
            Some(theme) => {
                theme.validate().map_err(|e| StoreError::Invalid(e.to_string()))?;
                theme.clone()
            }
            None => parent.theme.clone(),
        };
        if document_sha256 == parent.document_sha256 && theme == parent.theme {
            return Ok(parent);
        }
        let revision = Revision {
            id: new_id(),
            parent: Some(parent.id),
            author: "local".into(),
            timestamp: now_iso(),
            reason: reason.into(),
            document_sha256,
            theme,
        };
        write_atomic(
            &self.root.join("revisions").join(format!("{}.json", revision.id)),
            &to_json(&revision)?,
        )?;
        manifest.revisions.push(revision.id.clone());
        if manifest.revisions.len() > KEEP_REVISIONS {
            let excess = manifest.revisions.len() - KEEP_REVISIONS;
            manifest.revisions.drain(1..=excess);
        }
        manifest.current_revision = revision.id.clone();
        manifest.updated_at = revision.timestamp.clone();
        write_atomic(&self.root.join("manifest.json"), &to_json(&manifest)?)?;
        self.collect_garbage(&manifest);
        Ok(revision)
    }

    /// Removes files the manifest no longer reaches, including leftovers of interrupted saves.
    /// Failure is harmless: the next save tries again.
    fn collect_garbage(&self, manifest: &Manifest) {
        let keep: HashSet<String> = manifest.revisions.iter().map(|r| format!("{r}.json")).collect();
        let mut documents = HashSet::new();
        for id in &manifest.revisions {
            match read_json::<Revision>(&self.root.join("revisions").join(format!("{id}.json"))) {
                Ok(r) => documents.insert(format!("{}.json", r.document_sha256)),
                // Without a full picture nothing is safe to delete.
                Err(_) => return,
            };
        }
        for entry in fs::read_dir(&self.root).into_iter().flatten().flatten() {
            if entry.file_name().to_string_lossy().starts_with("manifest.tmp-") {
                let _ = fs::remove_file(entry.path());
            }
        }
        for (dir, keep) in [("revisions", &keep), ("documents", &documents)] {
            for entry in fs::read_dir(self.root.join(dir)).into_iter().flatten().flatten() {
                if !keep.contains(entry.file_name().to_string_lossy().as_ref()) {
                    let _ = fs::remove_file(entry.path());
                }
            }
        }
    }
}

fn check_document(book: &Book) -> Result<(), StoreError> {
    match validate(book).first() {
        Some(issue) => Err(StoreError::Invalid(issue.to_string())),
        None => Ok(()),
    }
}
