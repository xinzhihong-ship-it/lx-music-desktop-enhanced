package lx.music.mobile;

import android.app.Activity;
import android.content.Intent;
import android.graphics.Rect;
import android.graphics.SurfaceTexture;
import android.media.AudioAttributes;
import android.media.MediaPlayer;
import android.media.PlaybackParams;
import android.net.Uri;
import android.os.Build;
import android.os.SystemClock;
import android.util.Log;
import android.view.Surface;
import android.view.TextureView;
import android.view.View;
import android.webkit.JavascriptInterface;
import android.widget.FrameLayout;
import java.net.HttpURLConnection;
import java.net.URL;
import java.security.SecureRandom;
import java.util.concurrent.FutureTask;
import java.util.concurrent.TimeUnit;
import java.util.concurrent.TimeoutException;
import org.json.JSONArray;
import org.json.JSONException;
import org.json.JSONObject;

/**
 * The picture of a plugin's video, over the page with its controls. The system decodes: with the chip where there
 * is one for the format and by itself otherwise. Two players take turns, the next episode is ready before this ends.
 */
final class FilmView {
    /** What one player shows. Its view keeps the last picture until the other has its first. */
    private final class Reel implements TextureView.SurfaceTextureListener {
        final TextureView view = new TextureView(activity);
        MediaPlayer player;
        /** What reads it. Missing for lists of pieces, which the system loads by itself. */
        FilmSource data;
        Surface surface;
        String name = "", url = "", error = "", codec = "";
        /** The speed it was told. Asking the player waits for what it is reading, and the whole app with it. */
        float told = 1;
        boolean ready, begun, waiting, ended, primed, asked, held;
        int width, height, from, ahead, last, spot, stood, woken, wokenAt;
        long frames, since, opened, moved, still;

        Reel() {
            view.setSurfaceTextureListener(this);
            // Touches go to the page below.
            view.setClickable(false);
            view.setOpaque(true);
            view.setAlpha(0);
        }

        void open(String name, String url, int from) {
            close();
            this.name = name;
            this.url = url;
            this.from = spot = from;
            if (surface != null) prepare();
        }

        void prepare() {
            MediaPlayer p = make();
            data = new FilmSource(url, plain -> Core.main.post(() -> { if (p == player) begin(plain); }));
        }

        /** Another player for what has been loaded already, from there on. */
        void again(int at) {
            MediaPlayer old = player;
            player = null;
            old.release();
            spot = at;
            from = at < 500 ? 0 : at;
            told = 1;
            ready = begun = waiting = primed = held = false;
            since = still = 0;
            make();
            begin(true);
        }

        MediaPlayer make() {
            MediaPlayer p = new MediaPlayer();
            player = p;
            opened = SystemClock.elapsedRealtime();
            p.setAudioAttributes(new AudioAttributes.Builder().setUsage(AudioAttributes.USAGE_MEDIA).setContentType(AudioAttributes.CONTENT_TYPE_MOVIE).build());
            p.setSurface(surface);
            p.setScreenOnWhilePlaying(false);
            p.setOnPreparedListener(x -> {
                if (p != player) return;
                ready = true;
                if (from > 0) jump(p, from);
                sound(p);
                if (this == now()) run();
            });
            p.setOnVideoSizeChangedListener((x, w, h) -> {
                if (p != player || w == 0 || h == 0) return;
                width = w;
                height = h;
                shape();
            });
            p.setOnBufferingUpdateListener((x, percent) -> { if (p == player && data == null) ahead = percent; });
            p.setOnInfoListener((x, what, extra) -> {
                if (p != player) return false;
                if (what == MediaPlayer.MEDIA_INFO_BUFFERING_START) waiting = true;
                if (what == MediaPlayer.MEDIA_INFO_BUFFERING_END) waiting = false;
                if (what == MediaPlayer.MEDIA_INFO_VIDEO_RENDERING_START) seen();
                return false;
            });
            p.setOnCompletionListener(x -> {
                if (p != player || !error.isEmpty()) return;
                if (broken()) return;
                if (blind()) {
                    fail();
                    return;
                }
                ended = true;
                Reel other = other();
                if (this == now() && other.ready && !other.name.isEmpty()) {
                    turn = 1 - turn;
                    if (other.begun) other.show();
                    other.run();
                }
            });
            p.setOnErrorListener((x, what, extra) -> {
                if (p != player) return true;
                Log.w(Core.TAG, "video " + what + " " + extra);
                // More of them follow the first, which is the one that says why.
                if (!error.isEmpty() || broken()) return true;
                boolean line = extra == MediaPlayer.MEDIA_ERROR_IO || extra == MediaPlayer.MEDIA_ERROR_TIMED_OUT || what == MediaPlayer.MEDIA_ERROR_SERVER_DIED;
                // Decoders have numbers of their own: it was ready to play, and not one picture was drawn.
                boolean format = extra == MediaPlayer.MEDIA_ERROR_UNSUPPORTED || extra == MediaPlayer.MEDIA_ERROR_MALFORMED || ready && frames == 0 && surface != null && !line;
                error = format ? "decode" : "network";
                ready = false;
                return true;
            });
            return p;
        }

