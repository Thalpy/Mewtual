//! Read-only first A1 custody while the separate combined declaration owns
//! governance claim/Stage. The ordinary Pending repairer is never called.
use super::*;
use welcome::member_add::LinkedMembershipInventory;

pub(in crate::store::persistence::governance_layout::joined) struct SettledReviewA1 {
    index: SelectedPinIndex,
    membership: LinkedMembershipInventory,
    data: NativeTextJoinedRegistrationData,
}

impl SettledReviewA1 {
    pub(in crate::store::persistence::governance_layout::joined) fn capture(
        store: &ServerStore,
        key: &[u8; 32],
        layout: CurrentLayoutData,
    ) -> Result<Self, AppError> {
        let policy = store.governance_layout_policy.as_ref().ok_or_else(denied)?;
        // Reserve before opening/decoding the bounded Pending and Welcome.
        let fee = policy
            .current
            .archive
            .pending
            .pool
            .try_reserve(SOURCE_FEE)?;
        let index_fee = policy.current.archive.pending.pool.try_reserve(INDEX_FEE)?;
        absent(&fixed(store, false, INDEX_STAGE)?)?;
        let mut index = SelectedPinIndex::open(store, key, layout, None, index_fee)?;
        let original = read(&fixed(store, false, PENDING_NAME)?, MAX_FRAME)?.ok_or_else(denied)?;
        let pending =
            RecoveredPinnedPending::open(key, layout, &original.1, joined_welcome_limits()?)?;
        let (before, after) = pending.index_frames();
        let (request, context) = pending.pending_data();
        if index.selected.1.as_slice() != after
            || context.original_pending
                != original_pending_id(
                    key,
                    layout,
                    before,
                    request.request_bytes_data(),
                    pending.transport_data()?,
                )
        {
            return Err(denied());
        }
        let mut welcome =
            welcome::recover(store, key, &original.1, &pending)?.ok_or_else(denied)?;
        // Complete the paid in-memory Core replay before deriving the
        // registered A1 identity. This does not settle Pending or Welcome.
        welcome.finish_core()?;
        let membership = welcome.pristine_review_inventory(store, context)?;
        index.pending = Some(SelectedPending {
            original,
            _pending: pending,
            welcome: Some(welcome),
            _fee: fee,
        });
        let data = index
            .pending
            .as_ref()
            .ok_or_else(denied)?
            .registration_data()?
            .ok_or_else(denied)?;
        index
            .index
            .require_original_context(&data.group, data.context)?;
        let value = Self {
            index,
            membership,
            data,
        };
        value.require(store)?;
        Ok(value)
    }

    pub(in crate::store::persistence::governance_layout::joined) fn data(
        &self,
    ) -> NativeTextJoinedRegistrationData {
        self.data
    }

    /// Commit the exact selected Index/Pending/Welcome frames, not a caller
    /// status or just the pin context. The same objects remain held below.
    pub(in crate::store::persistence::governance_layout::joined) fn digest(
        &self,
    ) -> Result<[u8; 32], AppError> {
        let pending = self.index.pending.as_ref().ok_or_else(denied)?;
        let (entry, outcome) = pending
            .welcome
            .as_ref()
            .ok_or_else(denied)?
            .registration_files()?;
        let mut hash = blake3::Hasher::new_derive_key("catcoms/private-ranges-review-a1-files/v1");
        for bytes in [
            self.index.selected.1.as_slice(),
            pending.original.1.as_slice(),
            entry.1,
            outcome.1,
        ] {
            hash.update(&(bytes.len() as u64).to_le_bytes());
            hash.update(blake3::hash(bytes).as_bytes());
        }
        Ok(*hash.finalize().as_bytes())
    }

    pub(in crate::store::persistence::governance_layout::joined) fn require(
        &self,
        store: &ServerStore,
    ) -> Result<(), AppError> {
        self.membership.require()?;
        self.index.require(store)?;
        if self
            .index
            .pending
            .as_ref()
            .ok_or_else(denied)?
            .registration_data()?
            != Some(self.data)
        {
            return Err(denied());
        }
        self.index
            .index
            .require_original_context(&self.data.group, self.data.context)
    }
}
