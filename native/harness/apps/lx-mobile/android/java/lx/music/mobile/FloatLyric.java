package lx.music.mobile;

import android.annotation.SuppressLint;
import android.content.Context;
import android.content.SharedPreferences;
import android.graphics.Canvas;
import android.graphics.Color;
import android.graphics.Paint;
import android.graphics.PixelFormat;
import android.graphics.Typeface;
import android.graphics.drawable.GradientDrawable;
import android.provider.Settings;
import android.text.TextPaint;
import android.text.TextUtils;
import android.util.Log;
import android.view.Gravity;
import android.view.MotionEvent;
import android.view.View;
import android.view.ViewConfiguration;
import android.view.WindowManager;
import android.widget.ImageButton;
import android.widget.LinearLayout;
import org.json.JSONArray;
import org.json.JSONObject;

/** Lyrics above other apps. A tap shows the buttons, dragging moves it, and locked the finger passes through. */
final class FloatLyric {
    private final Context context;
    private final WindowManager windows;
    private final SharedPreferences kept;
    private WindowManager.LayoutParams place;
    private LinearLayout box, keys;
    private ImageButton play;
    private Lines lines;
    private final Runnable hide = () -> keys(false);

    FloatLyric(Context context) {
        this.context = context;
        windows = context.getSystemService(WindowManager.class);
        kept = context.getSharedPreferences("lyric", 0);
    }

    void show(JSONObject s) {
        JSONObject look = s.optJSONObject("float");
        if (look == null || !Settings.canDrawOverlays(context)) {
            close();
            return;
        }
        if (box == null) open();
        if (box == null) return;
        lines.take(s, look);
        play.setImageResource(s.optBoolean("playing") ? R.drawable.pause : R.drawable.play);
        boolean locked = look.optBoolean("locked");
        boolean gone = look.optBoolean("hide") && !s.optBoolean("playing");
        // Android lets touches through only when the window is not quite opaque.
        float cover = look.optInt("opacity", 95) / 100f * (look.optBoolean("fade") && !s.optBoolean("playing") ? .35f : 1f) * (gone ? 0 : 1);
        cover = locked ? Math.min(cover, .8f) : cover;
        int flags = WindowManager.LayoutParams.FLAG_NOT_FOCUSABLE | WindowManager.LayoutParams.FLAG_LAYOUT_NO_LIMITS | (locked || gone ? WindowManager.LayoutParams.FLAG_NOT_TOUCHABLE : 0);
        if (flags != place.flags || cover != place.alpha) {
            place.flags = flags;
            place.alpha = cover;
            if (locked || gone) keys(false);
            move();
        }
    }

    void close() {
        if (box == null) return;
        Core.main.removeCallbacks(hide);
        windows.removeView(box);
        box = null;
    }

    @SuppressLint("ClickableViewAccessibility")
    private void open() {
        float dp = context.getResources().getDisplayMetrics().density;
        box = new LinearLayout(context);
        box.setOrientation(LinearLayout.VERTICAL);
        lines = new Lines(context);
        box.addView(lines, new LinearLayout.LayoutParams(-1, -2));
        keys = new LinearLayout(context);
        keys.setGravity(Gravity.CENTER);
        String[] names = Core.words("上一首", "播放", "下一首", "锁定歌词", "关闭");
        key(R.drawable.prev, names[0], v -> Core.send("{\"cmd\":\"prev-track\"}"));
        play = key(R.drawable.play, names[1], v -> Core.send("{\"cmd\":\"toggle-play\"}"));
        key(R.drawable.next, names[2], v -> Core.send("{\"cmd\":\"next-track\"}"));
        key(R.drawable.lock, names[3], v -> Core.send("{\"cmd\":\"desktop-lyric\",\"action\":{\"op\":\"set\",\"settings\":{\"locked\":true}}}"));
        key(R.drawable.close, names[4], v -> Core.send("{\"cmd\":\"desktop-lyric\",\"action\":{\"op\":\"show\",\"on\":false}}"));
        keys.setVisibility(View.GONE);
        box.addView(keys, new LinearLayout.LayoutParams(-1, -2));

        place = new WindowManager.LayoutParams(-1, -2, WindowManager.LayoutParams.TYPE_APPLICATION_OVERLAY, WindowManager.LayoutParams.FLAG_NOT_FOCUSABLE | WindowManager.LayoutParams.FLAG_LAYOUT_NO_LIMITS, PixelFormat.TRANSLUCENT);
        place.gravity = Gravity.TOP;
        place.y = kept.getInt("y", Math.round(80 * dp));
        place.setTitle("LX Music");
        int slop = ViewConfiguration.get(context).getScaledTouchSlop();
        float[] from = new float[2];
        boolean[] dragged = {false};
        lines.setOnTouchListener((v, e) -> {
            switch (e.getActionMasked()) {
                case MotionEvent.ACTION_DOWN:
                    from[0] = e.getRawY();
                    from[1] = place.y;
                    dragged[0] = false;
                    return true;
                case MotionEvent.ACTION_MOVE:
                    float by = e.getRawY() - from[0];
                    if (!dragged[0] && Math.abs(by) < slop) return true;
                    dragged[0] = true;
                    int most = context.getResources().getDisplayMetrics().heightPixels - box.getHeight();
                    place.y = Math.max(0, Math.min(Math.max(0, most), Math.round(from[1] + by)));
                    move();
                    return true;
                case MotionEvent.ACTION_UP:
                    if (dragged[0]) kept.edit().putInt("y", place.y).apply();
                    else keys(keys.getVisibility() != View.VISIBLE);
                    return true;
                default:
                    return true;
            }
        });
        try {
            windows.addView(box, place);
        } catch (RuntimeException e) {
            Log.w(Core.TAG, "lyrics", e);
            box = null;
        }
    }

