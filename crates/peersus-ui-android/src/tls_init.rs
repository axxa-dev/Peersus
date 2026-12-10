//! Initialize the platform trust manager before activity or service networking.
//! The verifier shares this crate's `jni`, so the native frame's own environment and context go
//! straight to it.
#![allow(unsafe_code)]

use crate::java::{self, JClass, JObject, NativeEnv};

#[unsafe(no_mangle)]
pub extern "system" fn Java_dev_peersus_app_PluginBridge_initializeTls<'local>(
    mut env: NativeEnv<'local>,
    _class: JClass<'local>,
    context: JObject<'local>,
) {
    // `context` is a live local reference of this native frame and init_with_env creates the
    // verifier's own global references, so nothing here outlives the frame. Fail closed before
    // networking if initialization fails: an error or a panic becomes a Java exception here
    // rather than unwinding through FFI.
    java::throwing(&mut env, |env| {
        rustls_platform_verifier::android::init_with_env(env, context)
    });
}
