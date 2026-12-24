# leantar, tamnd fork

This is a changed copy of leangz, the program that packs and unpacks the
`.ltar` files of the Lean and Mathlib build cache. Mario Carneiro wrote
leangz. The original is at github.com/digama0/leangz under the Apache
License 2.0, and this fork keeps that license (see `LICENSE`).

We keep this fork for zan (github.com/tamnd/zan), which uses `leantar` to
unpack the Mathlib cache. Changes stay in this repository. We do not send
them to the original project.

## Changes from leangz

The fork starts at leangz commit 33570f2, which comes after v0.1.21.

Lean v4.37 and later download `leantar` v0.1.22-pre2 or v0.1.22-pre3 from
github.com/Kha/leangz, a fork of leangz under the same license. Joachim
Breitner and Sebastian Ullrich wrote its changes. This fork has the source
of v0.1.22-pre3 from there, as one commit:

- `.olean` files with header version 4 (Lean v4.37) and 5 (Lean v4.38),
  in `.ltar` files with the new magic numbers `LGZ3` and `LGZ4`.
- `leantar` packs files that `lgz` cannot pack with plain zstd.
- Pack and unpack run on threads with a 1 GiB stack.

Our own changes:

- `src/lgz.rs`: `LeanVersion::parse` uses `map_or`, for nightly clippy.
  The behaviour does not change.
- `Cargo.toml` and `Cargo.lock`: the version is `0.1.21-zan.3`, so that
  `leantar --version` shows the fork.
- `.github/workflows/release.yml`: builds the release archives of the fork
  (see below).
- `src/ltar.rs`: the unpack keeps one zstd context for each thread. It
  decodes a file in one call into a buffer that the thread keeps. The
  buffer starts at the content size of the frame, or 8 times the frame
  size, and grows up to 64 MiB. A larger file goes through the stream
  decoder, as before. The files that the unpack writes are the same.
- `src/ltar.rs`: a damaged `.ltar` gives an error. A name that is absolute
  or has `..` is an error. The sizes in the file must agree with the data,
  and they do not decide how much memory the unpack takes.
- `src/lgz.rs`: the sizes in an lgz file do not decide an allocation.
- `src/tar.rs`: when the system does not give a stack of 1 GiB, for
  example under `ulimit -v`, the threads try 64 MiB and then the default
  stack. Only when that also fails does `leantar` stop, with an error.
- `src/ltar.rs`: the unpack of one `.ltar` file renames the trace into
  place after the other files, not before them. Lake takes a module whose
  trace has the right hash as built, so a kill in the middle of the
  renames no longer leaves a trace with some files missing.
- `tests/damaged.rs`: cut files, flipped bits, wrong sizes and bad names.
- `.github/workflows/same-bytes.yml` and `ci/`: the unpack of the whole
  Mathlib cache of Lean v4.36.0, v4.37.1 and v4.38.0-rc2 must give the
  same names, modes and bytes as the leantar of the Lean toolchain. The
  fork must also work under a memory limit of 1 GiB, and with a damaged
  file in a batch it must unpack the other files and exit with an error.
  When it is killed in the middle of the renames, the trace must not be
  in place.

## Build

```
cargo build --release
```

This makes two programs in `target/release`: `leantar`, which packs and
unpacks `.ltar` files, and `leangz`, which compresses single `.olean`
files. `leantar --help` shows the options.

The CI checks the formatting with nightly `rustfmt`, because
`rustfmt.toml` uses options that only nightly has:

```
cargo +nightly fmt --all -- --check
cargo +nightly clippy -- -D warnings
cargo test
```

## Releases

A tag `v<version>-zan.<n>`, for example `v0.1.21-zan.3`, starts the
release workflow. It makes one archive for each of these targets:
`x86_64-unknown-linux-gnu`, `aarch64-unknown-linux-gnu`,
`x86_64-unknown-linux-musl`, `aarch64-unknown-linux-musl`,
`x86_64-apple-darwin`, `aarch64-apple-darwin` and `x86_64-pc-windows-msvc`.

The `gnu` programs need glibc 2.17 or newer. bin/lean of each supported
Lean release needs it too, so they run where Lean runs. The `musl`
programs are static and run on any Linux system.

Each archive has `leantar`, `README.md` and `LICENSE`. The release also has
`sha256.sum` and a build attestation for each archive:

```
sha256sum -c --ignore-missing sha256.sum
gh attestation verify leantar-v0.1.21-zan.3-x86_64-unknown-linux-musl.tar.gz --repo tamnd/leantar
```
