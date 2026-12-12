//! Pure quota arithmetic, separate from the real-file pressure regressions.
use super::*;

#[test]
fn default_offline_backlog_can_still_pay_to_checkpoint_every_item() {
    let quota = super::super::engine::MEMBER_OUTBOX_DEFAULT_QUOTA;
    assert_eq!(quota.max_pending, 512);
    let mut head = HeadData::initial();
    head.next_ordinal = quota.max_pending;
    // Model a populated outbox as well as its outstanding checkpoint debt.
    head.live_bytes = 64 * 1024 * 1024;
    head.live_objects = 32_768;
    let (bytes, objects) = checkpoint_commitment_data(&head);
    assert!(bytes.unwrap() <= quota.max_live_bytes);
    assert!(objects.unwrap() <= quota.max_live_objects);
    head.live_bytes = quota.max_live_bytes;
    assert!(checkpoint_commitment_data(&head).0.unwrap() > quota.max_live_bytes);
}

#[test]
fn checkpoint_reserve_covers_growth_and_refuses_arithmetic_exhaustion() {
    let mut before = HeadData::initial();
    before.next_ordinal = 3;
    before.live_bytes = 100;
    before.live_objects = 5;
    let original = checkpoint_commitment_data(&before);
    let mut after = before.clone();
    after.front = 1;
    after.live_bytes += MAX_NODE_OUTPUT_BYTES as u64;
    after.live_objects += MAX_NODE_OUTPUTS as u64;
    assert_eq!(checkpoint_commitment_data(&after), original);
    after.next_ordinal = u64::MAX;
    assert_eq!(checkpoint_commitment_data(&after), (None, None));
    after.next_ordinal = 1;
    after.front = 0;
    after.live_bytes = u64::MAX;
    after.live_objects = u64::MAX;
    assert_eq!(checkpoint_commitment_data(&after), (None, None));
}
