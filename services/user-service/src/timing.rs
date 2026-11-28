//! Response timing and hashing capacity for the auth endpoints.

use std::future::Future;
use std::sync::Arc;
use std::time::{Duration, Instant};

use tokio::sync::Semaphore;
use warp::{reject, Rejection};

use crate::models::{Busy, CustomRejection};

/// Run `work`, then wait until at least `floor` has elapsed since it started.
/// Work slower than `floor` is not interrupted; it is logged so the floor can be raised.
pub async fn with_floor<T>(floor: Duration, work: impl Future<Output = T>) -> T {
    if floor.is_zero() {
        return work.await;
    }
    let start = Instant::now();
    let output = work.await;
    let elapsed = start.elapsed();
    match floor.checked_sub(elapsed) {
        Some(remaining) => tokio::time::sleep(remaining).await,
        None => tracing::warn!(
            elapsed_ms = millis_saturating(elapsed),
            floor_ms = millis_saturating(floor),
            "auth request exceeded response floor; raise AUTH_RESPONSE_FLOOR_MS"
        ),
    }
    output
}

fn millis_saturating(duration: Duration) -> u64 {
    u64::try_from(duration.as_millis()).unwrap_or(u64::MAX)
}

/// Run CPU-bound hashing off the async runtime, behind a concurrency cap.
/// If no slot frees within `wait`, the call fails with [`Busy`].
///
/// # Errors
///
/// Returns an error if the operation fails. See the error type for details.
pub async fn hash_blocking<T, F>(
    slots: &Arc<Semaphore>,
    wait: Duration,
    work: F,
) -> Result<T, Rejection>
where
    F: FnOnce() -> T + Send + 'static,
    T: Send + 'static,
{
    let _permit = tokio::time::timeout(wait, slots.clone().acquire_owned())
        .await
        .map_err(|_| reject::custom(Busy))?
        .map_err(|_| reject::custom(Busy))?;

    tokio::task::spawn_blocking(work).await.map_err(|err| {
        tracing::error!(error = %err, "hashing task failed");
        reject::custom(CustomRejection("Internal Error01".to_string()))
    })
}

#[cfg(test)]
mod tests;
