//! The window a user looks for a larger copy of a card's art in: Google Lens,
//! or an artist search on ArtStation, DeviantArt or Pixiv.
//!
//! The app opens a page the core chose and then listens: a person does the
//! searching, and when they save an image, the download is caught here and
//! handed on. The app reads a page only when the user asks, from the window's
//! menu (on macOS, a menu in the app's menu bar, since a window there can't
//! have one), to find the art on it, and then reads only the addresses and sizes
//! of its images ([`PAGE_IMAGES`]); it never clicks, scrolls or navigates for
//! them. What came of an image is shown in a small toast of the app's own in
//! the page's corner ([`toast`]), kept apart from the page's content and
//! styles. The pages, and every site the user goes on to, get none of the
//! app's commands: the capabilities in `capabilities/` name only `main`.

use std::{
    collections::HashMap,
    path::PathBuf,
    sync::{
        atomic::{AtomicBool, AtomicU64, Ordering},
        Arc, Mutex, MutexGuard,
    },
    time::SystemTime,
};

use mtg_art_core::{manual::PageImage, themed::find};
use tauri::{
    menu::{Menu, MenuItem, Submenu},
    webview::{DownloadEvent, NewWindowResponse},
    AppHandle, Manager, Url, WebviewUrl, WebviewWindow, WebviewWindowBuilder,
};

pub const LABEL: &str = "finder";

/// The window's menu items.
const FIND_ART: &str = "find-art";
const SIGN_OUT: &str = "sign-out";

/// Lists the images on the page: each `<img>`'s source and the largest in its
/// `srcset`, `<picture>` sources, and the page's `og:image`, with the sizes
/// the page knows. It reads nothing else and changes nothing, and returns an
/// empty list rather than throw, since an exception is lost on Windows.
const PAGE_IMAGES: &str = r#"(() => {
  try {
    const found = new Map();
    const add = (src, width, height) => {
      if (!src) return;
      let url;
      try { url = new URL(src, location.href).href; } catch (_) { return; }
      const known = found.get(url);
      if (!known || width * Math.max(height, 1) > known.width * Math.max(known.height, 1)) {
        found.set(url, { url, width, height });
      }
    };
    const largest = (srcset) => {
      let best = null;
      for (const part of (srcset || "").split(/,\s+/)) {
        const [src, size] = part.trim().split(/\s+/);
        const width = size && size.endsWith("w") ? parseInt(size, 10) : 0;
        if (src && (!best || width > best.width)) best = { src, width };
      }
      return best;
    };
    for (const img of document.images) {
      add(img.currentSrc || img.src, img.naturalWidth, img.naturalHeight);
      const best = largest(img.srcset);
      if (best) {
        const height = best.width && img.naturalWidth
          ? Math.round((best.width * img.naturalHeight) / img.naturalWidth)
          : 0;
        add(best.src, best.width, height);
      }
    }
    for (const source of document.querySelectorAll("picture source[srcset]")) {
      const best = largest(source.srcset);
      if (best) add(best.src, best.width, 0);
    }
    const og = document.querySelector('meta[property="og:image"]');
    if (og) add(og.content, 0, 0);
    return [...found.values()];
  } catch (_) {
    return [];
  }
})()"#;

/// Numbers downloads for the whole session, so a download still waiting on
/// the user keeps its name when the window is closed and opened again.
static NEXT_DOWNLOAD: AtomicU64 = AtomicU64::new(0);

/// An image the user saved in the window.
#[derive(Debug, Clone)]
pub struct Saved {
    /// The image's address.
    pub image_url: Url,
    /// The page the user was on when they saved it.
    pub page: Option<Url>,
    /// Where it was saved: a file of its own in [`downloads_dir`].
    pub path: PathBuf,
}

