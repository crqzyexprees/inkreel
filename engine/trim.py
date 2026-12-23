"""Cut the pinned Suwayomi-Server jar down to what extensions need (classes are copied unmodified,
MPL-2.0 and their own licences stay as they are). usage: trim.py <Suwayomi-Server.jar> <out.jar> <dir of our classes>"""
import os, sys, warnings, zipfile
warnings.simplefilter("ignore")
src, out, ours = sys.argv[1:4]
KEEP = ('kotlin/', 'kotlinx/coroutines/', 'kotlinx/serialization/', 'kotlinx/io/', 'kotlinx/datetime/', 'okhttp3/', 'okio/', 'rx/',
        'org/jsoup/', 'org/json/', 'uy/kohesive/', 'org/koin/', 'co/touchlab/', 'eu/kanade/tachiyomi/',
        'suwayomi/tachidesk/manga/impl/util/lang/', 'xyz/nulldev/', 'android/', 'androidx/', 'com/android/internal', 'app/cash/',
        'com/typesafe/config/', 'io/github/config4k', 'io/github/oshai', 'org/slf4j/', 'ch/qos/logback/', 'ca/gosyer/',
        'com/russhwolf/', 'nl/adaptivity/', 'org/bouncycastle/crypto/', 'com/squareup/', 'jni/', 'ca/mpreg', 'tachiyomi/',
        'META-INF/services/', 'org/objectweb/asm', 'net/dongliu/apk', 'com/googlecode/', 'com/github/luben/', 'linux/', 'darwin/', 'win/')
RES = ('compat-reference.conf', 'server-reference.conf', 'logback.xml', 'reference.conf')
z = zipfile.ZipFile(src); o = zipfile.ZipFile(out, 'w', zipfile.ZIP_DEFLATED, compresslevel=9); seen = set()
for root, _, files in os.walk(ours):          # our classes first: they replace Suwayomi's (NetworkHelper)
    for f in files:
        p = os.path.join(root, f); n = os.path.relpath(p, ours).replace(os.sep, '/'); seen.add(n); o.write(p, n)
for i in z.infolist():
    n = i.filename
    if n.endswith('/') or n in seen: continue
    res = n.startswith(('META-INF/services/', 'kotlin/')) and not n.endswith('.class') or n in RES \
        or n.startswith('okhttp3/internal/idn') and not n.endswith('.class')
    if n.startswith(KEEP) or res:
        seen.add(n); o.writestr(i, z.read(i))
o.close(); print(out, os.path.getsize(out))
