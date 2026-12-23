// Inkreel's small extension engine: loads unmodified Mihon extension jars and answers requests
// from Rust, one JSON object per line on stdin, one per line on stdout. It keeps no user data
// (ADR 0002): Rust sends everything a call needs (manga url, chapter url, filter changes).
// Apache-2.0. It links against the trimmed Suwayomi-Server jar (MPL-2.0, unmodified classes).
import java.io.*; import java.net.*; import java.nio.charset.StandardCharsets; import java.nio.file.*; import java.util.*; import java.util.concurrent.*;
import org.json.*;
import eu.kanade.tachiyomi.source.*; import eu.kanade.tachiyomi.source.model.*; import eu.kanade.tachiyomi.source.online.HttpSource;
import androidx.preference.*;
import kotlin.coroutines.EmptyCoroutineContext;

public class Engine {
  static class ChildFirst extends URLClassLoader { ChildFirst(URL[] u, ClassLoader p){super(u,p);}
    protected Class<?> loadClass(String n, boolean r) throws ClassNotFoundException { synchronized(getClassLoadingLock(n)){ Class<?> c=findLoadedClass(n);
      if(c==null && !n.startsWith("java.")) try { c=findClass(n);} catch(ClassNotFoundException e){} if(c==null) c=super.loadClass(n,false); if(r) resolveClass(c); return c; } } }

  static PrintStream out; static android.app.Application app;
  static final Map<Long,Source> sources = new ConcurrentHashMap<>();
  static final Map<Long,String> jarOf = new ConcurrentHashMap<>();

  static void boot() {
    var a = new eu.kanade.tachiyomi.App(); app = a;
    org.koin.core.context.GlobalContext.INSTANCE.startKoin((kotlin.jvm.functions.Function1<org.koin.core.KoinApplication,kotlin.Unit>) k -> {
      k.modules(eu.kanade.tachiyomi.AppModuleKt.createAppModule(a), xyz.nulldev.androidcompat.AndroidCompatModuleKt.androidCompatModule(), xyz.nulldev.ts.config.ConfigManagerModuleKt.configManagerModule()); return kotlin.Unit.INSTANCE; });
    var g = xyz.nulldev.ts.config.GlobalConfigManager.INSTANCE; var c = g.getConfig();
    g.registerModules(xyz.nulldev.androidcompat.config.FilesConfigModule.Companion.register(c), xyz.nulldev.androidcompat.config.ApplicationInfoConfigModule.Companion.register(c), xyz.nulldev.androidcompat.config.SystemConfigModule.Companion.register(c));
    new xyz.nulldev.androidcompat.AndroidCompat().startApp(a);
  }
  @SuppressWarnings("unchecked")
  static <T> T run(kotlin.jvm.functions.Function2<kotlinx.coroutines.CoroutineScope, kotlin.coroutines.Continuation<? super T>, Object> f) throws Exception { return (T) kotlinx.coroutines.BuildersKt.runBlocking(EmptyCoroutineContext.INSTANCE, f); }

  public static void main(String[] a) throws Exception {
    long t0 = ProcessHandle.current().info().startInstant().map(i -> i.toEpochMilli()).orElse(System.currentTimeMillis());
    out = new PrintStream(new FileOutputStream(FileDescriptor.out), false, "UTF-8"); System.setOut(System.err);
    boot();
    String tap = System.getProperty("inkreel.replay");   // test only: answer every request from a file of canned pages
    if (tap != null) Replay.install(tap);
    emit(new JSONObject().put("ready", true).put("ms", System.currentTimeMillis()-t0));
    var pool = Executors.newCachedThreadPool(r -> { Thread t = new Thread(r); t.setDaemon(true); return t; });
    var in = new BufferedReader(new InputStreamReader(System.in, StandardCharsets.UTF_8)); String line;
    while ((line = in.readLine()) != null) { if (line.isBlank()) continue; final String l = line;
      pool.execute(() -> { Object id = JSONObject.NULL; JSONObject res = new JSONObject();
        try { JSONObject q = new JSONObject(l); id = q.opt("id"); res.put("id", id); res.put("ok", handle(q)); }
        catch (Throwable t) { try { res.put("id", id); res.put("err", err(t)); } catch (JSONException e) {} }
        emit(res); }); }
    System.exit(0);   // stdin closed: Inkreel is gone
  }
  static synchronized void emit(JSONObject o) { out.println(o.toString()); out.flush(); }
  static String err(Throwable t) { Throwable r = t; while (r.getCause() != null && r.getCause() != r) r = r.getCause(); String m = r.getMessage(); return r.getClass().getName() + ": " + (m == null ? "" : m); }

