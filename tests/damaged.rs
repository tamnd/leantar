//! Damaged `.ltar` files must fail with an error. They must not stop the
//! process, use much memory, or write a file outside the base folder.

use std::collections::BTreeMap;
use std::fs;
use std::io::Cursor;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::{Path, PathBuf};

const MODULE: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/module");
const DICT_V1: &[u8] = include_bytes!(concat!(env!("CARGO_MANIFEST_DIR"), "/dict/v1.dict"));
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

/// `ltar` with the frame at `start` (of `len` bytes) replaced by `frame`.
fn replace_frame(ltar: &[u8], (start, len): (usize, usize), frame: &[u8]) -> Vec<u8> {
  let mut out = ltar[..start - 8].to_vec();
  out.extend_from_slice(&(frame.len() as u64).to_le_bytes());
  out.extend_from_slice(frame);
  out.extend_from_slice(&ltar[start + len..]);
  out
}

/// All files under `dir`, with their bytes.
fn files(dir: &Path) -> BTreeMap<PathBuf, Vec<u8>> {
  let mut files = BTreeMap::new();
  let mut stack = vec![dir.to_owned()];
  while let Some(path) = stack.pop() {
    for entry in fs::read_dir(&path).unwrap() {
      let path = entry.unwrap().path();
      if path.is_dir() {
        stack.push(path);
      } else {
        files.insert(path.strip_prefix(dir).unwrap().to_owned(), fs::read(&path).unwrap());
      }
    }
  }
  files
}

/// Unpacks `ltar` into `base`. Fails the test if the unpack panics: a damaged
/// file must give an error.
fn unpack_into(base: &Path, ltar: &[u8]) -> bool {
  let base = [base.to_owned()];
  catch_unwind(AssertUnwindSafe(|| {
    leangz::ltar::unpack(&base, Cursor::new(ltar), true, None, false).is_ok()
  }))
  .expect("unpack panicked")
}

/// Unpacks `ltar` into a base folder inside a new folder, and checks that
/// nothing was written next to the base folder. Gives the files, or None if
/// the unpack failed.
fn unpack(ltar: &[u8]) -> Option<BTreeMap<PathBuf, Vec<u8>>> {
  let dir = tempfile::tempdir().unwrap();
  let base = dir.path().join("base");
  fs::create_dir(&base).unwrap();
  let ok = unpack_into(&base, ltar);
  let outside: Vec<_> = fs::read_dir(dir.path()).unwrap().map(|e| e.unwrap().file_name()).collect();
  assert_eq!(outside, ["base"], "unpack wrote outside the base folder");
  ok.then(|| files(&base))
}

/// The highest memory use of the process so far, in bytes, where the system
/// gives it.
fn peak_memory() -> Option<u64> {
  let status = fs::read_to_string("/proc/self/status").ok()?;
  let line = status.lines().find(|l| l.starts_with("VmHWM:"))?;
  let kib: u64 = line.split_whitespace().nth(1)?.parse().ok()?;
  Some(kib * 1024)
}

/// A step that gives about 400 places in `len` bytes.
fn step(len: usize) -> usize { (len / 400).max(1) }

fn check_memory() {
  if let Some(peak) = peak_memory() {
    assert!(peak < 512 << 20, "the damaged files used {} MiB", peak >> 20);
  }
}

