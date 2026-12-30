#!/usr/bin/env bash
# Builds the `tegas` program for one system and writes it, with its SHA-256 sum,
# to dist/. It also writes to bytes/NAME/ the sample PDFs that the program makes,
# and their sums, to compare the systems. Each is made two times, and a program
# that makes two different ones stops the release.
# Usage: scripts/release-build.sh NAME (such as linux-x86_64)
set -euo pipefail
cd "$(dirname "$0")/.."
name=tegas-${1:?name the system}
exe=""
case $1 in
  # Static, so that they run on every Linux, old or new. Needs musl-gcc.
  linux-x86_64) target=x86_64-unknown-linux-musl ;;
  linux-arm64) target=aarch64-unknown-linux-musl ;;
  macos-arm64) target=aarch64-apple-darwin ;;
  macos-x86_64) target=x86_64-apple-darwin ;;
  windows-x86_64)
    target=x86_64-pc-windows-msvc exe=.exe
    # No Visual C++ runtime needed on the computer that runs it.
    export RUSTFLAGS="-C target-feature=+crt-static"
    ;;
  *) echo "unknown system: $1" >&2; exit 2 ;;
esac
case $target in
  *-musl) export "CC_${target//-/_}=musl-gcc" ;;
esac
rustc -vV
rustup target add "$target"
cargo build --locked --release -p tegas-cli --target "$target"
mkdir -p dist "bytes/$1"
cp "${CARGO_TARGET_DIR:-target}/$target/release/tegas$exe" "dist/$name$exe"
"dist/$name$exe" --version
python3 - "dist/$name$exe" "bytes/$1" <<'PY'
import hashlib, json, pathlib, subprocess, sys

program, out = pathlib.Path(sys.argv[1]).resolve(), pathlib.Path(sys.argv[2])
samples = pathlib.Path("conformance/samples")
listed = json.loads((samples / "samples.json").read_bytes())
lines, unsteady = [], []
for sample in listed:
    if sample.get("attachments"):
        continue
    first = out / sample["file"].replace(".tegas", ".pdf")
    second = first.with_suffix(".second.pdf")
    for pdf in first, second:
        subprocess.run([program, "export", "pdf", samples / sample["file"], "-o", pdf], check=True)
    if first.read_bytes() == second.read_bytes():
        second.unlink()
    else:
        unsteady.append(first.name)
    lines.append(f"{hashlib.sha256(first.read_bytes()).hexdigest()}  {first.name}\n")
if not lines:
    sys.exit("no sample was exported")
(out / "SHA256SUMS").write_bytes("".join(lines).encode())
if unsteady:
    sys.exit(f"these PDFs came out different the second time: {unsteady}")
digest = hashlib.sha256(program.read_bytes()).hexdigest()
program.with_name(program.name.removesuffix(".exe") + ".sha256").write_bytes(f"{digest}  {program.name}\n".encode())
PY
