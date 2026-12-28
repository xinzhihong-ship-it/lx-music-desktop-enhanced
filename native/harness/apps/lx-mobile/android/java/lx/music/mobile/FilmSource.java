package lx.music.mobile;

import android.media.MediaDataSource;
import android.os.SystemClock;
import android.util.Log;
import java.io.FileNotFoundException;
import java.io.IOException;
import java.io.InputStream;
import java.net.HttpURLConnection;
import java.net.URL;
import java.util.TreeMap;

/**
 * Reads a video for the system's player: one download from front to back that goes on where it broke off. The reader
 * of the system opens a new connection whenever sound and picture lie some 100 KB apart and the line is not far ahead,
 * and then goes back and forth between the two, which stops the picture for up to a minute.
 */
final class FilmSource extends MediaDataSource implements Runnable {
    interface Opened {
        /** Once, from another thread: whether this can read it. Lists of pieces (HLS) are for the system. */
        void opened(boolean plain);
    }

    private static final int PIECE = 1 << 17;
    /** What lies this near is read on, not asked for anew. */
    private static final int SKIP = 1 << 20;
    private static final long BEHIND = 6L << 20;
    private static final long SOON = 4L << 20, PLAYING = 10L << 20;

    private final String url;
    private final Opened opened;
    private final TreeMap<Integer, byte[]> pieces = new TreeMap<>();
    /**
     * The index of an mp4 lies in one place, at the front or at the end, and the system looks things up in it all the
     * time while it plays. It stays, and looking into it is not where the film is.
     */
    private long table = -1, tableEnd = -1, walk = 0;
    private String moved;
    private InputStream in;
    private HttpURLConnection line;
    private boolean told, closed;
    private long size = -1, want = -1, read, ahead = SOON, blocked, came, since, got, speed;
    private volatile String fail = "";

    FilmSource(String url, Opened opened) {
        this.url = url;
        this.opened = opened;
        new Thread(this, "lx-film-net").start();
    }

    /** For one player. A player closes what it reads when it goes, but the next may go on with it. */
    MediaDataSource lent() {
        return new MediaDataSource() {
            @Override
            public int readAt(long at, byte[] to, int offset, int length) throws IOException {
                return FilmSource.this.readAt(at, to, offset, length);
            }

            @Override
            public long getSize() {
                return FilmSource.this.getSize();
            }

            @Override
            public void close() {}
        };
    }

    /** Why there is no more: "source" when the server has no such video, "network" otherwise. */
    String failed() {
        return fail;
    }

    /** Its turn has come: from now on it is further ahead. */
    synchronized void playing() {
        ahead = PLAYING;
        notifyAll();
    }

    /** The player is asking for what is not there yet. */
    synchronized boolean starving() {
        return blocked > 0 && SystemClock.elapsedRealtime() - blocked > 300;
    }

    /** Bytes that are there without a gap from where it is read. */
    synchronized long lead() {
        int p = (int) (read / PIECE);
        while (pieces.containsKey(p)) p++;
        return Math.max(0, Math.min(size, (long) p * PIECE) - read);
    }

    /** Enough to go on: so many bytes, all that is ever kept ahead, or the rest of it. */
    synchronized boolean enough(long bytes) {
        long l = lead();
        return size > 0 && (l >= bytes || l >= ahead - 2 * PIECE || read + l >= size);
    }

    /** Something has come in the last seconds, so it is slow and not broken. */
    synchronized boolean alive() {
        return !closed && fail.isEmpty() && SystemClock.elapsedRealtime() - came < 10000;
    }

    /** For the log: how fast it came lately. */
    synchronized String pace() {
        return speed + " KB/s, " + (lead() >> 10) + " KB ahead of " + (read >> 10) + " KB";
    }

    /** How much of it is there without a gap from where it is read, in percent of the whole. */
    synchronized int percent() {
        if (size <= 0) return 0;
        int p = (int) (read / PIECE);
        while (pieces.containsKey(p)) p++;
        return (int) (Math.min(size, (long) p * PIECE) * 100 / size);
    }

