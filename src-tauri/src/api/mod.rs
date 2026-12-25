mod catalog;
mod middleware;
mod reader;
mod series;
mod settings;
mod static_files;

use crate::catalog_reader::CatalogReader;
use crate::catalog_updater::CatalogUpdater;
use crate::services::app_update::AppUpdateService;
use crate::services::cache::CacheManager;
use crate::services::iiif::IiifService;
use crate::user_db::UserDb;
use archive_core::paths::AppPaths;
use axum::middleware::from_fn;
use axum::routing::{delete, get, patch, post, put};
use axum::Router;
use reqwest::{redirect::Policy, Client};
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::watch;

#[derive(Clone)]
pub struct AppState {
    pub paths: AppPaths,
    pub user_db: Arc<UserDb>,
    pub catalog: Arc<CatalogReader>,
    pub updater: Arc<CatalogUpdater>,
    pub app_update: Arc<AppUpdateService>,
    pub cache: Arc<CacheManager>,
    pub iiif: Arc<IiifService>,
    pub http_client: Client,
    pub shutdown_tx: watch::Sender<bool>,
}

impl AppState {
    pub fn new(paths: AppPaths, shutdown_tx: watch::Sender<bool>) -> Result<Self, String> {
        paths.ensure_dirs().map_err(|e| e.to_string())?;
        let user_db = Arc::new(UserDb::open(&paths).map_err(|e| e.to_string())?);
        let catalog = Arc::new(CatalogReader::new(paths.clone()));
        let updater = Arc::new(CatalogUpdater::new());
        let app_update = Arc::new(AppUpdateService::new());
        let cache = Arc::new(CacheManager::new());
        let http_client = Client::builder()
            .redirect(Policy::limited(10))
            .connect_timeout(Duration::from_secs(10))
            .timeout(Duration::from_secs(30))
            .pool_max_idle_per_host(8)
            .tcp_keepalive(Duration::from_secs(30))
            .build()
            .unwrap_or_else(|_| Client::new());
        let iiif = Arc::new(IiifService::new(http_client.clone()));

        {
            let cache_bg = Arc::clone(&cache);
            let user_db_bg = Arc::clone(&user_db);
            let paths_bg = paths.clone();
            std::thread::spawn(move || {
                cache_bg.enforce_cache_limits(&user_db_bg, &paths_bg);
            });
        }

        Ok(Self {
            paths,
            user_db,
            catalog,
            updater,
            app_update,
            cache,
            iiif,
            http_client,
            shutdown_tx,
        })
    }
}

