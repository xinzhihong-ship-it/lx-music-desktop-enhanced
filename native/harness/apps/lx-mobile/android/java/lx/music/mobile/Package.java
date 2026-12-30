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

/** Lets the installer of the system read the new version, and nothing else. */
public final class Package extends ContentProvider {
    static Uri at(Context app) {
        return Uri.parse("content://" + app.getPackageName() + ".package/LX-Music.apk");
    }

    @Override
    public boolean onCreate() {
        return true;
    }

    @Override
    public ParcelFileDescriptor openFile(Uri uri, String mode) throws FileNotFoundException {
        if (!mode.equals("r") || !at(getContext()).equals(uri)) throw new FileNotFoundException();
        return ParcelFileDescriptor.open(Installed.apk(getContext()), ParcelFileDescriptor.MODE_READ_ONLY);
    }

    @Override
    public String getType(Uri uri) {
        return "application/vnd.android.package-archive";
    }

    @Override
    public Cursor query(Uri uri, String[] columns, String where, String[] with, String order) {
        File apk = Installed.apk(getContext());
        MatrixCursor all = new MatrixCursor(new String[] {OpenableColumns.DISPLAY_NAME, OpenableColumns.SIZE});
        all.addRow(new Object[] {apk.getName(), apk.length()});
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
