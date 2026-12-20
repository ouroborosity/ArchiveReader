use reqwest::{Client, Response, StatusCode};
use std::time::Duration;
use tokio::sync::Semaphore;

pub struct RetryOptions {
    pub retries: usize,
    pub base_delay_ms: u64,
    pub timeout_ms: Option<u64>,
    /// Optional cap on how long we are willing to sleep between retries (especially `Retry-After`).
    /// If the server asks to wait longer than this cap, return the response immediately so the caller fails fast.
    pub max_retry_wait_ms: Option<u64>,
}

impl Default for RetryOptions {
    fn default() -> Self {
        Self {
            retries: 3,
            base_delay_ms: 1200,
            timeout_ms: None,
            max_retry_wait_ms: None,
        }
    }
}

fn is_retryable_status(status: StatusCode) -> bool {
    matches!(
        status,
        StatusCode::TOO_MANY_REQUESTS
            | StatusCode::BAD_GATEWAY
            | StatusCode::SERVICE_UNAVAILABLE
            | StatusCode::GATEWAY_TIMEOUT
    )
}

fn retry_wait_from_response(res: &Response, base_delay_ms: u64, attempt: usize) -> u64 {
    res.headers()
        .get("retry-after")
        .and_then(|v| v.to_str().ok())
        .and_then(|s| s.parse::<u64>().ok())
        .filter(|&sec| sec > 0)
        .map(|sec| (sec * 1000).min(30_000))
        .unwrap_or_else(|| base_delay_ms * (1u64 << attempt))
}

async fn fetch_with_retry_inner<F>(
    client: &Client,
    url: &str,
    build_req: F,
    semaphore: Option<&AsyncSemaphore>,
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

        // Acquire the semaphore permit only for the network request itself,
        // releasing it before any retry backoff sleep.
        let send_res = match semaphore {
            Some(sem) => sem.run(|| req.send()).await,
            None => req.send().await,
        };

        match send_res {
            Ok(res) => {
                if is_retryable_status(res.status()) && attempt < opts.retries {
                    let wait_ms = retry_wait_from_response(&res, opts.base_delay_ms, attempt);
                    if opts
                        .max_retry_wait_ms
                        .is_some_and(|cap| wait_ms > cap)
                    {
                        return Ok(res);
                    }
                    drop(res);
                    tokio::time::sleep(Duration::from_millis(wait_ms)).await;
                    continue;
                }
                return Ok(res);
            }
            Err(err) => {
                last_err = Some(err.to_string());
                if attempt < opts.retries {
                    let wait_ms = opts.base_delay_ms * (1u64 << attempt);
                    let wait_ms = match opts.max_retry_wait_ms {
                        Some(cap) => wait_ms.min(cap),
                        None => wait_ms,
                    };
                    tokio::time::sleep(Duration::from_millis(wait_ms)).await;
                    continue;
                }
            }
        }
    }

    Err(last_err.unwrap_or_else(|| format!("Request failed for {url}")))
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
    fetch_with_retry_inner(client, url, build_req, None, opts).await
}

/// Like `fetch_with_retry`, but bounds concurrent in-flight attempts with `semaphore`
/// while releasing the permit during retry backoff sleeps.
pub async fn fetch_with_retry_limited<F>(
    client: &Client,
    url: &str,
    build_req: F,
    semaphore: &AsyncSemaphore,
    opts: RetryOptions,
) -> Result<Response, String>
where
    F: Fn(&Client, &str) -> reqwest::RequestBuilder,
{
    fetch_with_retry_inner(client, url, build_req, Some(semaphore), opts).await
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
