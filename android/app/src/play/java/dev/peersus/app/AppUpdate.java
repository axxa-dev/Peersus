package dev.peersus.app;

import android.app.Activity;
import android.content.Context;
import android.content.IntentSender;
import android.content.SharedPreferences;
import com.google.android.play.core.appupdate.AppUpdateInfo;
import com.google.android.play.core.appupdate.AppUpdateManager;
import com.google.android.play.core.appupdate.AppUpdateManagerFactory;
import com.google.android.play.core.appupdate.AppUpdateOptions;
import com.google.android.play.core.install.InstallStateUpdatedListener;
import com.google.android.play.core.install.model.AppUpdateType;
import com.google.android.play.core.install.model.InstallStatus;
import com.google.android.play.core.install.model.UpdateAvailability;

/** Play's flexible update flow. Accessed on the activity thread. */
final class AppUpdate implements MainActivity.ManagedAppUpdate {
    private static final int REQUEST = 7243;
    private static final AppUpdateOptions FLEXIBLE = AppUpdateOptions.newBuilder(AppUpdateType.FLEXIBLE).build();
    // See the Rust activity bridge for the wire values.
    private static final int CHECKING = 0, CURRENT = 1, AVAILABLE = 2, CONSENT = 3,
            DOWNLOADING = 4, READY = 5, INSTALLING = 6, UNAVAILABLE = 7;

    private final MainActivity owner;
    private final InstallStateUpdatedListener listener;
    private AppUpdateManager manager;
    private boolean foreground;
    private boolean closed;
    private int query;
    private int state = CHECKING;
    private int offered;

    private AppUpdate(MainActivity owner) {
        this.owner = owner;
        listener = install -> owner.runOnUiThread(() -> {
            if (closed) return;
            int status = install.installStatus();
            boolean downloading = status == InstallStatus.DOWNLOADING;
            if (observe(status, downloading ? install.bytesDownloaded() : 0,
                    downloading ? install.totalBytesToDownload() : 0)) {
                ++query;
            } else if (status == InstallStatus.FAILED || status == InstallStatus.CANCELED) {
                report(UNAVAILABLE, 0, 0);
                if (foreground) refresh(false, false);
            }
        });
    }

    static MainActivity.ManagedAppUpdate store(MainActivity owner) { return new AppUpdate(owner); }

    /** Whether something else than the application keeps this installation up to date. */
    static boolean managed() { return true; }

    /** Nothing is installed from here in this distribution. */
    static int install(Context owner, String path, boolean reopen) { return 6; }

    @Override public String channelUrl() {
        return "https://play.google.com/apps/testing/" + owner.getPackageName();
    }

    @Override public void resumed() {
        foreground = true;
        if (manager == null) {
            try {
                AppUpdateManager candidate = AppUpdateManagerFactory.create(owner.getApplicationContext());
                candidate.registerListener(listener);
                manager = candidate;
            } catch (RuntimeException unavailable) {
                report(UNAVAILABLE, 0, 0);
                return;
            }
        }
        if (state != CONSENT && state != READY && state != INSTALLING) refresh(true, false);
    }

    @Override public void paused() {
        foreground = false;
        ++query;
    }

    @Override public void destroyed() {
        closed = true;
        if (manager != null) manager.unregisterListener(listener);
    }

    @Override public void request(boolean finish) {
        if (!foreground || closed || manager == null) return;
        if (finish && state == READY) {
            ++query;
            report(INSTALLING, 0, 0);
            try {
                manager.completeUpdate().addOnFailureListener(error -> {
                    if (!closed && state == INSTALLING) report(UNAVAILABLE, 0, 0);
                });
            } catch (RuntimeException unavailable) {
                report(UNAVAILABLE, 0, 0);
            }
        } else if (!finish && state == AVAILABLE) {
            report(CHECKING, 0, 0);
            refresh(false, true);
        }
    }

    @Override public boolean result(int request, int result) {
        if (request != REQUEST) return false;
        if (state == CONSENT) {
            if (result == Activity.RESULT_OK) {
                report(DOWNLOADING, 0, 0);
            } else {
                report(AVAILABLE, 0, 0);
                if (foreground) refresh(false, false);
            }
        }
        return true;
    }

    private void refresh(boolean allowAutomatic, boolean requested) {
        int started = ++query;
        manager.getAppUpdateInfo().addOnSuccessListener(info -> {
            if (!foreground || closed || started != query || owner.isFinishing()) return;
            int available = info.updateAvailability();
            if (available == UpdateAvailability.DEVELOPER_TRIGGERED_UPDATE_IN_PROGRESS) {
                int install = info.installStatus();
                boolean downloading = install == InstallStatus.DOWNLOADING;
                if (!observe(install, downloading ? info.bytesDownloaded() : 0,
                        downloading ? info.totalBytesToDownload() : 0)) report(UNAVAILABLE, 0, 0);
            } else if (available == UpdateAvailability.UPDATE_NOT_AVAILABLE) {
                report(CURRENT, 0, 0);
            } else if (available == UpdateAvailability.UPDATE_AVAILABLE
                    && info.isUpdateTypeAllowed(FLEXIBLE)) {
                // Play may still report availability just after the person accepted the download.
                if (state == DOWNLOADING) return;
                offered = info.availableVersionCode();
                report(AVAILABLE, 0, 0);
                SharedPreferences kept = owner.getSharedPreferences("app-update", Context.MODE_PRIVATE);
                if (requested || (allowAutomatic && kept.getInt("asked", 0) < offered)) {
                    prompt(info, kept);
                }
            } else {
                report(UNAVAILABLE, 0, 0);
            }
        }).addOnFailureListener(error -> {
            if (foreground && !closed && started == query) report(UNAVAILABLE, 0, 0);
        });
    }

    private void prompt(AppUpdateInfo info, SharedPreferences kept) {
        try {
            if (manager.startUpdateFlowForResult(info, owner, FLEXIBLE, REQUEST)) {
                if (kept.getInt("asked", 0) < offered) kept.edit().putInt("asked", offered).apply();
                report(CONSENT, 0, 0);
            } else {
                report(UNAVAILABLE, 0, 0);
            }
        } catch (IntentSender.SendIntentException | RuntimeException refused) {
            report(UNAVAILABLE, 0, 0);
        }
    }

    private boolean observe(int install, long downloaded, long total) {
        switch (install) {
            case InstallStatus.PENDING, InstallStatus.DOWNLOADING -> report(DOWNLOADING, downloaded, total);
            case InstallStatus.DOWNLOADED -> { if (state != INSTALLING) report(READY, 0, 0); }
            case InstallStatus.INSTALLING -> report(INSTALLING, 0, 0);
            case InstallStatus.INSTALLED -> report(CURRENT, 0, 0);
            default -> { return false; }
        }
        return true;
    }

    private void report(int next, long downloaded, long total) {
        state = next;
        owner.managedUpdateChanged(next, offered, downloaded, total);
    }
}
