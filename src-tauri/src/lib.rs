mod api;
mod catalog_reader;
mod catalog_updater;
mod featured;
mod services;
mod timeline;
mod user_db;

use api::{build_router, AppState};
use archive_core::paths::AppPaths;
use services::external_url::{is_loopback_url, open_external_url};
#[cfg(not(mobile))]
use std::net::SocketAddr;
use std::net::TcpListener as StdTcpListener;
#[cfg(mobile)]
use tauri::Manager;
use tauri::{WebviewUrl, WebviewWindowBuilder};
use tokio::net::TcpListener;

#[cfg(not(mobile))]
fn is_headless_mode() -> bool {
    std::env::args().any(|a| a == "--headless")
        || std::env::var("ARCHIVEREADER_HEADLESS").is_ok_and(|v| v == "1" || v == "true")
}

#[cfg(not(mobile))]
#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let paths = AppPaths::resolve();
    if let Err(e) = paths.ensure_dirs() {
        eprintln!("Failed to initialize portable data directory: {e}");
        std::process::exit(1);
    }

    // Force Edge WebView2 to keep all profile/cache data inside <app>/data/webview
    std::env::set_var("WEBVIEW2_USER_DATA_FOLDER", &paths.webview_dir);

    let headless = is_headless_mode();
    let state = match AppState::new(paths.clone()) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("Failed to initialize ArchiveReader state: {e}");
            std::process::exit(1);
        }
    };

    let router = build_router(state);
    let host = std::env::var("HOST").unwrap_or_else(|_| "127.0.0.1".to_string());
    let port: u16 = std::env::var("PORT")
        .ok()
        .and_then(|p| p.parse().ok())
        .unwrap_or(if headless { 3001 } else { 0 });

    let bind_addr: SocketAddr = format!("{host}:{port}")
        .parse()
        .expect("Invalid HOST/PORT bind address");
    let std_listener =
        StdTcpListener::bind(bind_addr).expect("Failed to bind local HTTP server");
    std_listener
        .set_nonblocking(true)
        .expect("Failed to set listener nonblocking");
    let local_addr = std_listener.local_addr().expect("Failed to get local_addr");
    let server_url = format!("http://{local_addr}");

    if headless {
        println!("ArchiveReader API listening on {server_url}");
        let rt = tokio::runtime::Runtime::new().expect("Failed to create tokio runtime");
        rt.block_on(async move {
            let listener = TcpListener::from_std(std_listener)
                .expect("Failed to convert std listener to tokio listener");
            if let Err(e) = axum::serve(listener, router).await {
                eprintln!("Server error: {e}");
                std::process::exit(1);
            }
        });
        return;
    }

    let webview_dir = paths.webview_dir.clone();
    tauri::Builder::default()
        .setup(move |app| {
            tauri::async_runtime::spawn(async move {
                let listener = TcpListener::from_std(std_listener)
                    .expect("Failed to convert std listener to tokio listener");
                if let Err(e) = axum::serve(listener, router).await {
                    eprintln!("Embedded API server error: {e}");
                }
            });

            let parsed_url: tauri::Url = server_url.parse()?;
            WebviewWindowBuilder::new(app, "main", WebviewUrl::External(parsed_url))
                .title("ArchiveReader")
                .inner_size(1280.0, 860.0)
                .min_inner_size(900.0, 600.0)
                .data_directory(webview_dir)
                .on_navigation(|url| {
                    if is_loopback_url(url) {
                        return true;
                    }
                    if matches!(url.scheme(), "http" | "https") {
                        let _ = open_external_url(url.as_str());
                        return false;
                    }
                    true
                })
                .build()?;
            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("error while running ArchiveReader");
}

#[cfg(mobile)]
#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .setup(|app| {
            let app_data = app.path().app_data_dir()?;
            let paths = AppPaths::from_data_dir(app_data.join("data"));
            paths.ensure_dirs()?;

            let state = AppState::new(paths)
                .map_err(|e| std::io::Error::new(std::io::ErrorKind::Other, e))?;
            let router = build_router(state);

            let std_listener = StdTcpListener::bind("127.0.0.1:0")?;
            std_listener.set_nonblocking(true)?;
            let local_addr = std_listener.local_addr()?;
            let server_url = format!("http://{local_addr}");

            tauri::async_runtime::spawn(async move {
                let listener = TcpListener::from_std(std_listener)
                    .expect("Failed to convert std listener to tokio listener");
                if let Err(e) = axum::serve(listener, router).await {
                    eprintln!("Embedded API server error: {e}");
                }
            });

            let parsed_url: tauri::Url = server_url.parse()?;
            WebviewWindowBuilder::new(app, "main", WebviewUrl::External(parsed_url))
                .on_navigation(|url| {
                    if is_loopback_url(url) {
                        return true;
                    }
                    if matches!(url.scheme(), "http" | "https") {
                        let _ = open_external_url(url.as_str());
                        return false;
                    }
                    true
                })
                .build()?;
            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("error while running ArchiveReader");
}