  static Source src(JSONObject q) throws Exception { long id = Long.parseLong(q.get("source").toString()); Source s = sources.get(id); if (s == null) throw new Exception("Source not installed: " + id); return s; }
  static HttpSource http(Source s) throws Exception { if (s instanceof HttpSource h) return h; throw new Exception("This Source has no website"); }
  static Object n(Object o) { return o == null ? JSONObject.NULL : o; }
  static String str(JSONObject o, String k) { Object v = o.opt(k); return v == null || v == JSONObject.NULL ? null : v.toString(); }

  static Object handle(JSONObject q) throws Exception {
    switch (q.getString("op")) {
      case "ping": return new JSONObject().put("sources", sources.size());
      case "mem": { System.gc(); JSONObject o = new JSONObject(); for (String l : Files.readAllLines(Path.of("/proc/self/status"))) if (l.startsWith("VmRSS") || l.startsWith("VmHWM")) o.put(l.substring(0,5), Long.parseLong(l.replaceAll("[^0-9]",""))); return o; }
      case "load": return load(q.getString("jar"), str(q, "class"));
      case "unload": { String jar = q.getString("jar"); jarOf.forEach((id, j) -> { if (j.equals(jar)) { sources.remove(id); jarOf.remove(id); } }); return true; }
      case "sources": { JSONArray l = new JSONArray(); for (Source s : sources.values()) l.put(info(s)); return l; }
      case "filters": return filters(src(q).getFilterList());
      case "browse": { Source s = src(q); int page = q.optInt("page", 1); String type = q.getString("type");
        MangasPage p = switch (type) {
          case "POPULAR" -> Engine.<MangasPage>run((sc,k) -> s.getPopularManga(page, k));
          case "LATEST" -> Engine.<MangasPage>run((sc,k) -> s.getLatestUpdates(page, k));
          default -> { FilterList fl = s.getFilterList(); applyChanges(fl.getList(), q.optJSONArray("filters")); String query = str(q, "query"); String qq = query == null ? "" : query;
            yield Engine.<MangasPage>run((sc,k) -> s.getSearchManga(page, qq, fl, k)); } };
        JSONArray l = new JSONArray(); for (SManga m : p.getMangas()) l.put(manga(s, m, false));
        return new JSONObject().put("hasNextPage", p.getHasNextPage()).put("mangas", l); }
      case "details": { Source s = src(q); SManga m = smanga(q.getJSONObject("manga"));
        SMangaUpdate u = Engine.<SMangaUpdate>run((sc,k) -> s.getMangaUpdate(m, List.of(), true, false, k));
        SManga d = u.getManga(); if (!initd(d, true)) d.setUrl(m.getUrl()); if (!initd(d, false)) d.setTitle(m.getTitle());
        return manga(s, d, true); }
      case "chapters": { Source s = src(q); SManga m = smanga(q.getJSONObject("manga"));
        SMangaUpdate u = Engine.<SMangaUpdate>run((sc,k) -> s.getMangaUpdate(m, List.of(), false, true, k));
        JSONArray l = new JSONArray();
        for (SChapter c : u.getChapters()) { if (s instanceof HttpSource h) h.prepareNewChapter(c, m);
          double num = eu.kanade.tachiyomi.util.chapter.ChapterRecognition.INSTANCE.parseChapterNumber(m.getTitle(), c.getName(), (double) c.getChapter_number());
          String real = null; if (s instanceof HttpSource h) try { real = h.getChapterUrl(c); } catch (Throwable t) {}
          l.put(new JSONObject().put("url", c.getUrl()).put("name", c.getName()).put("scanlator", n(c.getScanlator())).put("uploadDate", c.getDate_upload()).put("chapterNumber", num).put("realUrl", n(real))); }
        return l; }
      case "pages": { Source s = src(q); JSONObject cj = q.getJSONObject("chapter"); SChapter c = SChapter.Companion.create(); c.setUrl(cj.getString("url")); c.setName(cj.optString("name", ""));
        List<? extends Page> ps = Engine.<List<? extends Page>>run((sc,k) -> s.getPageList(c, k)); JSONArray l = new JSONArray();
        for (Page p : ps) l.put(new JSONObject().put("index", p.getIndex()).put("url", p.getUrl()).put("imageUrl", n(p.getImageUrl())));
        return l; }
      case "image": { HttpSource s = http(src(q)); JSONObject pj = q.getJSONObject("page"); Page p = new Page(pj.optInt("index", 0), pj.optString("url", ""), str(pj, "imageUrl"), null);
        if (p.getImageUrl() == null) p.setImageUrl(Engine.<String>run((sc,k) -> s.getImageUrl(p, k)));
        try (okhttp3.Response r = Engine.<okhttp3.Response>run((sc,k) -> s.getImage(p, k))) { return bytes(r); } }
      case "fetch": { HttpSource s = http(src(q));   // covers: the Source's own client and headers
        try (okhttp3.Response r = s.getClient().newCall(new okhttp3.Request.Builder().url(q.getString("url")).headers(s.getHeaders()).build()).execute()) {
          if (!r.isSuccessful()) throw new Exception("HTTP error " + r.code()); return bytes(r); } }
      case "prefs": return prefs(src(q));
      case "setPref": { Source s = src(q); List<Preference> l = screen(s); Preference p = l.get(q.getInt("position")); Object v = q.get("value"); Object nv;
        switch (p.getDefaultValueType()) { case "String": nv = v.toString(); break; case "Boolean": nv = (Boolean) v; break;
          case "Set<String>": { Set<String> set = new LinkedHashSet<>(); JSONArray ar = (JSONArray) v; for (int i = 0; i < ar.length(); i++) set.add(ar.getString(i)); nv = set; break; }
          default: throw new Exception("Unsupported setting type " + p.getDefaultValueType()); }
        p.saveNewValue(nv); p.callChangeListener(nv); return prefs(s); }
      default: throw new Exception("unknown op " + q.getString("op"));
    }
  }

