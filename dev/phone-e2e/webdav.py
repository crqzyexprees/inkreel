# A small WebDAV server for the check: GET (ETag, If-None-Match), PUT (If-Match), MKCOL. Tags are
# compared without quotes or W/, as lenient servers do, so Komikku's bare tags match.
import http.server, hashlib, os, sys
ROOT = sys.argv[1]; PORT = int(sys.argv[2]); LOG = sys.argv[3]
bare = lambda t: (t or '').strip().removeprefix('W/').strip('"')
class H(http.server.BaseHTTPRequestHandler):
    def path_(self): return os.path.join(ROOT, self.path.lstrip('/').replace('..', ''))
    def etag(self, p): return '"%s"' % hashlib.sha1(open(p, 'rb').read()).hexdigest()[:12]
    def done(self, code, etag=None, body=b''):
        open(LOG, 'a').write('%s %s %s %s\n' % (self.command, self.path, code, etag or ''))
        self.send_response(code)
        if etag: self.send_header('ETag', etag)
        self.send_header('Content-Length', str(len(body))); self.end_headers(); self.wfile.write(body)
    def do_MKCOL(self):
        p = self.path_()
        if os.path.isdir(p): return self.done(405)
        os.makedirs(p); self.done(201)
    def do_GET(self):
        p = self.path_()
        if not os.path.isfile(p): return self.done(404)
        e = self.etag(p)
        if bare(self.headers.get('If-None-Match')) == bare(e): return self.done(304, e)
        self.done(200, e, open(p, 'rb').read())
    def do_PUT(self):
        p = self.path_(); want = self.headers.get('If-Match')
        d = self.rfile.read(int(self.headers.get('Content-Length', 0)))
        if want and (not os.path.isfile(p) or bare(want) != bare(self.etag(p))): return self.done(412)
        if not os.path.isdir(os.path.dirname(p)): return self.done(409)
        open(p + '.tmp', 'wb').write(d); os.replace(p + '.tmp', p); self.done(201, self.etag(p))
    def log_message(self, *a): pass
http.server.ThreadingHTTPServer(('127.0.0.1', PORT), H).serve_forever()
