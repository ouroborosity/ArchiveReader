use reqwest::{Client, Response, StatusCode};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tokio::sync::Semaphore;

static JITTER_COUNTER: AtomicU64 = AtomicU64::new(0);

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

/// Apply ±25% deterministic-ish pseudo-random jitter to avoid synchronized retry storms.
fn apply_jitter(delay_ms: u64) -> u64 {
    if delay_ms <= 4 {
        return delay_ms;
    }
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.subsec_nanos() as u64)
        .unwrap_or(0);
    let seq = JITTER_COUNTER.fetch_add(1, Ordering::Relaxed);
    // SplitMix64 finalizer for well-distributed entropy across concurrent callers.
    let mut x = nanos ^ seq.wrapping_mul(0x9E37_79B9_7F4A_7C15);
    x = (x ^ (x >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    x ^= x >> 31;
    // Scale to [75%, 125%].
    let pct = 75 + (x % 51);
    delay_ms.saturating_mul(pct) / 100
}

fn compute_backoff_ms(base_delay_ms: u64, attempt: usize) -> u64 {
    let shift = (attempt.min(10)) as u32;
    let multiplier = 1u64.checked_shl(shift).unwrap_or(1024);
    apply_jitter(base_delay_ms.saturating_mul(multiplier))
}

fn parse_retry_after_header(value: &str) -> Option<u64> {
    let trimmed = value.trim();
    if let Ok(sec) = trimmed.parse::<u64>() {
        if sec > 0 {
            return Some(sec.saturating_mul(1000).min(30_000));
        }
        return None;
    }
    // Lightweight IMF-fixdate parser (e.g., "Wed, 21 Oct 2015 07:28:00 GMT") without adding httpdate crate.
    let parts: Vec<&str> = trimmed.split_whitespace().collect();
    if parts.len() == 6 && parts[5].eq_ignore_ascii_case("GMT") {
        let day: i64 = parts[1].parse().ok()?;
        let month: i64 = match parts[2] {
            "Jan" => 1,
            "Feb" => 2,
            "Mar" => 3,
            "Apr" => 4,
            "May" => 5,
            "Jun" => 6,
            "Jul" => 7,
            "Aug" => 8,
            "Sep" => 9,
            "Oct" => 10,
            "Nov" => 11,
            "Dec" => 12,
            _ => return None,
        };
        let year: i64 = parts[3].parse().ok()?;
        let mut t = parts[4].split(':');
        let hour: i64 = t.next()?.parse().ok()?;
        let min: i64 = t.next()?.parse().ok()?;
        let sec: i64 = t.next()?.parse().ok()?;
        if !(1..=31).contains(&day) || hour > 23 || min > 59 || sec > 60 {
            return None;
        }
        // Howard Hinnant's civil-from-days inverse for UTC unix seconds.
        let y = if month <= 2 { year - 1 } else { year };
        let era = if y >= 0 { y } else { y - 399 } / 400;
        let yoe = y - era * 400;
        let m = if month > 2 { month - 3 } else { month + 9 };
        let doy = (153 * m + 2) / 5 + day - 1;
        let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
        let days = era * 146_097 + doe - 719_468;
        let target_secs = days * 86_400 + hour * 3600 + min * 60 + sec;
        let now_secs = SystemTime::now().duration_since(UNIX_EPOCH).ok()?.as_secs() as i64;
        let delta = target_secs - now_secs;
        if delta > 0 {
            return Some((delta as u64).saturating_mul(1000).min(30_000));
        }
    }
    None
}

fn retry_wait_from_response(res: &Response, base_delay_ms: u64, attempt: usize) -> u64 {
    res.headers()
        .get("retry-after")
        .and_then(|v| v.to_str().ok())
        .and_then(parse_retry_after_header)
        .unwrap_or_else(|| compute_backoff_ms(base_delay_ms, attempt))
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
                    if opts.max_retry_wait_ms.is_some_and(|cap| wait_ms > cap) {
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
                    let wait_ms = compute_backoff_ms(opts.base_delay_ms, attempt);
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_retry_after_handles_huge_seconds_and_zero() {
        assert_eq!(parse_retry_after_header("5"), Some(5_000));
        assert_eq!(parse_retry_after_header("999999999999999999"), Some(30_000));
        assert_eq!(parse_retry_after_header("0"), None);
        assert_eq!(parse_retry_after_header("not-a-date"), None);
    }

    #[test]
    fn compute_backoff_is_bounded_and_within_jitter_range() {
        for attempt in [0, 1, 5, 63, 100] {
            let ms = compute_backoff_ms(1000, attempt);
            let exp = 1000u64.saturating_mul(1u64 << attempt.min(10));
            let min = exp.saturating_mul(75) / 100;
            let max = exp.saturating_mul(125) / 100;
            assert!(
                ms >= min && ms <= max,
                "attempt={attempt} ms={ms} not in [{min}, {max}]"
            );
        }
    }
}
