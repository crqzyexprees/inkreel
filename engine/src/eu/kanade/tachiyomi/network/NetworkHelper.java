package eu.kanade.tachiyomi.network;
import okhttp3.*; import java.util.*; import java.util.concurrent.*;
public final class NetworkHelper {
  final CookieJar jar = new CookieJar(){ final Map<String,List<Cookie>> m=new ConcurrentHashMap<>();
    public void saveFromResponse(HttpUrl u, List<Cookie> c){ if(!c.isEmpty()) m.put(u.host(), c);}
    public List<Cookie> loadForRequest(HttpUrl u){ return m.getOrDefault(u.host(), List.of()); } };
  public static volatile Interceptor tap;
  OkHttpClient client;
  public NetworkHelper(android.content.Context c){}
  public synchronized OkHttpClient getClient(){ if(client==null){ var b=new OkHttpClient.Builder().cookieJar(jar).connectTimeout(30,TimeUnit.SECONDS).readTimeout(30,TimeUnit.SECONDS); b.addInterceptor(new eu.kanade.tachiyomi.network.interceptor.UncaughtExceptionInterceptor()).addInterceptor(new eu.kanade.tachiyomi.network.interceptor.UserAgentInterceptor(()->defaultUserAgentProvider())); b.addInterceptor(new eu.kanade.tachiyomi.network.interceptor.CloudflareInterceptor(u->kotlin.Unit.INSTANCE)); if(tap!=null) b.addInterceptor(tap); client=b.build(); } return client; }
  public OkHttpClient getCloudflareClient(){ return getClient(); }
  public String defaultUserAgentProvider(){ return "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/138.0.0.0 Safari/537.36"; }
}
