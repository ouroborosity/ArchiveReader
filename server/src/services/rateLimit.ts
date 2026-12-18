export function sleep(ms: number): Promise<void> {
  return new Promise((resolve) => setTimeout(resolve, ms));
}

export async function fetchWithRetry(
  url: string,
  init?: RequestInit,
  opts: { retries?: number; baseDelayMs?: number; timeoutMs?: number } = {}
): Promise<Response> {
  const retries = opts.retries ?? 3;
  const baseDelayMs = opts.baseDelayMs ?? 1200;

  let lastErr: unknown;
  for (let attempt = 0; attempt <= retries; attempt++) {
    try {
      const attemptInit: RequestInit | undefined =
        opts.timeoutMs && !init?.signal
          ? { ...init, signal: AbortSignal.timeout(opts.timeoutMs) }
          : init;
      const res = await fetch(url, attemptInit);
      if (res.status === 429 || res.status === 502 || res.status === 503 || res.status === 504) {
        if (attempt < retries) {
          const retryAfter = res.headers.get('retry-after');
          const retrySec = retryAfter ? Number(retryAfter) : NaN;
          const waitMs =
            !Number.isNaN(retrySec) && retrySec > 0
              ? Math.min(30_000, retrySec * 1000)
              : baseDelayMs * Math.pow(2, attempt);
          await sleep(waitMs);
          continue;
        }
      }
      return res;
    } catch (err) {
      lastErr = err;
      if (attempt < retries) {
        await sleep(baseDelayMs * Math.pow(2, attempt));
        continue;
      }
    }
  }

  throw lastErr instanceof Error ? lastErr : new Error(`Request failed for ${url}`);
}

export function createSemaphore(maxConcurrent: number) {
  let active = 0;
  const queue: Array<() => void> = [];

  const acquire = () =>
    new Promise<void>((resolve) => {
      if (active < maxConcurrent) {
        active++;
        resolve();
      } else {
        queue.push(() => {
          active++;
          resolve();
        });
      }
    });

  const release = () => {
    active--;
    const next = queue.shift();
    if (next) next();
  };

  return {
    async run<T>(fn: () => Promise<T>): Promise<T> {
      await acquire();
      try {
        return await fn();
      } finally {
        release();
      }
    },
  };
}
