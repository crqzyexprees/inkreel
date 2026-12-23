// Test only: the wide comparison. For every extension jar, with the network replaced by canned pages:
//   fit    : learn which CSS selectors the extension asks for, build a page that satisfies them, save it
//   replay : load the saved page
// then run popular, search, details, chapters, page list and write every request and result to a line.
// Run it once on the stock jar (fit) and once on the small engine's jar (replay) and diff the two files.
import java.util.*; import java.nio.file.*; import java.net.*; import java.util.regex.*;
import eu.kanade.tachiyomi.source.*; import eu.kanade.tachiyomi.source.model.*; import eu.kanade.tachiyomi.source.online.HttpSource; import okhttp3.*;
public class Fit {
  public static final Set<String> seen = Collections.synchronizedSet(new LinkedHashSet<>());
  public static void rec(String q) { if (q != null && q.length() < 300 && !q.startsWith("meta[http-equiv=content-type]")) seen.add(q); }
  static final List<String> reqs = Collections.synchronizedList(new ArrayList<>());
  static volatile String HTML = "";
  static final String JSON = "{\"result\":\"ok\",\"success\":true,\"status\":200,\"total\":3,\"page\":1,\"data\":[" + item(1) + "," + item(2) + "," + item(3) + "],\"results\":[" + item(1) + "," + item(2) + "],\"items\":[" + item(1) + "," + item(2) + "]}";
  static String item(int i) { return "{\"id\":" + i + ",\"title\":\"Title " + i + "\",\"name\":\"Title " + i + "\",\"slug\":\"title-" + i + "\",\"url\":\"/manga/title-" + i + "/\",\"cover\":\"/c/" + i + ".jpg\",\"thumbnail\":\"/c/" + i + ".jpg\"}"; }

