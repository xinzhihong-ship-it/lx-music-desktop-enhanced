package lx.music.mobile;

import android.content.ContentProvider;
import android.content.ContentValues;
import android.content.Context;
import android.database.Cursor;
import android.database.MatrixCursor;
import android.net.Uri;
import android.os.ParcelFileDescriptor;
import android.provider.OpenableColumns;
import java.io.File;
import java.io.FileNotFoundException;
import java.io.FileOutputStream;
import java.io.IOException;
import java.io.InputStream;
import java.io.OutputStream;

/** Lets the installer of the system read the new version, and the page a picture that was chosen. Nothing else. */
public final class Package extends ContentProvider {
    static Uri at(Context app) {
        return Uri.parse("content://" + app.getPackageName() + ".package/LX-Music.apk");
    }

    /** The page takes no more than 40 MB. */
    private static final int MOST = 41 << 20;

    private static Uri picture(Context app) {
        return Uri.parse("content://" + app.getPackageName() + ".package/picture");
    }

    private static File kept(Context app) {
        return new File(app.getCacheDir(), "chosen-picture");
    }

    /**
     * A copy of the picture at `from`, or null if there is none. Of some twenty pictures the gallery of Android 14 hands over, the web
     * view cannot read one, however often it tries. Why is not known. It has read every copy so far.
     */
    static Uri keep(Context app, Uri from) {
        File fresh = new File(app.getCacheDir(), "chosen-picture.new");
        try (InputStream in = app.getContentResolver().openInputStream(from); OutputStream out = new FileOutputStream(fresh)) {
            if (in == null) return null;
            byte[] some = new byte[1 << 16];
            long all = 0;
            for (int n; (n = in.read(some)) > 0; out.write(some, 0, n)) if ((all += n) > MOST) throw new IOException("too large");
            if (all == 0) throw new IOException("empty");
        } catch (IOException | RuntimeException e) {
            fresh.delete();
            return null;
        }
        return fresh.renameTo(kept(app)) ? picture(app) : null;
    }

    private File file(Uri uri) {
        return at(getContext()).equals(uri) ? Installed.apk(getContext()) : picture(getContext()).equals(uri) ? kept(getContext()) : null;
    }

    @Override
    public boolean onCreate() {
        return true;
    }

    @Override
    public ParcelFileDescriptor openFile(Uri uri, String mode) throws FileNotFoundException {
        File file = file(uri);
        if (!mode.equals("r") || file == null) throw new FileNotFoundException();
        return ParcelFileDescriptor.open(file, ParcelFileDescriptor.MODE_READ_ONLY);
    }

    @Override
    public String getType(Uri uri) {
        return picture(getContext()).equals(uri) ? "image/*" : "application/vnd.android.package-archive";
    }

    @Override
    public Cursor query(Uri uri, String[] columns, String where, String[] with, String order) {
        File file = file(uri);
        MatrixCursor all = new MatrixCursor(new String[] {OpenableColumns.DISPLAY_NAME, OpenableColumns.SIZE});
        if (file != null) all.addRow(new Object[] {file.getName(), file.length()});
        return all;
    }

    @Override
    public Uri insert(Uri uri, ContentValues values) {
        return null;
    }

    @Override
    public int delete(Uri uri, String where, String[] with) {
        return 0;
    }

    @Override
    public int update(Uri uri, ContentValues values, String where, String[] with) {
        return 0;
    }
}