        void begin(boolean plain) {
            opened = SystemClock.elapsedRealtime();
            try {
                if (plain) player.setDataSource(data.lent());
                else {
                    data.close();
                    data = null;
                    player.setDataSource(activity, Uri.parse(url));
                }
                player.prepareAsync();
            } catch (Exception e) {
                Log.w(Core.TAG, "video", e);
                error = "network";
            }
        }

        /** There is no more to read. What was there has been played, so this is not its end. */
        boolean broken() {
            if (data == null || data.failed().isEmpty()) return false;
            error = data.failed();
            ready = false;
            return true;
        }

        void run() {
            if (!ready || paused) return;
            ended = held = false;
            if (since == 0) since = SystemClock.elapsedRealtime();
            if (primed) sound(player);
            if (data != null) data.playing();
            // First of all, or the system goes on to think of it as paused: a paused one has speed 0, and setting it starts it too.
            if (!player.isPlaying()) player.start();
            speed();
        }

        /** Setting the speed also starts a player. */
        void speed() {
            if (told == rate) return;
            try {
                player.setPlaybackParams(new PlaybackParams().setSpeed(rate));
                told = rate;
            } catch (RuntimeException e) {
                Log.w(Core.TAG, "speed", e);
            }
        }

        /** Too little is there: sound and picture wait together, or the sound runs away from the picture. */
        void pace() {
            if (!ready || paused || ended || data == null) return;
            if (!held && data.starving()) {
                Log.w(Core.TAG, "video waits: " + data.pace());
                held = true;
                if (player.isPlaying()) player.pause();
            } else if (held && !data.starving() && data.enough((long) (data.getSize() * Math.min(1, 5000.0 * rate / Math.max(1, player.getDuration()))))) {
                Log.w(Core.TAG, "video goes on: " + data.pace());
                since = 0;
                run();
            } else if (held && broken()) Log.w(Core.TAG, "video: no more of it");
        }

        /** Nothing moves, although it is told to play and does not wait for what it reads. */
        boolean asleep(long since) {
            return still > 0 && SystemClock.elapsedRealtime() - still > since;
        }

        /** The player of the system sometimes says that it plays and stays where it is, mostly right after its turn has come. */
        void wake() {
            int at = ready ? player.getCurrentPosition() : 0;
            boolean plays = ready && begun && !paused && !held && !waiting && !ended && data != null && !data.starving() && player.getDuration() - at > 1500;
            if (!plays || at != stood || still == 0) {
                stood = at;
                still = plays ? SystemClock.elapsedRealtime() : 0;
                if (Math.abs(at - wokenAt) > 3000) woken = 0;
                return;
            }
            // Moving it a little does not help for long, a new one does, and nothing has to be loaded again.
            if (woken > 1 || !asleep(woken == 0 ? 2500 : 5000) || !data.enough(1 << 18)) return;
            Log.w(Core.TAG, "video sleeps at " + at + ": " + data.pace());
            wokenAt = at;
            woken++;
            again(at);
        }

        /** Shortly before its turn it decodes the first picture, silently: starting a decoder takes a while. */
        void prime() {
            primed = true;
            player.setVolume(0, 0);
            player.start();
        }

        /** The system tries an address that is gone for most of a minute. The server says so at once. */
        void check() {
            if (!ready && error.isEmpty()) broken();
            if (data != null || asked || ready || player == null || !error.isEmpty() || SystemClock.elapsedRealtime() - opened < 4000) return;
            asked = true;
            MediaPlayer p = player;
            String from = url;
            new Thread(() -> {
                int code = 0;
                try {
                    HttpURLConnection c = (HttpURLConnection) new URL(from).openConnection();
                    c.setConnectTimeout(8000);
                    c.setReadTimeout(8000);
                    c.setRequestProperty("Range", "bytes=0-1");
                    code = c.getResponseCode();
                    c.disconnect();
                } catch (Exception e) {
                    Log.w(Core.TAG, "video address", e);
                }
                boolean gone = code == 401 || code == 403 || code == 404 || code == 410;
                int said = code;
                if (gone) Core.main.post(() -> {
                    if (p != player || ready) return;
                    Log.w(Core.TAG, "video address " + said);
                    error = "source";
                });
            }, "lx-film-address").start();
        }

