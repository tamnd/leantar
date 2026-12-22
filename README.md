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
`.ltar` format is the same. These files are changed:

- `src/lgz.rs`: `LeanVersion::parse` uses `map_or`, for nightly clippy.
  The behaviour does not change.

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
