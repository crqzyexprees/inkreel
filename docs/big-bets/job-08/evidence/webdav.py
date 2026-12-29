# A minimal WebDAV-style file server for the bridge test: GET (ETag, If-None-Match) and PUT (If-Match), as Komikku uses.
import http.server, hashlib, os, sys
ROOT = sys.argv[1]; PORT = int(sys.argv[2])
class H(http.server.BaseHTTPRequestHandler):
    def path_(self): return os.path.join(ROOT, self.path.lstrip('/').replace('..', ''))
    def etag(self, p): return '"%s"' % hashlib.sha1(open(p, 'rb').read()).hexdigest()
    def do_GET(self):
        p = self.path_()
        if not os.path.isfile(p): self.send_response(404); self.end_headers(); return
        e = self.etag(p)
        if self.headers.get('If-None-Match') == e: self.send_response(304); self.end_headers(); return
        d = open(p, 'rb').read(); self.send_response(200); self.send_header('ETag', e); self.send_header('Content-Length', str(len(d))); self.end_headers(); self.wfile.write(d)
    def do_PUT(self):
        p = self.path_(); want = self.headers.get('If-Match')
        if want and os.path.isfile(p) and want != self.etag(p): self.send_response(412); self.end_headers(); return
        d = self.rfile.read(int(self.headers.get('Content-Length', 0))); os.makedirs(os.path.dirname(p), exist_ok=True)
        open(p + '.tmp', 'wb').write(d); os.replace(p + '.tmp', p); self.send_response(201); self.send_header('ETag', self.etag(p)); self.end_headers()
    def log_message(self, *a): pass
http.server.HTTPServer(('127.0.0.1', PORT), H).serve_forever()
