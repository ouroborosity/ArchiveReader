use reqwest::{Client, Response, StatusCode};
use std::time::Duration;
use tokio::sync::Semaphore;

pub struct RetryOptions {
    pub retries: usize,
    pub base_delay_ms: u64,
    pub timeout_ms: Option<u64>,
}

impl Default for RetryOptions {
    fn default() -> Self {
        Self {
            retries: 3,
            base_delay_ms: 1200,
            timeout_ms: None,
        }
    }
}

pub async fn fetch_with_retry<F>(
    client: &Client,
    url: &str,
    build_req: F,
    opts: RetryOptions,
) -> Result<Response, String>
where
    F: Fn(&Client, &str) -> reqwest::RequestBuilder,
{
    let mut last_err: Option<String> = None;

    for attempt in 0..=opts.retries {
        let mut req = build_req(client, url);
        if let Some(timeout_ms) = opts.timeout_ms {
            req = req.timeout(Duration::from_millis(timeout_ms));
        }
        match req.send().await {
            Ok(res) => {
                let status = res.status();
                if matches!(
                    status,
                    StatusCode::TOO_MANY_REQUESTS
                        | StatusCode::BAD_GATEWAY
                        | StatusCode::SERVICE_UNAVAILABLE
                        | StatusCode::GATEWAY_TIMEOUT
                ) && attempt < opts.retries
                {
                    let wait_ms = res
                        .headers()
                        .get("retry-after")
                        .and_then(|v| v.to_str().ok())
                        .and_then(|s| s.parse::<u64>().ok())
                        .filter(|&sec| sec > 0)
                        .map(|sec| (sec * 1000).min(30_000))
                        .unwrap_or_else(|| opts.base_delay_ms * (1u64 << attempt));
                    tokio::time::sleep(Duration::from_millis(wait_ms)).await;
                    continue;
                }
                return Ok(res);
            }
            Err(err) => {
                last_err = Some(err.to_string());
                if attempt < opts.retries {
                    let wait_ms = opts.base_delay_ms * (1u64 << attempt);
                    tokio::time::sleep(Duration::from_millis(wait_ms)).await;
                    continue;
                }
            }
        }
    }

    Err(last_err.unwrap_or_else(|| format!("Request failed for {url}")))
}

pub struct AsyncSemaphore {
    inner: Semaphore,
}

impl AsyncSemaphore {
    pub fn new(max_concurrent: usize) -> Self {
        Self {
            inner: Semaphore::new(max_concurrent.max(1)),
        }
    }

    pub async fn run<F, Fut, T>(&self, f: F) -> T
    where
        F: FnOnce() -> Fut,
        Fut: std::future::Future<Output = T>,
    {
        let _permit = self.inner.acquire().await.expect("semaphore closed");
        f().await
    }
}
