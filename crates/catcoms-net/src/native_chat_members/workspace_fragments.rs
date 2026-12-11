//! Gossipsub signs the publisher, blinded topic, and each fragment including
//! its full ciphertext digest, total length and position. Only the elected
//! founder transport can start the one bounded assembly. The original MLS
//! recipient opens and verifies the signed application change after assembly.
use super::*;

/// Leave room for libp2p's signed envelope within the existing 64 KiB RPC.
pub(super) const PAYLOAD: usize = 32 * 1024;
pub(super) const MAGIC: &[u8; 8] = b"MWKFRG01";
const HEADER: usize = 8 + 32 + 4 + 1;

pub(super) fn encode(hash: &[u8; 32], total: usize, index: usize, part: &[u8]) -> Vec<u8> {
    let mut frame = Vec::with_capacity(HEADER + part.len());
    frame.extend_from_slice(MAGIC);
    frame.extend_from_slice(hash);
    frame.extend_from_slice(&(total as u32).to_be_bytes());
    frame.push(index as u8);
    frame.extend_from_slice(part);
    frame
}

struct Chunk<'a> {
    hash: [u8; 32],
    total: usize,
    index: usize,
    part: &'a [u8],
}
impl<'a> Chunk<'a> {
    fn parse(bytes: &'a [u8], maximum: usize) -> Option<Self> {
        if !bytes.starts_with(MAGIC) || bytes.len() <= HEADER {
            return None;
        }
        let hash = bytes[8..40].try_into().ok()?;
        let total = u32::from_be_bytes(bytes[40..44].try_into().ok()?) as usize;
        let index = bytes[44] as usize;
        let part = &bytes[HEADER..];
        if !(PAYLOAD + 1..=maximum.min(MAX_PUBLISH_ONCE_BYTES)).contains(&total)
            || index >= total.div_ceil(PAYLOAD)
            || part.len() != (total - index * PAYLOAD).min(PAYLOAD)
        {
            return None;
        }
        Some(Self {
            hash,
            total,
            index,
            part,
        })
    }
}
pub(super) struct Partial {
    hash: [u8; 32],
    data: Vec<u8>,
    seen: u32,
    carrier: ConnectionLease,
    grant: Option<Arc<dyn RequestAuthority>>,
    expires: u64,
    credit: Arc<event_dispatch::Credit>,
}
impl Partial {
    pub(super) fn live(&self, now: u64) -> bool {
        now < self.expires
            && self.carrier.is_live()
            && self.grant.as_ref().is_none_or(|grant| grant.authorized())
    }
}
pub(super) fn accept(
    pending: &mut Option<Partial>,
    mut frame: NativeChatMemberFrame,
    maximum: usize,
) -> Option<NativeChatMemberFrame> {
    let chunk = Chunk::parse(&frame.data, maximum)?;
    if !frame.observation.is_current_cached() {
        return None;
    }
    let carrier = &frame.observation.carrier;
    if !pending.as_ref().is_some_and(|p| {
        p.live(SystemClock.monotonic_ms())
            && match (&p.grant, &frame.observation.workspace_grant) {
                (Some(a), Some(b)) => Arc::ptr_eq(a, b),
                (None, None) => true,
                _ => false,
            }
            && p.hash == chunk.hash
            && p.data.len() == chunk.total
            && p.carrier.is_same(carrier)
    }) {
        // The next valid pass can replace a partial left on a dead connection.
        // Accept an out-of-order first fragment when no pass is underway.
        if chunk.index != 0 && pending.as_ref().is_some_and(|p| p.carrier.is_live()) {
            return None;
        }
        *pending = None;
        let credit = frame.budget.upgrade()?.charge(chunk.total, None)?;
        *pending = Some(Partial {
            hash: chunk.hash,
            data: vec![0; chunk.total],
            seen: 0,
            grant: frame.observation.workspace_grant.clone(),
            expires: SystemClock.monotonic_ms().saturating_add(30_000),
            carrier: carrier.clone(),
            credit,
        });
    }
    let p = pending.as_mut()?;
    let start = chunk.index * PAYLOAD;
    p.data[start..start + chunk.part.len()].copy_from_slice(chunk.part);
    p.seen |= 1u32 << chunk.index;
    if p.seen != (1u32 << chunk.total.div_ceil(PAYLOAD)) - 1 {
        return None;
    }
    let p = pending.take()?;
    if !frame.observation.is_current_cached() || blake3::hash(&p.data).as_bytes() != &p.hash {
        return None;
    }
    frame.data = event_dispatch::charged_bytes(Bytes::from(p.data), p.credit);
    Some(frame)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn fragment_header_refuses_truncated_expanded_and_overlapping_ranges() {
        let size = PAYLOAD + 1;
        let mut last = encode(&[8; 32], size, 1, &[9]);
        assert!(Chunk::parse(&last, size).is_some());
        assert!(Chunk::parse(&last, size - 1).is_none());
        last.push(0);
        assert!(Chunk::parse(&last, size).is_none());
        last.pop();
        last[44] = 2;
        assert!(Chunk::parse(&last, size).is_none());
        last[44] = 0;
        assert!(Chunk::parse(&last, size).is_none());
    }
}