    @Override
    public int readAt(long at, byte[] to, int offset, int length) throws IOException {
        int done = 0;
        synchronized (this) {
            while (done < length) {
                if (closed || size >= 0 && at >= size) break;
                byte[] piece = pieces.get((int) (at / PIECE));
                if (at < table || at >= tableEnd) read = at;
                if (piece == null) {
                    if (!fail.isEmpty()) throw new IOException(fail);
                    want = at;
                    if (blocked == 0) blocked = SystemClock.elapsedRealtime();
                    notifyAll();
                    try {
                        wait(1000);
                    } catch (InterruptedException e) {
                        throw new IOException(e);
                    }
                    continue;
                }
                if (want == at) want = -1;
                blocked = 0;
                int from = (int) (at % PIECE), n = Math.min(length - done, piece.length - from);
                System.arraycopy(piece, from, to, offset + done, n);
                done += n;
                at += n;
            }
            notifyAll();
        }
        return done == 0 && length > 0 ? -1 : done;
    }

    @Override
    public synchronized long getSize() {
        return size;
    }

    @Override
    public synchronized void close() {
        closed = true;
        pieces.clear();
        notifyAll();
    }

    /** Where to load next, or -1 when there is enough. */
    private long next(long at) {
        if (size < 0) return 0;
        int from;
        if (inIndex(at)) {
            from = (int) (at / PIECE);
        } else if (want >= 0 && !pieces.containsKey((int) (want / PIECE))) {
            int piece = (int) (want / PIECE);
            boolean near = in != null && at <= (long) piece * PIECE && (long) piece * PIECE - at <= SKIP;
            // The other of the two tracks asks for something a little before it soon.
            from = near ? (int) (at / PIECE) : Math.max(0, piece - 2);
            while (pieces.containsKey(from)) from++;
        } else {
            from = (int) (read / PIECE);
            while (pieces.containsKey(from)) from++;
            if ((long) from * PIECE - read > ahead) return -1;
        }
        return (long) from * PIECE >= size ? -1 : (long) from * PIECE;
    }

    /** Somebody waits for what this connection does not come to soon. */
    private synchronized boolean elsewhere(long at) {
        if (closed) return true;
        if (inIndex(at)) return false;
        if (want < 0 || pieces.containsKey((int) (want / PIECE))) return false;
        long start = want / PIECE * PIECE;
        return start + PIECE <= at || start - at > SKIP;
    }

    @Override
    public void run() {
        long at = 0;
        int tries = 0;
        while (true) {
            long go;
            synchronized (this) {
                while (!closed && (go = next(at)) < 0) {
                    try {
                        wait();
                    } catch (InterruptedException e) {
                        closed = true;
                    }
                }
                if (closed) break;
                go = next(at);
            }
            try {
                if (in == null || go < at || go - at > SKIP) at = open(go);
                if (in == null) break;
                while (at < go) {
                    long n = in.skip(go - at);
                    if (n <= 0) {
                        if (in.read() < 0) throw new IOException("ended");
                        n = 1;
                    }
                    at += n;
                    if (elsewhere(at)) break;
                }
                if (at < go) {
                    shut();
                    continue;
                }
                byte[] b = new byte[(int) Math.min(PIECE, size - at)];
                int n = 0;
                while (n < b.length) {
                    int k = in.read(b, n, b.length - n);
                    if (k < 0) throw new IOException("ended");
                    n += k;
                    if (n < b.length && elsewhere(at)) break;
                }
                if (n < b.length) {
                    shut();
                    continue;
                }
                tries = 0;
                put((int) (at / PIECE), b);
                at += n;
                if (at >= size) shut();
            } catch (IOException | RuntimeException e) {
                shut();
                boolean gone = e instanceof FileNotFoundException;
                synchronized (this) {
                    if (closed) break;
                    Log.w(Core.TAG, "video at " + at + ": " + e);
                    if (gone || ++tries > 7) {
                        fail = gone ? "source" : "network";
                        notifyAll();
                        break;
                    }
                    // The first time at once: a server that waited too long has hung up.
                    long until = SystemClock.elapsedRealtime() + (tries < 2 ? 0 : Math.min(4000, 250L << tries)), left;
                    try {
                        while (!closed && (left = until - SystemClock.elapsedRealtime()) > 0) wait(left);
                    } catch (InterruptedException x) {
                        closed = true;
                    }
                }
            }
        }
        shut();
    }