  // ---- a page that satisfies a set of selectors ----
  static List<String> split(String s, String seps) { List<String> out = new ArrayList<>(); int depth = 0; StringBuilder b = new StringBuilder(); char quote = 0;
    for (char c : s.toCharArray()) { if (quote != 0) { if (c == quote) quote = 0; b.append(c); continue; } if (c == '"' || c == '\'') { quote = c; b.append(c); continue; }
      if (c == '[' || c == '(') depth++; if (c == ']' || c == ')') depth--; if (depth == 0 && seps.indexOf(c) >= 0) { if (b.length() > 0) out.add(b.toString()); b.setLength(0); } else b.append(c); }
    if (b.length() > 0) out.add(b.toString()); return out; }
  static final Pattern TAG = Pattern.compile("^[a-zA-Z][\\w-]*"), ID = Pattern.compile("#([\\w-]+)"), CLS = Pattern.compile("\\.([\\w-]+)"), ATTR = Pattern.compile("\\[\\s*([^\\]=~^$*!\\s]+)\\s*(?:([~^$*]?=)\\s*([^\\]]*))?\\]"), PSEUDO = Pattern.compile(":([\\w-]+)(\\(((?:[^()]|\\([^()]*\\))*)\\))?");
  static final Set<String> VOID = Set.of("img", "input", "meta", "link", "br", "hr", "source");
  static String unq(String v) { v = v.trim(); if (v.length() >= 2 && (v.charAt(0) == '"' || v.charAt(0) == '\'')) v = v.substring(1, v.length() - 1); return v; }
  static String esc(String v) { return v.replace("&", "&amp;").replace("\"", "&quot;").replace("<", "&lt;"); }
  static String chain(List<String> parts, int at, int i, String inner, String parent) { if (at >= parts.size()) return inner;
    String c = parts.get(at); StringBuilder sib = new StringBuilder();
    if (c.indexOf('\u001f') >= 0) { String[] ss = c.split("\u001f"); for (int k = 0; k < ss.length - 1; k++) sib.append(chain(List.of(ss[k]), 0, i, "", parent)); c = ss[ss.length - 1]; }   // "a + b": a, then b, side by side
    String rest = c; StringBuilder text = new StringBuilder(), kids = new StringBuilder();
    Matcher pm = PSEUDO.matcher(c); while (pm.find()) { String n = pm.group(1), arg = pm.group(3); if (arg == null) continue;
      if (n.startsWith("contains") && !n.equals("containsData")) text.append(unq(arg)).append(' '); else if (n.equals("has")) kids.append(page1(arg, i, "")); }
    rest = PSEUDO.matcher(rest).replaceAll("");
    Map<String,String> at2 = new LinkedHashMap<>(); Matcher am = ATTR.matcher(rest); while (am.find()) { String k = am.group(1), op = am.group(2), v = am.group(3); if (k.startsWith("^") || k.startsWith("abs:")) continue; at2.put(k, op == null ? null : "~=".equals(op) ? "x" : unq(v)); }
    rest = ATTR.matcher(rest).replaceAll("");
    Matcher tm = TAG.matcher(rest); String tag = tm.find() ? tm.group().toLowerCase() : "div"; Matcher im = ID.matcher(rest); String id = im.find() ? im.group(1) : null;
    List<String> cls = new ArrayList<>(); Matcher cm = CLS.matcher(rest); while (cm.find()) cls.add(cm.group(1));
    String u = "/manga/title-" + i + "/"; Map<String,String> def = new LinkedHashMap<>(); def.put("href", u + "chapter-" + i + "/"); def.put("src", "https://img.example.org/i/" + i + ".jpg"); def.put("data-src", "https://img.example.org/d/" + i + ".jpg");
    def.put("title", "Title " + i); def.put("alt", "Title " + i); def.put("content", "Title " + i); def.put("value", "" + i); def.put("datetime", "2024-01-0" + (i + 1) + "T00:00:00Z"); def.put("data-id", "" + i);
    if (tag.equals("a")) def.put("href", u);
    for (var e : at2.entrySet()) { String v = e.getValue(); if (v == null) v = def.getOrDefault(e.getKey(), "v" + i); def.put(e.getKey(), v); }
    StringBuilder b = new StringBuilder("<" + tag); if (id != null) b.append(" id=\"" + id + "\""); if (!cls.isEmpty()) b.append(" class=\"" + String.join(" ", cls) + "\"");
    for (var e : def.entrySet()) b.append(" " + e.getKey() + "=\"" + esc(e.getValue()) + "\""); b.append(">");
    if (!VOID.contains(tag)) { boolean last = at == parts.size() - 1; if (tag.equals("script") || tag.equals("style")) b.append(text); else { b.append(esc(text.toString())); if (last) b.append("Title " + i + " Chapter " + (i + 1)); b.append(kids).append(chain(parts, at + 1, i, inner, tag)); } b.append("</" + tag + ">"); }
    String h = b.toString();
    if ((tag.equals("td") || tag.equals("th")) && !parent.equals("tr")) h = "<table><tbody><tr>" + h + "</tr></tbody></table>"; else if (tag.equals("tr") && !Set.of("tbody", "thead", "table").contains(parent)) h = "<table><tbody>" + h + "</tbody></table>";
    else if ((tag.equals("tbody") || tag.equals("thead")) && !parent.equals("table")) h = "<table>" + h + "</table>"; else if (tag.equals("option") && !parent.equals("select")) h = "<select>" + h + "</select>";
    return sib + h; }
  static String page1(String selector, int i, String inner) { StringBuilder b = new StringBuilder(); for (String alt : split(selector, ",")) { List<String> parts = split(alt.trim().replaceAll("\\s*[+~]\\s*(?![^\\[(]*[\\])])(?!=)", "\u001f"), " >"); if (!parts.isEmpty()) b.append(chain(parts, 0, i, inner, "body")); } return b.toString(); }
  static String page(Collection<String> sels) { List<String> l = new ArrayList<>(sels); StringBuilder inner = new StringBuilder();
    for (int rep = 0; rep < 1; rep++) for (String s : l.subList(0, Math.min(40, l.size()))) try { inner.append(page1(s, 0, "")); } catch (Throwable t) {}
    StringBuilder b = new StringBuilder("<html><head><title>Title 1</title></head><body>");
    for (String s : l.subList(0, Math.min(120, l.size()))) for (int i = 1; i <= 3; i++) try { b.append(page1(s, i, inner.toString().replace("title-0", "title-" + i).replace("Title 0", "Title " + i).replace("/0.jpg", "/" + i + ".jpg"))); } catch (Throwable t) {}
    return b.append("</body></html>").toString(); }

