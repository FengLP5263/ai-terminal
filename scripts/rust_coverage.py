"""Run scripts/windows/project.ps1 coverage to measure Rust lines on Windows."""
import json
import os
from pathlib import Path
import subprocess
import tempfile

ROOT = Path(__file__).resolve().parents[1]


def source_lines(report):
    """Keep only instrumented Rust files in the app's src directory."""
    root = ROOT
    data, = report["data"]
    files = {}
    for entry in data["files"]:
        path = (root / entry["filename"]).resolve()
        if path.suffix != ".rs" or not path.is_relative_to(root / "src"):
            continue
        lines = entry["summary"]["lines"]
        covered, total = lines["covered"], lines["count"]
        name = path.relative_to(root).as_posix()
        if name in files or not 0 <= covered <= total:
            raise ValueError(f"Invalid or duplicate coverage for {name}")
        if total:
            files[name] = covered, total
    if not files:
        raise ValueError("No instrumented Rust lines found in src/")
    return files


def summary(files):
    covered = sum(hits for hits, _ in files.values())
    total = sum(count for _, count in files.values())
    percent = f"{100 * covered / total:.1f}"
    rows = [
        "## Rust line coverage on Windows", "",
        f"**{percent}%** ({covered:,} of {total:,} instrumented lines in `src/`).",
        "", "| File | Covered lines | Coverage |", "| --- | ---: | ---: |",
    ]
    for name, (hits, count) in sorted(files.items()):
        rows.append(f"| `{name}` | {hits:,} / {count:,} | {100 * hits / count:.1f}% |")
    return percent, "\n".join(rows) + "\n"


def main():
    output = ROOT / "output" / "coverage"
    output.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(dir=output) as temp:
        report = Path(temp) / "llvm.json"
        subprocess.run([
            "cargo", "llvm-cov", "--locked", "--offline", "--package", "ai-terminal",
            "--tests", "-j", "4", "--json", "--summary-only", "--output-path", str(report),
        ], cwd=ROOT, check=True, env={
            **os.environ, "CARGO_PROFILE_TEST_DEBUG": "0", "CARGO_INCREMENTAL": "0",
            "RUST_TEST_THREADS": "4",
        })
        files = source_lines(json.loads(report.read_text(encoding="utf-8")))
    percent, markdown = summary(files)
    path = output / "summary.md"
    path.write_text(markdown, encoding="utf-8")
    print(f"Rust line coverage: {percent}% ({path.relative_to(ROOT)})")
    if os.getenv("GITHUB_STEP_SUMMARY"):
        with open(os.environ["GITHUB_STEP_SUMMARY"], "a", encoding="utf-8") as stream:
            stream.write(markdown)
    if os.getenv("GITHUB_OUTPUT"):
        with open(os.environ["GITHUB_OUTPUT"], "a", encoding="utf-8") as stream:
            stream.write(f"percent={percent}\n")


if __name__ == "__main__":
    main()
