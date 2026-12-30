//! Downloads with a file cache.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};
use std::time::Duration;

use anyhow::{Context, Result, anyhow, ensure};
use sha2::{Digest, Sha256};
use ureq::tls::{TlsConfig, TlsProvider};

const MAX_BYTES: u64 = 200 << 20;

pub fn sha256_hex(bytes: &[u8]) -> String {
    Sha256::digest(bytes).iter().map(|b| format!("{b:02x}")).collect()
}

pub fn agent() -> ureq::Agent {
    let tls = TlsConfig::builder().provider(TlsProvider::NativeTls).build();
    ureq::Agent::config_builder()
        .tls_config(tls)
        .timeout_global(Some(Duration::from_secs(60)))
        .http_status_as_error(false) // `send` looks at the status and its headers.
        .user_agent(concat!("atlas-build/", env!("CARGO_PKG_VERSION")))
        .build()
        .into()
}

fn cache_file(url: &str, cache: &Path) -> PathBuf {
    cache.join(&sha256_hex(url.as_bytes())[..24])
}

/// Returns the cached copy if there is one, otherwise downloads it, trying up to three times.
/// Suits addresses whose content never changes.
pub fn cached_get(url: &str, sha256: Option<&str>, cache: &Path) -> Result<Vec<u8>> {
    let file = cache_file(url, cache);
    let kept = std::fs::read(&file).ok();
    let is_new = kept.is_none();
    let bytes = kept.map_or_else(|| get(url), Ok)?;
    if let Some(expected) = sha256 {
        let found = sha256_hex(&bytes);
        ensure!(found == expected, "checksum mismatch for {url}: expected {expected}, got {found}");
    }
    if is_new {
        std::fs::create_dir_all(cache)?;
        std::fs::write(&file, &bytes)?;
    }
    Ok(bytes)
}

const ATTEMPTS: u32 = 6;

pub fn get(url: &str) -> Result<Vec<u8>> {
    send(|| agent().get(url).call()).with_context(|| format!("downloading {url}"))
}

/// Sends a request, up to six times over about three minutes. Servers that ask for a pause get it.
pub fn send(
    mut request: impl FnMut() -> Result<ureq::http::Response<ureq::Body>, ureq::Error>,
) -> Result<Vec<u8>> {
    let mut wait = Duration::from_secs(2);
    let mut attempt = 0;
    loop {
        attempt += 1;
        let (error, pause) = match request() {
            Ok(mut reply) if reply.status().is_success() => {
                match reply.body_mut().with_config().limit(MAX_BYTES).read_to_vec() {
                    Ok(bytes) => return Ok(bytes),
                    Err(error) => (anyhow::Error::from(error), wait),
                }
            }
            Ok(reply) => {
                let status = reply.status();
                let error = anyhow!("the server answered {status}");
                // Other refusals will not change by asking again.
                ensure!(status.as_u16() == 429 || status.is_server_error(), error);
                let asked = reply.headers().get("retry-after");
                let asked = asked.and_then(|v| v.to_str().ok()?.parse().ok());
                (error, asked.map_or(wait, |s: u64| Duration::from_secs(s.min(120))))
            }
            Err(error) => (error.into(), wait),
        };
        if attempt == ATTEMPTS {
            return Err(error);
        }
        std::thread::sleep(pause);
        wait = (wait * 3).min(Duration::from_secs(90));
    }
}

/// Keeps the result of a changing source for a day, which spares it repeated builds.
pub fn daily(key: &str, cache: &Path, fetch: impl FnOnce() -> Result<Vec<u8>>) -> Result<Vec<u8>> {
    let file = cache_file(key, cache);
    let age =
        std::fs::metadata(&file).and_then(|m| m.modified()).ok().and_then(|t| t.elapsed().ok());
    if age.is_some_and(|a| a < Duration::from_secs(86_400)) {
        return Ok(std::fs::read(&file)?);
    }
    let bytes = fetch()?;
    std::fs::create_dir_all(cache)?;
    std::fs::write(&file, &bytes)?;
    Ok(bytes)
}

/// Keeps the result of a source that never changes. `fetch` must check it, as only what it returns is kept.
pub fn kept(key: &str, cache: &Path, fetch: impl FnOnce() -> Result<Vec<u8>>) -> Result<Vec<u8>> {
    let file = cache_file(key, cache);
    if let Ok(bytes) = std::fs::read(&file) {
        return Ok(bytes);
    }
    let bytes = fetch()?;
    std::fs::create_dir_all(cache)?;
    // In one step, so that nothing is left half written.
    let part = file.with_extension("part");
    std::fs::write(&part, &bytes)?;
    std::fs::rename(&part, &file)?;
    Ok(bytes)
}