        /** There is enough to play, and still no picture: some decoders say nothing about a format they do not know. */
        boolean stuck() {
            if (!ready || paused || held || surface == null || since == 0 || SystemClock.elapsedRealtime() - since < 12000) return false;
            // Some even say that the first picture is there. Only one that was drawn counts, where one can be seen.
            boolean shown = view.getWindowVisibility() == View.VISIBLE && box.getTranslationX() > -1000;
            return (!begun || frames == 0 && shown) && player.getDuration() / 100.0 * ahead > Math.min(3000, player.getDuration() * 0.9);
        }

        /** At its end long before its time, and nothing was drawn. */
        boolean blind() {
            if (frames > 0 || surface == null) return false;
            return !begun || since == 0 || (SystemClock.elapsedRealtime() - since) * rate < player.getDuration() / 2.0;
        }

        void fail() {
            Log.w(Core.TAG, "video without a picture");
            if (player.isPlaying()) player.pause();
            ready = false;
            error = "decode";
        }

        void close() {
            MediaPlayer p = player;
            player = null;
            // First of all, or the player waits for what is still being read.
            if (data != null) data.close();
            data = null;
            if (p != null) p.release();
            name = url = error = codec = "";
            told = 1;
            ready = begun = waiting = ended = primed = asked = held = false;
            width = height = ahead = last = spot = stood = woken = wokenAt = 0;
            frames = since = moved = still = 0;
        }

        /** The first picture is there: it takes the place of the other. */
        void seen() {
            boolean first = !begun;
            begun = true;
            if (this == now()) show();
            else if (first && primed && ready) {
                player.pause();
                player.seekTo(0);
                sound(player);
            }
        }

        void show() {
            view.setAlpha(1);
            view.bringToFront();
            Reel other = other();
            if (other.ended || other.name.isEmpty() || !other.name.equals(following)) {
                other.view.setAlpha(0);
                other.close();
            }
        }

        /** As large as it fits, in its own shape. */
        void shape() {
            float w = view.getWidth(), h = view.getHeight();
            if (w == 0 || h == 0 || width == 0) return;
            float by = Math.min(w / width, h / height);
            android.graphics.Matrix m = new android.graphics.Matrix();
            m.setScale(width * by / w, height * by / h, w / 2, h / 2);
            view.setTransform(m);
        }

        @Override
        public void onSurfaceTextureAvailable(SurfaceTexture t, int w, int h) {
            surface = new Surface(t);
            if (since > 0) since = SystemClock.elapsedRealtime();
            if (player != null) player.setSurface(surface);
            else if (!url.isEmpty()) prepare();
            shape();
        }

        @Override
        public void onSurfaceTextureSizeChanged(SurfaceTexture t, int w, int h) {
            shape();
        }

        @Override
        public boolean onSurfaceTextureDestroyed(SurfaceTexture t) {
            if (player != null) player.setSurface(null);
            if (surface != null) surface.release();
            surface = null;
            return true;
        }

        @Override
        public void onSurfaceTextureUpdated(SurfaceTexture t) {
            frames++;
            if (!begun && player != null && width > 0) seen();
        }
    }

    interface Window {
        void full(boolean on);
    }

    private final Activity activity;
    private final FrameLayout frame;
    private final Window window;
    /** The page itself gets this. Pages of plugins inside it see the same functions, but do not know the word. */
    final String key = Long.toHexString(new SecureRandom().nextLong()) + Long.toHexString(new SecureRandom().nextLong());
    private FrameLayout box;
    private Reel[] reels;
    private int turn;
    private volatile String last = "{\"open\":false,\"ready\":true}";
    private String following = "";
    private boolean paused, muted, open;
    private float volume = 1, rate = 1;
    boolean isFull;

    FilmView(Activity activity, FrameLayout frame, Window window) {
        this.activity = activity;
        this.frame = frame;
        this.window = window;
    }

    private Reel now() {
        return reels[turn];
    }

    private Reel other() {
        return reels[1 - turn];
    }

