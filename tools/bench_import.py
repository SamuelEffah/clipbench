"""Time local video upload through the first readable editor preview."""
import argparse
import http.client
import json
import os
import re
import subprocess
import sys
import tempfile
import time
from pathlib import Path
from urllib.parse import urlencode

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / "scripts"))
import ffmpeg_env  # noqa: E402


def server_port(server, log, timeout):
    deadline = time.monotonic() + timeout
    while server.poll() is None and time.monotonic() < deadline:
        match = re.search(r"Clip bench on http://127\.0\.0\.1:(\d+)/", log.read_text(errors="replace"))
        if match:
            return int(match[1])
        time.sleep(0.05)
    raise RuntimeError(f"Clipbench did not start\n{log.read_text(errors='replace').strip()}")


def request(port, timeout, method, path, body=None, headers=None):
    connection = http.client.HTTPConnection("127.0.0.1", port, timeout=timeout)
    try:
        connection.request(method, path, body, headers or {})
        response = connection.getresponse()
        data = response.read()
        if response.status != 200:
            raise RuntimeError(f"{method} {path}: HTTP {response.status} {data.decode(errors='replace')}")
        return json.loads(data)
    finally:
        connection.close()


def benchmark(source, port, timeout):
    request(port, timeout, "POST", "/api/project-create", json.dumps({"name": "benchmark"}),
            {"Content-Type": "application/json"})
    deadline = time.monotonic() + timeout

    def remaining():
        seconds = deadline - time.monotonic()
        if seconds <= 0:
            raise TimeoutError("Import benchmark timed out")
        return seconds

    started = time.perf_counter()
    query = urlencode({"name": source.name, "project": "benchmark"})
    with source.open("rb") as video:
        uploaded = request(port, remaining(), "POST", f"/api/upload-video?{query}", video,
                           {"Content-Length": str(source.stat().st_size), "Content-Type": "application/octet-stream"})
    upload_done = time.perf_counter()
    library = request(port, remaining(), "GET", "/api/library?project=benchmark")
    entry = next((item for item in library if item["path"] == uploaded["path"]), None)
    if entry is None:
        raise RuntimeError("The uploaded video could not be read in the project library")
    library_done = time.perf_counter()

    vid = entry["id"]
    direct = entry["ready"]
    if not direct:
        path = f"/api/proxy/{vid}"
        status = request(port, remaining(), "POST", path)
        while status["state"] == "working":
            status = request(port, remaining(), "GET", f"{path}?wait=1")
        if status["state"] != "ready":
            raise RuntimeError(status.get("message") or "Preview preparation failed")
    preview_done = time.perf_counter()
    subprocess.run(
        ["ffprobe", "-v", "error", "-show_entries", "format=duration", f"http://127.0.0.1:{port}/media/{vid}"],
        stdout=subprocess.DEVNULL, check=True, timeout=remaining(),
    )
    metadata_done = time.perf_counter()

    print(f"{source.name} ({entry['duration']:.1f} s, {source.stat().st_size / 1024**2:.1f} MiB)")
    print(f"Upload and register     {upload_done - started:8.3f} s")
    print(f"Refresh media library  {library_done - upload_done:8.3f} s")
    if direct:
        print("Prepare preview             skipped (direct playback)")
    else:
        print(f"Prepare preview        {preview_done - library_done:8.3f} s")
    print(f"Read preview metadata  {metadata_done - preview_done:8.3f} s")
    print(f"Total                  {metadata_done - started:8.3f} s")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("video", type=Path, help="local video file to import")
    parser.add_argument("--timeout", type=int, default=600, help="seconds allowed for import and preview (default: 600)")
    args = parser.parse_args()
    source = args.video.resolve()
    if not source.is_file() or args.timeout <= 0:
        parser.error("provide an existing video file and a positive timeout")

    ffmpeg_env.activate()
    with tempfile.TemporaryDirectory(prefix="clipbench-import-") as directory:
        workspace = Path(directory)
        env = dict(os.environ, CLIPBENCH_WORKSPACE=str(workspace), CLIPBENCH_DATA=str(workspace / "data"))
        # Measure source playback without optional transcription and suggestion jobs.
        env["CLIPBENCH_PREPARE"] = "0"
        log = workspace / "server.log"
        with log.open("wb") as output, subprocess.Popen(
            [sys.executable, "-u", str(ROOT / "scripts" / "clipper.py"), "--port", "0", "--no-open"],
            env=env, stdout=output, stderr=subprocess.STDOUT,
        ) as server:
            try:
                benchmark(source, server_port(server, log, 30), args.timeout)
            finally:
                if server.poll() is None:
                    server.terminate()
                    try:
                        server.wait(timeout=5)
                    except subprocess.TimeoutExpired:
                        server.kill()


if __name__ == "__main__":
    try:
        main()
    except (OSError, RuntimeError, http.client.HTTPException, subprocess.SubprocessError) as err:
        sys.exit(f"Benchmark failed: {err}")