  // Pictures go through a file in the engine's own temp folder, not through JSON: Rust reads it and deletes it.
  static JSONObject bytes(okhttp3.Response r) throws Exception { okhttp3.ResponseBody b = r.body(); String ct = r.header("Content-Type");
    Path f = Files.createTempFile("img", ".bin"); try (InputStream in = b.byteStream()) { Files.copy(in, f, StandardCopyOption.REPLACE_EXISTING); }
    return new JSONObject().put("contentType", n(ct)).put("file", f.toString()); }

  static JSONArray load(String jar, String cls) throws Exception {
    var cl = new ChildFirst(new URL[]{ Path.of(jar).toUri().toURL() }, Engine.class.getClassLoader()); List<Object> roots = new ArrayList<>();
    if (cls != null) roots.add(cl.loadClass(cls).getDeclaredConstructor().newInstance());
    else try { roots.add(cl.loadClass("keiyoushi.source.Generated").getDeclaredConstructor().newInstance()); }
    catch (ClassNotFoundException e) {   // a jar converted from an APK by the old engine: find the entry class
      List<Object> fac = new ArrayList<>(), plain = new ArrayList<>();
      try (var zf = new java.util.zip.ZipFile(jar)) { for (var en = zf.entries(); en.hasMoreElements();) { String nm = en.nextElement().getName(); if (!nm.endsWith(".class") || nm.contains("$")) continue;
        try { Class<?> c = cl.loadClass(nm.substring(0, nm.length()-6).replace('/', '.')); if (java.lang.reflect.Modifier.isAbstract(c.getModifiers())) continue;
          if (SourceFactory.class.isAssignableFrom(c)) fac.add(c.getDeclaredConstructor().newInstance()); else if (Source.class.isAssignableFrom(c)) plain.add(c.getDeclaredConstructor().newInstance()); } catch (Throwable t) {} } }
      roots.addAll(fac.isEmpty() ? plain : fac); if (roots.isEmpty()) throw new Exception("no Source found in " + jar); }
    JSONArray l = new JSONArray();
    for (Object o : roots) for (Source s : o instanceof SourceFactory f ? f.createSources() : List.of((Source) o)) { sources.put(s.getId(), s); jarOf.put(s.getId(), jar); l.put(info(s)); }
    return l;
  }
  static JSONObject info(Source s) throws Exception { String base = null; if (s instanceof HttpSource h) try { base = h.getBaseUrl(); } catch (Throwable t) {}
    return new JSONObject().put("id", Long.toString(s.getId())).put("name", s.getName()).put("lang", s.getLang()).put("supportsLatest", s.getSupportsLatest())
      .put("isConfigurable", s instanceof ConfigurableSource).put("baseUrl", n(base)).put("jar", jarOf.get(s.getId())); }

