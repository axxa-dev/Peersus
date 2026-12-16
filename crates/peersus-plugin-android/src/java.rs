//! The one module of this crate that names the `jni` crate: what the worker's native entry asks of the service object it was
//! started from, and the descriptor requests it makes of it later. When the `jni` crate changes again, this file is the one
//! that changes.
//!
//! A Java exception never outlives the call that met it: it is cleared where it happened, and no text of it is ever made
//! into a Rust value. Nothing here throws into Java.
use jni::{
    AttachConfig, Env, JValue, JavaVM, Outcome,
    errors::Error,
    jni_sig, jni_str,
    refs::{Global, Reference},
};
// What the native method is declared with: the types Java gives it, under names that do not say which version of the `jni`
// crate they come from.
pub(crate) use jni::{
    EnvUnowned as NativeEnv,
    objects::{JObject, JString},
    sys::jint,
};

/// The local references one call may make before its frame ends.
const FRAME_CAPACITY: usize = 16;

/// This thread, attached to the Java machine by the system for the native call, for the few questions the worker asks before
/// it starts. A question that fails clears its exception and is not answered.
pub(crate) struct Frame<'f, 'local> {
    env: &'f mut Env<'local>,
}

impl Frame<'_, '_> {
    /// Whether the service says it runs in the worker process; `None` when it could not be asked.
    pub(crate) fn is_worker_process(&mut self, service: &JObject<'_>) -> Option<bool> {
        let said = self
            .env
            .call_method(service, jni_str!("isWorkerProcess"), jni_sig!("()Z"), &[])
            .and_then(|value| value.z());
        self.settled(said)
    }

    /// The text of a Java string; `None` when it is null or cannot be read.
    pub(crate) fn text(&mut self, text: &JString<'_>) -> Option<String> {
        let said = text.try_to_string(self.env);
        self.settled(said)
    }

    /// Keep the service object for later, from any thread; `None` when it is null or cannot be kept.
    pub(crate) fn service(&mut self, object: &JObject<'_>) -> Option<Service> {
        if object.is_null() {
            return None;
        }
        let said = self.env.new_global_ref(object);
        self.settled(said).map(|object| Service { object })
    }

    fn settled<T>(&self, said: Result<T, Error>) -> Option<T> {
        said.map_err(|_| self.env.exception_clear()).ok()
    }
}

/// Run `body` with the thread's frame inside a native method. `None` when `body` gives nothing or a question could not be
/// asked. A panic of `body` is raised again here, for the caller that counts on catching it.
pub(crate) fn frame<R>(
    env: &mut NativeEnv<'_>,
    body: impl FnOnce(&mut Frame<'_, '_>) -> Option<R>,
) -> Option<R> {
    let outcome = env
        .with_env(|env| -> Result<Option<R>, Error> {
            let value = body(&mut Frame { env: &mut *env });
            env.exception_clear();
            Ok(value)
        })
        .into_outcome();
    match outcome {
        Outcome::Ok(value) => value,
        Outcome::Err(_) => None,
        Outcome::Panic(payload) => std::panic::resume_unwind(payload),
    }
}

/// The service object, kept for the worker's data requests: a global reference, valid on any thread.
pub(crate) struct Service {
    object: Global<JObject<'static>>,
}

impl Service {
    /// A newly received Binder descriptor for the service's data channel (the canvas claim, or a plain data request), from any
    /// thread, which this thread attaches to the Java machine for good. `None` when Java gave none.
    pub(crate) fn open_data(&self, canvas: bool) -> Option<jint> {
        let vm = JavaVM::singleton().ok()?;
        vm.attach_current_thread_with_config(
            AttachConfig::default,
            Some(FRAME_CAPACITY),
            |env| -> Result<Option<jint>, Error> {
                let descriptor = env
                    .call_method(
                        &self.object,
                        jni_str!("openData"),
                        jni_sig!("(Z)I"),
                        &[JValue::Bool(canvas)],
                    )
                    .and_then(|value| value.i());
                env.exception_clear();
                Ok(descriptor.ok().filter(|descriptor| *descriptor >= 0))
            },
        )
        .ok()
        .flatten()
    }
}
