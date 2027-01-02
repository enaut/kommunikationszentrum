#!/usr/bin/env python3
"""Serve the static Admin SPA and forward OIDC traffic to SolaWi."""

from __future__ import annotations

import http.client
import mimetypes
import os
import re
import signal
import threading
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path
from urllib.parse import unquote, urlsplit

WEB_ROOT = Path(__file__).resolve().parent / "static"
SOLAWIS_NETWORK_ALIAS = os.environ.get(
    "SOLAWIS_NETWORK_ALIAS", "solawispielplatz"
).strip()
if not re.fullmatch(r"[A-Za-z0-9_.-]+", SOLAWIS_NETWORK_ALIAS):
    raise SystemExit("SOLAWIS_NETWORK_ALIAS must be a container-network hostname")

HOP_BY_HOP_HEADERS = {
    "connection",
    "keep-alive",
    "proxy-authenticate",
    "proxy-authorization",
    "te",
    "trailers",
    "transfer-encoding",
    "upgrade",
}


class QuietHandler(BaseHTTPRequestHandler):
    def log_message(self, _format: str, *args: object) -> None:
        return


class AdminStaticHandler(QuietHandler):
    def do_GET(self) -> None:
        self._serve_file(include_body=True)

    def do_HEAD(self) -> None:
        self._serve_file(include_body=False)

    def _serve_file(self, *, include_body: bool) -> None:
        request_path = unquote(urlsplit(self.path).path).lstrip("/")
        candidate = (WEB_ROOT / request_path).resolve()
        if not candidate.is_relative_to(WEB_ROOT):
            self.send_error(404)
            return

        if candidate.is_dir():
            candidate = candidate / "index.html"
        if not candidate.is_file():
            # Dioxus client routes, including /callback, are handled by the SPA.
            if Path(request_path).suffix:
                self.send_error(404)
                return
            candidate = WEB_ROOT / "index.html"
        if not candidate.is_file():
            self.send_error(500, "Admin bundle is missing index.html")
            return

        content = candidate.read_bytes()
        self.send_response(200)
        content_type = mimetypes.guess_type(candidate.name)[0]
        self.send_header("Content-Type", content_type or "application/octet-stream")
        self.send_header("Content-Length", str(len(content)))
        self.send_header("X-Content-Type-Options", "nosniff")
        self.end_headers()
        if include_body:
            self.wfile.write(content)


class OidcProxyHandler(QuietHandler):
    def do_GET(self) -> None:
        self._forward()

    def do_HEAD(self) -> None:
        self._forward()

    def do_POST(self) -> None:
        self._forward()

    def do_OPTIONS(self) -> None:
        self._forward()

    def _forward(self) -> None:
        content_length = int(self.headers.get("Content-Length", "0"))
        request_body = self.rfile.read(content_length) if content_length else None
        request_headers = {
            key: value
            for key, value in self.headers.items()
            if key.lower() not in HOP_BY_HOP_HEADERS and key.lower() != "host"
        }
        request_headers["Host"] = self.headers.get("Host", "127.0.0.1:8000")
        request_headers["X-Forwarded-Host"] = request_headers["Host"]
        request_headers["X-Forwarded-Proto"] = "http"
        request_headers["Connection"] = "close"

        connection = http.client.HTTPConnection(SOLAWIS_NETWORK_ALIAS, 8000, timeout=30)
        try:
            connection.request(
                self.command,
                self.path,
                body=request_body,
                headers=request_headers,
            )
            response = connection.getresponse()
            response_body = response.read()
            self.send_response(response.status, response.reason)
            for key, value in response.getheaders():
                if key.lower() not in HOP_BY_HOP_HEADERS:
                    self.send_header(key, value)
            self.end_headers()
            if self.command != "HEAD" and response_body:
                self.wfile.write(response_body)
        except (OSError, http.client.HTTPException) as error:
            self.send_error(502, f"Unable to reach SolaWi container: {error}")
        finally:
            connection.close()


def main() -> None:
    if not (WEB_ROOT / "index.html").is_file():
        raise SystemExit(f"Admin bundle not found under {WEB_ROOT}")

    servers = [
        ThreadingHTTPServer(("0.0.0.0", 8080), AdminStaticHandler),
        ThreadingHTTPServer(("0.0.0.0", 8000), OidcProxyHandler),
    ]
    threads = [
        threading.Thread(target=server.serve_forever, daemon=True) for server in servers
    ]
    for thread in threads:
        thread.start()

    stopped = threading.Event()
    signal.signal(signal.SIGTERM, lambda *_args: stopped.set())
    signal.signal(signal.SIGINT, lambda *_args: stopped.set())
    try:
        while not stopped.wait(1):
            if not all(thread.is_alive() for thread in threads):
                raise RuntimeError("An HTTP server stopped unexpectedly")
    finally:
        for server in servers:
            server.shutdown()
            server.server_close()


if __name__ == "__main__":
    main()
