use leangz::ltar;
use leangz::ltar::UnpackError;
use rayon::prelude::*;
use rayon::ThreadPoolBuilder;
use std::borrow::Cow;
use std::fs::File;
use std::io;
use std::io::BufReader;
use std::io::BufWriter;
use std::path::PathBuf;
use std::sync::atomic::AtomicBool;

/// The stack sizes to try for the threads that pack and unpack, largest
/// first.  `lgz` recurses once per object along a chain of objects that point
/// to each other, such as the cells of a linked list, at about 256 bytes per
/// object, so the default stacks overflow on a list of some ten thousand
/// elements.  The size is only reserved, and the system commits the pages when
/// they are first used.  But a limit on the address space (`ulimit -v`) or a
/// system that does not overcommit can refuse the reservation, so then try a
/// smaller stack, and at last the default stack of Rust (`None`).
const STACK_SIZES: [Option<usize>; 3] = [Some(1 << 30), Some(64 << 20), None];

fn main() {
  // The stack size of the main thread is fixed by the system (`ulimit -s`, or
  // 1 MiB on Windows), so do all the work in a thread of our own.
  let mut error = None;
  for size in STACK_SIZES {
    let builder = std::thread::Builder::new();
    let builder = match size {
      Some(size) => builder.stack_size(size),
      None => builder,
    };
    match builder.spawn(run) {
      Ok(thread) => {
        if let Err(e) = thread.join() {
          std::panic::resume_unwind(e)
        }
        return
      }
      Err(e) => error = Some(e),
    }
  }
  eprintln!("leantar: cannot start a thread: {}", error.expect("no stack size"));
  std::process::exit(1)
}

/// Starts a pool of `threads` threads with the largest stack of
/// [`STACK_SIZES`] that the system gives, and exits if none can start.
fn thread_pool(threads: usize) -> rayon::ThreadPool {
  let mut error = None;
  for size in STACK_SIZES {
    let builder = ThreadPoolBuilder::new().num_threads(threads);
    let builder = match size {
      Some(size) => builder.stack_size(size),
      None => builder,
    };
    match builder.build() {
      Ok(pool) => return pool,
      Err(e) => error = Some(e),
    }
  }
  eprintln!("leantar: cannot start {threads} threads: {}", error.expect("no stack size"));
  std::process::exit(1)
}

