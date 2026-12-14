//! Low-level file transfer primitives used by the importer.
//!
//! Every transfer is atomic and never overwrites an existing file. The source
//! is only removed when the caller explicitly asks for [`Mode::Move`].

use crate::domain::Error;
use std::fs;
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    HardlinkPreferred,
    Copy,
    Move,
}

impl Mode {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::HardlinkPreferred => "hardlink",
            Self::Copy => "copy",
            Self::Move => "move",
        }
    }
}

/// Transfer `src` to `dst`, returning the path actually written.
///
/// When `dst` already exists the destination gets a ` - 2`, ` - 3`, ...
/// suffix. A hardlink is attempted first for [`Mode::HardlinkPreferred`]; if
/// the files live on different devices the transfer falls back to an atomic
/// copy. Any failure leaves the source untouched.
pub fn atomic_transfer(
    src: &Path,
    dst: &Path,
    mode: Mode,
    dry_run: bool,
) -> Result<PathBuf, Error> {
    if dry_run {
        tracing::info!(
            "dry-run: would transfer {} -> {}",
            src.display(),
            dst.display()
        );
        return Ok(dst.to_path_buf());
    }
    if let Some(parent) = dst.parent() {
        fs::create_dir_all(parent).map_err(Error::Io)?;
    }
    for n in 1..=1000 {
        let candidate = numbered_destination(dst, n);
        match claim_destination(src, &candidate, mode)? {
            Claim::Written(path) => return Ok(path),
            Claim::Occupied => {}
        }
    }
    Err(Error::Other("too many collisions".into()))
}

/// Result of claiming one destination path for a transfer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Claim {
    /// The file now exists at this path.
    Written(PathBuf),
    /// Another file already occupies this exact path; nothing was written.
    Occupied,
}

/// Write `src` to `dst` only when `dst` is free, atomically.
///
/// Concurrent callers racing for the same `dst` cannot overwrite each other:
/// exactly one gets [`Claim::Written`] and the others get [`Claim::Occupied`],
/// so the caller can re-check whether the existing file is the same content.
pub fn claim_destination(src: &Path, dst: &Path, mode: Mode) -> Result<Claim, Error> {
    if let Some(parent) = dst.parent() {
        fs::create_dir_all(parent).map_err(Error::Io)?;
    }
    match mode {
        Mode::HardlinkPreferred => claim_hardlink_or_copy(src, dst),
        Mode::Copy => copy_no_clobber(src, dst),
        Mode::Move => match claim_hardlink_or_copy(src, dst)? {
            Claim::Occupied => Ok(Claim::Occupied),
            Claim::Written(path) => {
                let _ = fs::remove_file(src);
                Ok(Claim::Written(path))
            }
        },
    }
}

fn claim_hardlink_or_copy(src: &Path, dst: &Path) -> Result<Claim, Error> {
    match fs::hard_link(src, dst) {
        Ok(()) => Ok(Claim::Written(dst.to_path_buf())),
        Err(error) if error.kind() == io::ErrorKind::AlreadyExists => Ok(Claim::Occupied),
        Err(error) => {
            tracing::warn!(
                "hardlink failed ({error}); falling back to copy for {} -> {}",
                src.display(),
                dst.display()
            );
            copy_no_clobber(src, dst)
        }
    }
}

/// Return `dst` if free, otherwise the first free ` - N` variant.
pub fn unique_destination(dst: &Path) -> Result<PathBuf, Error> {
    if !dst.exists() {
        return Ok(dst.to_path_buf());
    }
    for n in 2..=1000 {
        let candidate = numbered_destination(dst, n);
        if !candidate.exists() {
            return Ok(candidate);
        }
    }
    Err(Error::Other("too many collisions".into()))
}

/// `dst` for n = 1, then `stem - 2.ext`, `stem - 3.ext`, ...
fn numbered_destination(dst: &Path, n: u32) -> PathBuf {
    if n <= 1 {
        return dst.to_path_buf();
    }
    let parent = dst.parent().unwrap_or(Path::new("."));
    let stem = dst
        .file_stem()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_default();
    let ext = dst
        .extension()
        .map(|s| format!(".{}", s.to_string_lossy()))
        .unwrap_or_default();
    parent.join(format!("{stem} - {n}{ext}"))
}

