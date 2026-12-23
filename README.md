# leantar, tamnd fork

This is a changed copy of leangz, the program that packs and unpacks the
`.ltar` files of the Lean and Mathlib build cache. Mario Carneiro wrote
leangz. The original is at github.com/digama0/leangz under the Apache
License 2.0, and this fork keeps that license (see `LICENSE`).

We keep this fork for zan (github.com/tamnd/zan), which uses `leantar` to
unpack the Mathlib cache. Changes stay in this repository. We do not send
them to the original project.

## Changes from leangz

The fork starts at leangz commit 33570f2, which comes after v0.1.21. The
`.ltar` format is the same. This build does not read the cache of Lean
v4.37 and later: those archives use the newer magic numbers `LGZ3` and
`LGZ4`, and `leantar` stops on them with "unrecognized LGZ version".
These files are changed:

- `src/lgz.rs`: `LeanVersion::parse` uses `map_or`, for nightly clippy.
  The behaviour does not change.
- `Cargo.toml` and `Cargo.lock`: the version is `0.1.21-zan.1`, so that
  `leantar --version` shows the fork.
- `.github/workflows/release.yml`: builds the release archives of the fork
  (see below).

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

A tag `v<version>-zan.<n>`, for example `v0.1.21-zan.1`, starts the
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
gh attestation verify leantar-v0.1.21-zan.1-x86_64-unknown-linux-musl.tar.gz --repo tamnd/leantar
```
