use tauri::{
    webview::{NewWindowResponse, WebviewWindowBuilder},
    WebviewUrl,
};
use tauri_plugin_opener::OpenerExt;

/// The MySSI web app the Mac app wraps. It always loads the live site, so every
/// update shipped to my-ssi.vercel.app appears in the app on the next launch.
const APP_URL: &str = "https://my-ssi.vercel.app";
const APP_HOST: &str = "my-ssi.vercel.app";

/// Pages that stay inside the app: MySSI itself and Tauri's internal schemes.
fn stays_in_app(url: &tauri::Url) -> bool {
    match url.scheme() {
        "tauri" | "about" | "blob" | "data" => true,
        "https" => url.host_str() == Some(APP_HOST),
        _ => false,
    }
}

/// External links (Canvas, the school site, YouTube, mail, phone) open in the
/// user's default browser instead of trapping them inside the app window.
fn open_in_browser<R: tauri::Runtime>(handle: &tauri::AppHandle<R>, url: &tauri::Url) {
    if matches!(url.scheme(), "http" | "https" | "mailto" | "tel") {
        let _ = handle.opener().open_url(url.as_str(), None::<&str>);
    }
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        // Links with target="_blank" are handled by on_new_window below, so the
        // plugin's own JS hook (which would need remote-page IPC access) stays off.
        .plugin(
            tauri_plugin_opener::Builder::new()
                .open_js_links_on_click(false)
                .build(),
        )
        .setup(|app| {
            let app_url: tauri::Url = APP_URL.parse().expect("valid MySSI URL");
            let nav_handle = app.handle().clone();
            let window_handle = app.handle().clone();

            let builder = WebviewWindowBuilder::new(app, "main", WebviewUrl::External(app_url))
                .title("MySSI")
                .inner_size(1280.0, 820.0)
                .min_inner_size(960.0, 640.0)
                .center()
                .resizable(true)
                .on_navigation(move |url| {
                    if stays_in_app(url) {
                        true
                    } else {
                        open_in_browser(&nav_handle, url);
                        false
                    }
                })
                .on_new_window(move |url, _features| -> NewWindowResponse<tauri::Wry> {
                    open_in_browser(&window_handle, &url);
                    NewWindowResponse::Deny
                });

            // Native macOS title bar: traffic lights over the window background, no title text.
            #[cfg(target_os = "macos")]
            let builder = builder
                .title_bar_style(tauri::TitleBarStyle::Transparent)
                .hidden_title(true);

            builder.build()?;
            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("error while running MySSI");
}
