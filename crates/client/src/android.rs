//! Android: обращения к Java через JNI (хранилище, ссылки, HTTP).

#![allow(clippy::missing_safety_doc)]

use macroquad::miniquad::native::android::{attach_jni_env, ACTIVITY};
use ndk_sys::{jobject, jstring, JNIEnv};
use std::ffi::{CStr, CString};

unsafe fn cstr(s: &str) -> CString {
    CString::new(s).unwrap()
}

unsafe fn check(env: *mut JNIEnv) -> Result<(), String> {
    if (**env).ExceptionCheck.unwrap()(env) != 0 {
        (**env).ExceptionClear.unwrap()(env);
        return Err("ошибка Java".into());
    }
    Ok(())
}

unsafe fn jstr(env: *mut JNIEnv, s: &str) -> jstring {
    let c = cstr(s);
    (**env).NewStringUTF.unwrap()(env, c.as_ptr())
}

unsafe fn to_string(env: *mut JNIEnv, s: jstring) -> String {
    if s.is_null() {
        return String::new();
    }
    let p = (**env).GetStringUTFChars.unwrap()(env, s, std::ptr::null_mut());
    let out = CStr::from_ptr(p).to_string_lossy().into_owned();
    (**env).ReleaseStringUTFChars.unwrap()(env, s, p);
    out
}

unsafe fn call_obj(env: *mut JNIEnv, obj: jobject, name: &str, sig: &str) -> Result<jobject, String> {
    let cls = (**env).GetObjectClass.unwrap()(env, obj);
    let (n, s) = (cstr(name), cstr(sig));
    let mid = (**env).GetMethodID.unwrap()(env, cls, n.as_ptr(), s.as_ptr());
    check(env)?;
    let r = (**env).CallObjectMethod.unwrap()(env, obj, mid);
    check(env)?;
    Ok(r)
}

/// Внутренняя папка приложения (getFilesDir).
pub fn files_dir() -> Option<std::path::PathBuf> {
    unsafe {
        let env = attach_jni_env();
        let file = call_obj(env, ACTIVITY, "getFilesDir", "()Ljava/io/File;").ok()?;
        let path = call_obj(env, file, "getAbsolutePath", "()Ljava/lang/String;").ok()?;
        Some(to_string(env, path).into())
    }
}

/// Открыть ссылку в браузере.
#[allow(dead_code)]
pub fn open_url(url: &str) -> Result<(), String> {
    unsafe {
        let env = attach_jni_env();
        let uri_cls = (**env).FindClass.unwrap()(env, cstr("android/net/Uri").as_ptr());
        let parse = (**env).GetStaticMethodID.unwrap()(env, uri_cls, cstr("parse").as_ptr(), cstr("(Ljava/lang/String;)Landroid/net/Uri;").as_ptr());
        let uri = (**env).CallStaticObjectMethod.unwrap()(env, uri_cls, parse, jstr(env, url));
        check(env)?;
        let intent_cls = (**env).FindClass.unwrap()(env, cstr("android/content/Intent").as_ptr());
        let ctor = (**env).GetMethodID.unwrap()(env, intent_cls, cstr("<init>").as_ptr(), cstr("(Ljava/lang/String;Landroid/net/Uri;)V").as_ptr());
        let intent = (**env).NewObject.unwrap()(env, intent_cls, ctor, jstr(env, "android.intent.action.VIEW"), uri);
        check(env)?;
        let act_cls = (**env).GetObjectClass.unwrap()(env, ACTIVITY);
        let start = (**env).GetMethodID.unwrap()(env, act_cls, cstr("startActivity").as_ptr(), cstr("(Landroid/content/Intent;)V").as_ptr());
        (**env).CallVoidMethod.unwrap()(env, ACTIVITY, start, intent);
        check(env)
    }
}