  // ---- one extension ----
  static String ex(Throwable t) { Throwable r = t; while (r.getCause() != null) r = r.getCause(); return r.getClass().getName() + ":" + String.valueOf(r.getMessage()).split("\n")[0].replaceAll("@[0-9a-f]{5,}", "@"); }
  static String mangas(MangasPage m) { StringBuilder b = new StringBuilder("OK next=" + m.getHasNextPage() + " n=" + m.getMangas().size()); for (SManga x : m.getMangas()) b.append("|" + x.getUrl() + "~" + x.getTitle() + "~" + x.getThumbnail_url()); return b.toString(); }
  interface Call { String run() throws Throwable; }
  static String safe(Call c) { try { return c.run(); } catch (Throwable t) { if (System.getenv("FIT_DEBUG") != null) t.printStackTrace(); return "ERR " + ex(t); } }
  static String g(java.util.function.Supplier<Object> s) { try { return String.valueOf(s.get()); } catch (Throwable t) { return "<unset>"; } }
  /** [popular, search, details, chapters, pages, items(popular), items(search), chapters n, pages n] */
  static String[] phases(Source s) { String[] r = new String[5]; SManga[] first = new SManga[1]; int[] n = new int[4];
    r[0] = safe(() -> { MangasPage m = Engine.<MangasPage>run((sc, k) -> s.getPopularManga(1, k)); n[0] = m.getMangas().size(); if (n[0] > 0) first[0] = m.getMangas().get(0); return mangas(m); });
    r[1] = safe(() -> { MangasPage m = Engine.<MangasPage>run((sc, k) -> s.getSearchManga(1, "title", s.getFilterList(), k)); n[1] = m.getMangas().size(); if (first[0] == null && n[1] > 0) first[0] = m.getMangas().get(0); return mangas(m); });
    SManga m = SManga.Companion.create(); m.setUrl("/manga/title-1/"); m.setTitle("Title 1"); if (first[0] != null) try { m.setUrl(first[0].getUrl()); m.setTitle(first[0].getTitle()); } catch (Throwable t) {}
    r[2] = safe(() -> { SManga d = Engine.<SMangaUpdate>run((sc, k) -> s.getMangaUpdate(m, List.of(), true, false, k)).getManga();
      return "OK " + g(d::getTitle) + "~" + g(d::getAuthor) + "~" + g(d::getArtist) + "~" + g(d::getStatus) + "~" + g(d::getGenre) + "~" + g(d::getThumbnail_url) + "~" + g(d::getDescription).replaceAll("\\s+", " "); });
    SChapter[] ch = new SChapter[1];
    r[3] = safe(() -> { List<SChapter> l = Engine.<SMangaUpdate>run((sc, k) -> s.getMangaUpdate(m, List.of(), false, true, k)).getChapters(); n[2] = l.size(); if (n[2] > 0) ch[0] = l.get(0);
      StringBuilder b = new StringBuilder("OK n=" + l.size()); for (SChapter c : l) b.append("|" + c.getUrl() + "~" + c.getName() + "~" + c.getDate_upload() + "~" + c.getChapter_number() + "~" + c.getScanlator()); return b.toString(); });
    SChapter c = SChapter.Companion.create(); c.setUrl("/manga/title-1/chapter-1/"); c.setName("Chapter 1"); if (ch[0] != null) try { c.setUrl(ch[0].getUrl()); c.setName(ch[0].getName()); } catch (Throwable t) {}
    r[4] = safe(() -> { List<? extends Page> l = Engine.<List<? extends Page>>run((sc, k) -> s.getPageList(c, k)); n[3] = l.size(); StringBuilder b = new StringBuilder("OK n=" + l.size()); for (Page p : l) b.append("|" + p.getIndex() + "~" + p.getUrl() + "~" + p.getImageUrl()); return b.toString(); });
    return new String[]{ r[0], r[1], r[2], r[3], r[4], "" + n[0], "" + n[1], "" + n[2], "" + n[3] }; }
  static String[] timed(Source s, long ms) throws Exception { Object[] ref = new Object[1]; Thread t = new Thread(() -> ref[0] = phases(s)); t.setDaemon(true); t.start(); t.join(ms); return (String[]) ref[0]; }

