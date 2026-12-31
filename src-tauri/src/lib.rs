use tauri::{
    menu::{Menu, MenuItem, PredefinedMenuItem},
    tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent},
    webview::{NewWindowResponse, WebviewWindowBuilder},
    AppHandle, Manager, WebviewUrl,
};
use tauri_plugin_global_shortcut::{GlobalShortcutExt, ShortcutState};
use tauri_plugin_opener::OpenerExt;

/// The MySSI web app the Mac app wraps. It always loads the live site, so every
/// update shipped to my-ssi.vercel.app appears in the app on the next launch.
const APP_URL: &str = "https://my-ssi.vercel.app";
const APP_HOST: &str = "my-ssi.vercel.app";
/// One key from anywhere (⌘⇧Space on a Mac, Ctrl+Shift+Space on Windows) opens MySSI on Toby.
const TOBY_SHORTCUT: &str = "CommandOrControl+Shift+Space";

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

/// Bring the main window back — from the menu bar icon, the dock, or the quick shortcut —
/// and optionally open a page inside MySSI ("/ai" or "/calendar").
fn show_main(app: &AppHandle, path: Option<&str>) {
    let Some(window) = app.get_webview_window("main") else {
        return;
    };
    let _ = window.show();
    let _ = window.unminimize();
    let _ = window.set_focus();
    if let Some(p) = path {
        let js = format!("window.location.assign({:?});", p);
        let _ = window.eval(js);
    }
}

/// A menu-bar menu action.
fn on_menu(app: &AppHandle, id: &str) {
    match id {
        "open" => show_main(app, None),
        "toby" => show_main(app, Some("/ai")),
        "calendar" => show_main(app, Some("/calendar")),
        "reload" => {
            if let Some(window) = app.get_webview_window("main") {
                let _ = window.eval("window.location.reload();");
                let _ = window.show();
                let _ = window.set_focus();
            }
        }
        "quit" => app.exit(0),
        _ => {}
    }
}

/// macOS transparent title bar: the web page fills the whole window, so a click in the top
/// strip enters the page instead of the system title bar and a double-click never zooms the
/// window. This small script (injected by the app, before the page loads) turns the top 28 px
/// into a title-bar strip: drag moves the window, double-click maximizes / restores it, the
/// same as any Mac app. Only the two window actions are granted to the remote page
/// (capabilities/remote-titlebar.json); nothing else is exposed.
#[cfg(target_os = "macos")]
const TITLEBAR_DRAG_SCRIPT: &str = r#"
(function () {
  var BAND = 28;
  var internals = window.__TAURI_INTERNALS__;
  if (!internals || typeof internals.invoke !== 'function') return;
  function inTitleBar(e) {
    if (e.clientY > BAND) return false;
    if (e.clientX < 84) return false; // leave room for the red / yellow / green buttons
    var t = e.target;
    if (t && t.closest && t.closest('a,button,input,select,textarea,label,summary,[role="button"],[contenteditable="true"]')) return false;
    return true;
  }
  window.addEventListener('mousedown', function (e) {
    if (e.button !== 0 || !inTitleBar(e)) return;
    e.preventDefault();
    if (e.detail >= 2) {
      internals.invoke('plugin:window|internal_toggle_maximize', { label: 'main' }).catch(function () {});
    } else {
      internals.invoke('plugin:window|start_dragging', { label: 'main' }).catch(function () {});
    }
  }, true);
})();
"#;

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
        // Quick key: ⌘⇧Space (Ctrl+Shift+Space on Windows) jumps straight to Toby.
        .plugin(tauri_plugin_global_shortcut::Builder::new().build())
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

            // Native macOS title bar: traffic lights over the window background, no title text,
            // plus the injected strip that makes drag and double-click-to-maximize work again.
            #[cfg(target_os = "macos")]
            let builder = builder
                .title_bar_style(tauri::TitleBarStyle::Transparent)
                .hidden_title(true)
                .initialization_script(TITLEBAR_DRAG_SCRIPT);

            let win = builder.build()?;
            #[cfg(not(target_os = "macos"))]
            let _ = &win;

            // Closing the window on a Mac keeps MySSI in the menu bar (like Mail or Music);
            // the menu-bar Quit item closes it for good.
            #[cfg(target_os = "macos")]
            {
                let w = win.clone();
                win.on_window_event(move |event| {
                    if let tauri::WindowEvent::CloseRequested { api, .. } = event {
                        api.prevent_close();
                        let _ = w.hide();
                    }
                });
            }

            // Menu-bar icon: open MySSI, jump to Toby or the calendar, reload, quit.
            let open_item = MenuItem::with_id(app, "open", "Open MySSI", true, None::<&str>)?;
            let toby_item = MenuItem::with_id(app, "toby", "Ask Toby  (⌘⇧Space)", true, None::<&str>)?;
            let cal_item = MenuItem::with_id(app, "calendar", "Calendar", true, None::<&str>)?;
            let reload_item = MenuItem::with_id(app, "reload", "Reload", true, None::<&str>)?;
            let separator = PredefinedMenuItem::separator(app)?;
            let quit_item = MenuItem::with_id(app, "quit", "Quit MySSI", true, Some("CmdOrCtrl+Q"))?;
            let menu = Menu::with_items(
                app,
                &[&open_item, &toby_item, &cal_item, &reload_item, &separator, &quit_item],
            )?;

            let mut tray = TrayIconBuilder::with_id("myssi-tray")
                .tooltip("MySSI")
                .menu(&menu)
                .show_menu_on_left_click(false)
                .on_menu_event(|app, event| on_menu(app, event.id().as_ref()))
                .on_tray_icon_event(|tray, event| {
                    if let TrayIconEvent::Click {
                        button: MouseButton::Left,
                        button_state: MouseButtonState::Up,
                        ..
                    } = event
                    {
                        show_main(tray.app_handle(), None);
                    }
                });
            if let Some(icon) = app.default_window_icon() {
                tray = tray.icon(icon.clone());
            }
            tray.build(app)?;

            // A shortcut already taken by another app must not stop MySSI from opening.
            if let Err(err) = app.global_shortcut().on_shortcut(TOBY_SHORTCUT, |app, _shortcut, event| {
                if event.state == ShortcutState::Pressed {
                    show_main(app, Some("/ai"));
                }
            }) {
                eprintln!("quick shortcut {TOBY_SHORTCUT} not available: {err}");
            }

            Ok(())
        })
        .build(tauri::generate_context!())
        .expect("error while building MySSI")
        .run(|app, event| {
            // Clicking the dock icon brings the hidden window back on a Mac.
            #[cfg(target_os = "macos")]
            if let tauri::RunEvent::Reopen { has_visible_windows, .. } = event {
                if !has_visible_windows {
                    show_main(app, None);
                }
            }
            #[cfg(not(target_os = "macos"))]
            let _ = (app, event);
        });
}
