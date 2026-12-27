"""Loopback Studio Media demo. Jobs live in memory. Only videos need FFmpeg."""
import argparse
from concurrent.futures import ThreadPoolExecutor
import hashlib
from http.server import BaseHTTPRequestHandler, HTTPServer
import json
import re
import struct
import subprocess
from threading import Event
import zlib


ROUTE = re.compile(
    r"/v1/jobs/([0-9a-f]{8}-[0-9a-f]{4}-4[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12})(/content)?"
)
MODELS = {"image": "paint-1", "video": "clip-1"}
MIME = {"image": "image/png", "video": "video/mp4"}
MAX_JOBS = 64
MAX_BODY = 64 * 1024
MAX_RESULT = 256 * 1024


def png(rgb):
    def chunk(tag, data):
        return struct.pack(">I", len(data)) + tag + data + struct.pack(">I", zlib.crc32(tag + data))

    header = struct.pack(">IIBBBBB", 160, 90, 8, 2, 0, 0, 0)
    pixels = (b"\0" + rgb * 160) * 90
    return (b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", header)
            + chunk(b"IDAT", zlib.compress(pixels)) + chunk(b"IEND", b""))


def render(kind, rgb, cancelled, delay):
    if cancelled.wait(delay):
        return None
    if kind == "image":
        return png(rgb)
    # Only six hex digits enter the fixed filter. No prompt or user path is
    # passed to FFmpeg. Fragmented MP4 permits writing directly to stdout.
    cmd = [
        "ffmpeg", "-nostdin", "-loglevel", "error", "-f", "lavfi",
        "-i", f"color=c=0x{rgb.hex()}:s=160x90:r=12:d=1",
        "-threads", "1", "-c:v", "mpeg4", "-movflags", "frag_keyframe+empty_moov",
        "-fs", str(MAX_RESULT), "-f", "mp4", "pipe:1",
    ]
    try:
        data = subprocess.run(cmd, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL,
                              timeout=10, check=True).stdout
    except (OSError, subprocess.SubprocessError):
        return None
    return data if 0 < len(data) <= MAX_RESULT else None


class Job:
    def __init__(self, server, kind, digest):
        self.kind = kind
        self.digest = digest
        self.cancelled = Event()
        self.result = server.pool.submit(render, kind, digest[:3], self.cancelled, server.delay)

    def cancel(self):
        self.cancelled.set()
        self.result = None  # Drop the bytes and ignore a late encoder result.

    def status(self):
        if self.cancelled.is_set():
            return "cancelled"
        if not self.result.done():
            return "running"
        return "ready" if self.result.result() else "failed"


class Handler(BaseHTTPRequestHandler):
    timeout = 5
    protocol_version = "HTTP/1.1"

    def log_message(self, *args):
        pass

    def reply(self, code, body=b"", mime="application/json"):
        self.send_response(code)
        self.send_header("Content-Type", mime)
        self.send_header("Content-Length", str(len(body)))
        self.send_header("Cache-Control", "no-store")
        self.send_header("Connection", "close")
        self.end_headers()
        self.wfile.write(body)

    def submit(self, job_id, prior):
        if (self.headers.get_all("Idempotency-Key") != [job_id]
                or self.headers.get_content_type() != "application/json"
                or "Transfer-Encoding" in self.headers):
            return 400
        try:
            length, = self.headers.get_all("Content-Length", [])
            size = int(length)
            if not 0 < size <= MAX_BODY:
                return 413
            data = self.rfile.read(size)
            if len(data) != size:
                return 400
            body = json.loads(data.decode("utf-8"))
            if not isinstance(body, dict) or set(body) != {"id", "kind", "model", "prompt"}:
                return 400
            kind, prompt = body["kind"], body["prompt"]
            if (body["id"] != job_id or kind not in MODELS or body["model"] != MODELS[kind]
                    or not isinstance(prompt, str) or not prompt.strip() or "\0" in prompt
                    or len(prompt.encode()) > 8192):
                return 400
            digest = hashlib.sha256(prompt.encode()).digest()
        except (TypeError, ValueError, RecursionError):
            return 400
        if prior:
            return 200 if (prior.kind, prior.digest) == (kind, digest) else 409
        if len(self.server.jobs) >= MAX_JOBS:
            return 429
        self.server.jobs[job_id] = Job(self.server, kind, digest)
        return 202

    def dispatch(self):
        match = ROUTE.fullmatch(self.path)
        if not match or (match[2] and self.command != "GET"):
            return self.reply(404)
        job_id = match[1]
        job = self.server.jobs.get(job_id)
        if self.command == "PUT":
            return self.reply(self.submit(job_id, job))
        if job is None:
            return self.reply(404)
        if self.command == "DELETE":
            job.cancel()
        status = job.status()
        if match[2]:
            if status != "ready":
                return self.reply(409)
            return self.reply(200, job.result.result(), MIME[job.kind])
        self.reply(200, json.dumps({"id": job_id, "status": status}).encode())

    do_PUT = do_GET = do_DELETE = dispatch


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--port", type=int, default=8911, help="loopback port (default 8911)")
    parser.add_argument("--delay", type=float, default=3, help="seconds before rendering (default 3)")
    args = parser.parse_args()
    if not 0 <= args.port <= 65535 or not 0 <= args.delay <= 60:
        parser.error("expected a port from 0 to 65535 and a delay from 0 to 60 seconds")
    # The HTTP thread owns the bounded job table. Only rendering runs in parallel.
    with HTTPServer(("127.0.0.1", args.port), Handler) as server, ThreadPoolExecutor(2) as pool:
        server.jobs = {}
        server.delay = args.delay
        server.pool = pool
        print(f"http://127.0.0.1:{server.server_port}/v1", flush=True)
        try:
            server.serve_forever()
        except KeyboardInterrupt:
            for job in server.jobs.values():
                job.cancel()


if __name__ == "__main__":
    main()
