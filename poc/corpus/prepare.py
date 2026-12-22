#!/usr/bin/env python3
"""Stage 1 of T02: write deterministic fixtures, stdin files, and jobs.

Runs inside the pinned T01 oracle container. Source specifications are
mounted read-only at /source and the output directory is writable at /out.
"""

from __future__ import annotations

import os
import shutil
import sys
from pathlib import Path

SOURCE = Path(os.environ.get("CORPUS_SOURCE", "/source"))
OUT = Path(os.environ.get("CORPUS_OUT", "/out"))

sys.path.insert(0, str(SOURCE))

import model  # noqa: E402


def clean_dir(path: Path) -> None:
    if path.exists():
        shutil.rmtree(path)
    path.mkdir(parents=True, exist_ok=True)


def main() -> int:
    OUT.mkdir(parents=True, exist_ok=True)
    clean_dir(OUT / "fixtures")
    clean_dir(OUT / "stdin")
    if (OUT / "results.json").exists():
        (OUT / "results.json").unlink()
    if (OUT / "catalog").exists():
        shutil.rmtree(OUT / "catalog")

    for rel_path, content in model.fixture_files().items():
        target = OUT / "fixtures" / rel_path
        target.parent.mkdir(parents=True, exist_ok=True)
        target.write_bytes(content)

    jobs = model.build_jobs()
    serializable = []
    for job in jobs:
        stdin_text = job.pop("stdin_text", None)
        if stdin_text is not None:
            rel = model.stdin_filename(job["id"])
            path = OUT / rel
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_bytes(stdin_text.encode("utf-8"))
            job["stdin"] = f"/jobs/{rel}"
        serializable.append(job)

    (OUT / "jobs.json").write_text(
        model.dumps_json({"jobs": serializable}),
        encoding="utf-8",
    )
    print(f"prepared {len(serializable)} oracle jobs and {len(model.fixture_files())} fixtures")
    return 0


if __name__ == "__main__":
    sys.exit(main())