/// Runs `f` over the items on a few threads, keeping their order.
pub fn parallel<T: Sync, R: Send>(
    items: &[T],
    threads: usize,
    f: impl Fn(&T) -> Result<R> + Sync,
) -> Result<Vec<R>> {
    let next = AtomicUsize::new(0);
    // Each takes the next item when it is free, as some take far longer than others.
    let work = || {
        let mut done = Vec::new();
        loop {
            let i = next.fetch_add(1, Relaxed);
            let Some(item) = items.get(i) else { return done };
            let result = f(item);
            let failed = result.is_err();
            done.push((i, result));
            if failed {
                // Nobody needs the rest.
                next.store(items.len(), Relaxed);
            }
        }
    };
    let mut done = std::thread::scope(|scope| {
        let threads: Vec<_> = (0..threads.max(1)).map(|_| scope.spawn(work)).collect();
        let mut done = Vec::new();
        for t in threads {
            done.extend(t.join().map_err(|_| anyhow::anyhow!("a thread panicked"))?);
        }
        anyhow::Ok(done)
    })?;
    done.sort_by_key(|(i, _)| *i);
    done.into_iter().map(|(_, result)| result).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_kept_file_is_not_written_again() {
        let cache = tempfile::tempdir().unwrap();
        let file = cache_file("https://example.org/a", cache.path());
        std::fs::write(&file, b"abc").unwrap();
        let mut only_read = std::fs::metadata(&file).unwrap().permissions();
        only_read.set_readonly(true);
        std::fs::set_permissions(&file, only_read).unwrap();
        // Another build may be reading it.
        assert_eq!(cached_get("https://example.org/a", None, cache.path()).unwrap(), b"abc");
    }

    #[test]
    fn work_in_parallel_keeps_its_order_and_errors() {
        let items: Vec<u64> = (0..20).collect();
        let slow_first = |n: &u64| {
            std::thread::sleep(Duration::from_millis(20 - n));
            Ok(n * 2)
        };
        let doubled: Vec<u64> = items.iter().map(|n| n * 2).collect();
        assert_eq!(parallel(&items, 4, slow_first).unwrap(), doubled);
        let fails = |n: &u64| if *n == 7 { Err(anyhow!("seven")) } else { Ok(*n) };
        assert_eq!(parallel(&items, 4, fails).unwrap_err().to_string(), "seven");
        assert!(parallel(&[], 4, slow_first).unwrap().is_empty());
    }

    #[test]
    fn what_fails_is_not_kept() {
        let dir = tempfile::tempdir().unwrap();
        assert!(kept("query", dir.path(), || Err(anyhow!("busy"))).is_err());
        assert_eq!(kept("query", dir.path(), || Ok(b"good".to_vec())).unwrap(), b"good");
        assert_eq!(kept("query", dir.path(), || Err(anyhow!("asked again"))).unwrap(), b"good");
    }

    #[test]
    fn rejects_wrong_checksum() {
        let dir = tempfile::tempdir().unwrap();
        let url = "https://example.invalid/x";
        std::fs::write(cache_file(url, dir.path()), b"tampered").unwrap();
        let good = sha256_hex(b"tampered");
        assert_eq!(cached_get(url, Some(&good), dir.path()).unwrap(), b"tampered");
        let err = cached_get(url, Some(&sha256_hex(b"original")), dir.path()).unwrap_err();
        assert!(err.to_string().contains("checksum mismatch"));
    }

    /// Serves the given answers, one connection each, and tells how many were used.
    fn server(answers: Vec<&'static str>) -> (String, std::thread::JoinHandle<usize>) {
        use std::io::{Read, Write};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/", listener.local_addr().unwrap());
        let served = std::thread::spawn(move || {
            let count = answers.len();
            for answer in answers {
                let (mut stream, _) = listener.accept().unwrap();
                let _ = stream.read(&mut [0; 4096]);
                let _ = stream.write_all(answer.as_bytes());
            }
            count
        });
        (url, served)
    }

    #[test]
    fn waits_when_a_server_asks_for_it() {
        let (url, served) = server(vec![
            "HTTP/1.1 429 Slow\r\nretry-after: 1\r\ncontent-length: 0\r\nconnection: close\r\n\r\n",
            "HTTP/1.1 200 OK\r\ncontent-length: 2\r\nconnection: close\r\n\r\nok",
        ]);
        let started = std::time::Instant::now();
        assert_eq!(get(&url).unwrap(), b"ok");
        assert!((1000..1900).contains(&started.elapsed().as_millis()), "{:?}", started.elapsed());
        assert_eq!(served.join().unwrap(), 2);
    }

    #[test]
    fn a_missing_page_is_an_error_at_once() {
        let (url, _) =
            server(vec!["HTTP/1.1 404 No\r\ncontent-length: 0\r\nconnection: close\r\n\r\n"]);
        assert!(format!("{:#}", get(&url).unwrap_err()).contains("404"));
    }
}
