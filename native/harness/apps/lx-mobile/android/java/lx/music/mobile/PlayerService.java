package lx.music.mobile;

import android.Manifest;
import android.app.Notification;
import android.app.NotificationChannel;
import android.app.NotificationManager;
import android.app.PendingIntent;
import android.app.Service;
import android.content.BroadcastReceiver;
import android.content.Context;
import android.content.Intent;
import android.content.IntentFilter;
import android.content.pm.ApplicationInfo;
import android.content.pm.PackageManager;
import android.content.pm.ServiceInfo;
import android.graphics.Bitmap;
import android.graphics.drawable.Icon;
import android.media.AudioAttributes;
import android.media.AudioFocusRequest;
import android.media.AudioManager;
import android.media.MediaDescription;
import android.media.MediaMetadata;
import android.media.browse.MediaBrowser;
import android.media.session.MediaSession;
import android.media.session.PlaybackState;
import android.net.wifi.WifiManager;
import android.os.Build;
import android.os.Bundle;
import android.os.PowerManager;
import android.os.Process;
import android.provider.Settings;
import android.service.media.MediaBrowserService;
import android.util.Log;
import android.view.KeyEvent;
import java.nio.ByteBuffer;
import java.util.ArrayList;
import java.util.List;
import org.json.JSONArray;
import org.json.JSONException;
import org.json.JSONObject;

/**
 * Keeps the music going while the page is away, and speaks for the player with the system: the card on
 * the lock screen, keys of headsets and steering wheels, calls and other programs that want to be heard,
 * and the screen of a car.
 */
public final class PlayerService extends MediaBrowserService implements Core.Listener {
    static final String BOOT = "boot";
    private static final String CHANNEL = "playing", LOVE = "love";
    private static final int CARD = 1;

    private MediaSession session;
    private NotificationManager notes;
    private AudioManager audio;
    private AudioFocusRequest focus;
    private boolean focused, resume, front, started, hears;
    private PowerManager.WakeLock awake;
    private WifiManager.WifiLock online;
    private FloatLyric lyric;
    private JSONObject now;
    private String shown = "", listed = "";
    private long art;
    private Bitmap picture;
    private String[] words = {"上一首", "播放", "暂停", "下一首", "收藏", "取消收藏", "正在播放"};

    private final BroadcastReceiver unplugged = new BroadcastReceiver() {
        @Override
        public void onReceive(Context context, Intent intent) {
            // Nobody wants the loudspeaker to go on in public.
            Core.playing(false);
        }
    };

    @Override
    public void onCreate() {
        super.onCreate();
        notes = getSystemService(NotificationManager.class);
        audio = getSystemService(AudioManager.class);
        awake = getSystemService(PowerManager.class).newWakeLock(PowerManager.PARTIAL_WAKE_LOCK, "LXMusic:playing");
        online = getApplicationContext().getSystemService(WifiManager.class).createWifiLock(WifiManager.WIFI_MODE_FULL_HIGH_PERF, "LXMusic:playing");
        awake.setReferenceCounted(false);
        online.setReferenceCounted(false);

        session = new MediaSession(this, "LXMusic");
        session.setCallback(new Keys());
        session.setSessionActivity(PendingIntent.getActivity(this, 0, new Intent(this, MainActivity.class), PendingIntent.FLAG_IMMUTABLE));
        session.setPlaybackState(new PlaybackState.Builder().setActions(ACTIONS).setState(PlaybackState.STATE_NONE, 0, 1).build());
        session.setActive(true);
        setSessionToken(session.getSessionToken());

        AudioAttributes music = new AudioAttributes.Builder().setUsage(AudioAttributes.USAGE_MEDIA).setContentType(AudioAttributes.CONTENT_TYPE_MUSIC).build();
        focus = new AudioFocusRequest.Builder(AudioManager.AUDIOFOCUS_GAIN).setAudioAttributes(music).setOnAudioFocusChangeListener(this::heard, Core.main).build();
        registerReceiver(unplugged, new IntentFilter(AudioManager.ACTION_AUDIO_BECOMING_NOISY));
        lyric = new FloatLyric(this);
        Core.open(this, () -> {
            words = Core.words(words);
            NotificationChannel channel = new NotificationChannel(CHANNEL, words[6], NotificationManager.IMPORTANCE_LOW);
            channel.setShowBadge(false);
            notes.createNotificationChannel(channel);
            Core.listen(this);
        });
    }

