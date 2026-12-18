#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod api;
mod catalog_reader;
mod catalog_updater;
mod featured;
mod services;
mod timeline;
mod user_db;

use api::{build_router, AppState};
use archive_core::paths::AppPaths;
use std::net::SocketAddr;
use tauri::{WebviewUrl, WebviewWindowBuilder};
use tokio::net::TcpListener;

fn is_headless_mode() -> bool {
    std::env::args().any(|a| a == "--headless")
        || std::env::var("ARCHIVEREADER_HEADLESS").is_ok_and(|v| v == "1" || v == "true")
}

#[tokio::main]
async fn main() {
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
    let listener = TcpListener::bind(bind_addr)
        .await
        .expect("Failed to bind local HTTP server");
    let local_addr = listener.local_addr().expect("Failed to get local_addr");
    let server_url = format!("http://{local_addr}");

    if headless {
        println!("ArchiveReader API listening on {server_url}");
        if let Err(e) = axum::serve(listener, router).await {
            eprintln!("Server error: {e}");
            std::process::exit(1);
        }
        return;
    }

    tokio::spawn(async move {
        if let Err(e) = axum::serve(listener, router).await {
            eprintln!("Embedded API server error: {e}");
        }
    });

    let webview_dir = paths.webview_dir.clone();
    tauri::Builder::default()
        .setup(move |app| {
            let parsed_url: tauri::Url = server_url.parse()?;
            WebviewWindowBuilder::new(app, "main", WebviewUrl::External(parsed_url))
                .title("ArchiveReader")
                .inner_size(1280.0, 860.0)
                .min_inner_size(900.0, 600.0)
                .data_directory(webview_dir)
                .build()?;
            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("error while running ArchiveReader");
}