    @JavascriptInterface
    public String call(String word, String text) {
        if (!key.equals(word)) return "{\"open\":false}";
        FutureTask<String> job = new FutureTask<>(() -> {
            JSONObject order = new JSONObject(text);
            if ("other".equals(order.getString("op"))) return new JSONObject().put("none", !elsewhere(order.getString("url"))).toString();
            act(order);
            return state().toString();
        });
        Core.main.post(job);
        try {
            String said = job.get(4, TimeUnit.SECONDS);
            // What another app was found for says nothing about this picture.
            if (!said.startsWith("{\"none\"")) last = said;
            return said;
        } catch (TimeoutException e) {
            // Slow, not gone.
            Log.w(Core.TAG, "film is slow to answer");
            return last;
        } catch (Exception e) {
            Log.w(Core.TAG, "film", e);
            return "{\"open\":false,\"ready\":true}";
        }
    }

    /** Another player of the device takes what this one cannot decode. False if there is none. */
    private boolean elsewhere(String url) {
        Uri u = Uri.parse(url);
        if (!"https".equals(u.getScheme())) return false;
        try {
            activity.startActivity(new Intent(Intent.ACTION_VIEW).setDataAndType(u, "video/*").addFlags(Intent.FLAG_ACTIVITY_NEW_TASK));
            return true;
        } catch (RuntimeException e) {
            return false;
        }
    }

    private void act(JSONObject o) throws JSONException {
        switch (o.getString("op")) {
            case "open": {
                String url = o.getString("url");
                if (!"https".equals(Uri.parse(url).getScheme())) throw new JSONException("https");
                make();
                open = true;
                following = "";
                paused = o.optBoolean("paused");
                hear(o);
                rate = (float) o.optDouble("rate", 1);
                String name = o.getString("name");
                int from = (int) (o.optDouble("at", 0) * 1000);
                Reel slow = now();
                if (slow.ready && slow.held && slow.url.equals(url) && slow.data != null && slow.data.alive() && Math.abs(slow.player.getCurrentPosition() - from) < 3000) {
                    // Asked once more because nothing moves, but it is coming. What is there already is not thrown away.
                    slow.name = name;
                    break;
                }
                // The last picture stays until the new one is there.
                if (now().begun) {
                    if (now().ready) now().player.pause();
                    now().ended = true;
                    turn = 1 - turn;
                    Reel r = now();
                    if (from == 0 && r.player != null && r.error.isEmpty() && r.url.equals(url)) {
                        // It has been getting ready for this.
                        r.name = name;
                        if (r.ready) sound(r.player);
                        if (r.begun) r.show();
                        r.run();
                        break;
                    }
                }
                now().open(name, url, from);
                break;
            }
            case "next": {
                if (!open) break;
                String name = o.optString("name"), url = o.optString("url");
                following = name;
                Reel spare = other();
                if (name.isEmpty()) {
                    if (!spare.name.isEmpty() && spare.view.getAlpha() == 0) spare.close();
                } else if (!spare.name.isEmpty() && spare.url.equals(url) && spare.player != null && spare.error.isEmpty() && !spare.ended) {
                    // The same under a new number.
                    spare.name = name;
                } else if (!spare.name.equals(name) && "https".equals(Uri.parse(url).getScheme())) {
                    spare.open(name, url, 0);
                }
                break;
            }
            case "pause":
                if (!open) break;
                paused = o.optBoolean("on");
                now().since = 0;
                now().held = false;
                if (now().ready) {
                    if (paused) now().player.pause();
                    else {
                        now().ended = false;
                        now().run();
                    }
                }
                break;
            case "seek":
                if (open && now().ready) {
                    int to = (int) (o.optDouble("to", 0) * 1000);
                    now().ended = false;
                    jump(now().player, to);
                }
                break;
            case "volume":
                hear(o);
                if (open) for (Reel r : reels) if (r.ready) sound(r.player);
                break;
            case "rate":
                rate = (float) o.optDouble("rate", 1);
                if (open && now().ready && !paused && !now().held) now().speed();
                break;
            case "place":
                place(o);
                break;
            case "full":
                isFull = o.optBoolean("on");
                window.full(isFull);
                break;
            case "close":
                close();
                break;
            default:
        }
    }

    private void hear(JSONObject o) {
        volume = (float) Math.max(0, Math.min(1, o.optDouble("volume", 100) / 100));
        muted = o.optBoolean("muted");
    }

    /** Exactly there. Without the second word it goes to the last whole picture before, which may be seconds away. */
    private static void jump(MediaPlayer p, int to) {
        if (Build.VERSION.SDK_INT >= 26) p.seekTo(to, MediaPlayer.SEEK_CLOSEST);
        else p.seekTo(to);
    }