#[test]
fn damaged_files_fail_without_harm() {
  // `lgz` reports a damaged file with a panic, which unpack turns into an
  // error. Keep the output short, but show the panics of the tests.
  let report = std::panic::take_hook();
  std::panic::set_hook(Box::new(move |info| {
    if !info.location().is_some_and(|l| l.file().starts_with("src")) {
      report(info);
    }
  }));
  let good = good_ltar();
  let expected = unpack(&good).expect("the good .ltar unpacks");
  assert_eq!(expected.len(), 5);
  let frames = frames(&good);
  assert_eq!(frames.len(), 2, "one plain zstd frame and one lgz frame");
  let mut failed = 0;
  let mut count = |ltar: &[u8]| {
    if unpack(ltar).is_none() {
      failed += 1;
    }
  };

  // The archive cut at many places.
  for keep in (0..good.len()).step_by(step(good.len())) {
    count(&good[..keep]);
  }
  // One bit flipped, all through the archive, also in the frames.
  for at in (0..good.len()).step_by(step(good.len())) {
    let mut damaged = good.clone();
    damaged[at] ^= 0x10;
    count(&damaged);
  }
  // The length before each frame too small, too large and huge.
  for &(start, len) in &frames {
    for wrong in [0, 1, len as u64 - 1, len as u64 + 1, len as u64 + 4096, u64::MAX / 2, u64::MAX] {
      let mut damaged = good.clone();
      damaged[start - 8..start].copy_from_slice(&wrong.to_le_bytes());
      count(&damaged);
    }
  }

  // Wrong bytes inside the lgz data, in a zstd frame that is correct. The
  // sizes in the lgz data come from the file, and a wrong size must not
  // make unpack allocate it.
  let lgz_frame = frames[1];
  let mut lgz = vec![];
  let frame = &good[lgz_frame.0..lgz_frame.0 + lgz_frame.1];
  std::io::copy(&mut zstd::stream::Decoder::with_dictionary(frame, DICT_V1).unwrap(), &mut lgz)
    .unwrap();
  let compress = |data: &[u8]| {
    let mut enc = zstd::stream::Encoder::with_dictionary(vec![], 3, DICT_V1).unwrap();
    std::io::Write::write_all(&mut enc, data).unwrap();
    enc.finish().unwrap()
  };
  assert_eq!(unpack(&replace_frame(&good, lgz_frame, &compress(&lgz))).as_ref(), Some(&expected));
  for at in (0..lgz.len()).step_by(step(lgz.len())) {
    for value in [0xff, 0x7f, 0x00] {
      let mut damaged = lgz.clone();
      damaged[at] = value;
      count(&replace_frame(&good, lgz_frame, &compress(&damaged)));
    }
  }
  // Eight bytes of 0xff, so that a size field read there is huge.
  for at in (0..lgz.len().saturating_sub(8)).step_by(step(lgz.len())) {
    let mut damaged = lgz.clone();
    damaged[at..at + 8].fill(0xff);
    count(&replace_frame(&good, lgz_frame, &compress(&damaged)));
  }
  // A frame with 100 MiB of zeros after the lgz data. It is too large for
  // one zstd call, so unpack reads it as a stream. lgz stops at the end of
  // its data, so the files are the same.
  let mut big = lgz.clone();
  big.resize(lgz.len() + (100 << 20), 0);
  assert_eq!(unpack(&replace_frame(&good, lgz_frame, &compress(&big))).as_ref(), Some(&expected));

  assert!(failed > 100, "only {failed} damaged files failed");
  assert_eq!(unpack(&good).as_ref(), Some(&expected), "the good file after the damaged ones");
  check_memory();
}

/// Packs the file `name`, read from `base`, as one entry of a `.ltar`.
fn pack_one(base: &Path, name: &str) -> Vec<u8> {
  fs::write(base.join("A.trace"), "0").unwrap();
  let mut ltar = vec![];
  leangz::ltar::pack(&[base.to_owned()], &mut ltar, "A.trace", [name.to_owned()], true, false)
    .unwrap();
  ltar
}

#[test]
fn paths_stay_in_the_base_folder() {
  let src = tempfile::tempdir().unwrap();
  let base = src.path().join("base");
  // `sub` must be there, so that the pack can open `sub/../../up.c`.
  fs::create_dir_all(base.join("sub")).unwrap();
  fs::write(src.path().join("up.c"), "up").unwrap();
  fs::write(base.join("ok.c"), "ok").unwrap();
  assert!(unpack(&pack_one(&base, "ok.c")).is_some(), "a plain name unpacks");
  assert!(unpack(&pack_one(&base, "../up.c")).is_none(), "a name with `..` must fail");
  assert!(unpack(&pack_one(&base, "sub/../../up.c")).is_none(), "a name with `..` must fail");

  // An absolute name: the file must not come back after unpack.
  let abs = src.path().join("abs.c");
  fs::write(&abs, "abs").unwrap();
  let ltar = pack_one(&base, abs.to_str().unwrap());
  fs::remove_file(&abs).unwrap();
  let dst = tempfile::tempdir().unwrap();
  assert!(!unpack_into(dst.path(), &ltar), "an absolute name must fail");
  assert!(!abs.exists(), "unpack wrote the absolute name {}", abs.display());
}
