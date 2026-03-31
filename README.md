# lines

A tiny Rust CLI for counting lines in a file or across a directory tree.

## What It Does

- Counts lines in a single file
- Counts total lines across a directory recursively
- Skips `.git` and `target` directories when scanning folders
- Treats files with NUL bytes as non-text during directory scans and counts them as `0`
- Uses a small amount of parallelism for larger directory scans

## Requirements

- Rust and Cargo installed

## Build

```bash
cargo build --release
```

The compiled binary will be available at:

```bash
target/release/lines
```

## Usage

```bash
lines [file-or-directory]
```

If you do not pass a path, `lines` counts the current working directory.

## Examples

Count the current directory:

```bash
cargo run --release
```

Count a specific directory:

```bash
cargo run --release -- src
```

Count a single file:

```bash
cargo run --release -- src/main.rs
```

Run the built binary directly:

```bash
./target/release/lines .
```

## Example Output

```text
1234 total lines in /path/to/project
187 lines in src/main.rs
```

## Notes

- Directory mode is recursive.
- Single-file mode counts the file directly.
- Passing more than one argument returns a usage error.

## Test

```bash
cargo test
```