/// Draws the app's toast in the corner of the page: `kind` (`loading`,
/// `info`, `success`, `warning` or `error`) colours it, and `text` is set as text, not
/// markup. It sits in a shadow root, so the page's styles don't reach it, and
/// goes after a few seconds unless it's `loading`. Another replaces it.
const TOAST: &str = r##"((kind, text) => {
  const id = "mtg-art-downloader-toast";
  let host = document.getElementById(id);
  if (!host) {
    host = document.createElement("div");
    host.id = id;
    host.style.cssText =
      "all: initial; position: fixed; right: 16px; bottom: 16px; z-index: 2147483647;";
    host.attachShadow({ mode: "open" });
    (document.body || document.documentElement).appendChild(host);
  }
  const colours = {
    loading: "#3b82f6", info: "#3b82f6", success: "#22c55e", warning: "#f59e0b", error: "#ef4444",
  };
  const box = document.createElement("div");
  box.setAttribute("role", "status");
  box.textContent = text;
  box.style.cssText = [
    "font: 14px/1.45 system-ui, -apple-system, 'Segoe UI', sans-serif",
    "color: #f9fafb", "background: #1f2937", "max-width: 380px",
    "padding: 10px 14px", "border-radius: 6px",
    `border-left: 4px solid ${colours[kind] || colours.loading}`,
    "box-shadow: 0 6px 20px rgba(0, 0, 0, 0.35)",
  ].join("; ");
  host.shadowRoot.replaceChildren(box);
  clearTimeout(host.hideAfter);
  if (kind !== "loading") host.hideAfter = setTimeout(() => host.remove(), 7000);
})"##;

/// Shows `text` in the window's toast; see [`TOAST`]. Nothing if the window
/// is closed.
pub fn toast(app: &AppHandle, kind: &str, text: &str) {
    let Some(window) = app.get_webview_window(LABEL) else {
        return;
    };
    // Both arguments go in as JSON strings, so neither can be read as script.
    let (Ok(kind), Ok(text)) = (serde_json::to_string(kind), serde_json::to_string(text)) else {
        return;
    };
    let _ = window.eval(format!("{TOAST}({kind}, {text})"));
}

/// Where the window's downloads go until they're dealt with.
pub fn downloads_dir(app: &AppHandle) -> tauri::Result<PathBuf> {
    Ok(app.path().app_cache_dir()?.join("finder-downloads"))
}

/// Where the images of a page the user asked to find the art on are
/// downloaded, for the main window to show them.
pub fn page_images_dir(app: &AppHandle) -> tauri::Result<PathBuf> {
    Ok(downloads_dir(app)?.join("page"))
}

/// Where the pictures each running copy of the app found for themed decks are.
fn all_found_art_dir(app: &AppHandle) -> tauri::Result<PathBuf> {
    Ok(app.path().app_cache_dir()?.join("found-art"))
}

/// Where the pictures this one found are kept while it runs, for the main window
/// to show them. Apart from any other copy's: they're numbered the same, and may
/// be looked through for hours.
pub fn found_art_dir(app: &AppHandle) -> tauri::Result<PathBuf> {
    Ok(all_found_art_dir(app)?.join(std::process::id().to_string()))
}

/// Deletes the pictures this copy of the app found, as it closes.
pub fn clear_found_art(app: &AppHandle) {
    if let Ok(dir) = found_art_dir(app) {
        let _ = std::fs::remove_dir_all(dir);
    }
}

/// Deletes downloads an earlier session left behind.
pub fn clear_downloads(app: &AppHandle) {
    if let Ok(dir) = downloads_dir(app) {
        let _ = std::fs::remove_dir_all(dir);
    }
    // One that crashed can have had this one's number.
    clear_found_art(app);
    if let Ok(dir) = all_found_art_dir(app) {
        find::clear_left_behind(&dir, SystemTime::now());
    }
}