  static boolean initd(SManga m, boolean url) { try { return (url ? m.getUrl() : m.getTitle()) != null; } catch (Throwable t) { return false; } }
  static SManga smanga(JSONObject j) { SManga m = SManga.Companion.create(); m.setUrl(j.getString("url")); m.setTitle(j.optString("title", ""));
    if (str(j, "thumbnailUrl") != null) m.setThumbnail_url(str(j, "thumbnailUrl")); return m; }
  static JSONObject manga(Source s, SManga m, boolean detailed) throws Exception { JSONArray g = new JSONArray(); if (m.getGenre() != null) for (String x : m.getGenres()) g.put(x);
    String real = null; if (detailed && s instanceof HttpSource h) try { real = h.getMangaUrl(m); } catch (Throwable t) {}
    return new JSONObject().put("sourceId", Long.toString(s.getId())).put("url", m.getUrl()).put("title", m.getTitle()).put("artist", n(m.getArtist())).put("author", n(m.getAuthor()))
      .put("description", n(m.getDescription())).put("genre", g).put("status", m.getStatus()).put("thumbnailUrl", n(m.getThumbnail_url())).put("realUrl", n(real)).put("initialized", m.getInitialized()); }

  // Filters and settings use the same field names as the old engine's GraphQL, so Rust parses both alike.
  static JSONArray filters(Iterable<? extends Filter<?>> fl) throws Exception { JSONArray l = new JSONArray();
    for (Filter<?> f : fl) { JSONObject o = new JSONObject().put("name", f.getName());
      if (f instanceof Filter.Header) o.put("__typename", "HeaderFilter");
      else if (f instanceof Filter.Separator) o.put("__typename", "SeparatorFilter");
      else if (f instanceof Filter.CheckBox c) o.put("__typename", "CheckBoxFilter").put("c", c.getState());
      else if (f instanceof Filter.TriState t) o.put("__typename", "TriStateFilter").put("t", new String[]{"IGNORE","INCLUDE","EXCLUDE"}[t.getState()]);
      else if (f instanceof Filter.Text t) o.put("__typename", "TextFilter").put("s", t.getState());
      else if (f instanceof Filter.Select<?> s) { JSONArray v = new JSONArray(); for (String x : s.getDisplayValues()) v.put(x); o.put("__typename", "SelectFilter").put("i", s.getState()).put("values", v); }
      else if (f instanceof Filter.Sort s) { JSONArray v = new JSONArray(); for (String x : s.getValues()) v.put(x); Filter.Sort.Selection sel = s.getState();
        o.put("__typename", "SortFilter").put("values", v).put("o", sel == null ? JSONObject.NULL : new JSONObject().put("index", sel.getIndex()).put("ascending", sel.getAscending())); }
      else if (f instanceof Filter.Group<?> g) { @SuppressWarnings("unchecked") List<Filter<?>> in = (List<Filter<?>>) (List<?>) g.getState(); o.put("__typename", "GroupFilter").put("filters", filters(in)); }
      else o.put("__typename", "HeaderFilter");
      l.put(o); }
    return l; }
  @SuppressWarnings({"unchecked","rawtypes"})
  static void applyChanges(List<? extends Filter<?>> fl, JSONArray ch) throws Exception { if (ch == null) return;
    for (int i = 0; i < ch.length(); i++) { JSONObject c = ch.getJSONObject(i); Filter f = fl.get(c.getInt("position"));
      if (c.has("checkBoxState")) f.setState(c.getBoolean("checkBoxState"));
      else if (c.has("triState")) f.setState(List.of("IGNORE","INCLUDE","EXCLUDE").indexOf(c.getString("triState")));
      else if (c.has("textState")) f.setState(c.getString("textState"));
      else if (c.has("selectState")) f.setState(c.getInt("selectState"));
      else if (c.has("sortState")) { JSONObject s = c.getJSONObject("sortState"); f.setState(new Filter.Sort.Selection(s.getInt("index"), s.getBoolean("ascending"))); }
      else if (c.has("groupChange")) applyChanges((List<Filter<?>>) f.getState(), new JSONArray().put(c.getJSONObject("groupChange"))); } }

