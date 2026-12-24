//! What `Core.java` calls.
use crate::Places;
use jni::objects::{GlobalRef, JByteArray, JClass, JObject, JObjectArray, JString};
use jni::sys::{jboolean, jint};
use jni::JNIEnv;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::PathBuf;
use std::sync::OnceLock;
use std::time::Duration;

fn text(env: &mut JNIEnv, s: &JString) -> String {
    if s.is_null() { String::new() } else { env.get_string(s).map(Into::into).unwrap_or_default() }
}
fn give<'a>(env: &mut JNIEnv<'a>, s: &str) -> JString<'a> {
    env.new_string(s).unwrap_or_default()
}
/// An error of the program must not end the app without a word. Java reads `!` as an error.
fn answer<'a>(env: &mut JNIEnv<'a>, work: impl FnOnce() -> Result<String, String>) -> JString<'a> {
    let done = catch_unwind(AssertUnwindSafe(work)).unwrap_or_else(|_| Err("程序内部错误，详情见日志".into()));
    let done = done.unwrap_or_else(|e| format!("!{e}"));
    give(env, &done)
}

#[no_mangle]
extern "system" fn Java_lx_music_mobile_Core_start<'a>(mut env: JNIEnv<'a>, _: JClass, app: JObject, data: JString, cache: JString, home: JString, music: JString) -> JString<'a> {
    static APP: OnceLock<GlobalRef> = OnceLock::new();
    if APP.get().is_none() {
        if let (Ok(vm), Ok(app)) = (env.get_java_vm(), env.new_global_ref(&app)) {
            // The sound output asks Java about the loudspeakers. Both stay for as long as the process lives.
            unsafe { ndk_context::initialize_android_context(vm.get_java_vm_pointer().cast(), app.as_raw().cast()) };
            let _ = APP.set(app);
        }
    }
    let [data, cache, home, music] = [&data, &cache, &home, &music].map(|s| PathBuf::from(text(&mut env, s)));
    answer(&mut env, || crate::start(&Places { data: &data, cache: &cache, home: &home, music: &music }))
}
#[no_mangle]
extern "system" fn Java_lx_music_mobile_Core_act<'a>(mut env: JNIEnv<'a>, _: JClass, command: JString) -> JString<'a> {
    let command = text(&mut env, &command);
    answer(&mut env, || crate::act(&command))
}
#[no_mangle]
extern "system" fn Java_lx_music_mobile_Core_sound<'a>(mut env: JNIEnv<'a>, _: JClass, on: jboolean) -> JString<'a> {
    answer(&mut env, || crate::sound(on != 0))
}
/// `null` when nothing changed for that long.
#[no_mangle]
extern "system" fn Java_lx_music_mobile_Core_state<'a>(mut env: JNIEnv<'a>, _: JClass, limit: jint, fresh: jboolean) -> JString<'a> {
    let got = catch_unwind(|| crate::state(Duration::from_millis(limit.max(0) as u64), fresh != 0)).ok().flatten();
    got.map_or_else(JString::default, |v| give(&mut env, &v.to_string()))
}
/// Width and height with four bytes each, the higher ones first, then the points.
#[no_mangle]
extern "system" fn Java_lx_music_mobile_Core_cover<'a>(env: JNIEnv<'a>, _: JClass) -> JByteArray<'a> {
    let Some((w, h, points)) = catch_unwind(crate::cover).ok().flatten() else { return JByteArray::default() };
    let all: Vec<u8> = w.to_be_bytes().into_iter().chain(h.to_be_bytes()).chain(points).collect();
    env.byte_array_from_slice(&all).unwrap_or_default()
}
#[no_mangle]
extern "system" fn Java_lx_music_mobile_Core_browse<'a>(mut env: JNIEnv<'a>, _: JClass, id: JString) -> JString<'a> {
    let id = text(&mut env, &id);
    let all = catch_unwind(AssertUnwindSafe(|| crate::browse(&id))).unwrap_or_default();
    give(&mut env, &serde_json::Value::Array(all).to_string())
}
#[no_mangle]
extern "system" fn Java_lx_music_mobile_Core_play<'a>(mut env: JNIEnv<'a>, _: JClass, id: JString) -> JString<'a> {
    let id = text(&mut env, &id);
    answer(&mut env, || crate::play(&id))
}
/// Name, path, name, path…
#[no_mangle]
extern "system" fn Java_lx_music_mobile_Core_folders(mut env: JNIEnv, _: JClass, all: JObjectArray) {
    let texts = texts(&mut env, &all);
    crate::folders(texts.chunks_exact(2).map(|p| (p[0].clone(), p[1].clone().into())).collect());
}
#[no_mangle]
extern "system" fn Java_lx_music_mobile_Core_say<'a>(mut env: JNIEnv<'a>, _: JClass, locale: JString, all: JObjectArray<'a>) -> JObjectArray<'a> {
    let (locale, texts) = (text(&mut env, &locale), texts(&mut env, &all));
    let said = catch_unwind(AssertUnwindSafe(|| crate::say(&locale, &texts.iter().map(String::as_str).collect::<Vec<_>>()))).unwrap_or(texts);
    for (i, s) in said.iter().enumerate() {
        let s = give(&mut env, s);
        let _ = env.set_object_array_element(&all, i as i32, s);
    }
    all
}
fn texts(env: &mut JNIEnv, all: &JObjectArray) -> Vec<String> {
    let count = env.get_array_length(all).unwrap_or(0);
    (0..count).map(|i| {
        let Ok(one) = env.get_object_array_element(all, i) else { return String::new() };
        let one = JString::from(one);
        let read = text(env, &one);
        let _ = env.delete_local_ref(one);
        read
    }).collect()
}
