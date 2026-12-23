// Test only (-Dinkreel.replay=<file>): every request the extensions make is answered from a file
// instead of the network, and written to <file>.log, so two engines can be fed the same pages.
// File: JSON {"html": "...", "json": "..."}; requests that look like API calls get the JSON.
import okhttp3.*; import java.nio.file.*; import org.json.*;
public class Replay {
  static void install(String file) throws Exception { JSONObject j = new JSONObject(Files.readString(Path.of(file))); String html = j.getString("html"), json = j.getString("json");
    var log = new java.io.PrintWriter(new java.io.FileWriter(file + ".log", true), true);
    eu.kanade.tachiyomi.network.NetworkHelper.tap = ch -> { Request r = ch.request(); String u = r.url().toString(); synchronized (log) { log.println(r.method() + " " + u); }
      boolean img = u.matches(".*\\.(jpg|jpeg|png|webp|gif)(\\?.*)?$"); boolean js = u.contains("api") || u.contains("json") || u.contains("graphql") || String.valueOf(r.header("Accept")).contains("json");
      String ct = img ? "image/png" : js ? "application/json" : "text/html; charset=utf-8";
      return new Response.Builder().request(r).protocol(Protocol.HTTP_1_1).code(200).message("OK").header("Content-Type", ct).body(ResponseBody.create(img ? "\u0089PNG-replay" : js ? json : html, MediaType.parse(ct))).build(); }; }
}
