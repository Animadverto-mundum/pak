# CLAUDE.md

Guidance for working in this repository.

## What this is

`pak` is a Rust CLI that packs, compresses and extracts all common archive
formats (`zip`, `7z`, `tar`, `tar.{gz,bz2,xz,zst}`, and bare `gz`/`bz2`/`xz`/`zst`
streams) with dual progress bars, glob filters and tool-compatible password
protection. User-facing strings and code are English; see `README.md` for usage.

## Build, test, run

```sh
cargo build                 # debug binary -> target/debug/pak
cargo build --release       # optimized (LTO) -> target/release/pak
cargo test                  # 42 unit + integration tests
cargo test --test cross_tool   # just the official-tool interop tests
```

Cross-tool tests shell out to `tar`/`zip`/`unzip`/`xz`/`zstd`/`7z` and
**self-skip** (print "skipping" and pass) when a tool is missing, so the suite
is green on any machine. `7z` interop requires `p7zip-full`.

## Module map (`src/`)

| File | Responsibility |
|------|----------------|
| `main.rs` | Entry point, Ctrl-C handler install, subcommand dispatch, custom `--help` expansion, exit codes (130 on interrupt). |
| `cli.rs` | clap derive structs for `c`/`x`/`l` and all flags. |
| `format.rs` | `Format` enum + extension detection (longest suffix wins) + `archive_stem`. |
| `source.rs` | Walks user inputs into a flat, deterministic `Vec<Item>` with archive-relative names. |
| `filter.rs` | `--include`/`--exclude` glob matching (excludes win). |
| `password.rs` | Resolves `-p` into a password (prompt twice on create, once on read). |
| `progress.rs` | Two-bar `Progress`, `CountingReader`/`CountingWriter`, and the global interrupt flag. |
| `compress.rs` | Per-format writers + level validation + `human_bytes`. |
| `extract.rs` | Per-format extractors + smart un-nesting via a staging dir. |
| `list.rs` | `pak l` listing per format. |
| `util.rs` | `safe_join` (path-escape guard) and `ScopedPath` (delete-on-drop guard). |

## Key design decisions (don't regress these)

- **Tool-compatible encryption only.** zip uses WinZip **AES-256**
  (`with_aes_encryption`), 7z uses AES-256 (`sevenz-rust2`). `--password` is
  rejected for `tar.*`/bare streams (no standard scheme). Legacy `unzip` cannot
  read AES zips — that is expected; 7-Zip/WinRAR can.
- **`-p` parsing.** Optional value: put `-p` last to be prompted, or
  `-p secret` / `-p=secret` inline. Do not make it greedily consume a following
  positional path.
- **Progress accounting.** Compression measures the *uncompressed read side*
  (both bars). Extraction: zip/7z update both bars on the *written* side (totals
  from entry sizes); tar updates the overall bar from *compressed bytes read* and
  the file bar from written bytes; single streams track compressed input on both.
- **Crash/Ctrl-C safety.** Compression writes `<out>.pak-partial` then renames.
  Extraction writes into `<dest>/.pak-staging-*` then promotes it. The
  `ScopedPath` guard removes the partial/staging on any early return; the
  interrupt flag is polled inside `CountingReader`/`CountingWriter`. Never write
  directly to the final path.
- **Smart un-nesting.** One top-level entry → placed directly in dest; multiple →
  nested under `dest/<archive-stem>/`. Implemented in `extract::finalize_staging`.
- **Path safety.** All extracted names go through `util::safe_join`; unsafe
  entries (`..`, absolute) are skipped, not written.

## Conventions

- Errors use `anyhow`; surface context with `.with_context(...)`.
- `sevenz-rust2::Error` is wrapped with `anyhow!("7z: {e:?}")` at call sites.
- Add a cross-tool test (guarded by `have("tool")`) whenever touching a format's
  on-disk encoding, and a roundtrip test for any new format.