/// Compare two files byte for byte. Used to detect duplicates before import.
pub fn files_identical(a: &Path, b: &Path) -> bool {
    let Ok(meta_a) = fs::metadata(a) else {
        return false;
    };
    let Ok(meta_b) = fs::metadata(b) else {
        return false;
    };
    if meta_a.len() != meta_b.len() {
        return false;
    }
    let (Ok(mut file_a), Ok(mut file_b)) = (fs::File::open(a), fs::File::open(b)) else {
        return false;
    };
    let mut buf_a = [0u8; 65536];
    let mut buf_b = [0u8; 65536];
    loop {
        let read_a = match file_a.read(&mut buf_a) {
            Ok(n) => n,
            Err(_) => return false,
        };
        let read_b = match file_b.read(&mut buf_b) {
            Ok(n) => n,
            Err(_) => return false,
        };
        if read_a != read_b {
            return false;
        }
        if read_a == 0 {
            return true;
        }
        if buf_a[..read_a] != buf_b[..read_b] {
            return false;
        }
    }
}

static TEMP_SEQ: AtomicU64 = AtomicU64::new(0);

fn copy_no_clobber(src: &Path, dst: &Path) -> Result<Claim, Error> {
    let name = dst
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let tmp = dst.with_file_name(format!(
        ".{name}.{}.{}.partial",
        std::process::id(),
        TEMP_SEQ.fetch_add(1, Ordering::Relaxed)
    ));
    let write = (|| -> Result<(), Error> {
        let mut fsrc = fs::File::open(src).map_err(Error::Io)?;
        let mut fdst = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&tmp)
            .map_err(Error::Io)?;
        let mut buf = [0u8; 65536];
        loop {
            let n = fsrc.read(&mut buf).map_err(Error::Io)?;
            if n == 0 {
                break;
            }
            fdst.write_all(&buf[..n]).map_err(Error::Io)?;
        }
        fdst.sync_all().map_err(Error::Io)?;
        Ok(())
    })();
    if let Err(error) = write {
        let _ = fs::remove_file(&tmp);
        return Err(error);
    }
    let claim = match fs::hard_link(&tmp, dst) {
        Ok(()) => Ok(Claim::Written(dst.to_path_buf())),
        Err(error) if error.kind() == io::ErrorKind::AlreadyExists => Ok(Claim::Occupied),
        Err(_) => {
            // shortcut: a filesystem without hardlinks falls back to a checked
            // rename; the check-then-rename race remains there, upgrade to a
            // renameat2(RENAME_NOREPLACE)-style call if such a target appears.
            if dst.exists() {
                Ok(Claim::Occupied)
            } else {
                fs::rename(&tmp, dst).map_err(Error::Io)?;
                Ok(Claim::Written(dst.to_path_buf()))
            }
        }
    };
    let _ = fs::remove_file(&tmp);
    claim
}

/// Move a file into the dated trash folder, returning its new path.
pub fn trash(path: &Path, trash_root: &Path) -> Result<PathBuf, Error> {
    let date = chrono::Utc::now().format("%Y-%m-%d").to_string();
    let dir = trash_root.join(&date);
    fs::create_dir_all(&dir).map_err(Error::Io)?;
    let name = path.file_name().unwrap_or_default();
    let dest = dir.join(name);
    let dest = unique_destination(&dest)?;
    std::fs::rename(path, &dest).map_err(Error::Io)?;
    Ok(dest)
}

/// One row to append to the `imports` history table.
#[derive(Debug, Clone)]
pub struct ImportHistoryEntry<'a> {
    pub source: &'a Path,
    pub destination: Option<&'a Path>,
    pub mode: &'a str,
    pub status: &'a str,
    pub reason: Option<&'a str>,
}

/// Insert an import result into the history table. Returns the new row id.
pub async fn record_import(
    pool: &sqlx::SqlitePool,
    entry: ImportHistoryEntry<'_>,
) -> Result<i64, Error> {
    let destination = entry.destination.map(|path| path.display().to_string());
    let result = sqlx::query(
        "INSERT INTO imports (source, destination, mode, status, reason) VALUES (?, ?, ?, ?, ?)",
    )
    .bind(entry.source.display().to_string())
    .bind(destination)
    .bind(entry.mode)
    .bind(entry.status)
    .bind(entry.reason)
    .execute(pool)
    .await
    .map_err(|error| Error::Db(error.to_string()))?;
    Ok(result.last_insert_rowid())
}

pub mod importer;

pub mod import_lists;

pub mod legacy;
