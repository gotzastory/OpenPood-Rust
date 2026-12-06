//! Microphone permission for our own WebView2 pages (OpenPood-Rust Issue #2).
//!
//! WebView2 shows its own "Allow microphone?" prompt, which pops up inside the
//! 320x90 widget, and a "Block" answer is remembered for good. The app's own
//! origin (index.html served by Tauri) is trusted, so we:
//! 1. reset the stored decision for that origin to Allow (undoes an old Block);
//! 2. answer later microphone requests from that origin with Allow, so no
//!    prompt appears. Other origins and other permissions keep the default.

use tauri::{Runtime, WebviewWindow};

/// `scheme://host[:port]` of a URL, or None for URLs without a host.
pub fn origin_of(url: &url::Url) -> Option<String> {
    let host = url.host_str()?;
    Some(match url.port() {
        Some(port) => format!("{}://{}:{}", url.scheme(), host, port),
        None => format!("{}://{}", url.scheme(), host),
    })
}

/// True when `request_uri` belongs to `origin` (same scheme, host and port).
pub fn same_origin(origin: &str, request_uri: &str) -> bool {
    url::Url::parse(request_uri)
        .ok()
        .and_then(|u| origin_of(&u))
        .is_some_and(|o| o.eq_ignore_ascii_case(origin))
}


/// Origins our own pages are served from. In release builds Tauri serves
/// `index.html` from `http://tauri.localhost` on Windows (`https://` if
/// `useHttpsScheme` is on); in debug builds from `build.devUrl`. The webview's
/// current URL cannot be used: right after creation it is still `about:blank`.
pub fn app_origins<R: Runtime>(app: &tauri::AppHandle<R>) -> Vec<String> {
    let mut origins = vec![
        "http://tauri.localhost".to_string(),
        "https://tauri.localhost".to_string(),
    ];
    if cfg!(debug_assertions) {
        if let Some(dev) = app.config().build.dev_url.as_ref().and_then(origin_of) {
            origins.push(dev);
        }
    }
    origins
}

#[cfg(windows)]
pub fn allow_app_microphone<R: Runtime>(webview: &WebviewWindow<R>) {
    use tauri::Manager;
    let origins = app_origins(webview.app_handle());
    let _ = webview.with_webview(move |platform| unsafe {
        if let Err(err) = install(platform.controller(), origins) {
            eprintln!("[mic-permission] could not set WebView2 microphone permission: {err}");
        }
    });
}
#[cfg(not(windows))]
pub fn allow_app_microphone<R: Runtime>(_webview: &WebviewWindow<R>) {}

#[cfg(windows)]
unsafe fn install(
    controller: webview2_com::Microsoft::Web::WebView2::Win32::ICoreWebView2Controller,
    origins: Vec<String>,
) -> windows_core::Result<()> {
    use webview2_com::Microsoft::Web::WebView2::Win32::{
        ICoreWebView2PermissionRequestedEventArgs, ICoreWebView2Profile4, ICoreWebView2_13,
        COREWEBVIEW2_PERMISSION_KIND, COREWEBVIEW2_PERMISSION_KIND_MICROPHONE,
        COREWEBVIEW2_PERMISSION_STATE_ALLOW,
    };
    use webview2_com::{take_pwstr, PermissionRequestedEventHandler, SetPermissionStateCompletedHandler};
    use windows_core::{Interface, HSTRING, PWSTR};

    let core = controller.CoreWebView2()?;

    // 1. Persisted state: undo an earlier "Block" for our origin (needs a
    //    WebView2 runtime with ICoreWebView2Profile4; skipped if older).
    if let Ok(core13) = core.cast::<ICoreWebView2_13>() {
        if let Ok(profile) = core13.Profile().and_then(|p| p.cast::<ICoreWebView2Profile4>()) {
            let done = SetPermissionStateCompletedHandler::create(Box::new(|_hr| Ok(())));
            for origin in &origins {
                let _ = profile.SetPermissionState(
                    COREWEBVIEW2_PERMISSION_KIND_MICROPHONE,
                    &HSTRING::from(origin.as_str()),
                    COREWEBVIEW2_PERMISSION_STATE_ALLOW,
                    &done,
                );
            }
        }
    }

    // 2. Live requests: answer microphone requests from our origin, no prompt.
    let handler = PermissionRequestedEventHandler::create(Box::new(
        move |_sender, args: Option<ICoreWebView2PermissionRequestedEventArgs>| {
            let Some(args) = args else { return Ok(()) };
            let mut kind = COREWEBVIEW2_PERMISSION_KIND::default();
            args.PermissionKind(&mut kind)?;
            if kind != COREWEBVIEW2_PERMISSION_KIND_MICROPHONE {
                return Ok(());
            }
            let mut uri = PWSTR::null();
            args.Uri(&mut uri)?;
            let u = take_pwstr(uri);
            if origins.iter().any(|origin| same_origin(origin, &u)) {
                args.SetState(COREWEBVIEW2_PERMISSION_STATE_ALLOW)?;
            }
            Ok(())
        },
    ));
    let mut token = Default::default();
    core.add_PermissionRequested(&handler, &mut token)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn origin_keeps_scheme_host_and_port() {
        let u = url::Url::parse("http://tauri.localhost/index.html?surface=main#/settings").unwrap();
        assert_eq!(origin_of(&u).as_deref(), Some("http://tauri.localhost"));
        let dev = url::Url::parse("http://localhost:1420/index.html").unwrap();
        assert_eq!(origin_of(&dev).as_deref(), Some("http://localhost:1420"));
    }

    #[test]
    fn only_our_origin_is_allowed() {
        let origin = "http://tauri.localhost";
        assert!(same_origin(origin, "http://tauri.localhost/index.html#/onboarding"));
        assert!(same_origin(origin, "http://tauri.localhost/"));
        assert!(!same_origin(origin, "https://tauri.localhost/"));
        assert!(!same_origin(origin, "http://evil.example/"));
        assert!(!same_origin(origin, "http://tauri.localhost.evil.example/"));
        assert!(!same_origin(origin, "not a url"));
    }
}
