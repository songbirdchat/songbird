//! WebRTC's Android setup (D-0253). libwebrtc's own `JNI_OnLoad` is left out of the core
//! (BoltFFI defines the library's, D-0201), so the app calls this once, with its application
//! context, before the first call: it hands WebRTC the JVM and its class loader, then
//! `ContextUtils` the context its audio and camera need. A JNI method rather than a BoltFFI
//! export, because only JNI carries the JVM and a Java object.

use jni::JNIEnv;
use jni::objects::{JClass, JObject};
use jni::sys::jboolean;

/// `chat.songbird.app.calls.WebRtc.init(context)`: true once WebRTC is set up. Idempotent.
#[unsafe(no_mangle)]
pub extern "system" fn Java_chat_songbird_app_calls_WebRtc_init<'local>(
    env: JNIEnv<'local>,
    _class: JClass<'local>,
    context: JObject<'local>,
) -> jboolean {
    let Ok(vm) = env.get_java_vm() else { return 0 };
    u8::from(songbird_calls_media::initialize_android_context(
        &vm, &context,
    ))
}
