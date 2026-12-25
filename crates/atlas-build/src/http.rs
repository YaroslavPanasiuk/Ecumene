//! Downloads with a file cache.

use std::path::{Path, PathBuf};
use std::time::Duration;

use anyhow::{Context, Result, ensure};
use sha2::{Digest, Sha256};

const MAX_BYTES: u64 = 200 << 20;

pub fn sha256_hex(bytes: &[u8]) -> String {
    Sha256::digest(bytes).iter().map(|b| format!("{b:02x}")).collect()
}

pub fn agent() -> ureq::Agent {
    ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(60)))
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
    let bytes = match std::fs::read(&file) {
        Ok(bytes) => bytes,
        Err(_) => get(url)?,
    };
    if let Some(expected) = sha256 {
        let found = sha256_hex(&bytes);
        ensure!(found == expected, "checksum mismatch for {url}: expected {expected}, got {found}");
    }
    std::fs::create_dir_all(cache)?;
    std::fs::write(&file, &bytes)?;
    Ok(bytes)
}

pub fn get(url: &str) -> Result<Vec<u8>> {
    retry(|| {
        Ok(agent().get(url).call()?.body_mut().with_config().limit(MAX_BYTES).read_to_vec()?)
    })
    .with_context(|| format!("downloading {url}"))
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

/// Runs `f` over the items on a few threads, keeping their order.
pub fn parallel<T: Sync, R: Send>(
    items: &[T],
    threads: usize,
    f: impl Fn(&T) -> Result<R> + Sync,
) -> Result<Vec<R>> {
    let size = items.len().div_ceil(threads).max(1);
    std::thread::scope(|scope| {
        let work: Vec<_> = items
            .chunks(size)
            .map(|chunk| scope.spawn(|| chunk.iter().map(&f).collect::<Result<Vec<R>>>()))
            .collect();
        let mut out = Vec::new();
        for w in work {
            out.extend(w.join().map_err(|_| anyhow::anyhow!("a download thread panicked"))??);
        }
        Ok(out)
    })
}

pub fn retry<T>(mut f: impl FnMut() -> Result<T>) -> Result<T> {
    let mut wait = Duration::from_secs(2);
    for _ in 0..2 {
        match f() {
            Ok(v) => return Ok(v),
            Err(_) => std::thread::sleep(wait),
        }
        wait *= 4;
    }
    f()
}

#[cfg(test)]
mod tests {
    use super::*;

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
}
