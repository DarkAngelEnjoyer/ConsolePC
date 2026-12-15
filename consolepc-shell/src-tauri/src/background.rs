//! Putting the shell to sleep while a game (or the desktop) has the screen.
//!
//! Hidden, with its WebView suspended and asked to use little memory, the
//! shell uses no CPU and gives back most of its RAM. Waking reverses it.

use tauri::WebviewWindow;
use webview2_com::Microsoft::Web::WebView2::Win32::{
    COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_LOW, COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_NORMAL, ICoreWebView2_3,
    ICoreWebView2_19,
};
use webview2_com::TrySuspendCompletedHandler;
use windows_core::Interface;

pub fn sleep(window: &WebviewWindow) {
    let _ = window.hide();
    let _ = window.with_webview(|webview| unsafe {
        let controller = webview.controller();
        // TrySuspend only works on a WebView that isn't visible.
        let _ = controller.SetIsVisible(false);
        let Ok(core) = controller.CoreWebView2() else { return };
        if let Ok(core19) = core.cast::<ICoreWebView2_19>() {
            let _ = core19.SetMemoryUsageTargetLevel(COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_LOW);
        }
        if let Ok(core3) = core.cast::<ICoreWebView2_3>() {
            let handler = TrySuspendCompletedHandler::create(Box::new(|_result, _suspended| Ok(())));
            let _ = core3.TrySuspend(&handler);
        }
    });
}

pub fn wake(window: &WebviewWindow) {
    let _ = window.with_webview(|webview| unsafe {
        let controller = webview.controller();
        if let Ok(core) = controller.CoreWebView2() {
            if let Ok(core3) = core.cast::<ICoreWebView2_3>() {
                let _ = core3.Resume();
            }
            if let Ok(core19) = core.cast::<ICoreWebView2_19>() {
                let _ = core19.SetMemoryUsageTargetLevel(COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_NORMAL);
            }
        }
        let _ = controller.SetIsVisible(true);
    });
    let _ = window.show();
}
