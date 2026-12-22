#!/usr/bin/env python3
"""Batch driver executed inside the pinned T01 oracle container.

This file is mounted read-only into the container at
/opt/corpus/oracle_batch.py. It imports the T01 runner from /opt/oracle and
runs a list of jobs sequentially. The host generator only orchestrates
Docker; every oracle tool is launched inside the isolated container by the
pinned T01 runner.

Usage (inside the container):
    python3 /opt/corpus/oracle_batch.py /jobs/jobs.json
"""

from __future__ import annotations

import json
import os
import shutil
import sys

sys.path.insert(0, "/opt/oracle")

import oracle_run  # noqa: E402


def main(argv: list[str]) -> int:
    if len(argv) != 2:
        print(json.dumps({"error": "usage: oracle_batch.py JOBS_JSON"}))
        return 2

    with open(argv[1], "r", encoding="utf-8") as handle:
        payload = json.load(handle)

    def clean_workdir() -> None:
        """Give every job a fresh /work directory."""
        for entry in os.scandir("/work"):
            if entry.is_dir(follow_symlinks=False):
                shutil.rmtree(entry.path)
            else:
                os.unlink(entry.path)

    results = []
    for job in payload["jobs"]:
        clean_workdir()
        try:
            result = oracle_run.run_tool(
                job["tool"],
                list(job.get("args", [])),
                stdin_path=job.get("stdin"),
                timeout=float(job.get("timeout", oracle_run.DEFAULT_TIMEOUT)),
                fixture_dir=job.get("fixture_dir"),
                output_cap=int(job.get("output_cap", oracle_run.DEFAULT_OUTPUT_CAP)),
            )
            result["id"] = job["id"]
        except Exception as error:  # noqa: BLE001 - emit per-job failures as JSON.
            result = {
                "id": job.get("id"),
                "error": type(error).__name__,
                "message": str(error),
            }
        results.append(result)

    print(json.dumps({"results": results}, sort_keys=True))
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
