package dev.peersus.app;
import android.content.ClipData;
import android.os.ParcelFileDescriptor;
import dev.peersus.app.IClipboardChange;
/** Private shell UserService; no writes, paths, or network operations. */
interface IClipboardSource {
    boolean start(int user, IClipboardChange listener) = 0;
    ClipData read() = 1;
    void stop() = 2;
    /** The picture on the clipboard now, whose address was opened to the shell and to nobody here. Null when there is none. */
    ParcelFileDescriptor picture() = 3;
    void destroy() = 16777114;
}