/// Opens the window on `url`, or moves the open one there. `on_saved` gets
/// every image the user saves in it; `on_page` gets the images of the page
/// they're on, with its address, when they ask to find the art on it.
pub fn open(
    app: &AppHandle,
    url: Url,
    title: &str,
    on_saved: impl Fn(&AppHandle, Saved) + Send + Sync + 'static,
    on_page: impl Fn(&AppHandle, Vec<PageImage>, Option<Url>) + Send + Sync + 'static,
) -> tauri::Result<WebviewWindow> {
    if let Some(window) = app.get_webview_window(LABEL) {
        window.navigate(url)?;
        window.set_title(title)?;
        let _ = window.unminimize();
        window.set_focus()?;
        return Ok(window);
    }

    let downloads = downloads_dir(app)?;
    std::fs::create_dir_all(&downloads)?;
    // Where each download was sent, by its URL: macOS never says where a
    // finished download went.
    let pending: Mutex<HashMap<Url, PathBuf>> = Mutex::default();
    let opener = app.clone();
    let saver = app.clone();
    let on_page: Arc<PageHandler> = Arc::new(on_page);

    let mut builder = WebviewWindowBuilder::new(app, LABEL, WebviewUrl::External(url))
        .title(title)
        .inner_size(1100.0, 800.0);
    if cfg!(target_os = "macos") {
        // A window can't have a menu of its own on macOS: the menu bar is the
        // app's, so the window's commands are a menu in it.
        add_to_app_menu(app, on_page)?;
    } else {
        let (find_art, sign_out) = menu_items(app)?;
        builder = builder
            .menu(Menu::with_items(app, &[&find_art, &sign_out])?)
            .on_menu_event(move |window, event| on_menu(window.app_handle(), event.id().as_ref(), &on_page));
    }
    builder
        // The sites' cookies are kept apart from the app's own storage.
        .data_directory(app.path().app_local_data_dir()?.join("finder-webview"))
        .on_navigation(|url| matches!(url.scheme(), "http" | "https"))
        // A result that opens in a new window opens here instead, so every
        // download goes through the one handler below.
        .on_new_window(move |url, _features| {
            if matches!(url.scheme(), "http" | "https") {
                if let Some(window) = opener.get_webview_window(LABEL) {
                    let _ = window.navigate(url);
                }
            }
            NewWindowResponse::Deny
        })
        .on_download(move |webview, event| {
            match event {
                DownloadEvent::Requested { url, destination } => {
                    let n = NEXT_DOWNLOAD.fetch_add(1, Ordering::Relaxed);
                    *destination = downloads.join(format!("{n}.part"));
                    lock(&pending).insert(url, destination.clone());
                }
                DownloadEvent::Finished { url, path, success } => {
                    let path = lock(&pending).remove(&url).or(path);
                    match (success, path) {
                        (true, Some(path)) => on_saved(
                            &saver,
                            Saved {
                                image_url: url,
                                page: webview.url().ok(),
                                path,
                            },
                        ),
                        (false, Some(path)) => {
                            let _ = std::fs::remove_file(path);
                        }
                        _ => {}
                    }
                }
                _ => {}
            }
            true
        })
        .build()
}

/// What's handed the images of the page the user is on.
type PageHandler = dyn Fn(&AppHandle, Vec<PageImage>, Option<Url>) + Send + Sync;

/// Whether the window's commands are in the app's menu yet, on macOS.
static IN_APP_MENU: AtomicBool = AtomicBool::new(false);

fn menu_items(app: &AppHandle) -> tauri::Result<(MenuItem<tauri::Wry>, MenuItem<tauri::Wry>)> {
    Ok((
        MenuItem::with_id(app, FIND_ART, "Find the art on this page", true, None::<&str>)?,
        MenuItem::with_id(app, SIGN_OUT, "Sign out of sites", true, None::<&str>)?,
    ))
}

/// Adds the window's commands to the app's menu, once: the default menu,
/// with a menu of the window's after it. They do nothing while the window is
/// closed.
fn add_to_app_menu(app: &AppHandle, on_page: Arc<PageHandler>) -> tauri::Result<()> {
    if IN_APP_MENU.swap(true, Ordering::SeqCst) {
        return Ok(());
    }
    let (find_art, sign_out) = menu_items(app)?;
    let menu = Menu::default(app)?;
    menu.append(&Submenu::with_items(app, "Find Art", true, &[&find_art, &sign_out])?)?;
    app.set_menu(menu)?;
    app.on_menu_event(move |app, event| on_menu(app, event.id().as_ref(), &on_page));
    Ok(())
}

/// Does what the menu item `id` says, in the window, if it's open.
fn on_menu(app: &AppHandle, id: &str, on_page: &Arc<PageHandler>) {
    let Some(webview) = app.get_webview_window(LABEL) else {
        return;
    };
    match id {
        FIND_ART => {
            let (app, on_page) = (app.clone(), Arc::clone(on_page));
            let page = webview.url().ok();
            let _ = webview.eval_with_callback(PAGE_IMAGES, move |json| {
                let images = serde_json::from_str(&json).unwrap_or_default();
                on_page(&app, images, page.clone());
            });
        }
        SIGN_OUT => {
            // Cookies and storage go; the page is loaded again without them.
            let _ = webview.clear_all_browsing_data();
            if let Ok(url) = webview.url() {
                let _ = webview.navigate(url);
            }
        }
        _ => {}
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}
