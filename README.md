# pak

A friendly command-line tool to **pack, compress and extract all common archive
formats**, with dual progress bars, glob filters and tool-compatible password
protection.

## Features

- **Formats**: `zip`, `7z`, `tar`, `tar.gz`/`tgz`, `tar.bz2`/`tbz2`,
  `tar.xz`/`txz`, `tar.zst`/`tzst`, and bare `gz` / `bz2` / `xz` / `zst` streams.
  The format is inferred from the output file's extension.
- **Two progress bars**: an *overall* bar and a *current file* bar, each showing
  percentage, transferred bytes, elapsed time, ETA and throughput.
- **Passwords**: AES-256 encryption for `zip` (WinZip AES, readable by 7-Zip /
  WinRAR) and AES-256 for `7z` (readable by 7-Zip). `-p` prompts interactively
  (twice when creating) if no value is given.
- **Glob filters**: `--include` / `--exclude` to pick exactly what is packed.
- **Smart extraction**: if an archive has a single top-level entry it is placed
  directly into the destination; otherwise everything is nested under a folder
  named after the archive (no "tar bombs").
- **Safe by design**: archives are written to a temp file and renamed on
  success; extraction happens in a staging directory. A `Ctrl-C` at any point
  removes the partial output and exits cleanly (code 130).

## Usage

```sh
# Compress (format from the output extension)
pak c out.tar.zst src/ readme.md
pak c out.tar.gz src/ -l 9            # choose a compression level

# Encrypt (zip / 7z only). Put -p last to be prompted (entered twice):
pak c backup.zip photos/ -p
pak c backup.7z  photos/ -p secret   # or inline; -p=secret also works

# Filter what gets packed
pak c src.zip ./proj --exclude '**/*.log' --exclude '**/target/**'
pak c rs.zip  ./proj --include  '**/*.rs'

# Extract (into the current dir, or with -C into a chosen dir)
pak x out.tar.zst
pak x backup.zip -C ./restore -p secret

# List contents
pak l backup.zip
```

### Help

- `pak -h` — concise summary.
- `pak --help` — full help for the tool and every subcommand.
- `pak <cmd> -h` / `pak <cmd> --help` — help for that subcommand.

## Compression levels

| Format       | `-l` range | Default |
|--------------|-----------|---------|
| gzip / xz    | 0–9       | 6       |
| bzip2        | 1–9       | 9       |
| zstd         | 1–22      | 3       |

## Notes on password compatibility

- Encrypted **zip** uses WinZip **AES-256**. It is read by 7-Zip, WinRAR and
  recent Info-ZIP builds, but *not* by the legacy `unzip` (which predates the
  AES extension).
- Encrypted **7z** uses **AES-256** and is read by the official 7-Zip tools.
- The plain `tar.*` family has no standard encryption, so `--password` is
  rejected for those formats (pak will tell you to use `.zip` or `.7z`).

## Development

```sh
cargo build --release        # binary at target/release/pak
cargo test                   # unit + integration tests
```

The test suite (42 tests) covers per-format round trips, byte-for-byte fidelity,
cross-checks against the system `tar` / `zip` / `unzip` / `xz` / `zstd` / `7z`
tools — in both directions and including AES-encrypted `zip`/`7z` — plus
wrong-password failures, glob filtering, smart extraction and partial-output
cleanup. Cross-tool tests self-skip when a given tool is absent.
