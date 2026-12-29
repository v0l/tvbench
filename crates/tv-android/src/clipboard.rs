use jni::JavaVM;
use jni::objects::{JObject, JString, JValue};

const SERVICE: &str = "clipboard";
const LABEL: &str = "tvbench";

fn with_manager<T>(
    act: impl FnOnce(&mut jni::JNIEnv, &JObject) -> jni::errors::Result<T>,
) -> Option<T> {
    let context = ndk_context::android_context();
    let vm = unsafe { JavaVM::from_raw(context.vm().cast()) }.ok()?;
    let mut env = vm.attach_current_thread().ok()?;
    let activity = unsafe { JObject::from_raw(context.context().cast()) };
    let result = (|| {
        let name = env.new_string(SERVICE)?;
        let manager = env
            .call_method(
                &activity,
                "getSystemService",
                "(Ljava/lang/String;)Ljava/lang/Object;",
                &[JValue::Object(&name)],
            )?
            .l()?;
        act(&mut env, &manager)
    })();
    if env.exception_check().unwrap_or(false) {
        let _ = env.exception_clear();
    }
    match result {
        Ok(value) => Some(value),
        Err(e) => {
            log::warn!("android clipboard: {e}");
            None
        }
    }
}

fn get() -> Option<String> {
    with_manager(|env, manager| {
        let clip = env
            .call_method(
                manager,
                "getPrimaryClip",
                "()Landroid/content/ClipData;",
                &[],
            )?
            .l()?;
        if clip.is_null() {
            return Ok(None);
        }
        let item = env
            .call_method(
                &clip,
                "getItemAt",
                "(I)Landroid/content/ClipData$Item;",
                &[JValue::Int(0)],
            )?
            .l()?;
        let text = env
            .call_method(&item, "getText", "()Ljava/lang/CharSequence;", &[])?
            .l()?;
        if text.is_null() {
            return Ok(None);
        }
        let string = env
            .call_method(&text, "toString", "()Ljava/lang/String;", &[])?
            .l()?;
        let string = JString::from(string);
        Ok(Some(env.get_string(&string)?.into()))
    })
    .flatten()
}

fn set(text: &str) -> bool {
    with_manager(|env, manager| {
        let label = env.new_string(LABEL)?;
        let text = env.new_string(text)?;
        let clip = env
            .call_static_method(
                "android/content/ClipData",
                "newPlainText",
                "(Ljava/lang/CharSequence;Ljava/lang/CharSequence;)Landroid/content/ClipData;",
                &[JValue::Object(&label), JValue::Object(&text)],
            )?
            .l()?;
        env.call_method(
            manager,
            "setPrimaryClip",
            "(Landroid/content/ClipData;)V",
            &[JValue::Object(&clip)],
        )?;
        Ok(())
    })
    .is_some()
}

fn primary() -> Option<String> {
    log::warn!("Android has no primary selection to paste");
    None
}

pub const ACCESS: tv_app::clipboard::SystemAccess = (get, set, primary);
