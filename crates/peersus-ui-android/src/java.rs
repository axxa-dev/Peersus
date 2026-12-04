//! The one module of this crate that names the `jni` crate.
//!
//! Everything else reaches Java through four things: a [`Frame`] (this thread, attached, for one piece of work), a
//! [`Remote`] (a Java object kept across threads), the bodies of native methods ([`native`], [`throwing`], [`throw_io`]) and
//! the plain words of [`Arg`] and [`Reply`]. When the `jni` crate changes again, this file is the one that changes.
//!
//! WHAT IS DECIDED HERE, FOR EVERY CALLER.
//! - A thread that calls into Java is attached for good, in a local frame of its own, and detached when it ends: attaching
//!   and detaching for every call made the runtime create a Java thread each time (`Thread-N`, climbing about 16 times a
//!   second while nothing happened). The frame frees the call's references when it returns.
//! - A Java exception never outlives the call that met it: it is cleared where it happened, and only fixed words travel on.
//!   No text of an exception, and no stack trace, is ever made into a Rust value, so none can reach an extension or a log.
//! - A native method that must stay silent ([`native`]) never throws into Java and never lets a panic unwind into it.
//! - Classes are named as `FindClass` names them (`android/os/Build`); the `jni` crate looks them up through the thread's
//!   context class loader first and `FindClass` after, which finds the platform's classes from any thread.
#![allow(unsafe_code)]

use jni::{
    AttachConfig, Env, JValue, JValueOwned, JavaVM,
    errors::{Error, ErrorPolicy},
    jni_str,
    objects::{JIntArray, JObjectArray},
    refs::{Global, Reference},
    signature::{RuntimeFieldSignature, RuntimeMethodSignature},
    strings::JNIString,
};
// What the native methods of this crate are declared with: the same types as Java gives them, under names that do not say
// which version of the `jni` crate they come from.
pub(crate) use jni::{
    EnvUnowned as NativeEnv,
    objects::{JByteArray, JClass, JObject, JString},
    sys::{jboolean, jint, jlong},
};
use zeroize::Zeroizing;

/// The local references a call may make before the frame ends. A frame is popped when its work is done, so a thread that
/// stays attached for good never gathers references.
const FRAME_CAPACITY: usize = 16;

/// What is said of a failure: fixed words, never the text of the `jni` error (which can carry the message and the stack of a
/// Java exception).
fn said(error: &Error) -> String {
    match error {
        Error::JavaException | Error::CaughtJavaException { .. } => "The Java side threw",
        Error::NullPtr(_) => "The Java side gave nothing",
        _ => "The Java side could not be called",
    }
    .to_owned()
}