    @Override
    public int onStartCommand(Intent intent, int flags, int id) {
        String action = intent == null ? null : intent.getAction();
        started = true;
        if (BOOT.equals(action)) {
            // The system wants to see something at once.
            notes.createNotificationChannel(new NotificationChannel(CHANNEL, words[6], NotificationManager.IMPORTANCE_LOW));
            raise(card());
            if (Settings.canDrawOverlays(this)) startActivity(new Intent(this, MainActivity.class).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK));
        } else if (Intent.ACTION_MEDIA_BUTTON.equals(action)) {
            KeyEvent key = intent.getParcelableExtra(Intent.EXTRA_KEY_EVENT);
            if (key != null) session.getController().dispatchMediaButtonEvent(key);
        } else if (action != null) {
            press(action);
        }
        return START_NOT_STICKY;
    }

    @Override
    public void onTaskRemoved(Intent root) {
        // Swiped away while it is quiet: then it is over.
        if (now == null || !now.optBoolean("playing") && !hears) stopSelf();
    }

    @Override
    public void onDestroy() {
        Core.leave(this);
        unregisterReceiver(unplugged);
        audio.abandonAudioFocusRequest(focus);
        awake.release();
        if (online.isHeld()) online.release();
        lyric.close();
        session.release();
        notes.cancel(CARD);
        super.onDestroy();
    }

    // ---- What the player says.

    @Override
    public void changed(JSONObject s) {
        now = s;
        JSONObject song = s.optJSONObject("song");
        boolean playing = s.optBoolean("playing"), here = s.optBoolean("here", true);
        if (s.optLong("art") != art) {
            art = s.optLong("art");
            picture = art == 0 ? null : draw(Core.cover());
        }
        getSharedPreferences("app", 0).edit().putBoolean("boot", s.optBoolean("boot")).putString("car", s.optString("car", "auto")).apply();
        listen(playing && here);
        lyric.show(s);
        String lists = s.optString("lists");
        if (!lists.equals(listed)) {
            listed = lists;
            notifyChildrenChanged("lists");
        }
        // Sound from a page has a card of its own.
        boolean wanted = song != null && here && s.optBoolean("card", true);
        // Recording goes on behind other apps only while the system knows of it.
        boolean mic = s.optBoolean("mic") && checkSelfPermission(Manifest.permission.RECORD_AUDIO) == PackageManager.PERMISSION_GRANTED, other = mic != hears;
        hears = mic;
        session.setActive(wanted);
        if (!wanted && mic) {
            if (!front || other) raise(card());
            shown = "";
            return;
        }
        if (!wanted) {
            lower();
            notes.cancel(CARD);
            shown = "";
            return;
        }
        tell(s, song);
        String card = song.optString("id") + playing + s.optBoolean("loading") + song.optBoolean("liked") + art + title(s, song) + s.optString("language");
        if ((playing || mic) && !front || front && other) {
            raise(card());
        } else if (!card.equals(shown)) {
            notes.notify(CARD, card());
        }
        if (!playing && !mic) lower();
        shown = card;
    }

    private static final long ACTIONS = PlaybackState.ACTION_PLAY | PlaybackState.ACTION_PAUSE | PlaybackState.ACTION_PLAY_PAUSE | PlaybackState.ACTION_STOP
            | PlaybackState.ACTION_SKIP_TO_NEXT | PlaybackState.ACTION_SKIP_TO_PREVIOUS | PlaybackState.ACTION_SEEK_TO
            | PlaybackState.ACTION_PLAY_FROM_MEDIA_ID | PlaybackState.ACTION_PLAY_FROM_SEARCH;

    /** The sung line in place of the name, for screens that show nothing else. */
    private String title(JSONObject s, JSONObject song) {
        String line = s.isNull("line") ? "" : s.optString("line").trim();
        return s.optBoolean("title_lyric") && s.optBoolean("playing") && !line.isEmpty() ? line : song.optString("title");
    }

    private void tell(JSONObject s, JSONObject song) {
        String title = title(s, song), name = song.optString("title"), by = song.optString("artist");
        MediaMetadata.Builder about = new MediaMetadata.Builder()
                .putString(MediaMetadata.METADATA_KEY_MEDIA_ID, song.optString("id"))
                .putString(MediaMetadata.METADATA_KEY_TITLE, title)
                .putString(MediaMetadata.METADATA_KEY_ARTIST, title.equals(name) ? by : name + " - " + by)
                .putString(MediaMetadata.METADATA_KEY_ALBUM, song.optString("album"))
                .putLong(MediaMetadata.METADATA_KEY_DURATION, s.optLong("length"));
        if (picture != null) about.putBitmap(MediaMetadata.METADATA_KEY_ALBUM_ART, picture);
        session.setMetadata(about.build());
        boolean playing = s.optBoolean("playing"), loading = s.optBoolean("loading"), liked = song.optBoolean("liked");
        int state = loading ? PlaybackState.STATE_BUFFERING : playing ? PlaybackState.STATE_PLAYING : PlaybackState.STATE_PAUSED;
        session.setPlaybackState(new PlaybackState.Builder().setActions(ACTIONS)
                .addCustomAction(new PlaybackState.CustomAction.Builder(LOVE, words[liked ? 5 : 4], liked ? R.drawable.heart_full : R.drawable.heart).build())
                .setState(state, Core.position(), playing && !loading ? s.optInt("speed", 100) / 100f : 0f).build());
    }

    private static Bitmap draw(byte[] all) {
        if (all == null || all.length < 8) return null;
        ByteBuffer points = ByteBuffer.wrap(all);
        int w = points.getInt(), h = points.getInt();
        if (w <= 0 || h <= 0 || all.length - 8 < (long) w * h * 4) return null;
        Bitmap b = Bitmap.createBitmap(w, h, Bitmap.Config.ARGB_8888);
        // Android 8 frees the wrong place, and the app with it, when a buffer does not begin where its array does.
        b.copyPixelsFromBuffer(ByteBuffer.wrap(java.util.Arrays.copyOfRange(all, points.position(), all.length)));
        // It travels to other programs and over Bluetooth.
        int most = Math.max(w, h);
        return most <= 512 ? b : Bitmap.createScaledBitmap(b, w * 512 / most, h * 512 / most, true);
    }

    // ---- The card.

    private PendingIntent key(String action) {
        return PendingIntent.getService(this, 0, new Intent(this, PlayerService.class).setAction(action), PendingIntent.FLAG_IMMUTABLE);
    }

    private Notification.Action button(int icon, String name, String action) {
        return new Notification.Action.Builder(Icon.createWithResource(this, icon), name, key(action)).build();
    }

    private Notification card() {
        Notification.Builder n = new Notification.Builder(this, CHANNEL).setSmallIcon(R.drawable.note)
                .setVisibility(Notification.VISIBILITY_PUBLIC).setCategory(Notification.CATEGORY_TRANSPORT).setShowWhen(false).setOnlyAlertOnce(true)
                .setContentIntent(PendingIntent.getActivity(this, 0, new Intent(this, MainActivity.class), PendingIntent.FLAG_IMMUTABLE))
                .setDeleteIntent(key("close"));
        JSONObject song = now == null ? null : now.optJSONObject("song");
        if (song == null) return n.setContentTitle("LX Music").build();
        boolean playing = now.optBoolean("playing"), liked = song.optBoolean("liked");
        if (Build.VERSION.SDK_INT >= 31) n.setForegroundServiceBehavior(Notification.FOREGROUND_SERVICE_IMMEDIATE);
        return n.setContentTitle(title(now, song)).setContentText(song.optString("artist")).setLargeIcon(picture).setOngoing(playing)
                .addAction(button(R.drawable.prev, words[0], "previous"))
                .addAction(playing ? button(R.drawable.pause, words[2], "pause") : button(R.drawable.play, words[1], "play"))
                .addAction(button(R.drawable.next, words[3], "next"))
                .addAction(button(liked ? R.drawable.heart_full : R.drawable.heart, words[liked ? 5 : 4], LOVE))
                .setStyle(new Notification.MediaStyle().setMediaSession(session.getSessionToken()).setShowActionsInCompactView(0, 1, 2)).build();
    }

    private void raise(Notification card) {
        try {
            // Bound to a car only, it would end with that.
            if (!started) startService(new Intent(this, PlayerService.class));
            if (Build.VERSION.SDK_INT >= 30 && hears) {
                try {
                    startForeground(CARD, card, ServiceInfo.FOREGROUND_SERVICE_TYPE_MEDIA_PLAYBACK | ServiceInfo.FOREGROUND_SERVICE_TYPE_MICROPHONE);
                    front = true;
                    return;
                } catch (RuntimeException e) {
                    // Refused while no window is open. The music at least goes on.
                    Log.w(Core.TAG, "microphone", e);
                }
            }
            if (Build.VERSION.SDK_INT >= 29) startForeground(CARD, card, ServiceInfo.FOREGROUND_SERVICE_TYPE_MEDIA_PLAYBACK);
            else startForeground(CARD, card);
            front = true;
        } catch (RuntimeException e) {
            // Started by something else than the user, the system may refuse this until the page is open again.
            Log.w(Core.TAG, "foreground", e);
            notes.notify(CARD, card);
        }
    }

    private void lower() {
        if (front) stopForeground(Service.STOP_FOREGROUND_DETACH);
        front = false;
    }

    // ---- Others that want to be heard, and staying awake.

    private void listen(boolean playing) {
        if (playing) {
            awake.acquire(6 * 60 * 60 * 1000L);
            if (!online.isHeld()) online.acquire();
            if (!focused) focused = audio.requestAudioFocus(focus) == AudioManager.AUDIOFOCUS_REQUEST_GRANTED;
            resume = false;
        } else {
            awake.release();
            if (online.isHeld()) online.release();
            if (focused && !resume) {
                audio.abandonAudioFocusRequest(focus);
                focused = false;
            }
        }
    }

    private void heard(int change) {
        boolean playing = now != null && now.optBoolean("playing");
        switch (change) {
            case AudioManager.AUDIOFOCUS_GAIN:
                focused = true;
                if (resume) Core.playing(true);
                resume = false;
                break;
            case AudioManager.AUDIOFOCUS_LOSS:
                focused = false;
                resume = false;
                Core.playing(false);
                break;
            case AudioManager.AUDIOFOCUS_LOSS_TRANSIENT:
                // A call or the voice of the navigation: it goes on afterwards. For short sounds the system
                // lowers the music by itself.
                resume = playing;
                if (playing) Core.playing(false);
                break;
            default:
        }
    }

    // ---- Keys.

    private void press(String action) {
        switch (action) {
            case "play": Core.playing(true); break;
            case "pause": Core.playing(false); break;
            case "next": Core.send("{\"cmd\":\"next-track\"}"); break;
            case "previous": Core.send("{\"cmd\":\"prev-track\"}"); break;
            case LOVE:
                JSONObject song = now == null ? null : now.optJSONObject("song");
                if (song != null) Core.link(song.optBoolean("liked") ? "lxmusic://player/uncollect" : "lxmusic://player/collect");
                break;
            case "unlock": Core.send("{\"cmd\":\"desktop-lyric\",\"action\":{\"op\":\"set\",\"settings\":{\"locked\":false}}}"); break;
            case "close":
                Core.playing(false);
                lower();
                break;
            default:
        }
    }

    private final class Keys extends MediaSession.Callback {
        @Override public void onPlay() { press("play"); }
        @Override public void onPause() { press("pause"); }
        @Override public void onStop() { press("pause"); }
        @Override public void onSkipToNext() { press("next"); }
        @Override public void onSkipToPrevious() { press("previous"); }
        @Override public void onSeekTo(long to) { Core.send("{\"cmd\":\"seek-ms\",\"position_ms\":" + Math.max(0, to) + "}"); }
        @Override public void onCustomAction(String action, Bundle extras) { press(action); }
        @Override public void onPlayFromMediaId(String id, Bundle extras) { Core.choose(id); }
        @Override public void onPlayFromSearch(String words, Bundle extras) { find(words); }
    }

    /** What somebody said to the car or the assistant. Nothing in particular means just music. */
    static void find(String words) {
        if (words == null || words.trim().isEmpty()) Core.playing(true);
        else Core.link("lxmusic://music/searchPlay/" + android.net.Uri.encode(words.trim().replace('-', ' ')));
    }

    // ---- The screen of a car.

    @Override
    public BrowserRoot onGetRoot(String who, int uid, Bundle hints) {
        if (!known(who, uid)) return null;
        // Lists as rows.
        Bundle look = new Bundle();
        look.putInt("android.media.browse.CONTENT_STYLE_BROWSABLE_HINT", 1);
        look.putInt("android.media.browse.CONTENT_STYLE_PLAYABLE_HINT", 1);
        look.putBoolean("android.media.browse.SEARCH_SUPPORTED", false);
        return new BrowserRoot("root", look);
    }

    /** Names of lists are nobody else's business: only this app, the system and what came with it. */
    private boolean known(String who, int uid) {
        if (uid == Process.myUid() || uid == Process.SYSTEM_UID || who.equals("com.google.android.projection.gearhead")) return true;
        try {
            return (getPackageManager().getApplicationInfo(who, 0).flags & (ApplicationInfo.FLAG_SYSTEM | ApplicationInfo.FLAG_UPDATED_SYSTEM_APP)) != 0;
        } catch (PackageManager.NameNotFoundException e) {
            return false;
        }
    }

    @Override
    public void onLoadChildren(String parent, Result<List<MediaBrowser.MediaItem>> result) {
        result.detach();
        Core.open(this, () -> Core.later(() -> {
            List<MediaBrowser.MediaItem> all = new ArrayList<>();
            try {
                if (parent.equals("root")) {
                    String[] names = Core.words("我的歌单");
                    all.add(new MediaBrowser.MediaItem(new MediaDescription.Builder().setMediaId("lists").setTitle(names[0]).build(), MediaBrowser.MediaItem.FLAG_BROWSABLE));
                } else {
                    JSONArray items = new JSONArray(Core.browse(parent.equals("lists") ? "" : parent));
                    for (int i = 0; i < items.length(); i++) {
                        JSONObject item = items.getJSONObject(i);
                        MediaDescription.Builder d = new MediaDescription.Builder().setMediaId(item.getString("id")).setTitle(item.optString("title"));
                        if (item.has("sub")) d.setSubtitle(item.optString("sub"));
                        else d.setSubtitle(Core.words("{} 首")[0].replace("{}", item.optString("songs")));
                        all.add(new MediaBrowser.MediaItem(d.build(), item.has("songs") ? MediaBrowser.MediaItem.FLAG_BROWSABLE : MediaBrowser.MediaItem.FLAG_PLAYABLE));
                    }
                }
            } catch (JSONException e) {
                Log.e(Core.TAG, "browse", e);
            }
            result.sendResult(all);
        }));
    }
}
