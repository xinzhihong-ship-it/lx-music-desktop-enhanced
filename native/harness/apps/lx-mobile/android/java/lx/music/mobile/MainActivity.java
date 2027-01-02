package lx.music.mobile;

import android.Manifest;
import android.annotation.SuppressLint;
import android.app.Activity;
import android.app.UiModeManager;
import android.content.BroadcastReceiver;
import android.content.ClipData;
import android.content.ContentValues;
import android.content.Context;
import android.content.Intent;
import android.content.IntentFilter;
import android.content.pm.ApplicationInfo;
import android.content.pm.PackageManager;
import android.content.res.Configuration;
import android.graphics.Color;
import android.graphics.Insets;
import android.net.Uri;
import android.os.BatteryManager;
import android.os.Build;
import android.os.Bundle;
import android.os.Environment;
import android.provider.MediaStore;
import android.provider.Settings;
import android.util.Log;
import android.view.Gravity;
import android.view.View;
import android.view.ViewGroup;
import android.view.WindowInsets;
import android.view.WindowManager;
import android.webkit.CookieManager;
import android.webkit.PermissionRequest;
import android.webkit.RenderProcessGoneDetail;
import android.webkit.URLUtil;
import android.webkit.ValueCallback;
import android.webkit.WebChromeClient;
import android.webkit.WebResourceRequest;
import android.webkit.WebSettings;
import android.webkit.WebView;
import android.webkit.WebViewClient;
import android.widget.FrameLayout;
import android.widget.TextView;
import java.io.File;
import java.io.FileOutputStream;
import java.io.InputStream;
import java.io.OutputStream;
import java.net.HttpURLConnection;
import java.net.URL;
import java.util.ArrayList;
import java.util.List;
import java.util.regex.Matcher;
import java.util.regex.Pattern;
import org.json.JSONArray;
import org.json.JSONObject;

/** The window: the page of the player, and what a page cannot do by itself. */
public final class MainActivity extends Activity implements Core.Listener {
    private static final int FILES = 1, ALL_FILES = 2, OVERLAY = 3, INSTALL = 4, ASK = 100;

    private FrameLayout frame;
    private WebView page;
    private View film;
    private FilmView screen;
    private WebChromeClient.CustomViewCallback filmEnd;
    private ValueCallback<Uri[]> chosen;
    private boolean picture;
    private PermissionRequest wanted;
    /** What the page waits for, by the number of the question. */
    private final String[] asked = new String[16];
    private int turn;
    private String waiting = "", bars = "", safe = "", look = "";
    private boolean ready;

    private final BroadcastReceiver disks = new BroadcastReceiver() {
        @Override
        public void onReceive(Context context, Intent intent) {
            Core.later(() -> Core.offerFolders(getApplicationContext()));
        }
    };

    @Override
    protected void onCreate(Bundle old) {
        super.onCreate(old);
        frame = new FrameLayout(this);
        frame.setBackgroundColor(getColor(R.color.canvas));
        setContentView(frame);
        edges();
        IntentFilter filter = new IntentFilter(Intent.ACTION_MEDIA_MOUNTED);
        for (String gone : new String[] {Intent.ACTION_MEDIA_UNMOUNTED, Intent.ACTION_MEDIA_EJECT, Intent.ACTION_MEDIA_REMOVED}) filter.addAction(gone);
        filter.addDataScheme("file");
        registerReceiver(disks, filter);
        startService(new Intent(this, PlayerService.class));
        Core.open(this, () -> {
            if (isDestroyed()) return;
            if (Core.url == null) {
                say("LX Music 无法启动\n\n" + Core.trouble);
                return;
            }
            load();
            Core.listen(this);
            take(getIntent());
        });
    }

    @Override
    protected void onNewIntent(Intent intent) {
        super.onNewIntent(intent);
        setIntent(intent);
        take(intent);
    }

    /** A link, or words that somebody said. */
    private void take(Intent intent) {
        if (intent == null || intent.getBooleanExtra("taken", false)) return;
        intent.putExtra("taken", true);
        Uri link = intent.getData();
        if (Intent.ACTION_VIEW.equals(intent.getAction()) && link != null && "lxmusic".equals(link.getScheme())) {
            run("openLink({value:" + JSONObject.quote(link.toString()) + "})");
        } else if ("android.media.action.MEDIA_PLAY_FROM_SEARCH".equals(intent.getAction())) {
            PlayerService.find(intent.getStringExtra("query"));
        }
    }