  static List<Preference> screen(Source s) throws Exception { if (!(s instanceof ConfigurableSource c)) return List.of();
    var sp = c.getSourcePreferences(); PreferenceScreen sc = new PreferenceScreen(app); c.setupPreferenceScreen(sc); for (Preference p : sc.getPreferences()) p.setSharedPreferences(sp); return sc.getPreferences(); }
  static JSONArray arr(Object[] a) { JSONArray l = new JSONArray(); if (a != null) for (Object x : a) l.put(x == null ? JSONObject.NULL : x.toString()); return l; }
  static Object cs(Object o) { return o == null ? JSONObject.NULL : o.toString(); }
  static Object set(Object o) { if (!(o instanceof Collection<?> c)) return JSONObject.NULL; JSONArray l = new JSONArray(); for (Object x : c) l.put(x.toString()); return l; }
  static Object bool(Object o) { return o instanceof Boolean ? o : JSONObject.NULL; }
  static JSONArray prefs(Source s) throws Exception { JSONArray l = new JSONArray();
    for (Preference p : screen(s)) { JSONObject o = new JSONObject().put("key", n(p.getKey())).put("title", cs(p.getTitle())).put("summary", cs(p.getSummary())).put("visible", p.getVisible()).put("enabled", p.isEnabled());
      Object cur = null, def = null; try { cur = p.getCurrentValue(); } catch (Throwable t) {} try { def = p.getDefaultValue(); } catch (Throwable t) {}
      if (p instanceof SwitchPreferenceCompat) o.put("__typename", "SwitchPreference").put("b", bool(cur)).put("bDefault", bool(def));
      else if (p instanceof TwoStatePreference) o.put("__typename", "CheckBoxPreference").put("b", bool(cur)).put("bDefault", bool(def));
      else if (p instanceof EditTextPreference e) o.put("__typename", "EditTextPreference").put("s", cs(cur)).put("sDefault", cs(def)).put("text", cs(e.getText())).put("dialogTitle", cs(e.getDialogTitle())).put("dialogMessage", cs(e.getDialogMessage()));
      else if (p instanceof ListPreference e) o.put("__typename", "ListPreference").put("s", cs(cur)).put("sDefault", cs(def)).put("entries", arr(e.getEntries())).put("entryValues", arr(e.getEntryValues()));
      else if (p instanceof MultiSelectListPreference e) o.put("__typename", "MultiSelectListPreference").put("l", set(cur)).put("lDefault", set(def)).put("entries", arr(e.getEntries())).put("entryValues", arr(e.getEntryValues())).put("dialogTitle", cs(e.getDialogTitle())).put("dialogMessage", cs(e.getDialogMessage()));
      else o.put("__typename", p.getClass().getSimpleName());
      l.put(o); }
    return l; }
}
