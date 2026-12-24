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
use std::net::TcpListener as StdTcpListener;
#[cfg(mobile)]
use tauri::Manager;
use tauri::{WebviewUrl, WebviewWindowBuilder};
use tokio::net::TcpListener;
use tokio::sync::watch;

fn init_logging(paths: &AppPaths) {
    use tracing_subscriber::EnvFilter;

    let filter = EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| EnvFilter::new("info,archive_reader_lib=info"));

    #[cfg(not(mobile))]
    {
        let _ = std::fs::create_dir_all(&paths.logs_dir);
        let log_path = paths.logs_dir.join("archivereader.log");
        // Keep log file bounded across restarts by rotating at 5 MB.
        if let Ok(meta) = std::fs::metadata(&log_path) {
            if meta.len() > 5 * 1024 * 1024 {
                let prev = paths.logs_dir.join("archivereader.prev.log");
                let _ = std::fs::rename(&log_path, &prev);
            }
        }
        let writer_file = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&log_path)
            .ok();
        if let Some(file) = writer_file {
            let _ = tracing_subscriber::fmt()
                .with_env_filter(filter)
                .with_ansi(false)
                .with_writer(std::sync::Mutex::new(file))
                .try_init();
            return;
        }
    }

    let _ = paths;
    let _ = tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_ansi(false)
        .try_init();
}

fn handle_navigation(url: &tauri::Url) -> bool {
    if is_loopback_url(url) || matches!(url.scheme(), "about" | "blob") {
        return true;
    }
    if matches!(url.scheme(), "http" | "https") {
        if let Err(err) = open_external_url(url.as_str()) {
            tracing::warn!(url = %url, error = %err, "Failed to open external URL");
        }
        return false;
    }
    tracing::warn!(url = %url, scheme = url.scheme(), "Blocked disallowed navigation scheme");
    false
}

fn spawn_embedded_server(
    std_listener: StdTcpListener,
    router: axum::Router,
    mut shutdown_rx: watch::Receiver<bool>,
) {
    tauri::async_runtime::spawn(async move {
        let listener = match TcpListener::from_std(std_listener) {
            Ok(l) => l,
            Err(e) => {
                tracing::error!(error = %e, "Failed to convert std listener to tokio listener");
                return;
            }
        };
        let serve = axum::serve(listener, router).with_graceful_shutdown(async move {
            let _ = shutdown_rx.wait_for(|v| *v).await;
        });
        if let Err(e) = serve.await {
            tracing::error!(error = %e, "Embedded API server error");
        }
    });
}

#[cfg(not(mobile))]
fn is_headless_mode() -> bool {
    std::env::args().any(|a| a == "--headless")
        || std::env::var("ARCHIVEREADER_HEADLESS").is_ok_and(|v| v == "1" || v == "true")
}

#[cfg(not(mobile))]
pub fn run() {
    use std::net::SocketAddr;

    let paths = AppPaths::resolve();
    if let Err(e) = paths.ensure_dirs() {
        eprintln!("Failed to initialize portable data directory: {e}");
        std::process::exit(1);
    }
    init_logging(&paths);

    // Force Edge WebView2 to keep all profile/cache data inside <app>/data/webview
    std::env::set_var("WEBVIEW2_USER_DATA_FOLDER", &paths.webview_dir);

    let headless = is_headless_mode();
    let (shutdown_tx, shutdown_rx) = watch::channel(false);
    let state = match AppState::new(paths.clone(), shutdown_tx.clone()) {
        Ok(s) => s,
        Err(e) => {
            tracing::error!(error = %e, "Failed to initialize ArchiveReader state");
            eprintln!("Failed to initialize ArchiveReader state: {e}");
            std::process::exit(1);
        }
    };

    let router = build_router(state.clone());
    let host = std::env::var("HOST").unwrap_or_else(|_| "127.0.0.1".to_string());
    let port: u16 = std::env::var("PORT")
        .ok()
        .and_then(|p| p.parse().ok())
        .unwrap_or(if headless { 3001 } else { 0 });

    let bind_addr: SocketAddr = format!("{host}:{port}")
        .parse()
        .expect("Invalid HOST/PORT bind address");
    let std_listener = StdTcpListener::bind(bind_addr).expect("Failed to bind local HTTP server");
    std_listener
        .set_nonblocking(true)
        .expect("Failed to set listener nonblocking");
    let local_addr = std_listener.local_addr().expect("Failed to get local_addr");
    let server_url = format!("http://{local_addr}");

    if headless {
        println!("ArchiveReader API listening on {server_url}");
        tracing::info!(url = %server_url, "ArchiveReader headless API listening");
        let rt = tokio::runtime::Runtime::new().expect("Failed to create tokio runtime");
        let mut rx = shutdown_rx;
        rt.block_on(async move {
            let listener = TcpListener::from_std(std_listener)
                .expect("Failed to convert std listener to tokio listener");
            let serve = axum::serve(listener, router).with_graceful_shutdown(async move {
                let _ = rx.wait_for(|v| *v).await;
            });
            if let Err(e) = serve.await {
                tracing::error!(error = %e, "Server error");
                eprintln!("Server error: {e}");
                std::process::exit(1);
            }
        });
        state.user_db.checkpoint();
        return;
    }

    let webview_dir = paths.webview_dir.clone();
    let app_state_exit = state.clone();
    let app_result = tauri::Builder::default()
        .setup(move |app| {
            spawn_embedded_server(std_listener, router, shutdown_rx);
            let parsed_url: tauri::Url = server_url.parse()?;
            WebviewWindowBuilder::new(app, "main", WebviewUrl::External(parsed_url))
                .title("ArchiveReader")
                .inner_size(1280.0, 860.0)
                .min_inner_size(900.0, 600.0)
                .data_directory(webview_dir)
                .on_navigation(handle_navigation)
                .build()?;
            Ok(())
        })
        .build(tauri::generate_context!())
        .expect("error while building ArchiveReader");

    let shutdown_tx_run = shutdown_tx;
    app_result.run(move |_handle, event| {
        if let tauri::RunEvent::Exit = event {
            let _ = shutdown_tx_run.send(true);
            app_state_exit.user_db.checkpoint();
        }
    });
}

#[cfg(mobile)]
#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .setup(|app| {
            let app_data = app.path().app_data_dir()?;
            let paths = AppPaths::from_data_dir(app_data.join("data"));
            paths.ensure_dirs()?;
            init_logging(&paths);

            let (shutdown_tx, shutdown_rx) = watch::channel(false);
            let state = AppState::new(paths, shutdown_tx)
                .map_err(|e| std::io::Error::new(std::io::ErrorKind::Other, e))?;
            let router = build_router(state);

            let std_listener = StdTcpListener::bind("127.0.0.1:0")?;
            std_listener.set_nonblocking(true)?;
            let local_addr = std_listener.local_addr()?;
            let server_url = format!("http://{local_addr}");

            spawn_embedded_server(std_listener, router, shutdown_rx);

            let parsed_url: tauri::Url = server_url.parse()?;
            WebviewWindowBuilder::new(app, "main", WebviewUrl::External(parsed_url))
                .on_navigation(handle_navigation)
                .build()?;
            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("error while running ArchiveReader");
}