/// One argument of a call into Java, as this crate has them. Texts and arrays are made as Java objects for the call, in the
/// order they are given, and freed with its frame.
pub(crate) enum Arg<'a> {
    Bool(bool),
    Int(i32),
    Long(i64),
    Text(&'a str),
    Bytes(&'a [u8]),
    Ints(&'a [i32]),
    /// A `String[]`.
    Texts(&'a [String]),
    Object(&'a JObject<'a>),
    /// A null reference.
    Null,
}

/// What a call into Java gives back, read as a Rust value. A reply that cannot be read is a failure of the call.
pub(crate) trait Reply: Sized {
    fn read(env: &mut Env<'_>, value: JValueOwned<'_>) -> Result<Self, Error>;
}

/// Nothing is wanted of the call: whatever it returned is dropped.
impl Reply for () {
    fn read(_env: &mut Env<'_>, _value: JValueOwned<'_>) -> Result<Self, Error> {
        Ok(())
    }
}

impl Reply for bool {
    fn read(_env: &mut Env<'_>, value: JValueOwned<'_>) -> Result<Self, Error> {
        value.z()
    }
}

impl Reply for i32 {
    fn read(_env: &mut Env<'_>, value: JValueOwned<'_>) -> Result<Self, Error> {
        value.i()
    }
}

impl Reply for i64 {
    fn read(_env: &mut Env<'_>, value: JValueOwned<'_>) -> Result<Self, Error> {
        value.j()
    }
}

/// A `String`: `None` is null.
impl Reply for Option<String> {
    fn read(env: &mut Env<'_>, value: JValueOwned<'_>) -> Result<Self, Error> {
        let object = value.l()?;
        if object.is_null() {
            return Ok(None);
        }
        let text = env.cast_local::<JString>(object)?;
        text.try_to_string(env).map(Some)
    }
}

/// An `int[]`: `None` is null.
impl Reply for Option<Vec<i32>> {
    fn read(env: &mut Env<'_>, value: JValueOwned<'_>) -> Result<Self, Error> {
        let object = value.l()?;
        if object.is_null() {
            return Ok(None);
        }
        let array = env.cast_local::<JIntArray>(object)?;
        let mut values = vec![0; array.len(env)?];
        array.get_region(env, 0, &mut values)?;
        Ok(Some(values))
    }
}

/// A `byte[]` that is a secret, at most `MOST` long (anything else, and null, is a failure). It is copied out and the array
/// in Java is overwritten with zeros at once; the copy is zeroed when dropped.
pub(crate) struct Secret<const MOST: usize>(pub(crate) Zeroizing<Vec<u8>>);

impl<const MOST: usize> Reply for Secret<MOST> {
    fn read(env: &mut Env<'_>, value: JValueOwned<'_>) -> Result<Self, Error> {
        let object = value.l()?;
        if object.is_null() {
            return Err(Error::NullPtr("a secret that is not there"));
        }
        let array = env.cast_local::<JByteArray>(object)?;
        let length = array.len(env)?;
        if length > MOST {
            return Err(Error::IndexOutOfBounds);
        }
        let bytes = Zeroizing::new(env.convert_byte_array(&array)?);
        array.set_region(env, 0, &vec![0; length])?;
        Ok(Self(bytes))
    }
}

/// Make the Java objects some arguments need, one slot for each argument (a null where the argument is a plain value).
fn lower<'local>(env: &mut Env<'local>, args: &[Arg<'_>]) -> Result<Vec<JObject<'local>>, Error> {
    args.iter()
        .map(|arg| match arg {
            Arg::Text(text) => JString::new(env, text).map(JObject::from),
            Arg::Bytes(bytes) => env.byte_array_from_slice(bytes).map(JObject::from),
            Arg::Ints(values) => {
                let array = JIntArray::new(env, values.len())?;
                array.set_region(env, 0, values)?;
                Ok(JObject::from(array))
            }
            Arg::Texts(items) => {
                let array = JObjectArray::<JString>::new(env, items.len(), JString::null())?;
                for (index, item) in items.iter().enumerate() {
                    let text = JString::new(env, item)?;
                    array.set_element(env, index, &text)?;
                    env.delete_local_ref(text);
                }
                Ok(JObject::from(array))
            }
            Arg::Bool(_) | Arg::Int(_) | Arg::Long(_) | Arg::Object(_) | Arg::Null => {
                Ok(JObject::null())
            }
        })
        .collect()
}

/// The values of a call: the plain ones as they are, the others as the objects `lower` made.
fn values<'a>(args: &'a [Arg<'_>], made: &'a [JObject<'_>]) -> Vec<JValue<'a>> {
    args.iter()
        .zip(made)
        .map(|(arg, made)| match arg {
            Arg::Bool(value) => JValue::Bool(*value),
            Arg::Int(value) => JValue::Int(*value),
            Arg::Long(value) => JValue::Long(*value),
            Arg::Object(object) => JValue::Object(object),
            Arg::Text(_) | Arg::Bytes(_) | Arg::Ints(_) | Arg::Texts(_) | Arg::Null => {
                JValue::Object(made)
            }
        })
        .collect()
}

fn invoke<'local>(
    env: &mut Env<'local>,
    on: &JObject<'_>,
    method: &str,
    signature: &str,
    args: &[Arg<'_>],
) -> Result<JValueOwned<'local>, Error> {
    let signature = RuntimeMethodSignature::from_str(signature)?;
    let made = lower(env, args)?;
    env.call_method(
        on,
        JNIString::new(method),
        signature.method_signature(),
        &values(args, &made),
    )
}

fn invoke_static<'local>(
    env: &mut Env<'local>,
    class: &str,
    method: &str,
    signature: &str,
    args: &[Arg<'_>],
) -> Result<JValueOwned<'local>, Error> {
    let signature = RuntimeMethodSignature::from_str(signature)?;
    let made = lower(env, args)?;
    env.call_static_method(
        JNIString::new(class),
        JNIString::new(method),
        signature.method_signature(),
        &values(args, &made),
    )
}

/// This thread, attached to the Java machine, in a local frame of its own, for one piece of work. Every call that fails
/// clears its Java exception, so the next call of the same frame starts clean.
pub(crate) struct Frame<'f, 'local> {
    env: &'f mut Env<'local>,
}

impl<'local> Frame<'_, 'local> {
    /// Run `attempt`; when it fails, clear what Java left pending and say the failure in fixed words.
    fn run<T>(
        &mut self,
        attempt: impl FnOnce(&mut Env<'local>) -> Result<T, Error>,
    ) -> Result<T, String> {
        match attempt(&mut *self.env) {
            Ok(value) => Ok(value),
            Err(error) => {
                self.env.exception_clear();
                Err(said(&error))
            }
        }
    }

    /// The text of a Java string; `None` when it is null or cannot be read.
    pub(crate) fn text(&mut self, text: &JString<'_>) -> Option<String> {
        if text.is_null() {
            return None;
        }
        self.run(|env| text.try_to_string(env)).ok()
    }

    /// The bytes of a Java byte array; `None` when it is null, longer than `most` (checked before anything is copied), or
    /// cannot be read.
    pub(crate) fn bytes(&mut self, array: &JByteArray<'_>, most: Option<usize>) -> Option<Vec<u8>> {
        if array.is_null() {
            return None;
        }
        self.run(|env| {
            if let Some(most) = most
                && array.len(env)? > most
            {
                return Err(Error::IndexOutOfBounds);
            }
            env.convert_byte_array(array)
        })
        .ok()
    }

    /// Call a method of `on`, which gives `R`.
    pub(crate) fn call<R: Reply>(
        &mut self,
        on: &JObject<'_>,
        method: &str,
        signature: &str,
        args: &[Arg<'_>],
    ) -> Result<R, String> {
        self.run(|env| {
            let value = invoke(env, on, method, signature, args)?;
            R::read(env, value)
        })
    }

    /// Call a method of `on` that gives an object; `None` is null.
    pub(crate) fn call_object(
        &mut self,
        on: &JObject<'_>,
        method: &str,
        signature: &str,
        args: &[Arg<'_>],
    ) -> Result<Option<JObject<'local>>, String> {
        self.run(|env| {
            let object = invoke(env, on, method, signature, args)?.l()?;
            Ok((!object.is_null()).then_some(object))
        })
    }

    /// Call a static method of `class`, which gives `R`.
    pub(crate) fn call_static<R: Reply>(
        &mut self,
        class: &str,
        method: &str,
        signature: &str,
        args: &[Arg<'_>],
    ) -> Result<R, String> {
        self.run(|env| {
            let value = invoke_static(env, class, method, signature, args)?;
            R::read(env, value)
        })
    }

    /// Make an object of `class` with the constructor of `signature`.
    pub(crate) fn construct(
        &mut self,
        class: &str,
        signature: &str,
        args: &[Arg<'_>],
    ) -> Result<JObject<'local>, String> {
        self.run(|env| {
            let signature = RuntimeMethodSignature::from_str(signature)?;
            let made = lower(env, args)?;
            env.new_object(
                JNIString::new(class),
                signature.method_signature(),
                &values(args, &made),
            )
        })
    }

    /// A static `String` field of `class`; `None` is null.
    pub(crate) fn static_text(
        &mut self,
        class: &str,
        field: &str,
    ) -> Result<Option<String>, String> {
        self.run(|env| {
            let signature = RuntimeFieldSignature::from_str("Ljava/lang/String;")?;
            let value = env.get_static_field(
                JNIString::new(class),
                JNIString::new(field),
                signature.field_signature(),
            )?;
            Option::<String>::read(env, value)
        })
    }

    /// Keep `object` for later, from any thread: a null is refused.
    pub(crate) fn remote(&mut self, object: &JObject<'_>) -> Result<Remote, String> {
        if object.is_null() {
            return Err(said(&Error::NullPtr("the object to keep")));
        }
        self.run(|env| env.new_global_ref(object))
            .map(|object| Remote { object })
    }

    /// Whether `other` is the very object `known` keeps.
    pub(crate) fn is_same(&mut self, known: &Remote, other: &JObject<'_>) -> bool {
        self.env
            .is_same_object(&known.object, other)
            .unwrap_or(false)
    }
}

/// Attach this thread for good if it is not yet, and run `body` in a local frame of its own. Whatever exception `body` leaves
/// pending is cleared inside the frame, so that the `jni` crate never has to make a value of its text.
fn attach<T>(body: impl FnOnce(&mut Env<'_>) -> Result<T, Error>) -> Result<T, String> {
    let vm = JavaVM::singleton().map_err(|error| said(&error))?;
    vm.attach_current_thread_with_config(AttachConfig::default, Some(FRAME_CAPACITY), |env| {
        let result = body(&mut *env);
        env.exception_clear();
        result
    })
    .map_err(|error| said(&error))
}

/// Run `body` on this thread, attached to the Java machine (see [`Frame`]). Every repeated call from Rust into Java goes
/// through here, whatever thread asks again and again.
fn attached<R>(body: impl FnOnce(&mut Frame<'_, '_>) -> Result<R, String>) -> Result<R, String> {
    attach(|env| Ok(body(&mut Frame { env }))).and_then(|result| result)
}

/// A Java object kept for later, from any thread: a global reference, which stays valid after the frame it was made in.
pub(crate) struct Remote {
    object: Global<JObject<'static>>,
}

impl Remote {
    /// Keep the object `object` of the virtual machine `vm`, as `AndroidApp` gives them.
    ///
    /// # Safety
    /// `vm` must be the `JavaVM` pointer of this process and `object` a live Java object (a local or a global reference) that
    /// stays valid until this call returns.
    pub(crate) unsafe fn from_raw(
        vm: *mut std::ffi::c_void,
        object: *mut std::ffi::c_void,
    ) -> Result<Self, String> {
        if vm.is_null() || object.is_null() {
            return Err(said(&Error::NullPtr("the virtual machine or the object")));
        }
        let raw = vm.cast();
        // SAFETY: the caller promises that `vm` is the JavaVM of this process; a process has only one, which the `jni` crate
        // keeps from now on.
        let machine = unsafe { JavaVM::from_raw(raw) };
        if machine.get_raw() != raw {
            return Err("The object belongs to another virtual machine".to_owned());
        }
        let object: jni::sys::jobject = object.cast();
        attach(|env| {
            // SAFETY: the caller promises that `object` is live until this call returns, and the borrow below ends before
            // it does: the global reference made from it is what is kept.
            let borrowed = unsafe { env.as_cast_raw::<JObject>(&object) }?;
            env.new_global_ref(&*borrowed)
        })
        .map(|object| Self { object })
    }

    /// Run `body` on this thread, attached to the Java machine, with the object.
    pub(crate) fn with<R>(
        &self,
        body: impl FnOnce(&mut Frame<'_, '_>, &JObject<'static>) -> Result<R, String>,
    ) -> Result<R, String> {
        attached(|java| body(java, &self.object))
    }

    /// Call a method of the object, which gives `R`.
    pub(crate) fn call<R: Reply>(
        &self,
        method: &str,
        signature: &str,
        args: &[Arg<'_>],
    ) -> Result<R, String> {
        self.with(|java, object| java.call(object, method, signature, args))
    }

    /// A look that may find nothing: `None` when the thread cannot be attached or `body` gives nothing.
    pub(crate) fn ask<R>(
        &self,
        body: impl FnOnce(&mut Frame<'_, '_>, &JObject<'static>) -> Option<R>,
    ) -> Option<R> {
        self.with(|java, object| body(java, object).ok_or_else(String::new))
            .ok()
    }
}

/// What a native method that must stay silent does with a failure or a panic: nothing, but to clear what Java may have left
/// pending, so that neither an exception nor a message ever reaches the caller.
struct Quiet;

impl<T: Default> ErrorPolicy<T, Error> for Quiet {
    type Captures<'unowned_env_local: 'native_method, 'native_method> = ();

    fn on_error<'unowned_env_local: 'native_method, 'native_method>(
        env: &mut Env<'unowned_env_local>,
        _captures: &mut Self::Captures<'unowned_env_local, 'native_method>,
        _error: Error,
    ) -> jni::errors::Result<T> {
        env.exception_clear();
        Ok(T::default())
    }

    fn on_panic<'unowned_env_local: 'native_method, 'native_method>(
        env: &mut Env<'unowned_env_local>,
        _captures: &mut Self::Captures<'unowned_env_local, 'native_method>,
        _payload: Box<dyn std::any::Any + Send + 'static>,
    ) -> jni::errors::Result<T> {
        env.exception_clear();
        Ok(T::default())
    }
}

/// The body of a native method that must stay silent: `body` runs in the thread's frame (see [`Frame`]) with panics caught,
/// and nothing is thrown into Java whatever happens. `None` when it panicked; an early `return` of `body` is its own value.
pub(crate) fn native<R: 'static>(
    env: &mut NativeEnv<'_>,
    body: impl FnOnce(&mut Frame<'_, '_>) -> R,
) -> Option<R> {
    env.with_env(|env| -> Result<Option<R>, Error> {
        let value = body(&mut Frame { env: &mut *env });
        env.exception_clear();
        Ok(Some(value))
    })
    .resolve::<Quiet>()
}

/// The body of a native method that fails closed: an error of `body`, or a panic, is thrown into Java as a
/// `RuntimeException` (unless Java already has an exception pending), and the type's default is returned.
pub(crate) fn throwing<T, E>(
    env: &mut NativeEnv<'_>,
    body: impl FnOnce(&mut Env<'_>) -> Result<T, E>,
) -> T
where
    T: Default + 'static,
    E: From<Error> + std::error::Error,
{
    env.with_env(body)
        .resolve::<jni::errors::ThrowRuntimeExAndDefault>()
}

/// Leave an `IOException` pending, for Java to meet when the native method returns. Call it after [`native`], never inside
/// it: that clears every exception.
pub(crate) fn throw_io(env: &mut NativeEnv<'_>, message: &str) {
    env.with_env(|env| -> Result<(), Error> {
        let _ = env.throw_new(jni_str!("java/io/IOException"), JNIString::new(message));
        Ok(())
    })
    .resolve::<Quiet>();
}
