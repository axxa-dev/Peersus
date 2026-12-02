package dev.peersus.app;

import android.app.Activity;
import android.content.Context;

/** Same-UID private Binder bridge. Tokens and clipboard contents never enter logs or storage. */
public final class PluginBridge {
    private static PluginBridge instance;
    private final Context context;

    private PluginBridge(Context context) { this.context = context.getApplicationContext(); }
    private static native void initializeTls(Context context);

    static void initialize(Context context) {
        initializeTls(context.getApplicationContext());
        ClipboardAccess.initialize(context);
        InputRecoveryProvider.initialize(context);
        if (instance == null) { instance = new PluginBridge(context); nativeAttach(instance); }
    }

    static void attach(Activity activity) {
        initialize(activity);
        ClipboardAccess.attach(activity);
    }

    public boolean launchWasm(long generation, String module, String socket, String dataSocket, String token) {
        return ModuleBridge.launch(context, generation, module, socket, dataSocket, token);
    }

    public boolean launchNative(long generation, String module, String socket, String dataSocket, String token) {
        return NativeModules.launch(context, generation, module, socket, dataSocket, token);
    }

    public void stop(long generation) {
        ModuleBridge.stop(generation);
        NativeModules.stop(generation);
    }

    static void moduleExited(long generation) { nativeExited(generation); }

    static void focus(Activity activity, boolean focused) {
        ClipboardAccess.focus(activity, focused);
    }

    static void pause(Activity activity) {
        ClipboardAccess.pause(activity);
    }

    private static native void nativeAttach(PluginBridge bridge);
    private static native void nativeExited(long generation);
}
