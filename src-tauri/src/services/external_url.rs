use url::Url;

pub fn validate_external_url(raw: &str) -> Result<String, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err("URL must not be empty.".to_string());
    }
    let parsed = Url::parse(trimmed).map_err(|e| format!("Invalid URL: {e}"))?;
    match parsed.scheme() {
        "http" | "https" => Ok(parsed.to_string()),
        scheme => Err(format!(
            "Unsupported URL scheme '{scheme}'. Only http and https are allowed."
        )),
    }
}

pub fn is_loopback_url(url: &Url) -> bool {
    matches!(
        url.host_str(),
        Some("127.0.0.1") | Some("localhost") | Some("::1") | Some("[::1]")
    )
}

pub fn open_external_url(raw: &str) -> Result<(), String> {
    let validated = validate_external_url(raw)?;
    open_url_platform(&validated)
}

#[cfg(target_os = "android")]
fn open_url_platform(url: &str) -> Result<(), String> {
    use jni::objects::{JObject, JValue};
    use jni::JavaVM;

    let ctx = ndk_context::android_context();
    if ctx.vm().is_null() || ctx.context().is_null() {
        return Err("Android context is unavailable.".to_string());
    }
    let vm = unsafe { JavaVM::from_raw(ctx.vm().cast()) }
        .map_err(|e| format!("Failed to access Android JavaVM: {e}"))?;
    let mut env = vm
        .attach_current_thread()
        .map_err(|e| format!("Failed to attach thread to JVM: {e}"))?;

    let result = env.with_local_frame(16, |env| -> jni::errors::Result<JObject> {
        let context = unsafe { JObject::from_raw(ctx.context().cast()) };

        let uri_class = env.find_class("android/net/Uri")?;
        let url_jstr = env.new_string(url)?;
        let uri = env
            .call_static_method(
                uri_class,
                "parse",
                "(Ljava/lang/String;)Landroid/net/Uri;",
                &[(&url_jstr).into()],
            )?
            .l()?;

        let intent_class = env.find_class("android/content/Intent")?;
        let action_jstr = env.new_string("android.intent.action.VIEW")?;
        let intent = env.new_object(
            intent_class,
            "(Ljava/lang/String;Landroid/net/Uri;)V",
            &[(&action_jstr).into(), (&uri).into()],
        )?;

        const FLAG_ACTIVITY_NEW_TASK: i32 = 0x1000_0000;
        env.call_method(
            &intent,
            "addFlags",
            "(I)Landroid/content/Intent;",
            &[JValue::Int(FLAG_ACTIVITY_NEW_TASK)],
        )?;

        env.call_method(
            &context,
            "startActivity",
            "(Landroid/content/Intent;)V",
            &[(&intent).into()],
        )?;

        Ok(JObject::null())
    });

    if result.is_err() {
        let _ = env.exception_clear();
    }

    result
        .map(|_| ())
        .map_err(|e| format!("Failed to launch Android browser intent: {e}"))
}

#[cfg(target_os = "windows")]
fn open_url_platform(url: &str) -> Result<(), String> {
    use std::ffi::OsStr;
    use std::os::windows::ffi::OsStrExt;
    use std::ptr;

    #[link(name = "shell32")]
    extern "system" {
        fn ShellExecuteW(
            hwnd: *mut core::ffi::c_void,
            lp_operation: *const u16,
            lp_file: *const u16,
            lp_parameters: *const u16,
            lp_directory: *const u16,
            n_show_cmd: i32,
        ) -> isize;
    }

    const SW_SHOWNORMAL: i32 = 1;
    let op: Vec<u16> = OsStr::new("open").encode_wide().chain(Some(0)).collect();
    let target: Vec<u16> = OsStr::new(url).encode_wide().chain(Some(0)).collect();
    let code = unsafe {
        ShellExecuteW(
            ptr::null_mut(),
            op.as_ptr(),
            target.as_ptr(),
            ptr::null(),
            ptr::null(),
            SW_SHOWNORMAL,
        )
    };
    if code <= 32 {
        return Err(format!(
            "Failed to open URL in system browser (ShellExecuteW code {code})"
        ));
    }
    Ok(())
}

#[cfg(all(not(target_os = "android"), not(target_os = "windows")))]
fn open_url_platform(url: &str) -> Result<(), String> {
    let opener = if cfg!(target_os = "macos") {
        "open"
    } else {
        "xdg-open"
    };
    std::process::Command::new(opener)
        .arg(url)
        .spawn()
        .map_err(|e| format!("Failed to open URL in system browser: {e}"))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_http_and_https_urls() {
        assert_eq!(
            validate_external_url("https://github.com/ouroborosity/ArchiveReader/releases/download/v1.0.4/ArchiveReader-android-arm64.apk").unwrap(),
            "https://github.com/ouroborosity/ArchiveReader/releases/download/v1.0.4/ArchiveReader-android-arm64.apk"
        );
        assert_eq!(
            validate_external_url("  http://example.com/test  ").unwrap(),
            "http://example.com/test"
        );
    }

    #[test]
    fn rejects_unsafe_or_invalid_urls() {
        assert!(validate_external_url("").is_err());
        assert!(validate_external_url("   ").is_err());
        assert!(validate_external_url("javascript:alert(1)").is_err());
        assert!(validate_external_url("file:///etc/passwd").is_err());
        assert!(validate_external_url("intent://scan/#Intent;scheme=zxing;end").is_err());
        assert!(validate_external_url("not a url").is_err());
    }

    #[test]
    fn detects_loopback_hosts() {
        assert!(is_loopback_url(
            &Url::parse("http://127.0.0.1:3001/").unwrap()
        ));
        assert!(is_loopback_url(
            &Url::parse("http://localhost:5173/series/foo").unwrap()
        ));
        assert!(is_loopback_url(&Url::parse("http://[::1]:3001/").unwrap()));
        assert!(!is_loopback_url(
            &Url::parse("https://github.com/ouroborosity/ArchiveReader").unwrap()
        ));
        assert!(!is_loopback_url(
            &Url::parse("https://archive.org/").unwrap()
        ));
    }
}