    private void move() {
        if (box != null && box.isAttachedToWindow()) windows.updateViewLayout(box, place);
    }

    private void keys(boolean on) {
        if (box == null) return;
        keys.setVisibility(on ? View.VISIBLE : View.GONE);
        GradientDrawable back = new GradientDrawable();
        back.setColor(on ? 0xB0202022 : 0);
        back.setCornerRadius(14 * context.getResources().getDisplayMetrics().density);
        box.setBackground(back);
        Core.main.removeCallbacks(hide);
        if (on) Core.main.postDelayed(hide, 5000);
    }

    private ImageButton key(int icon, String name, View.OnClickListener act) {
        int size = Math.round(46 * context.getResources().getDisplayMetrics().density);
        ImageButton b = new ImageButton(context);
        b.setImageResource(icon);
        b.setBackground(null);
        b.setContentDescription(name);
        b.setOnClickListener(v -> {
            keys(true);
            act.onClick(v);
        });
        keys.addView(b, new LinearLayout.LayoutParams(0, size, 1));
        return b;
    }

    /** One or two lines. The sung part has another colour, word by word where that is known. */
    private static final class Lines extends View {
        private final TextPaint paint = new TextPaint(Paint.ANTI_ALIAS_FLAG | Paint.SUBPIXEL_TEXT_FLAG);
        private final float dp;
        private String first = "", second = "";
        private JSONArray words;
        private int size = 20, color = Color.WHITE, played = Color.RED, shift;
        private boolean single, playing;
        private String align = "center";

        Lines(Context context) {
            super(context);
            dp = context.getResources().getDisplayMetrics().scaledDensity;
            paint.setTypeface(Typeface.DEFAULT_BOLD);
        }

        void take(JSONObject s, JSONObject look) {
            JSONObject song = s.optJSONObject("song");
            String line = s.isNull("line") ? "" : s.optString("line");
            first = !line.isEmpty() ? line : song == null ? "LX Music" : song.optString("title") + " - " + song.optString("artist");
            second = s.isNull("second") ? "" : s.optString("second");
            words = line.isEmpty() ? null : look.optJSONArray("words");
            shift = look.optInt("shift");
            int now = look.optInt("size", 30);
            // The size is meant for a desk, a phone is held closer.
            now = Math.max(12, Math.round(now * .62f));
            boolean one = look.optBoolean("single");
            if (now != size || one != single) requestLayout();
            size = now;
            single = one;
            align = look.optString("align", "center");
            color = parse(look.optString("color"), Color.WHITE);
            played = parse(look.optString("played"), 0xFFFA2D48);
            playing = s.optBoolean("playing") && !s.optBoolean("loading");
            int shadow = parse(look.optString("shadow"), Color.BLACK);
            paint.setShadowLayer(3 * dp, 0, dp, shadow);
            invalidate();
        }

        private static int parse(String color, int usual) {
            try {
                return Color.parseColor(color);
            } catch (RuntimeException e) {
                return usual;
            }
        }

        @Override
        protected void onMeasure(int width, int height) {
            float rows = single ? 1.7f : 1.6f + 1.35f;
            setMeasuredDimension(MeasureSpec.getSize(width), Math.round(size * dp * rows));
        }

        @Override
        protected void onDraw(Canvas canvas) {
            float big = size * dp, room = getWidth() - 24 * dp;
            boolean two = !single && !second.isEmpty();
            // Both lines have one size, that of the longer one.
            paint.setTextSize(big);
            float wide = Math.max(paint.measureText(first), two ? paint.measureText(second) : 0);
            if (wide > room) paint.setTextSize(Math.max(big * .54f, big * room / wide));
            row(canvas, first, room, big * 1.25f, true);
            if (two) row(canvas, second, room, big * 2.6f, false);
        }

        private void row(Canvas canvas, String text, float room, float base, boolean sung) {
            float wide = paint.measureText(text);
            if (wide > room) {
                text = TextUtils.ellipsize(text, paint, room, TextUtils.TruncateAt.END).toString();
                wide = paint.measureText(text);
            }
            float x = align.equals("left") ? 12 * dp : align.equals("right") ? getWidth() - 12 * dp - wide : (getWidth() - wide) / 2;
            float done = !sung ? 0 : words == null || words.length() == 0 ? wide : until(text);
            paint.setColor(color);
            canvas.drawText(text, x, base, paint);
            if (done <= 0) return;
            canvas.save();
            canvas.clipRect(x, 0, x + done, getHeight());
            paint.setColor(played);
            canvas.drawText(text, x, base, paint);
            canvas.restore();
            if (sung && playing && done < wide && isShown()) postInvalidateDelayed(33);
        }

        /** How far the line is sung, in points. */
        private float until(String text) {
            long at = Core.position() + shift;
            int letters = 0;
            for (int i = 0; i < words.length(); i++) {
                JSONArray w = words.optJSONArray(i);
                if (w == null) continue;
                long start = w.optLong(0), length = Math.max(1, w.optLong(1));
                int end = Math.min(text.length(), w.optInt(3));
                if (at < start) break;
                int from = Math.min(end, w.optInt(2));
                float before = paint.measureText(text, 0, from), after = paint.measureText(text, 0, end);
                if (at < start + length) return before + (after - before) * (at - start) / length;
                letters = end;
            }
            return paint.measureText(text, 0, letters);
        }
    }
}
