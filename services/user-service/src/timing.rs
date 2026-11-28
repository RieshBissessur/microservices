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
            elapsed_ms = elapsed.as_millis() as u64,
            floor_ms = floor.as_millis() as u64,
            "auth request exceeded response floor; raise AUTH_RESPONSE_FLOOR_MS"
        ),
    }
    output
}

/// Run CPU-bound hashing off the async runtime, behind a concurrency cap.
/// If no slot frees within `wait`, the call fails with [`Busy`].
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
mod tests {
    use super::*;

    #[tokio::test]
    async fn floor_holds_fast_work_until_it_has_elapsed() {
        let start = Instant::now();
        let output = with_floor(Duration::from_millis(80), async { 7 }).await;
        assert_eq!(output, 7);
        assert!(start.elapsed() >= Duration::from_millis(80));
    }

    #[tokio::test]
    async fn floor_does_not_cut_slow_work_short() {
        let start = Instant::now();
        let output = with_floor(Duration::from_millis(10), async {
            tokio::time::sleep(Duration::from_millis(60)).await;
            "slow"
        })
        .await;
        assert_eq!(output, "slow");
        assert!(start.elapsed() >= Duration::from_millis(60));
    }

    #[tokio::test]
    async fn zero_floor_adds_no_delay() {
        let start = Instant::now();
        with_floor(Duration::ZERO, async {}).await;
        assert!(start.elapsed() < Duration::from_millis(50));
    }

    #[tokio::test]
    async fn hash_blocking_returns_the_work_output() {
        let slots = Arc::new(Semaphore::new(1));
        let output = hash_blocking(&slots, Duration::from_secs(1), || 5)
            .await
            .expect("slot is free");
        assert_eq!(output, 5);
    }

    #[tokio::test]
    async fn hash_blocking_releases_its_slot() {
        let slots = Arc::new(Semaphore::new(1));
        for _ in 0..3 {
            hash_blocking(&slots, Duration::from_secs(1), || ())
                .await
                .expect("each call must release the single slot");
        }
    }

    #[tokio::test]
    async fn hash_blocking_refuses_when_no_slot_frees_in_time() {
        let slots = Arc::new(Semaphore::new(0));
        let refused = hash_blocking(&slots, Duration::from_millis(20), || 1)
            .await
            .expect_err("no permits, so the call must be refused");
        assert!(refused.find::<Busy>().is_some());
    }
}