fn run() {
  let help = || {
    eprintln!(
      "leantar {} lean (de)compression utility\
      \n\
      \nusage:\
      \n* leantar [OPTS] {{-d,-x}} [FILE.ltar ...]\
      \n  Decompress each file FILE.ltar into the current directory.\
      \n  * If one of the arguments is '-', then additional files are read from stdin,\
      \n    one filename per line.\
      \n  * With '-j -', stdin is instead read as JSON: a list of records of the form\
      \n      {{ file: string, base?: string | [string], hash?: string }}\
      \n    where \"foo\" is interpreted like {{\"file\": \"foo\"}}.\
      \n    * file: the ltar file to decompress\
      \n    * base: the extraction base (overrides -C)\
      \n    * hash: a (hex) depHash to write into the unpacked .trace, replacing the\
      \n      one stored in the .ltar (required if the file was packed with -s)\
      \n\
      \n* leantar [OPTS] OUT.ltar FILE.trace [(FILE | -c COMMENT) ...]\
      \n  Compress files FILE.trace and FILE ... into OUT.ltar\
      \n  * -c COMMENT will add a comment to the file which can be recovered using -k\
      \n\
      \n* leantar [OPTS] -k FILE.ltar\
      \n  Unpack comments in FILE.ltar\
      \n\
      \ngeneral options:\
      \n  --version   Prints the version and exits\
      \n  --help      Prints the help and exits\
      \n  -v          Show verbose information\
      \n  -C <DIR>    Use DIR instead of current dir as extraction base\
      \n              (can be overridden per-file with the JSON input)\
      \n\
      \ncompress opts:\
      \n  -s          Strip depHash from .ltar output\
      \n\
      \ndecompress opts:\
      \n  -f          Always unpack even if a matching trace file exists\
      \n  -j          Read the '-' stdin input as JSON (default: one filename per line)\
      \n  -r, --delete-corrupted\
      \n              Delete input FILE.ltar files if they fail parsing\
      \n  --jobs <N>  Unpack files with N threads (default: num CPUs)",
      env!("CARGO_PKG_VERSION")
    )
  };
  let help_err = |s: &str| {
    eprintln!("error: {s}");
    help();
    std::process::exit(1)
  };
  let mut do_decompress = false;
  let mut do_show_comments = false;
  let mut verbose = false;
  let mut force = false;
  let mut from_stdin = false;
  let mut json_stdin = false;
  let mut delete_corrupted = false;
  let mut include_hash = true;
  let mut basedirs = vec![];
  let mut jobs = None;
  let mut args = std::env::args();
  args.next();
  let mut args = args.peekable();
  while let Some(arg) = args.peek() {
    match &**arg {
      "--version" => {
        println!("leantar {}", env!("CARGO_PKG_VERSION"));
        std::process::exit(0);
      }
      "--help" => {
        help();
        std::process::exit(0)
      }
      "-v" => {
        verbose = true;
        args.next();
      }
      "-f" => {
        force = true;
        args.next();
      }
      "-j" => {
        json_stdin = true;
        args.next();
      }
      "-r" | "--delete-corrupted" => {
        delete_corrupted = true;
        args.next();
      }
      "--jobs" => {
        args.next();
        jobs = Some(
          args
            .next()
            .unwrap_or_else(|| help_err("--jobs missing argument"))
            .parse::<usize>()
            .unwrap(),
        );
      }
      "-d" | "-x" => {
        do_decompress = true;
        args.next();
      }
      "-C" => {
        args.next();
        basedirs
          .push(PathBuf::from(args.next().unwrap_or_else(|| help_err("-C missing argument"))));
      }
      "-k" => {
        do_show_comments = true;
        args.next();
      }
      "-s" => {
        include_hash = false;
        args.next();
      }
      _ => break,
    }
  }
  if basedirs.is_empty() {
    basedirs.push(".".into())
  }
  if do_show_comments {
    let file = args.next().unwrap_or_else(|| help_err("expected FILE.ltar"));
    let tarfile = match File::open(&file) {
      Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
        eprintln!("{file} not found");
        std::process::exit(1);
      }
      e => BufReader::new(e.unwrap()),
    };
    match ltar::comments(tarfile) {
      Err(e) => {
        eprintln!("{e}");
        std::process::exit(1);
      }
      Ok(comments) =>
        for comment in comments {
          println!("{comment}")
        },
    }
  } else if do_decompress {
    struct Arg {
      base: Vec<Option<PathBuf>>,
      file: String,
      hash: Option<u64>,
    }
    fn from_file(file: String) -> Arg { Arg { base: vec![], file, hash: None } }
    let mut args_vec = vec![];
    for arg in args {
      if arg == "-" {
        assert!(!from_stdin, "two stdin inputs");
        from_stdin = true;
        if json_stdin {
          let str = std::io::read_to_string(std::io::stdin()).unwrap();
          for j in serde_json::from_str::<Vec<serde_json::Value>>(&str).unwrap() {
            args_vec.push(if let serde_json::Value::String(s) = j {
              from_file(s)
            } else {
              let j = j.as_object().expect("expected object");
              let file = j["file"].as_str().expect("expected string");
              let base = match j.get("base") {
                None => vec![],
                Some(b) => match b.as_array() {
                  Some(arr) => arr
                    .iter()
                    .map(|v| {
                      if v.is_null() {
                        None::<PathBuf>
                      } else {
                        Some(v.as_str().expect("expected string or null").into())
                      }
                    })
                    .collect(),
                  None => vec![Some(b.as_str().expect("expected string or array").into())],
                },
              };
              let hash = j.get("hash").filter(|v| !v.is_null()).map(|value| {
                value
                  .as_str()
                  .and_then(|s| u64::from_str_radix(s, 16).ok())
                  .expect("expected hex hash")
              });
              Arg { base, file: file.into(), hash }
            })
          }
        } else {
          for arg in std::io::stdin().lines().map(|arg| arg.unwrap()) {
            args_vec.push(from_file(arg))
          }
        }
      } else {
        args_vec.push(from_file(arg))
      }
    }

    // No more threads than files, so as not to reserve stacks for nothing
    let jobs = jobs
      .filter(|&jobs| jobs != 0)
      .or_else(|| std::thread::available_parallelism().ok().map(Into::into))
      .unwrap_or(1);
    let pool = thread_pool(jobs.min(args_vec.len()).max(1));
    let mut error = AtomicBool::new(false);
    let fail = || error.store(true, std::sync::atomic::Ordering::Relaxed);
    let unpack = |Arg { base, file, hash }: Arg| {
      if verbose {
        println!("unpacking {file}");
      }
      let mut basedirs = Cow::Borrowed(&basedirs);
      for (i, basedir2) in base.iter().enumerate() {
        if let Some(basedir2) = basedir2 {
          let basedirs = basedirs.to_mut();
          if let Some(b) = basedirs.get_mut(i) {
            b.clone_from(basedir2)
          } else {
            assert_eq!(i, basedirs.len(), "{file}: missing basedir {}", basedirs.len());
            basedirs.push(basedir2.clone())
          }
        }
      }
      let tarfile = match File::open(&file) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
          eprintln!("{file} not found");
          return fail()
        }
        e => BufReader::new(e.unwrap()),
      };
      if let Err(e) = ltar::unpack(&basedirs, tarfile, force, hash, verbose) {
        if matches!(&e, UnpackError::IOError(e)
          if matches!(e.kind(), io::ErrorKind::UnexpectedEof))
        {
          if delete_corrupted {
            eprintln!("{file}: removing corrupted file");
            let _ = std::fs::remove_file(file);
          } else {
            eprintln!("{file}: file is corrupted, try deleting or redownloading it");
            fail()
          }
        } else {
          eprintln!("{file}: {e}");
          fail()
        }
      }
    };
    pool.install(|| args_vec.into_par_iter().for_each(unpack));
    std::process::exit(*error.get_mut() as i32);
  } else {
    let tarfile = args.next().unwrap_or_else(|| help_err("expected OUT.ltar"));
    let trace_path = args.next().unwrap_or_else(|| help_err("expected FILE.trace"));
    let mut temp = leangz::TempFile::new(tarfile.into()).unwrap();
    ltar::pack(&basedirs, BufWriter::new(&mut *temp), &trace_path, args, include_hash, verbose)
      .unwrap();
    temp.save().unwrap();
  }
}
