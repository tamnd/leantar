use std::{fs::File, io, path::PathBuf};
use tempfile::NamedTempFile;

pub mod lgz;
pub mod ltar;

/// Experiment switches, read once from the `LT_EXP` environment variable.
/// Each letter turns on one change of the unpack path:
/// * `a`: one zstd context for each thread, in place of a new one for each file
/// * `b`: one write for each file, with a temp file of our own (no getcwd, no fcntl)
/// * `c`: decode plain zstd files in one call into a buffer that the thread keeps
/// * `d`: decode the zstd frame of an lgz file in one call, then run lgz on the bytes
/// * `e`: write a file straight to its last name when the name is new (`O_EXCL`)
pub struct Exp {
  pub a: bool,
  pub b: bool,
  pub c: bool,
  pub d: bool,
  pub e: bool,
}

pub fn exp() -> &'static Exp {
  static EXP: std::sync::OnceLock<Exp> = std::sync::OnceLock::new();
  EXP.get_or_init(|| {
    let s = std::env::var("LT_EXP").unwrap_or_default();
    Exp {
      a: s.contains('a'),
      b: s.contains('b'),
      c: s.contains('c'),
      d: s.contains('d'),
      e: s.contains('e'),
    }
  })
}

pub struct TempFile {
  file: NamedTempFile,
  path: PathBuf,
}

impl std::ops::Deref for TempFile {
  type Target = File;
  fn deref(&self) -> &Self::Target { self.file.as_file() }
}
impl std::ops::DerefMut for TempFile {
  fn deref_mut(&mut self) -> &mut Self::Target { self.file.as_file_mut() }
}

impl TempFile {
  pub fn new(path: PathBuf) -> io::Result<Self> {
    Ok(TempFile { file: NamedTempFile::new_in(path.parent().unwrap_or(&path))?, path })
  }

  pub fn save(self) -> io::Result<PathBuf> {
    self.file.persist(&self.path).map_err(|e| e.error)?;
    Ok(self.path)
  }

  /// Stage the fully written file for commit, closing the file handle and
  /// keeping only the temp path for the final rename.
  pub fn stage(self) -> StagedFile {
    StagedFile(Staged::Temp { temp: self.file.into_temp_path(), path: self.path })
  }
}

enum Staged {
  Temp { temp: tempfile::TempPath, path: PathBuf },
  Own { temp: Option<PathBuf>, path: PathBuf },
  Done(PathBuf),
}

/// A file fully written under a temporary name, staged for commit. `save`
/// renames it into place; dropping it unsaved deletes it.
pub struct StagedFile(Staged);

impl StagedFile {
  pub fn save(mut self) -> io::Result<PathBuf> {
    match std::mem::replace(&mut self.0, Staged::Done(PathBuf::new())) {
      Staged::Temp { temp, path } => {
        temp.persist(&path).map_err(|e| e.error)?;
        Ok(path)
      }
      Staged::Own { mut temp, path } => {
        let t = temp.take().unwrap();
        if let Err(e) = std::fs::rename(&t, &path) {
          drop(std::fs::remove_file(&t));
          return Err(e)
        }
        Ok(path)
      }
      Staged::Done(path) => Ok(path),
    }
  }
}

impl Drop for StagedFile {
  fn drop(&mut self) {
    if let Staged::Own { temp: Some(t), .. } = &self.0 {
      drop(std::fs::remove_file(t));
    }
  }
}

/// Creates a new file with mode 0600, as `tempfile` does.
fn create_new(path: &std::path::Path) -> io::Result<File> {
  use std::os::unix::fs::OpenOptionsExt;
  std::fs::OpenOptions::new().write(true).create_new(true).mode(0o600).open(path)
}

/// Writes `data` as the file `path` in one write, under the switches `b` and `e`.
pub fn put(path: PathBuf, data: &[u8]) -> io::Result<StagedFile> {
  use std::io::Write;
  use std::sync::atomic::{AtomicU64, Ordering};
  let exp = exp();
  if !exp.b && !exp.e {
    let mut file = TempFile::new(path)?;
    file.write_all(data)?;
    return Ok(file.stage())
  }
  if exp.e {
    match create_new(&path) {
      Ok(mut file) => {
        if let Err(e) = file.write_all(data) {
          drop(std::fs::remove_file(&path));
          return Err(e)
        }
        return Ok(StagedFile(Staged::Done(path)))
      }
      Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {}
      Err(e) => return Err(e),
    }
  }
  static COUNTER: AtomicU64 = AtomicU64::new(0);
  let dir = path.parent().unwrap_or(&path);
  loop {
    let n = COUNTER.fetch_add(1, Ordering::Relaxed);
    let temp = dir.join(format!(".tmp{:x}.{n:x}", std::process::id()));
    match create_new(&temp) {
      Ok(mut file) => {
        let staged = StagedFile(Staged::Own { temp: Some(temp), path });
        file.write_all(data)?;
        return Ok(staged)
      }
      Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
      Err(e) => return Err(e),
    }
  }
}