    private synchronized void put(int piece, byte[] b) {
        if (closed) return;
        pieces.put(piece, b);
        came = SystemClock.elapsedRealtime();
        got += b.length;
        if (came - since > 3000) {
            speed = got * 1000 / 1024 / (came - since);
            since = came;
            got = 0;
        }
        index();
        int here = (int) (read / PIECE);
        long kept = table < 0 ? 0 : tableEnd - table;
        while ((long) pieces.size() * PIECE > ahead + BEHIND + kept) {
            Integer first = pieces.firstKey(), last = pieces.lastKey();
            while (first != null && indexed(first)) first = pieces.higherKey(first);
            while (last != null && indexed(last)) last = pieces.lowerKey(last);
            if (first == null) break;
            // Far ahead lies only what was read once.
            pieces.remove((last - here) * (long) PIECE > ahead + SKIP ? last : first);
        }
        notifyAll();
    }

    /** Once there it takes the whole index along, or it has to come back for every look into the rest. */
    private boolean inIndex(long at) {
        return in != null && table >= 0 && at + PIECE > table && at < tableEnd && tableEnd - at <= 4L << 20 && !pieces.containsKey((int) (at / PIECE));
    }

    private boolean indexed(int piece) {
        return table >= 0 && (piece + 1L) * PIECE > table && (long) piece * PIECE < tableEnd;
    }

    private int byteAt(long at) {
        byte[] b = pieces.get((int) (at / PIECE));
        return b == null ? -1 : b[(int) (at % PIECE)] & 255;
    }

    /** Looks for the index, from one part of the file to the next as far as they are there. */
    private void index() {
        while (table < 0 && walk >= 0 && walk + 16 <= size) {
            long n = 0, large = 0;
            StringBuilder type = new StringBuilder();
            for (int i = 0; i < 16; i++) {
                int b = byteAt(walk + i);
                if (b < 0) return;
                if (i < 4) n = n << 8 | b;
                else if (i < 8) type.append((char) b);
                else large = large << 8 | b;
            }
            if (n == 1) n = large;
            boolean known = "ftyp moov mdat free skip wide uuid styp sidx".contains(type) && type.indexOf(" ") < 0;
            if (!known || n < 8 || walk + n > size) walk = -1;
            else if (!"moov".contentEquals(type)) walk += n;
            else if (n > 12L << 20) walk = -1;
            else {
                table = walk;
                tableEnd = walk + n;
                if (read >= table && read < tableEnd) read = table > 0 && table < PIECE ? tableEnd : 0;
            }
        }
    }

    /** A connection from there on. Answers where it begins, which is the front for servers that know no other place. */
    private long open(long from) throws IOException {
        shut();
        HttpURLConnection c = (HttpURLConnection) new URL(moved != null ? moved : url).openConnection();
        line = c;
        c.setConnectTimeout(8000);
        // Some take ten seconds to answer and are fast then.
        c.setReadTimeout(15000);
        c.setRequestProperty("Range", "bytes=" + from + "-");
        c.setRequestProperty("Accept-Encoding", "identity");
        int code = c.getResponseCode();
        if (code != 200 && code != 206) {
            // The place it was sent to may have been good for a while only.
            boolean again = moved != null;
            moved = null;
            if (!again && (code == 401 || code == 403 || code == 404 || code == 410)) throw new FileNotFoundException("" + code);
            throw new IOException("" + code);
        }
        if (!"https".equals(c.getURL().getProtocol())) throw new FileNotFoundException("https");
        moved = c.getURL().toString();
        String type = String.valueOf(c.getContentType()).toLowerCase(), range = c.getHeaderField("Content-Range");
        long whole = code == 206 && range != null && range.matches(".*/\\d+") ? Long.parseLong(range.substring(range.lastIndexOf('/') + 1)) : code == 200 ? c.getContentLengthLong() : -1;
        if (!told) {
            told = true;
            boolean plain = whole > 0 && !type.contains("mpegurl") && !type.contains("dash") && !c.getURL().getPath().toLowerCase().endsWith(".m3u8") && !c.getURL().getPath().toLowerCase().endsWith(".mpd");
            synchronized (this) {
                size = whole;
            }
            opened.opened(plain);
            if (!plain) {
                shut();
                return 0;
            }
        } else if (whole != size) throw new FileNotFoundException("another size");
        in = c.getInputStream();
        return code == 206 ? from : 0;
    }

    private void shut() {
        HttpURLConnection c = line;
        line = null;
        in = null;
        if (c != null) c.disconnect();
    }
}
