package dev.peersus.app;
import android.content.ClipData;
import android.net.Uri;
import android.os.ParcelFileDescriptor;
import dev.peersus.app.IClipboardChange;
/** Private shell UserService; no writes, paths, or network operations. */
interface IClipboardSource {
    boolean start(int user, IClipboardChange listener) = 0;
    ClipData read() = 1;
    void stop() = 2;
    /** The picture at `accepted`, whose address was opened to the shell and to nobody here. Null when the clipboard holds another by now. */
    ParcelFileDescriptor picture(in Uri accepted) = 3;
    void destroy() = 16777114;
}