pub fn build_router(state: AppState) -> Router {
    Router::new()
        .route("/api/health", get(settings::health))
        .route("/api/featured", get(series::featured))
        .route("/api/filters", get(series::filters))
        .route(
            "/api/shelves",
            get(series::shelves_list).post(series::shelves_create),
        )
        .route("/api/shelves/{id}", delete(series::shelves_delete))
        .route("/api/search", get(series::search_all))
        .route("/api/series", get(series::series_list))
        .route(
            "/api/series/{id}",
            get(series::series_detail).patch(series::series_patch),
        )
        .route("/api/series/{id}/guide", get(series::series_guide))
        .route(
            "/api/series/{id}/wiki/search",
            get(series::series_wiki_search),
        )
        .route("/api/series/{id}/wiki", put(series::series_wiki_put))
        .route("/api/issues/{identifier}", patch(series::issue_patch))
        .route(
            "/api/settings",
            get(settings::settings_get).put(settings::settings_put),
        )
        .route(
            "/api/settings/cache/clear",
            post(settings::settings_cache_clear),
        )
        .route("/api/app/update", get(settings::app_update_get))
        .route("/api/app/update/check", post(settings::app_update_check))
        .route(
            "/api/app/update/install",
            post(settings::app_update_install),
        )
        .route("/api/app/open-url", post(settings::app_open_url))
        .route("/api/catalog/status", get(catalog::catalog_status))
        .route("/api/catalog/packs", get(catalog::catalog_packs_list))
        .route(
            "/api/catalog/packs/{id}/install",
            post(catalog::catalog_pack_install),
        )
        .route(
            "/api/catalog/packs/{id}",
            delete(catalog::catalog_pack_remove),
        )
        .route("/api/catalog/settings", put(catalog::catalog_settings_put))
        .route("/api/catalog/check", post(catalog::catalog_check))
        .route("/api/catalog/update", post(catalog::catalog_update))
        .route(
            "/api/catalog/reports",
            get(catalog::catalog_reports_list).post(catalog::catalog_reports_create),
        )
        .route(
            "/api/catalog/reports/flush",
            post(catalog::catalog_reports_flush),
        )
        .route(
            "/api/catalog/reports/{id}",
            delete(catalog::catalog_reports_delete),
        )
        .route("/api/reading/recent", get(reader::reading_recent))
        .route(
            "/api/reading/{identifier}",
            delete(reader::reading_delete_one),
        )
        .route("/api/reading", delete(reader::reading_clear_all))
        .route(
            "/api/reader/{identifier}/manifest",
            get(reader::reader_manifest),
        )
        .route(
            "/api/reader/{identifier}/page/{pageIndex}",
            get(reader::reader_page),
        )
        .route(
            "/api/reader/{identifier}/progress",
            put(reader::reader_progress_put),
        )
        .route("/api/img/{identifier}", get(reader::cover_image))
        .fallback(static_files::static_handler)
        .layer(from_fn(middleware::security_guard))
        .with_state(state)
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::body::Body;
    use axum::extract::Path;
    use axum::http::{Request, StatusCode};
    use axum::Json;
    use http_body_util::BodyExt;
    use serde_json::{json, Value};
    use tower::ServiceExt;

    fn test_state(paths: AppPaths) -> AppState {
        let (tx, _rx) = watch::channel(false);
        AppState::new(paths, tx).unwrap()
    }

    #[tokio::test]
    async fn axum_route_decodes_percent_2f_composite_identifier() {
        let app = Router::new().route(
            "/api/reader/{identifier}/manifest",
            get(|Path(identifier): Path<String>| async move {
                Json(json!({ "identifier": identifier }))
            }),
        );

        let req = Request::builder()
            .uri("/api/reader/OMNI197908%2FBest_of_OMNI_1_1980/manifest")
            .body(Body::empty())
            .unwrap();

        let res = app.oneshot(req).await.unwrap();
        assert_eq!(res.status(), StatusCode::OK);
        let bytes = res.into_body().collect().await.unwrap().to_bytes();
        let json: Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(json["identifier"], "OMNI197908/Best_of_OMNI_1_1980");
    }

    fn create_v3_pack_db(
        path: &std::path::Path,
        pack_id: &str,
        label: &str,
        categories_json: &str,
        default_installed: bool,
        sql_seed: &str,
    ) {
        let conn = rusqlite::Connection::open(path).unwrap();
        conn.execute_batch(archive_core::schema::CATALOG_PACK_TABLES_SQL)
            .unwrap();
        conn.execute_batch(archive_core::schema::CATALOG_PACK_FTS_SQL)
            .unwrap();
        conn.execute_batch(archive_core::schema::CATALOG_PACK_INDEXES_SQL)
            .unwrap();
        conn.execute_batch(sql_seed).unwrap();
        for (k, v) in [
            (
                archive_core::schema::SYNC_KEY_SCHEMA_VERSION,
                &archive_core::CATALOG_SCHEMA_VERSION.to_string() as &str,
            ),
            (archive_core::packs::SYNC_KEY_PACK_ID, pack_id),
            (archive_core::packs::SYNC_KEY_PACK_LABEL, label),
            (archive_core::packs::SYNC_KEY_PACK_DESCRIPTION, "Test pack"),
            (
                archive_core::packs::SYNC_KEY_PACK_DEFAULT_INSTALLED,
                if default_installed { "true" } else { "false" },
            ),
            (
                archive_core::packs::SYNC_KEY_PACK_CATEGORIES_JSON,
                categories_json,
            ),
        ] {
            conn.execute("INSERT INTO sync_state (key, value) VALUES (?, ?)", [k, v])
                .unwrap();
        }
        conn.execute_batch(
            "INSERT INTO series_fts(series_fts) VALUES('rebuild');
             INSERT INTO issues_fts(issues_fts) VALUES('rebuild');",
        )
        .unwrap();
    }

    #[tokio::test]
    async fn borrow_only_issue_short_circuits_manifest_and_page_with_403() {
        let base_dir = std::env::temp_dir().join(format!(
            "ar_api_restricted_{}_{}",
            std::process::id(),
            chrono::Utc::now().timestamp_nanos_opt().unwrap_or(0)
        ));
        let paths = AppPaths::from_data_dir(base_dir.clone());
        paths.ensure_dirs().unwrap();

        create_v3_pack_db(
            &paths.pack_db_path("magazines").unwrap(),
            "magazines",
            "Magazines",
            r#"["Computers & Tech","General"]"#,
            true,
            "INSERT INTO series (id, name, sort_name, content_type, categories, issue_count, updated_at)
             VALUES ('test-mag', 'Test Mag', 'test mag', 'magazines', 'General', 1, 0);
             INSERT INTO series_categories (series_id, category) VALUES ('test-mag', 'General');
             INSERT INTO issues (identifier, series_id, title, access_restricted, created_at)
             VALUES ('restricted-issue-1', 'test-mag', 'Test Mag #1', 1, 0);",
        );

        let state = test_state(paths);
        let app = build_router(state);

        let manifest_req = Request::builder()
            .uri("/api/reader/restricted-issue-1/manifest")
            .body(Body::empty())
            .unwrap();
        let manifest_res = app.clone().oneshot(manifest_req).await.unwrap();
        assert_eq!(manifest_res.status(), StatusCode::FORBIDDEN);
        let manifest_bytes = manifest_res.into_body().collect().await.unwrap().to_bytes();
        let manifest_json: Value = serde_json::from_slice(&manifest_bytes).unwrap();
        assert_eq!(manifest_json["accessRestricted"], true);
        assert_eq!(manifest_json["issue"]["identifier"], "restricted-issue-1");

        let page_req = Request::builder()
            .uri("/api/reader/restricted-issue-1/page/0")
            .body(Body::empty())
            .unwrap();
        let page_res = app.oneshot(page_req).await.unwrap();
        assert_eq!(page_res.status(), StatusCode::FORBIDDEN);
        let page_bytes = page_res.into_body().collect().await.unwrap().to_bytes();
        let page_json: Value = serde_json::from_slice(&page_bytes).unwrap();
        assert_eq!(page_json["accessRestricted"], true);

        let _ = std::fs::remove_dir_all(&base_dir);
    }

    #[tokio::test]
    async fn multi_pack_discovery_search_and_non_destructive_pack_removal() {
        let base_dir = std::env::temp_dir().join(format!(
            "ar_api_multipack_{}_{}",
            std::process::id(),
            chrono::Utc::now().timestamp_nanos_opt().unwrap_or(0)
        ));
        let paths = AppPaths::from_data_dir(base_dir.clone());
        paths.ensure_dirs().unwrap();

        create_v3_pack_db(
            &paths.pack_db_path("magazines").unwrap(),
            "magazines",
            "Magazines",
            r#"["Computers & Tech","General"]"#,
            true,
            "INSERT INTO series (id, name, sort_name, content_type, categories, tags, issue_count, updated_at)
             VALUES ('byte', 'Byte', 'byte', 'magazines', 'Computers & Tech', 'computers', 1, 0);
             INSERT INTO series_categories (series_id, category) VALUES ('byte', 'Computers & Tech');
             INSERT INTO series_tags (series_id, tag) VALUES ('byte', 'computers');
             INSERT INTO issues (identifier, series_id, title, tags, description, created_at)
             VALUES ('byte-1980', 'byte', 'Byte 1980', 'computers', 'Microcomputer review', 0);",
        );
        create_v3_pack_db(
            &paths.pack_db_path("pulps").unwrap(),
            "pulps",
            "Pulps",
            r#"["Science Fiction","General"]"#,
            false,
            "INSERT INTO series (id, name, sort_name, content_type, categories, tags, description, issue_count, updated_at)
             VALUES ('astounding', 'Astounding', 'astounding', 'pulps', 'Science Fiction', 'science fiction, short stories', 'Science fiction short story pulp', 1, 0);
             INSERT INTO series_categories (series_id, category) VALUES ('astounding', 'Science Fiction');
             INSERT INTO series_tags (series_id, tag) VALUES ('astounding', 'science fiction'), ('astounding', 'short stories');
             INSERT INTO issues (identifier, series_id, title, tags, description, created_at)
             VALUES ('astounding-1950', 'astounding', 'Astounding 1950', 'science fiction, short stories', 'Classic science fiction short story issue', 0);",
        );
        let _ = rusqlite::Connection::open(paths.staging_db_path()).unwrap();

        let state = test_state(paths);
        state
            .user_db
            .save_reading_progress("astounding-1950", 5, 20, None)
            .unwrap();
        let app = build_router(state.clone());

        let packs_res = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/api/catalog/packs")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(packs_res.status(), StatusCode::OK);
        let packs_json: Value =
            serde_json::from_slice(&packs_res.into_body().collect().await.unwrap().to_bytes())
                .unwrap();
        assert_eq!(packs_json["installed"].as_array().unwrap().len(), 2);

        let filters_res = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/api/filters?pack=pulps")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(filters_res.status(), StatusCode::OK);
        let filters_json: Value =
            serde_json::from_slice(&filters_res.into_body().collect().await.unwrap().to_bytes())
                .unwrap();
        assert_eq!(
            filters_json["categories"],
            json!(["Science Fiction", "General"])
        );

        let search_res = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/api/search?q=science%20fiction%20short%20story&pack=pulps")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(search_res.status(), StatusCode::OK);
        let search_json: Value =
            serde_json::from_slice(&search_res.into_body().collect().await.unwrap().to_bytes())
                .unwrap();
        assert_eq!(search_json["series"][0]["id"], "astounding");
        assert_eq!(search_json["totalCount"], 1);
        assert_eq!(search_json["hasMore"], false);
        assert_eq!(search_json["issues"][0]["identifier"], "astounding-1950");

        let del_res = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("DELETE")
                    .uri("/api/catalog/packs/pulps")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(del_res.status(), StatusCode::OK);

        let recent_res = app
            .oneshot(
                Request::builder()
                    .uri("/api/reading/recent")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        let recent_json: Value =
            serde_json::from_slice(&recent_res.into_body().collect().await.unwrap().to_bytes())
                .unwrap();
        assert_eq!(recent_json["recent"].as_array().unwrap().len(), 0);
        assert_eq!(recent_json["totalCount"], 0);
        assert!(state
            .user_db
            .get_reading_progress("astounding-1950")
            .is_some());

        let _ = std::fs::remove_dir_all(&base_dir);
    }

    #[tokio::test]
    async fn unknown_api_route_returns_404_and_cross_origin_mutation_is_rejected() {
        let base_dir = std::env::temp_dir().join(format!(
            "ar_api_sec_{}_{}",
            std::process::id(),
            chrono::Utc::now().timestamp_nanos_opt().unwrap_or(0)
        ));
        let paths = AppPaths::from_data_dir(base_dir.clone());
        let app = build_router(test_state(paths));

        let missing = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/api/does-not-exist")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(missing.status(), StatusCode::NOT_FOUND);

        let csrf = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/api/settings/cache/clear")
                    .header("origin", "https://evil.example")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(csrf.status(), StatusCode::FORBIDDEN);

        let bad_host = app
            .oneshot(
                Request::builder()
                    .uri("/api/health")
                    .header("host", "evil.example")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(bad_host.status(), StatusCode::FORBIDDEN);

        let _ = std::fs::remove_dir_all(&base_dir);
    }

    #[tokio::test]
    async fn catalog_reports_crud_mirrors_jsonl_and_validates_endpoint() {
        let base_dir = std::env::temp_dir().join(format!(
            "ar_api_reports_{}_{}",
            std::process::id(),
            chrono::Utc::now().timestamp_nanos_opt().unwrap_or(0)
        ));
        let paths = AppPaths::from_data_dir(base_dir.clone());
        paths.ensure_dirs().unwrap();
        create_v3_pack_db(
            &paths.pack_db_path("computers").unwrap(),
            "computers",
            "Computers & Tech",
            r#"["Computers & Tech","General"]"#,
            true,
            "INSERT INTO series (id, name, sort_name, content_type, categories, tags, issue_count, updated_at)
             VALUES ('wrong-mag', 'Wrong Mag', 'wrong mag', 'magazines', 'Computers & Tech', 'computers, art', 5, 0);
             INSERT INTO series_categories (series_id, category) VALUES ('wrong-mag', 'Computers & Tech');",
        );

        let app = build_router(test_state(paths.clone()));

        let create_res = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/api/catalog/reports")
                    .header("content-type", "application/json")
                    .body(Body::from(
                        r#"{"seriesId":"wrong-mag","reportedFromPack":"computers","suggestedPack":"arts-design","note":"Actually an art magazine"}"#,
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(create_res.status(), StatusCode::OK);
        let created: Value =
            serde_json::from_slice(&create_res.into_body().collect().await.unwrap().to_bytes())
                .unwrap();
        assert_eq!(created["report"]["seriesId"], "wrong-mag");
        assert_eq!(created["report"]["seriesName"], "Wrong Mag");
        assert_eq!(created["report"]["suggestedPack"], "arts-design");
        assert_eq!(created["report"]["status"], "pending");
        let report_id = created["report"]["id"].as_i64().unwrap();

        let jsonl = std::fs::read_to_string(paths.sorting_reports_jsonl_path()).unwrap();
        assert!(jsonl.contains("\"seriesId\":\"wrong-mag\""));

        let list_res = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/api/catalog/reports")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(list_res.status(), StatusCode::OK);
        let listed: Value =
            serde_json::from_slice(&list_res.into_body().collect().await.unwrap().to_bytes())
                .unwrap();
        assert_eq!(listed["pendingCount"], 1);
        assert_eq!(listed["reportedSeriesIds"], json!(["wrong-mag"]));

        let del_res = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("DELETE")
                    .uri(format!("/api/catalog/reports/{report_id}"))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(del_res.status(), StatusCode::OK);

        let bad_ep = app
            .oneshot(
                Request::builder()
                    .method("PUT")
                    .uri("/api/catalog/settings")
                    .header("content-type", "application/json")
                    .body(Body::from(
                        r#"{"reportEndpoint":"http://insecure.example/report"}"#,
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(bad_ep.status(), StatusCode::BAD_REQUEST);

        let _ = std::fs::remove_dir_all(&base_dir);
    }
}