    @Override
    protected void onResume() {
        super.onResume();
        if (page != null) page.onResume();
        Core.later(() -> {
            if (Core.url != null) Core.offerFolders(getApplicationContext());
        });
    }

    @Override
    protected void onPause() {
        Installed.covered++;
        // The page rests. The music does not come from it, unless it is chosen as the player.
        JSONObject s = Core.last;
        if (page != null && (s == null || s.optBoolean("here", true))) page.onPause();
        super.onPause();
    }

    @Override
    protected void onDestroy() {
        Core.leave(this);
        unregisterReceiver(disks);
        if (page != null) {
            screen.close();
            frame.removeView(page);
            page.destroy();
        }
        super.onDestroy();
    }

    @Override
    public void onBackPressed() {
        if (film != null) {
            filmEnd.onCustomViewHidden();
            return;
        }
        if (screen != null && screen.isFull) {
            screen.isFull = false;
            full(false);
            run("dispatchEvent(new Event('lx-video-back'))");
            return;
        }
        if (page == null || !ready) {
            moveTaskToBack(true);
            return;
        }
        // The page closes what is open or goes back. At its beginning the music goes on without the window.
        page.evaluateJavascript("typeof phoneBack==='function'&&phoneBack()", done -> {
            if (!"true".equals(done)) moveTaskToBack(true);
        });
    }

    private void say(String text) {
        TextView t = new TextView(this);
        t.setText(text);
        t.setTextColor(0xFFEBEBF5);
        t.setTextSize(16);
        t.setGravity(Gravity.CENTER);
        t.setPadding(60, 60, 60, 60);
        t.setTextIsSelectable(true);
        frame.addView(t, new FrameLayout.LayoutParams(-1, -1));
    }

    // ---- The page.

    /** The big view for driving is meant for boxes in cars. Many of them say they are tablets, but have no battery. */
    private boolean isCar() {
        UiModeManager mode = getSystemService(UiModeManager.class);
        if (mode.getCurrentModeType() == Configuration.UI_MODE_TYPE_CAR || getPackageManager().hasSystemFeature(PackageManager.FEATURE_AUTOMOTIVE)) return true;
        Intent battery = registerReceiver(null, new IntentFilter(Intent.ACTION_BATTERY_CHANGED));
        boolean without = battery != null && !battery.getBooleanExtra(BatteryManager.EXTRA_PRESENT, true);
        return without && mode.getCurrentModeType() != Configuration.UI_MODE_TYPE_TELEVISION && getResources().getConfiguration().orientation == Configuration.ORIENTATION_LANDSCAPE;
    }

    @SuppressLint("SetJavaScriptEnabled")
    private void load() {
        ready = false;
        // Nothing of the page before is left, not even a video over the whole screen.
        reads = watches = false;
        bright();
        try {
            page = new WebView(this);
        } catch (RuntimeException e) {
            // Being updated, or taken out by whoever built the device.
            Log.e(Core.TAG, "web view", e);
            say("这台设备没有可用的 Android System WebView，请安装或更新后再打开");
            return;
        }
        if ((getApplicationInfo().flags & ApplicationInfo.FLAG_DEBUGGABLE) != 0) WebView.setWebContentsDebuggingEnabled(true);
        page.setBackgroundColor(Color.TRANSPARENT);
        page.setOverScrollMode(View.OVER_SCROLL_NEVER);
        WebSettings s = page.getSettings();
        s.setJavaScriptEnabled(true);
        s.setDomStorageEnabled(true);
        s.setMediaPlaybackRequiresUserGesture(false);
        s.setAllowFileAccess(false);
        s.setAllowContentAccess(false);
        s.setTextZoom(100);
        s.setMixedContentMode(WebSettings.MIXED_CONTENT_NEVER_ALLOW);
        boolean hasMpv = getClassLoader() instanceof dalvik.system.BaseDexClassLoader &&
                ((dalvik.system.BaseDexClassLoader) getClassLoader()).findLibrary("mpv") != null;
        s.setUserAgentString(s.getUserAgentString() + " LXMusicApp/" + version()
                + (isCar() ? " LXMusicCar" : "") + (hasMpv ? " LXMPV/1" : ""));
        page.setWebViewClient(new Pages());
        page.setWebChromeClient(new Chrome());
        screen = new FilmView(this, frame, this::full);
        page.addJavascriptInterface(screen, "lxScreen");
        page.setDownloadListener((url, agent, disposition, mime, length) -> keep(url, disposition, mime));
        frame.addView(page, 0, new FrameLayout.LayoutParams(-1, -1));
        page.loadUrl(Core.url);
    }

