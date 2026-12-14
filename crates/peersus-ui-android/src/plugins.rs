//! Installed plugins run in the private :plugins process, never on the owner's executor. Nothing is built into the
//! application: every plugin is a module the person installed.
#![allow(unsafe_code)]
use crate::java::{self, Arg, JObject, JString, NativeEnv, Remote, jint, jlong};
use peersus_plugin::supervisor::{Bootstrap, Launcher, Lifecycle};
use std::{
    collections::BTreeMap,
    future::Future,
    io,
    panic::catch_unwind,
    pin::Pin,
    sync::{
        Arc, Mutex,
        atomic::{AtomicU64, Ordering},
    },
};
use tokio::sync::watch;

type Platform = Arc<Remote>;
static PLATFORM: Mutex<Option<Platform>> = Mutex::new(None);
static GENERATIONS: Mutex<BTreeMap<u64, watch::Sender<bool>>> = Mutex::new(BTreeMap::new());
static SEQUENCE: AtomicU64 = AtomicU64::new(1);

pub fn packages(directory: &std::path::Path) -> peersus_app::plugin_manager::Manager {
    // Android owns the mode of files/ (commonly 0771). Do not chmod that system
    // directory or weaken desktop checks: the manager creates this child as 0700.
    peersus_app::plugin_manager::Manager::new(&directory.join("extensions"))
}

pub fn registry(directory: &std::path::Path) -> Result<peersus_app::discovery::Discovered, String> {
    // Nothing is built into the application: every plugin is installed by the person, from the store or by hand.
    Ok(packages(directory).load())
}

fn failure() -> io::Error {
    io::Error::other("The private plugin service is unavailable")
}

pub struct AndroidModules;
struct ModuleLauncher {
    module: std::path::PathBuf,
    native: bool,
}
impl peersus_plugin::module::ModuleFactory for AndroidModules {
    fn launcher(
        &self,
        manifest: &peersus_api::manifest::Manifest,
        module: &std::path::Path,
    ) -> io::Result<Arc<dyn Launcher>> {
        use peersus_api::manifest::{EXECUTION_ABI_VERSION, Execution};
        if !module.is_absolute() {
            return Err(failure());
        }
        let native = match manifest.execution {
            Execution::Wasm {
                abi: EXECUTION_ABI_VERSION,
            } => false,
            #[cfg(feature = "native-extensions")]
            Execution::NativeLibrary {
                abi: EXECUTION_ABI_VERSION,
            } => true,
            _ => return Err(failure()),
        };
        Ok(Arc::new(ModuleLauncher {
            module: module.to_owned(),
            native,
        }))
    }
}
impl Launcher for ModuleLauncher {
    fn launch(&self, bootstrap: Bootstrap) -> io::Result<Box<dyn Lifecycle>> {
        launch_android(bootstrap, &self.module, self.native)
    }
}

fn launch_android(
    bootstrap: Bootstrap,
    module: &std::path::Path,
    native: bool,
) -> io::Result<Box<dyn Lifecycle>> {
    let platform = PLATFORM
        .lock()
        .map_err(|_| failure())?
        .clone()
        .ok_or_else(failure)?;
    let id = SEQUENCE.fetch_add(1, Ordering::Relaxed);
    let java_id = i64::try_from(id)
        .ok()
        .filter(|id| *id > 0)
        .ok_or_else(failure)?;
    let (ended, state) = watch::channel(false);
    GENERATIONS.lock().map_err(|_| failure())?.insert(id, ended);
    let result = (|| {
        let module = module.to_str().ok_or_else(failure)?;
        let socket = bootstrap.socket.to_str().ok_or_else(failure)?;
        let data = bootstrap.data_socket.to_str().ok_or_else(failure)?;
        let method = if native { "launchNative" } else { "launchWasm" };
        let signature =
            "(JLjava/lang/String;Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;)Z";
        match platform.call::<bool>(
            method,
            signature,
            &[
                Arg::Long(java_id),
                Arg::Text(module),
                Arg::Text(socket),
                Arg::Text(data),
                Arg::Text(&bootstrap.token),
            ],
        ) {
            Ok(true) => Ok(()),
            _ => Err(failure()),
        }
    })();
    if result.is_err() {
        if let Ok(mut generations) = GENERATIONS.lock() {
            generations.remove(&id);
        }
        return Err(failure());
    }
    Ok(Box::new(Generation {
        id,
        platform,
        state,
    }))
}

struct Generation {
    id: u64,
    platform: Platform,
    state: watch::Receiver<bool>,
}
impl Generation {
    fn terminate(&self) {
        if *self.state.borrow() {
            return;
        }
        let _ = self
            .platform
            .call::<()>("stop", "(J)V", &[Arg::Long(self.id as i64)]);
    }
    async fn ended(&mut self) {
        while !*self.state.borrow_and_update() {
            if self.state.changed().await.is_err() {
                break;
            }
        }
    }
}
impl Lifecycle for Generation {
    fn wait(&mut self) -> Pin<Box<dyn Future<Output = ()> + Send + '_>> {
        Box::pin(self.ended())
    }
    fn stop(&mut self) -> Pin<Box<dyn Future<Output = ()> + Send + '_>> {
        self.terminate();
        Box::pin(self.ended())
    }
}
impl Drop for Generation {
    fn drop(&mut self) {
        self.terminate();
    }
}

// SAFETY: Android calls these symbols with JNI references valid for the duration of each call.
// Every callback contains panics; owned cross-thread references are global references (`Remote`), never local JNI references.
#[unsafe(no_mangle)]
pub extern "system" fn Java_dev_peersus_app_PluginBridge_nativeAttach(
    mut env: NativeEnv<'_>,
    _: JObject<'_>,
    object: JObject<'_>,
) {
    let _ = java::native(&mut env, |java| {
        if let (Ok(platform), Ok(mut slot)) = (java.remote(&object), PLATFORM.lock()) {
            *slot = Some(Arc::new(platform));
        }
    });
}

// SAFETY: The same-UID private Binder lifecycle supplies the generation; unknown/stale values are ignored.
#[unsafe(no_mangle)]
pub extern "system" fn Java_dev_peersus_app_PluginBridge_nativeExited(
    _: NativeEnv<'_>,
    _: JObject<'_>,
    generation: jlong,
) {
    let _ = catch_unwind(|| {
        if let Ok(mut generations) = GENERATIONS.lock()
            && let Some(ended) = generations.remove(&(generation as u64))
        {
            ended.send_replace(true);
        }
    });
}

/// SAFETY: path belongs to the host bootstrap, never to a guest; ownership of the
/// connected descriptor transfers once to ParcelFileDescriptor.adoptFd in the owner.
#[unsafe(no_mangle)]
pub extern "system" fn Java_dev_peersus_app_ModuleBridge_nativeConnect(
    mut env: NativeEnv<'_>,
    _: JObject<'_>,
    path: JString<'_>,
) -> jint {
    use std::os::fd::IntoRawFd;
    let connected = java::native(&mut env, |java| {
        let path = java.text(&path)?;
        if !path.starts_with('/') || path.len() > 4096 {
            return None;
        }
        std::os::unix::net::UnixStream::connect(path)
            .ok()
            .map(IntoRawFd::into_raw_fd)
    })
    .flatten();
    if let Some(descriptor) = connected {
        return descriptor;
    }
    // The exception stays pending for Java to meet: `native` has returned, so nothing clears it. 0 is a valid descriptor, so the
    // answer for a failure is -1.
    java::throw_io(&mut env, "Plugin descriptor could not be connected");
    -1
}
