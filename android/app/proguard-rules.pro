# Java names/members in the small platform bridge are resolved dynamically by Rust JNI.
# Keeping the bridge also covers new clipboard callbacks without a fragile second list.
-keep class dev.peersus.app.** { *; }
# Xen looks up the activity and these methods by name over JNI in both directions.
-keep class dev.xen.ui.XenActivity {
    public void xenEditor(long, long, java.lang.String, int, int, int, int, int, int, int, int, int, int);
    public void xenBack(long);
    public void xenFinish();
    native <methods>;
}
-keep class android.app.NativeActivity { *; }
-keep class org.rustwindowing.** { *; }
-keepclasseswithmembernames,includedescriptorclasses class * {
    native <methods>;
}
# Android certificate verification is called only through Rust JNI.
-keep,includedescriptorclasses class org.rustls.platformverifier.** { *; }