  public static void main(String[] a) throws Exception { boolean fit = a[0].equals("fit"); Path pages = Path.of(a[2]); Files.createDirectories(pages); long lim = System.currentTimeMillis() + Long.parseLong(a[4]) * 1000;
    int shard = a.length > 5 ? Integer.parseInt(a[5]) : 0, shards = a.length > 6 ? Integer.parseInt(a[6]) : 1;
    System.setOut(System.err); Engine.boot();
    eu.kanade.tachiyomi.network.NetworkHelper.tap = ch -> { Request r = ch.request(); String u = r.url().toString(); reqs.add(r.method() + " " + u);
      boolean img = u.matches(".*\\.(jpg|jpeg|png|webp|gif)(\\?.*)?$"); boolean js = u.contains("api") || u.contains("json") || u.contains("graphql") || String.valueOf(r.header("Accept")).contains("json");
      String ct = img ? "image/png" : js ? "application/json" : "text/html; charset=utf-8";
      return new Response.Builder().request(r).protocol(Protocol.HTTP_1_1).code(200).message("OK").header("Content-Type", ct).body(ResponseBody.create(img ? "PNG" : js ? JSON : HTML, MediaType.parse(ct))).build(); };
    List<Path> ps = new ArrayList<>(); try (var ds = Files.newDirectoryStream(Path.of(a[1]), "*.jar")) { ds.forEach(ps::add); } Collections.sort(ps); Collections.shuffle(ps, new Random(7));   // any prefix is a fair sample
    var out = new java.io.PrintWriter(a[3], "UTF-8"); int n = 0;
    for (int pi = 0; pi < ps.size(); pi++) { if (pi % shards != shard) continue; if (System.currentTimeMillis() > lim) break; Path p = ps.get(pi); n++; String name = p.getFileName().toString(); Path saved = pages.resolve(name + ".html"); String line;
      if (fit && System.getenv("FIT_SKIP_DONE") != null && Files.exists(saved)) { n--; continue; }
      try { if (!fit && !Files.exists(saved)) continue;
        var cl = new Engine.ChildFirst(new URL[]{ p.toUri().toURL() }, Fit.class.getClassLoader()); Object o = cl.loadClass("keiyoushi.source.Generated").getDeclaredConstructor().newInstance();
        List<Source> l = o instanceof SourceFactory f ? f.createSources() : List.of((Source) o); Source s = l.get(0);
        String[] r = null; int rounds = 0;
        if (fit) { seen.clear(); HTML = "<html><head><title>T</title></head><body><div><a href='/manga/title-1/'>Title 1</a></div></body></html>"; int had = -1;
          while (rounds < 12) { rounds++; r = timed(s, 8000); if (r == null) break; List<String> snap; synchronized (seen) { snap = new ArrayList<>(seen); } if (snap.size() == had) break; had = snap.size(); HTML = page(snap); }
          Files.writeString(saved, HTML); synchronized (seen) { Files.write(pages.resolve(name + ".sel"), seen); } } else HTML = Files.readString(saved);
        reqs.clear(); r = r == null && fit ? null : timed(s, 8000);
        if (r == null) line = name + "\tTIMEOUT"; else { List<String> rq; synchronized (reqs) { rq = new ArrayList<>(reqs); } boolean json = rq.stream().anyMatch(u -> u.contains("api") || u.contains("json") || u.contains("graphql"));
          line = name + "\t" + r[5] + "\t" + r[6] + "\t" + r[7] + "\t" + r[8] + "\t" + (json ? "json" : "html") + "\t" + rq + "\t" + String.join("\t", Arrays.copyOf(r, 5)).replace("\n", " ").replace("\r", " "); }
      } catch (Throwable t) { line = name + "\tLOADERR " + ex(t); }
      out.println(line); out.flush(); }
    out.close(); System.err.println("FIT done n=" + n); System.exit(0); }
}
