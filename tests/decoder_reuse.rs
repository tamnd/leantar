//! Each thread keeps its zstd contexts between files. These tests unpack a
//! damaged `.ltar` and then a good one on the same thread, and check that the
//! good one still gives the same files as on a fresh thread.

use std::collections::BTreeMap;
use std::fs;
use std::io::Cursor;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::{Path, PathBuf};

const MODULE: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/module");
/// The magic number at the start of each zstd frame.
const ZSTD_MAGIC: [u8; 4] = [0x28, 0xb5, 0x2f, 0xfd];

/// A `.ltar` with a text file, stored as plain zstd, and the three `.olean`
/// files of a module, stored as lgz with the dictionary.
fn good_ltar() -> Vec<u8> {
  let dir = tempfile::tempdir().unwrap();
  for name in ["Attr.trace", "Attr.olean", "Attr.olean.server", "Attr.olean.private"] {
    fs::copy(Path::new(MODULE).join(name), dir.path().join(name)).unwrap();
  }
  fs::copy(Path::new(MODULE).join("README.md"), dir.path().join("Attr.c")).unwrap();
  let mut ltar = vec![];
  let files = ["Attr.c", "Attr.olean", "Attr.olean.server", "Attr.olean.private"].map(String::from);
  leangz::ltar::pack(&[dir.path().to_owned()], &mut ltar, "Attr.trace", files, true, false)
    .unwrap();
  ltar
}

/// The start and the length of each zstd frame in `ltar`. The `.ltar` format
/// writes the length of a frame as a `u64` just before it.
fn frames(ltar: &[u8]) -> Vec<(usize, usize)> {
  let mut frames = vec![];
  for start in 8..ltar.len().saturating_sub(4) {
    if ltar[start..start + 4] == ZSTD_MAGIC {
      let len = u64::from_le_bytes(ltar[start - 8..start].try_into().unwrap()) as usize;
      if start + len <= ltar.len() {
        frames.push((start, len));
      }
    }
  }
  frames
}

/// Unpacks `ltar` into a new folder and gives the files, or None if the
/// unpack failed or panicked.
fn unpack(ltar: &[u8]) -> Option<BTreeMap<PathBuf, Vec<u8>>> {
  let dir = tempfile::tempdir().unwrap();
  let base = [dir.path().to_owned()];
  let result = catch_unwind(AssertUnwindSafe(|| {
    leangz::ltar::unpack(&base, Cursor::new(ltar), true, None, false).is_ok()
  }));
  if !matches!(result, Ok(true)) {
    return None
  }
  let mut files = BTreeMap::new();
  let mut stack = vec![dir.path().to_owned()];
  while let Some(path) = stack.pop() {
    for entry in fs::read_dir(&path).unwrap() {
      let path = entry.unwrap().path();
      if path.is_dir() {
        stack.push(path);
      } else {
        files.insert(path.strip_prefix(dir.path()).unwrap().to_owned(), fs::read(&path).unwrap());
      }
    }
  }
  Some(files)
}

#[test]
fn good_file_after_damaged_file() {
  // The damaged files make `lgz::decompress` panic. Keep the output short.
  std::panic::set_hook(Box::new(|_| {}));
  let good = good_ltar();
  let expected = std::thread::spawn({
    let good = good.clone();
    move || unpack(&good)
  })
  .join()
  .unwrap();
  let expected = expected.expect("the good .ltar unpacks on a fresh thread");
  assert_eq!(expected.len(), 5);

  let frames = frames(&good);
  assert_eq!(frames.len(), 2, "one plain zstd frame and one lgz frame");
  let mut damaged_runs = 0;
  // Damage one byte at a time inside the plain frame, so that the decoder
  // stops in the middle of the frame or reads wrong data. The lgz frame only
  // gets cut: wrong bytes there can give `lgz::decompress` a size that it
  // cannot allocate, which aborts the process.
  let (start, len) = frames[0];
  for at in (start + 4..start + len).step_by(3) {
    let mut damaged = good.clone();
    damaged[at] ^= 0x5a;
    if unpack(&damaged).is_none() {
      damaged_runs += 1;
    }
    assert_eq!(unpack(&good).as_ref(), Some(&expected), "after damage at byte {at}");
  }
  for &(start, len) in &frames {
    // Cut the frame short, with the length fixed to match.
    for keep in [4, len / 3, len / 2, len - 1] {
      let mut cut = good[..start].to_vec();
      cut[start - 8..start].copy_from_slice(&(keep as u64).to_le_bytes());
      cut.extend_from_slice(&good[start..start + keep]);
      cut.extend_from_slice(&good[start + len..]);
      if unpack(&cut).is_none() {
        damaged_runs += 1;
      }
      assert_eq!(unpack(&good).as_ref(), Some(&expected), "after a frame cut to {keep} bytes");
    }
  }
  assert!(damaged_runs > 0, "no damaged .ltar failed, so the test did not test anything");
}
