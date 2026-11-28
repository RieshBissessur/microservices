use super::*;

#[tokio::test]
async fn floor_holds_fast_work_until_elapsed() {
    let start = Instant::now();
    let output = with_floor(Duration::from_millis(80), async { 7 }).await;
    assert_eq!(output, 7);
    assert!(start.elapsed() >= Duration::from_millis(80));
}

#[tokio::test]
async fn floor_leaves_slow_work_uninterrupted() {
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
async fn hash_blocking_returns_work_output() {
    let slots = Arc::new(Semaphore::new(1));
    let output = hash_blocking(&slots, Duration::from_secs(1), || 5)
        .await
        .expect("slot is free");
    assert_eq!(output, 5);
}

#[tokio::test]
async fn hash_blocking_releases_slot_for_next_call() {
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

#[test]
fn millis_saturating_converts_whole_milliseconds() {
    assert_eq!(millis_saturating(Duration::from_millis(1500)), 1500);
}

#[test]
fn millis_saturating_clamps_values_beyond_u64() {
    assert_eq!(millis_saturating(Duration::MAX), u64::MAX);
}