    private void sound(MediaPlayer p) {
        float v = muted ? 0 : volume;
        p.setVolume(v, v);
    }

    private void make() {
        if (box != null) return;
        box = new FrameLayout(activity);
        box.setBackgroundColor(0xFF000000);
        box.setClickable(false);
        reels = new Reel[] {new Reel(), new Reel()};
        for (Reel r : reels) box.addView(r.view, new FrameLayout.LayoutParams(-1, -1));
        // Out of sight, but there: a view that is gone gets no picture.
        box.setTranslationX(-100000);
        frame.addView(box, new FrameLayout.LayoutParams(16, 9));
        Core.main.postDelayed(tick, 200);
    }

    private final Runnable tick = new Runnable() {
        @Override
        public void run() {
            if (box == null) return;
            if (open) {
                now().pace();
                now().wake();
            }
            Core.main.postDelayed(this, 200);
        }
    };

    private void place(JSONObject o) throws JSONException {
        if (box == null) return;
        JSONArray at = o.getJSONArray("at"), seen = o.getJSONArray("seen");
        float dp = (float) o.optDouble("scale", 1);
        int w = Math.max(2, Math.round((float) at.getDouble(2) * dp)), h = Math.max(2, Math.round((float) at.getDouble(3) * dp));
        FrameLayout.LayoutParams p = (FrameLayout.LayoutParams) box.getLayoutParams();
        if (p.width != w || p.height != h) {
            p.width = w;
            p.height = h;
            box.setLayoutParams(p);
        }
        box.setClipBounds(new Rect(0, Math.round((float) seen.getDouble(0) * dp), w, Math.round((float) seen.getDouble(1) * dp)));
        box.setTranslationX(o.optBoolean("on") ? (float) at.getDouble(0) * dp : -100000);
        box.setTranslationY((float) at.getDouble(1) * dp);
    }

    void close() {
        if (isFull) {
            isFull = false;
            window.full(false);
        }
        if (box == null) return;
        Core.main.removeCallbacks(tick);
        open = false;
        for (Reel r : reels) r.close();
        frame.removeView(box);
        box = null;
        reels = null;
        turn = 0;
        following = "";
    }

    private JSONObject state() throws JSONException {
        JSONObject s = new JSONObject().put("engine", "android").put("ready", true).put("open", open);
        if (!open) return s;
        Reel r = now(), next = other();
        r.check();
        if (r.data != null) r.ahead = r.data.percent();
        if (r.stuck()) r.fail();
        // Early enough for a slow line too: once started it may have to load for some seconds.
        if (r.begun && r.ready && next.ready && !next.primed && !next.begun && next.surface != null && next.name.equals(following) && !following.isEmpty() && r.player.getDuration() - r.player.getCurrentPosition() < 15000 * rate) next.prime();
        // Without the player: where it was, or where it is about to begin. A second try goes there.
        if (r.ready) r.spot = r.player.getCurrentPosition();
        double position = r.spot / 1000.0, duration = r.ready ? Math.max(0, r.player.getDuration() / 1000.0) : 0;
        s.put("name", r.name).put("loaded", r.ready).put("error", r.error).put("position", position).put("duration", duration).put("paused", paused);
        long now = SystemClock.elapsedRealtime();
        if ((int) (position * 1000) != r.last) {
            r.last = (int) (position * 1000);
            r.moved = now;
        }
        boolean starving = r.data != null && r.data.starving() && now - r.moved > 400;
        s.put("waiting", r.waiting || r.held || starving || !r.begun || r.asleep(1200)).put("ended", r.ended).put("frame", r.frames).put("ahead", Math.max(0, duration * r.ahead / 100 - position));
        // The picture of the one before is still a picture.
        Reel p = r.begun ? r : other();
        s.put("width", p.width).put("height", p.height).put("decoder", decoder(r));
        return s;
    }

    /** The name of what decodes the picture, for checks. */
    private String decoder(Reel r) {
        if (!r.codec.isEmpty()) return r.codec;
        if (!r.ready || r.frames == 0 || Build.VERSION.SDK_INT < 26) return "system";
        try {
            android.os.PersistableBundle m = r.player.getMetrics();
            String name = m == null ? null : m.getString(MediaPlayer.MetricsConstants.CODEC_VIDEO);
            if (name != null) r.codec = name;
            return name == null ? "system" : name;
        } catch (RuntimeException e) {
            return "system";
        }
    }
}
