#!/usr/bin/env python3
"""Serve only the browser bundle and the explicitly selected local dev config."""
from http.server import SimpleHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path
import json, ssl, os
ROOT = Path(__file__).resolve().parent
class Handler(SimpleHTTPRequestHandler):
    def __init__(self,*a,**kw): super().__init__(*a,directory=str(ROOT/'www'),**kw)
    def do_GET(self):
        if self.path == '/config.json':
            config = ROOT/'.local/config.json'
            if not config.exists(): self.send_error(404); return
            data = config.read_bytes()
            self.send_response(200); self.send_header('Content-Type','application/json'); self.send_header('Cache-Control','no-store'); self.end_headers(); self.wfile.write(data)
        else: super().do_GET()
    def end_headers(self):
        self.send_header('X-Content-Type-Options','nosniff')
        self.send_header('Referrer-Policy','strict-origin-when-cross-origin')
        if self.path.endswith('.wasm'): self.send_header('Cache-Control','no-cache')
        super().end_headers()
server = ThreadingHTTPServer(('127.0.0.1', int(os.environ.get('FEINOTES_WEB_PORT','4173'))), Handler)
if os.environ.get('FEINOTES_WEB_TLS') == '1':
    context=ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
    context.load_cert_chain(ROOT/'.local/localhost-cert.pem',ROOT/'.local/localhost-key.pem')
    # Chrome opens speculative sockets. Do the TLS handshake in the worker,
    # so an idle preconnection cannot stall all CSS/WASM requests.
    def tls_request(request, address):
        secured=None
        try:
            request.settimeout(15)
            secured=context.wrap_socket(request,server_side=True)
            secured.settimeout(None)
            server.finish_request(secured,address)
        except (ssl.SSLError,TimeoutError,ConnectionError,OSError):
            pass
        finally:
            server.shutdown_request(secured or request)
    server.process_request_thread=tls_request
server.serve_forever()
