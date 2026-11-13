use std::sync::Barrier;

use super::*;

#[test]
fn accepted_cancellation_prevents_commit_and_commit_rejects_cancellation() {
    let cancelled = TaskControl::default();
    assert!(cancelled.cancel());
    assert_eq!(cancelled.begin_commit().unwrap_err().code, ErrorCode::Cancelled);
    assert!(!cancelled.cancel());

    let committing = TaskControl::default();
    committing.begin_commit().unwrap();
    assert!(!committing.cancel());
    assert!(!committing.is_cancelled());
    assert_eq!(committing.begin_commit().unwrap_err().code, ErrorCode::TaskState);
}

#[test]
fn cancellation_commit_race_has_exactly_one_winner() {
    for _ in 0..32 {
        let control = Arc::new(TaskControl::default());
        let barrier = Arc::new(Barrier::new(2));
        let cancelling = Arc::clone(&control);
        let start = Arc::clone(&barrier);
        let thread = std::thread::spawn(move || {
            start.wait();
            cancelling.cancel()
        });
        barrier.wait();
        let committed = control.begin_commit().is_ok();
        let cancelled = thread.join().unwrap();
        assert_ne!(committed, cancelled);
        assert_eq!(control.is_cancelled(), cancelled);
    }
}

#[tokio::test]
async fn only_exact_ack_releases_waiter_and_fast_ack_is_retained() {
    let control = TaskControl::default();
    let receiver = control.expect_acknowledgement(1).unwrap();
    assert_eq!(control.acknowledge(2).unwrap_err().code, ErrorCode::TaskState);
    assert_eq!(control.expect_acknowledgement(2).unwrap_err().code, ErrorCode::TaskState);
    control.acknowledge(1).unwrap();
    control.wait_for_acknowledgement(receiver).await.unwrap();
    assert_eq!(control.acknowledge(1).unwrap_err().code, ErrorCode::TaskState);
    let receiver = control.expect_acknowledgement(2).unwrap();
    control.acknowledge(2).unwrap();
    control.wait_for_acknowledgement(receiver).await.unwrap();
}

#[tokio::test]
async fn cancellation_interrupts_ack_and_unready_operation_without_lost_notification() {
    let control = TaskControl::default();
    let receiver = control.expect_acknowledgement(1).unwrap();
    assert!(control.cancel());
    assert_eq!(
        control.wait_for_acknowledgement(receiver).await.unwrap_err().code,
        ErrorCode::Cancelled
    );
    assert_eq!(
        control
            .cancellable(std::future::pending::<AppResult<()>>())
            .await
            .unwrap_err().code,
        ErrorCode::Cancelled
    );
}

#[tokio::test]
async fn dropped_task_future_removes_registry_entry() {
    let registry = TaskRegistry::default();
    let (guard, _control) = registry.register().unwrap();
    let task_id = guard.task_id.clone();
    let (started, ready) = oneshot::channel();
    let task = tokio::spawn(async move {
        let _guard = guard;
        started.send(()).unwrap();
        std::future::pending::<()>().await;
    });
    ready.await.unwrap();
    assert!(registry.control(&task_id).unwrap().is_some());
    task.abort();
    let _ = task.await;
    assert!(registry.control(&task_id).unwrap().is_none());
}

#[test]
fn panic_unwind_removes_registry_entry() {
    let registry = TaskRegistry::default();
    let (guard, _control) = registry.register().unwrap();
    let task_id = guard.task_id.clone();
    assert!(std::panic::catch_unwind(move || {
        let _guard = guard;
        panic!("task failed");
    })
    .is_err());
    assert!(registry.control(&task_id).unwrap().is_none());
}
