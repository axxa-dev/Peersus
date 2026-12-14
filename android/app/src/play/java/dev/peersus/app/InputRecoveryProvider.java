package dev.peersus.app;

import android.app.Activity;
import android.app.AlertDialog;
import android.content.Context;

/** Remote control of this phone needs an accessibility service, which this distribution does not declare. */
final class InputRecoveryProvider {
    static final String MISSING = "Remote control of this phone is not available in the Google Play version of Peersus";
    static void initialize(Context owner) { }
    static void request() { }
    static void wanted(Context owner, boolean value) { }
    static void resumed(Activity owner) { }
    static boolean on() { return false; }
    static void set(Activity owner, boolean value) { if (value) open(owner); }
    static String status() { return MISSING + "."; }
    static String providers(Context owner) { return ""; }
    static void requestProviders(Context owner) { }
    static void open(Activity owner) {
        new AlertDialog.Builder(owner).setTitle("Remote control")
            .setMessage(MISSING + ".")
            .setPositiveButton("OK", null).show();
    }
    private InputRecoveryProvider() { }
}