/// HTTP GET (вызывать из фонового потока: сеть в главном потоке Android запрещает).
pub fn http_get(url: &str) -> Result<String, String> {
    unsafe {
        let env = attach_jni_env();
        let res = (|| {
            let url_cls = (**env).FindClass.unwrap()(env, cstr("java/net/URL").as_ptr());
            check(env)?;
            let ctor = (**env).GetMethodID.unwrap()(env, url_cls, cstr("<init>").as_ptr(), cstr("(Ljava/lang/String;)V").as_ptr());
            let u = (**env).NewObject.unwrap()(env, url_cls, ctor, jstr(env, url));
            check(env)?;
            let conn = call_obj(env, u, "openConnection", "()Ljava/net/URLConnection;")?;
            let conn_cls = (**env).GetObjectClass.unwrap()(env, conn);
            let set_prop = (**env).GetMethodID.unwrap()(env, conn_cls, cstr("setRequestProperty").as_ptr(), cstr("(Ljava/lang/String;Ljava/lang/String;)V").as_ptr());
            (**env).CallVoidMethod.unwrap()(env, conn, set_prop, jstr(env, "User-Agent"), jstr(env, "buildastrat-updater"));
            check(env)?;
            let input = call_obj(env, conn, "getInputStream", "()Ljava/io/InputStream;")?;
            let sc_cls = (**env).FindClass.unwrap()(env, cstr("java/util/Scanner").as_ptr());
            let sc_ctor = (**env).GetMethodID.unwrap()(env, sc_cls, cstr("<init>").as_ptr(), cstr("(Ljava/io/InputStream;)V").as_ptr());
            let sc = (**env).NewObject.unwrap()(env, sc_cls, sc_ctor, input);
            check(env)?;
            let delim = (**env).GetMethodID.unwrap()(env, sc_cls, cstr("useDelimiter").as_ptr(), cstr("(Ljava/lang/String;)Ljava/util/Scanner;").as_ptr());
            let sc = (**env).CallObjectMethod.unwrap()(env, sc, delim, jstr(env, "\\A"));
            check(env)?;
            let text = call_obj(env, sc, "next", "()Ljava/lang/String;")?;
            Ok(to_string(env, text))
        })();
        res
    }
}

/// Плотность экрана (1.0 = 160 dpi): getResources().getDisplayMetrics().density.
pub fn density() -> Option<f32> {
    unsafe {
        let env = attach_jni_env();
        let res = call_obj(env, ACTIVITY, "getResources", "()Landroid/content/res/Resources;").ok()?;
        let dm = call_obj(env, res, "getDisplayMetrics", "()Landroid/util/DisplayMetrics;").ok()?;
        let cls = (**env).GetObjectClass.unwrap()(env, dm);
        let fid = (**env).GetFieldID.unwrap()(env, cls, cstr("density").as_ptr(), cstr("F").as_ptr());
        check(env).ok()?;
        Some((**env).GetFloatField.unwrap()(env, dm, fid))
    }
}

/// Отступы от выреза камеры в пикселях экрана: [слева, сверху, справа, снизу].
pub fn safe_insets() -> Option<[f32; 4]> {
    unsafe {
        let env = attach_jni_env();
        let arr = call_obj(env, ACTIVITY, "basSafeInsets", "()[I").ok()?;
        if arr.is_null() {
            return None;
        }
        let mut v = [0i32; 4];
        (**env).GetIntArrayRegion.unwrap()(env, arr as _, 0, 4, v.as_mut_ptr());
        check(env).ok()?;
        Some(v.map(|x| x as f32))
    }
}

/// Отцепить фоновый поток от JVM (вызвать перед его завершением, иначе Android упадёт).
pub fn detach_thread() {
    unsafe {
        let env = attach_jni_env();
        let mut vm: *mut ndk_sys::JavaVM = std::ptr::null_mut();
        (**env).GetJavaVM.unwrap()(env, &mut vm);
        if !vm.is_null() {
            (**vm).DetachCurrentThread.unwrap()(vm);
        }
    }
}

unsafe fn method(env: *mut JNIEnv, name: &str, sig: &str) -> ndk_sys::jmethodID {
    let cls = (**env).GetObjectClass.unwrap()(env, ACTIVITY);
    (**env).GetMethodID.unwrap()(env, cls, cstr(name).as_ptr(), cstr(sig).as_ptr())
}

/// Начать фоновую загрузку APK обновления.
pub fn update_download(url: &str) -> Result<(), String> {
    unsafe {
        let env = attach_jni_env();
        let m = method(env, "basUpdateDownload", "(Ljava/lang/String;)V");
        check(env)?;
        (**env).CallVoidMethod.unwrap()(env, ACTIVITY, m, jstr(env, url));
        check(env)
    }
}

/// Состояние загрузки: idle / downloading / ready / installing / installed / fail: …
pub fn update_state() -> String {
    unsafe {
        let env = attach_jni_env();
        call_obj(env, ACTIVITY, "basUpdateState", "()Ljava/lang/String;").map(|s| to_string(env, s)).unwrap_or_else(|e| format!("fail: {e}"))
    }
}

/// Доля скачанного, 0..1.
pub fn update_progress() -> f32 {
    unsafe {
        let env = attach_jni_env();
        let m = method(env, "basUpdateProgress", "()F");
        if check(env).is_err() {
            return 0.0;
        }
        let v = (**env).CallFloatMethod.unwrap()(env, ACTIVITY, m);
        if check(env).is_err() {
            return 0.0;
        }
        v
    }
}

/// Запустить установку скачанного APK (Android покажет окно подтверждения).
/// Пустая строка — установка пошла, иначе текст для игрока.
pub fn update_install() -> String {
    unsafe {
        let env = attach_jni_env();
        call_obj(env, ACTIVITY, "basUpdateInstall", "()Ljava/lang/String;").map(|s| to_string(env, s)).unwrap_or_else(|e| e)
    }
}