    private String version() {
        try {
            return getPackageManager().getPackageInfo(getPackageName(), 0).versionName;
        } catch (PackageManager.NameNotFoundException e) {
            return "";
        }
    }

    /** Once the page is there. */
    private void run(String script) {
        if (ready && page != null) page.evaluateJavascript(script, null);
        else waiting += script + ";";
    }

    private static boolean own(Uri u) {
        Uri home = Uri.parse(Core.url);
        return u != null && "http".equals(u.getScheme()) && home.getHost().equals(u.getHost()) && home.getPort() == u.getPort();
    }

    private void outside(Uri u) {
        String scheme = u.getScheme();
        if (!"https".equals(scheme) && !"http".equals(scheme) && !"mailto".equals(scheme)) return;
        try {
            startActivity(new Intent(Intent.ACTION_VIEW, u).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK));
        } catch (RuntimeException e) {
            toast(Core.words("没有能打开这个链接的应用")[0]);
        }
    }

    private void toast(String text) {
        run("toast(" + JSONObject.quote(text) + ")");
    }

    private final class Pages extends WebViewClient {
        @Override
        public boolean shouldOverrideUrlLoading(WebView v, WebResourceRequest r) {
            if (own(r.getUrl()) || !r.isForMainFrame()) return false;
            outside(r.getUrl());
            return true;
        }

        @Override
        public void onPageStarted(WebView v, String url, android.graphics.Bitmap icon) {
            reads = false;
            bright();
        }

        @Override
        public void onPageFinished(WebView v, String url) {
            // The web view of a box in a car may be older than the page for old ones can bear.
            v.evaluateJavascript("typeof phoneBack", kind -> {
                if (v != page || "\"function\"".equals(kind)) return;
                Matcher old = Pattern.compile("Chrome/(\\d+)").matcher(v.getSettings().getUserAgentString());
                v.setVisibility(View.GONE);
                say(Core.words("系统网页组件（Android System WebView）的版本太旧：{}。请更新到 58 或更新的版本，再打开 LX Music。")[0].replace("{}", old.find() ? old.group(1) : "?"));
            });
            ready = true;
            safe = "";
            // Reaches the page itself, not what is inside it.
            v.evaluateJavascript("window.lxScreenKey='" + screen.key + "'", null);
            v.requestApplyInsets();
            if (!waiting.isEmpty()) v.evaluateJavascript(waiting, null);
            waiting = "";
        }

        @Override
        public boolean onRenderProcessGone(WebView v, RenderProcessGoneDetail why) {
            // The system took its memory back. The music went on, the page begins again.
            screen.close();
            frame.removeView(v);
            v.destroy();
            page = null;
            load();
            return true;
        }
    }

    private final class Chrome extends WebChromeClient {
        @Override
        public boolean onShowFileChooser(WebView v, ValueCallback<Uri[]> done, FileChooserParams p) {
            if (chosen != null) chosen.onReceiveValue(null);
            chosen = done;
            // Endings such as `.js` or `.lxmc` mean nothing to Android, so everything can be chosen.
            // Pictures have a kind of their own, for which the system shows what is in the gallery.
            boolean pictures = p.getAcceptTypes().length > 0;
            for (String kind : p.getAcceptTypes()) pictures &= kind.startsWith("image/");
            picture = pictures;
            Intent pick = new Intent(Intent.ACTION_GET_CONTENT).addCategory(Intent.CATEGORY_OPENABLE).setType(pictures ? "image/*" : "*/*");
            pick.putExtra(Intent.EXTRA_ALLOW_MULTIPLE, p.getMode() == FileChooserParams.MODE_OPEN_MULTIPLE);
            try {
                startActivityForResult(pick, FILES);
            } catch (RuntimeException e) {
                chosen = null;
                toast(Core.words("这台设备没有选择文件的应用")[0]);
                return false;
            }
            return true;
        }

        @Override
        public void onPermissionRequest(PermissionRequest r) {
            String what = r.getResources().length == 1 ? r.getResources()[0] : "";
            boolean film = PermissionRequest.RESOURCE_VIDEO_CAPTURE.equals(what);
            if (!own(r.getOrigin()) || !film && !PermissionRequest.RESOURCE_AUDIO_CAPTURE.equals(what)) {
                r.deny();
            } else if (has(film ? Manifest.permission.CAMERA : Manifest.permission.RECORD_AUDIO)) {
                r.grant(r.getResources());
            } else {
                wanted = r;
                ask(film ? "camera" : "microphone");
            }
        }

        @Override
        public void onShowCustomView(View v, CustomViewCallback end) {
            if (film != null) {
                end.onCustomViewHidden();
                return;
            }
            film = v;
            filmEnd = end;
            frame.addView(v, new FrameLayout.LayoutParams(-1, -1));
            page.setVisibility(View.INVISIBLE);
            full(true);
        }

        @Override
        public void onHideCustomView() {
            if (film == null) return;
            frame.removeView(film);
            film = null;
            page.setVisibility(View.VISIBLE);
            full(false);
        }
    }

    @SuppressWarnings("deprecation")
    private void full(boolean on) {
        int hidden = View.SYSTEM_UI_FLAG_FULLSCREEN | View.SYSTEM_UI_FLAG_HIDE_NAVIGATION | View.SYSTEM_UI_FLAG_IMMERSIVE_STICKY;
        View d = getWindow().getDecorView();
        d.setSystemUiVisibility(on ? d.getSystemUiVisibility() | hidden : d.getSystemUiVisibility() & ~hidden);
        watches = on;
        bright();
    }

    /** What keeps the screen on: a video over the whole screen, the road, and the lyrics page if the user wants that. */
    private boolean watches, drives, reads;

    private void bright() {
        if (watches || drives || reads) getWindow().addFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON);
        else getWindow().clearFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON);
    }

    // ---- The edges of the screen.

    @SuppressWarnings("deprecation")
    private void edges() {
        View d = getWindow().getDecorView();
        d.setSystemUiVisibility(View.SYSTEM_UI_FLAG_LAYOUT_STABLE | View.SYSTEM_UI_FLAG_LAYOUT_FULLSCREEN | View.SYSTEM_UI_FLAG_LAYOUT_HIDE_NAVIGATION);
        if (Build.VERSION.SDK_INT >= 28) {
            WindowManager.LayoutParams p = getWindow().getAttributes();
            p.layoutInDisplayCutoutMode = WindowManager.LayoutParams.LAYOUT_IN_DISPLAY_CUTOUT_MODE_SHORT_EDGES;
            getWindow().setAttributes(p);
        }
        if (Build.VERSION.SDK_INT >= 29) getWindow().setNavigationBarContrastEnforced(false);
        frame.setOnApplyWindowInsetsListener((v, all) -> {
            int left, top, right, bottom, keyboard;
            if (Build.VERSION.SDK_INT >= 30) {
                Insets b = all.getInsets(WindowInsets.Type.systemBars() | WindowInsets.Type.displayCutout());
                left = b.left; top = b.top; right = b.right; bottom = b.bottom;
                keyboard = all.getInsets(WindowInsets.Type.ime()).bottom;
            } else {
                left = all.getSystemWindowInsetLeft(); top = all.getSystemWindowInsetTop();
                right = all.getSystemWindowInsetRight(); bottom = all.getSystemWindowInsetBottom();
                // Taller than any bar of buttons.
                keyboard = bottom > 120 * getResources().getDisplayMetrics().density ? bottom : 0;
            }
            // Above the keyboard there is no bar.
            frame.setPadding(0, 0, 0, keyboard);
            if (keyboard > 0) bottom = 0;
            float dp = getResources().getDisplayMetrics().density;
            String now = String.format(java.util.Locale.ROOT, "%.1f,%.1f,%.1f,%.1f,%.1f", top / dp, right / dp, bottom / dp, left / dp, keyboard / dp);
            if (ready && !now.equals(safe)) {
                safe = now;
                run("phoneEdges(" + now + ")");
            }
            return all;
        });
    }

    @Override
    @SuppressWarnings("deprecation")
    public void changed(JSONObject s) {
        // The language of the page and the colour behind it.
        String now = s.optString("color") + s.optBoolean("dark");
        if (!now.equals(bars)) {
            bars = now;
            try {
                frame.setBackgroundColor(Color.parseColor(s.optString("color")));
            } catch (RuntimeException e) {
                Log.w(Core.TAG, "colour", e);
            }
            dark = s.optBoolean("dark");
            tone();
        }
        String car = s.optString("car", "auto");
        // While driving nobody touches the screen to keep it on.
        boolean on = car.equals("on") || car.equals("auto") && isCarOnce();
        if (!String.valueOf(on).equals(look)) {
            look = String.valueOf(on);
            drives = on;
            bright();
        }
        JSONArray all = s.optJSONArray("asked");
        for (int i = 0; all != null && i < all.length(); i++) wish(all.optString(i));
    }

    /** The theme is dark. */
    private boolean dark;
    /** What the page shows is dark or light whatever the theme is. Null follows the theme. */
    private Boolean darkPage;

    /** Light signs on what is dark, and the other way round. */
    @SuppressWarnings("deprecation")
    private void tone() {
        View d = getWindow().getDecorView();
        int light = View.SYSTEM_UI_FLAG_LIGHT_STATUS_BAR | View.SYSTEM_UI_FLAG_LIGHT_NAVIGATION_BAR;
        d.setSystemUiVisibility((darkPage == null ? dark : darkPage) ? d.getSystemUiVisibility() & ~light : d.getSystemUiVisibility() | light);
    }

    private Boolean car;

    private boolean isCarOnce() {
        if (car == null) car = isCar();
        return car;
    }

    // ---- What the page asks for.

    private void wish(String what) {
        if (what.startsWith("need-")) ask(what.substring(5));
        else if (what.startsWith("bars-")) {
            darkPage = what.equals("bars-theme") ? null : (Boolean) what.equals("bars-dark");
            tone();
        } else if (what.startsWith("bright-")) {
            reads = what.equals("bright-on");
            bright();
        } else if (what.equals("install-update")) install();
        else if (what.equals("open-update")) openPackage();
        else if (what.equals("save-update")) savePackage();
        else if (what.equals("quit")) {
            Core.playing(false);
            finishAndRemoveTask();
            stopService(new Intent(this, PlayerService.class));
        }
    }

    private static final String NOT_ALLOWED = "还没有允许 LX Music 安装应用。可以重试，或者保存安装包再从文件管理器里安装";

    /** The package the player fetched and checked. The system asks the user, and only takes one with the same signature. */
    private void install() {
        if (!getPackageManager().canRequestPackageInstalls()) {
            try {
                startActivityForResult(new Intent(Settings.ACTION_MANAGE_UNKNOWN_APP_SOURCES, Uri.parse("package:" + getPackageName())), INSTALL);
                toast(Core.words("请允许 LX Music 安装应用，返回后会接着安装")[0]);
            } catch (RuntimeException e) {
                Log.w(Core.TAG, "install", e);
                Installed.say(this, NOT_ALLOWED);
            }
            return;
        }
        if (Installed.bySystem(this) && systemInstaller()) return;
        android.content.Context app = getApplicationContext();
        Core.later(() -> Installed.begin(app, Installed.apk(app)));
    }

    /** The way every system knows: its own installer opens the file. */
    private boolean systemInstaller() {
        try {
            startActivity(new Intent(Intent.ACTION_VIEW).setDataAndType(Package.at(this), "application/vnd.android.package-archive").addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION));
            return true;
        } catch (RuntimeException e) {
            Log.w(Core.TAG, "installer", e);
            return false;
        }
    }

    private void openPackage() {
        if (!systemInstaller()) Installed.say(this, "系统安装器打不开。可以保存安装包，再从文件管理器里安装");
    }

    private void savePackage() {
        new Thread(() -> {
            String name = free("LX-Music-update.apk"), said;
            try (InputStream in = new java.io.FileInputStream(Installed.apk(this)); OutputStream out = create(name, "application/vnd.android.package-archive")) {
                byte[] part = new byte[65536];
                for (int n; (n = in.read(part)) > 0; ) out.write(part, 0, n);
                said = Core.words("已保存到「下载」文件夹：{}")[0].replace("{}", name);
            } catch (Exception e) {
                Log.w(Core.TAG, "save", e);
                said = Core.words("没有保存成功：{}")[0].replace("{}", String.valueOf(e.getMessage()));
            }
            String told = said;
            Core.main.post(() -> toast(told));
        }).start();
    }

    private boolean has(String permission) {
        return checkSelfPermission(permission) == PackageManager.PERMISSION_GRANTED;
    }

    private void answer(String what, boolean yes) {
        run("phoneSays(" + JSONObject.quote(what) + "," + yes + ")");
        if ((what.equals("microphone") || what.equals("camera")) && wanted != null) {
            if (yes) wanted.grant(wanted.getResources());
            else wanted.deny();
            wanted = null;
        }
        if (what.contains("files")) Core.later(() -> Core.offerFolders(getApplicationContext()));
    }

    private boolean allFiles() {
        return Build.VERSION.SDK_INT >= 30 ? Environment.isExternalStorageManager() : has(Manifest.permission.READ_EXTERNAL_STORAGE) && (Build.VERSION.SDK_INT > 29 || has(Manifest.permission.WRITE_EXTERNAL_STORAGE));
    }

    private void ask(String what) {
        List<String> need = new ArrayList<>();
        switch (what) {
            case "files":
                if (allFiles()) break;
                if (Build.VERSION.SDK_INT >= 33) {
                    need.add(Manifest.permission.READ_MEDIA_AUDIO);
                    need.add(Manifest.permission.READ_MEDIA_VIDEO);
                } else {
                    need.add(Manifest.permission.READ_EXTERNAL_STORAGE);
                    if (Build.VERSION.SDK_INT <= 29) need.add(Manifest.permission.WRITE_EXTERNAL_STORAGE);
                }
                break;
            case "package":
                // Newer systems let every app put files of its own there.
                if (Build.VERSION.SDK_INT < 29) need.add(Manifest.permission.WRITE_EXTERNAL_STORAGE);
                break;
            case "all-files":
                if (allFiles()) break;
                if (Build.VERSION.SDK_INT < 30) {
                    ask("files");
                    return;
                }
                open(new Intent(Settings.ACTION_MANAGE_APP_ALL_FILES_ACCESS_PERMISSION, Uri.parse("package:" + getPackageName())), ALL_FILES, what);
                return;
            case "microphone":
                need.add(Manifest.permission.RECORD_AUDIO);
                break;
            case "camera":
                need.add(Manifest.permission.CAMERA);
                break;
            case "overlay":
                if (!Settings.canDrawOverlays(this)) {
                    open(new Intent(Settings.ACTION_MANAGE_OVERLAY_PERMISSION, Uri.parse("package:" + getPackageName())), OVERLAY, what);
                    return;
                }
                break;
            default:
                return;
        }
        need.removeIf(this::has);
        if (need.isEmpty()) {
            answer(what, true);
            return;
        }
        turn = (turn + 1) % asked.length;
        asked[turn] = what;
        requestPermissions(need.toArray(new String[0]), ASK + turn);
    }

    private void open(Intent page, int number, String what) {
        try {
            startActivityForResult(page, number);
        } catch (RuntimeException e) {
            // Some boxes in cars leave these pages out.
            answer(what, false);
        }
    }

    @Override
    public void onRequestPermissionsResult(int number, String[] names, int[] given) {
        int i = number - ASK;
        if (i < 0 || i >= asked.length || asked[i] == null) return;
        String what = asked[i];
        asked[i] = null;
        // Of music and videos one is enough.
        boolean yes = false;
        for (int g : given) yes |= g == PackageManager.PERMISSION_GRANTED;
        answer(what, yes);
    }

    @Override
    protected void onActivityResult(int number, int result, Intent data) {
        if (number == ALL_FILES) answer("all-files", allFiles());
        if (number == INSTALL) {
            if (getPackageManager().canRequestPackageInstalls()) install();
            else Installed.say(this, NOT_ALLOWED);
        }
        if (number == OVERLAY) answer("overlay", Settings.canDrawOverlays(this));
        if (number != FILES || chosen == null) return;
        List<Uri> all = new ArrayList<>();
        if (result == RESULT_OK && data != null) {
            ClipData many = data.getClipData();
            if (many != null) for (int i = 0; i < many.getItemCount(); i++) all.add(many.getItemAt(i).getUri());
            else if (data.getData() != null) all.add(data.getData());
        }
        ValueCallback<Uri[]> done = chosen;
        chosen = null;
        if (!picture || all.size() != 1) {
            done.onReceiveValue(all.isEmpty() ? null : all.toArray(new Uri[0]));
            return;
        }
        // It can be a large one, or still be on its way from the cloud.
        new Thread(() -> {
            Uri own = Package.keep(getApplicationContext(), all.get(0));
            runOnUiThread(() -> done.onReceiveValue(new Uri[] {own == null ? all.get(0) : own}));
        }).start();
    }

    // ---- Files that the page gives out, such as a list or the settings.

    private void keep(String url, String disposition, String mime) {
        if (!own(Uri.parse(url))) {
            outside(Uri.parse(url));
            return;
        }
        String cookie = CookieManager.getInstance().getCookie(url), agent = page.getSettings().getUserAgentString();
        new Thread(() -> {
            String news;
            try {
                HttpURLConnection wire = (HttpURLConnection) new URL(url).openConnection();
                wire.setRequestProperty("Cookie", cookie);
                wire.setRequestProperty("User-Agent", agent);
                String named = wire.getHeaderField("Content-Disposition");
                String name = free(named(named == null ? disposition : named, url, mime));
                try (InputStream in = wire.getInputStream(); OutputStream out = create(name, mime)) {
                    byte[] part = new byte[65536];
                    for (int n; (n = in.read(part)) > 0; ) out.write(part, 0, n);
                }
                news = Core.words("已保存到「下载」文件夹：{}")[0].replace("{}", name);
            } catch (Exception e) {
                Log.w(Core.TAG, "save", e);
                news = Core.words("没有保存成功：{}")[0].replace("{}", String.valueOf(e.getMessage()));
            }
            String said = news;
            Core.main.post(() -> toast(said));
        }).start();
    }

    /** `filename*=UTF-8''…` is the one with Chinese names, which Android does not read. */
    private static String named(String disposition, String url, String mime) {
        String mark = "filename*=UTF-8''";
        int at = disposition == null ? -1 : disposition.toUpperCase(java.util.Locale.ROOT).indexOf(mark.toUpperCase(java.util.Locale.ROOT));
        String name = at < 0 ? URLUtil.guessFileName(url, disposition, mime) : Uri.decode(disposition.substring(at + mark.length()).split(";")[0].trim());
        return name.replaceAll("[\\\\/:*?\"<>|\\p{Cntrl}]", "_");
    }

    /** Newer systems find another name by themselves when a file has it already. */
    private static String free(String name) {
        if (Build.VERSION.SDK_INT >= 29) return name;
        File folder = Environment.getExternalStoragePublicDirectory(Environment.DIRECTORY_DOWNLOADS);
        int dot = name.lastIndexOf('.'), end = dot > 0 ? dot : name.length();
        String now = name;
        for (int i = 1; new File(folder, now).exists(); i++) now = name.substring(0, end) + " (" + i + ")" + name.substring(end);
        return now;
    }

    private OutputStream create(String name, String mime) throws java.io.IOException {
        if (Build.VERSION.SDK_INT >= 29) {
            ContentValues about = new ContentValues();
            about.put(MediaStore.MediaColumns.DISPLAY_NAME, name);
            about.put(MediaStore.MediaColumns.MIME_TYPE, "application/octet-stream");
            Uri to = getContentResolver().insert(MediaStore.Downloads.EXTERNAL_CONTENT_URI, about);
            if (to == null) throw new java.io.IOException("MediaStore");
            return getContentResolver().openOutputStream(to);
        }
        File folder = Environment.getExternalStoragePublicDirectory(Environment.DIRECTORY_DOWNLOADS);
        folder.mkdirs();
        return new FileOutputStream(new File(folder, name));
    }
}
