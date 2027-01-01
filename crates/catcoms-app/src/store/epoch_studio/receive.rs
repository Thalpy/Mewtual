//! Same-epoch catch-up admission: one page, one checked owned source, one atomic save/flush.
//! The caller advances its provider cursor only after success. This is not a network scheduler.
use super::*;
use catcoms_replication::studio::catchup::{
    StudioFrontier, StudioPageOutcome, StudioPageProvider, StudioPageRequest,
    MAX_STUDIO_PAGE_BYTES, MAX_STUDIO_PAGE_OPS,
};

use catcoms_replication::studio::{StudioIndexProjection, StudioKind};

type NativePageProgress = (usize, Option<[u8; 32]>);

impl EpochStudioState {
    /// Use the same stable order and winning creation for ordinary scans and
    /// the first pull. Overflow, tombstones and losing creations are not targets.
    pub(in crate::store) fn visible_index_targets(
        channel: [u8; 16],
        index: StudioIndexProjection,
    ) -> impl Iterator<Item = StudioTarget> {
        index
            .objects
            .into_iter()
            .filter_map(move |(object, entry)| {
                Some(match entry.creations.first()?.value.kind {
                    StudioKind::Score => StudioTarget::Score { channel, object },
                    StudioKind::Flipnote => StudioTarget::Flipnote { channel, object },
                })
            })
    }

    /// A newly saved index can spare one more index reconstruction on a cold
    /// vault. A projection failure cannot undo a successful durable write.
    fn first_index_hint(&self, was_absent: bool, added: usize) -> Option<StudioTarget> {
        let StudioTarget::Index { channel } = self.unit.target() else {
            return None;
        };
        if !was_absent || added == 0 {
            return None;
        }
        let StudioProjection::Index(index) = self.projection().ok()? else {
            return None;
        };
        Self::visible_index_targets(channel, index).next()
    }
}

/// Locally durable page counts and the resulting verified frontier. Completion of a provider's
/// prefix is not owner settlement, peer delivery or proof of global currency. No intent retires.
#[derive(Debug)]
pub struct StudioPageAdmission {
    pub accepted: usize,
    pub duplicates: usize,
    pub frontier: StudioFrontier,
}

impl ServerStore {
    /// Revalidate the detached record against the original mount immediately
    /// before serving, reading heads or receiving. Absence must also be current.
    pub(in crate::store) fn select_native_studio_source(
        &self,
        server: u64,
        access: &catcoms_sync::workspace_wiki::studio::StudioAccess<'_>,
        target: StudioTarget,
        prepared: Option<PreparedStudioSource>,
    ) -> Result<Option<EpochStudioState>, AppError> {
        let context = access.member_context()?;
        match prepared {
            Some(held) => {
                let state = held.into_native(self, &context)?;
                if state.unit.target() != target {
                    return Err(invalid("Studio target changed"));
                }
                Ok(Some(state))
            }
            None => {
                let logical = target.document(access.group()).map_err(invalid)?;
                let scope = scope_bytes(server, &logical)?;
                if self
                    .read_studio_record_bounded(&scope, source::MAX_RETAINED_BYTES as usize)?
                    .is_some()
                {
                    return Err(invalid("Studio source appeared during preparation"));
                }
                Ok(None)
            }
        }
    }

    /// Commit every successfully authenticated P1 operation as a single durable
    /// source. A rejected middle entry only changes the detached graph. A
    /// duplicate page can be retried after any uncertain prior write.
    pub(in crate::store) fn ingest_native_studio_page(
        &mut self,
        server: u64,
        access: &mut catcoms_sync::workspace_wiki::studio::StudioAccess<'_>,
        page: &catcoms_sync::owner_v2::WorkspaceStudioPage,
        state: Option<EpochStudioState>,
        budget: &mut EpochStudioBudget,
    ) -> Result<(NativePageProgress, Option<StudioTarget>), AppError> {
        self.enter_studio_budget_scope(server, access.group(), budget)?;
        let was_absent = state.is_none();
        let (mut unit, version) = match state {
            Some(held) => (held.unit, held.source),
            None => (access.restore(page.target, None)?, None),
        };
        let scope = scope_bytes(server, unit.document())?;
        let observed = version.as_ref().map(source::SourceVersion::record);
        budget
            .storage
            .verify_record(
                &StorageScope::new(server, access.group()).map_err(invalid)?,
                *blake3::hash(&scope).as_bytes(),
                observed,
            )
            .map_err(invalid)?;
        let before = Zeroizing::new(unit.snapshot().map_err(invalid)?);
        let applied = access.ingest_page(&mut unit, page)?;
        if applied.0 == 0 && observed.is_none() {
            return Ok((applied, None));
        }
        let committed = self.save_studio_source_reusing(
            server,
            unit,
            observed,
            &before,
            WritePurpose::Ordinary,
            &mut access.storage_rng(),
            &mut budget.storage,
            WriteStep::new(WriteTag::Source),
            &mut WriteHooks::None,
            version,
        )?;
        Ok((applied, committed.first_index_hint(was_absent, applied.0)))
    }

    /// Cooperative trusted-local provider adapter. The caller authenticates requester transport
    /// identity and owns provider lifetime/rate limits/native custody; this registers no handler.
    /// Check membership/MAC/expiry before I/O, then serve only the exact warm owned source.
    /// Missing/stale/cold sources refuse locally, never report an empty remote document or rebuild
    /// inside an admitted request. The provider secret must be reminted on runtime/mount restart.
    #[allow(clippy::too_many_arguments)]
    pub fn serve_studio_page(
        &mut self,
        server: u64,
        group: &ServerGroup,
        target: StudioTarget,
        device: &MlsDevice,
        provider: &mut StudioPageProvider,
        request: StudioPageRequest<'_>,
        rng: &mut impl CryptoRngCore,
    ) -> Result<StudioPageOutcome, AppError> {
        if !provider
            .preflight_request(group, device, target, &request)
            .map_err(invalid)?
        {
            return Ok(StudioPageOutcome::Restart);
        }
        self.with_prepared_studio_source(server, group, target, device, |state| {
            provider
                .page(&state.unit, group, device, request, rng)
                .map_err(invalid)
        })
    }

    /// Admit a complete bounded page under exclusive store/current-actor custody. Every entry
    /// uses the existing author/DAG/domain/preflight gate; a bad middle entry saves no prefix.
    /// Empty/duplicate pages verify the exact Open epoch and flush existing bytes too. Actual
    /// absence at epoch zero stays absent. No raw seed or snapshot is accepted by this API.
    ///
    /// An I/O error may leave either the OLD source or the COMPLETE new page after atomic rename.
    /// Reconcile uncertain accounting, then retry the same page without advancing its cursor.
    /// Changed sources and previously warm sources return to the existing one-slot policy for
    /// the next page. An unchanged cold flush has no warm stamp and need not populate the slot.
    /// Cold sources retain the local 256-KiB rail; explicit preparation is separate, never an
    /// implicit expensive retry under a remote request deadline.
    #[allow(clippy::too_many_arguments)]
    pub fn ingest_studio_page(
        &mut self,
        server: u64,
        group: &ServerGroup,
        target: StudioTarget,
        expected_doc_id: u128,
        device: &MlsDevice,
        operations: &[SealedOp],
        rng: &mut impl CryptoRngCore,
        budget: &mut EpochStudioBudget,
    ) -> Result<StudioPageAdmission, AppError> {
        self.ingest_studio_page_with_io(
            server,
            group,
            target,
            expected_doc_id,
            device,
            operations,
            rng,
            budget,
            &mut WriteHooks::None,
        )
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn ingest_studio_page_with_io(
        &mut self,
        server: u64,
        group: &ServerGroup,
        target: StudioTarget,
        expected_doc_id: u128,
        device: &MlsDevice,
        operations: &[SealedOp],
        rng: &mut impl CryptoRngCore,
        budget: &mut EpochStudioBudget,
        hooks: &mut WriteHooks<'_>,
    ) -> Result<StudioPageAdmission, AppError> {
        if operations.len() > MAX_STUDIO_PAGE_OPS {
            return Err(invalid("Studio page exceeds operation cap"));
        }
        let logical = target.document(&group.group_id()).map_err(invalid)?;
        let mut bytes = 0;
        for op in operations {
            if op.doc_type != logical.doc_type
                || op.doc_id != expected_doc_id
                || op.epoch != group.epoch()
                || op.blob.ciphertext.len() > MAX_INBOUND_CIPHERTEXT
            {
                return Err(invalid("Studio page operation scope or size is invalid"));
            }
            // Fixed SealedOp framing plus the page entry's u32 length; no encoding allocation.
            bytes += op.blob.ciphertext.len() + 62;
            if bytes > MAX_STUDIO_PAGE_BYTES {
                return Err(invalid("Studio page exceeds byte cap"));
            }
        }
        let source::CheckedReceiveSource {
            mut unit,
            observed,
            before,
            version,
        } = self.checked_studio_receive_source(server, group, target, device, budget)?;
        if unit.doc_id() != expected_doc_id || unit.phase() != EpochPhase::Open {
            return Err(invalid("Studio page target is replaced or not open"));
        }
        let mut accepted = 0;
        let mut duplicates = 0;
        for op in operations {
            match unit.ingest(op, group, device).map_err(invalid)? {
                Admission::Accepted => accepted += 1,
                Admission::Duplicate => duplicates += 1,
                _ => return Err(invalid("Studio page was not admitted")),
            }
        }
        if observed.is_none() && operations.is_empty() {
            return Ok(StudioPageAdmission {
                accepted,
                duplicates,
                frontier: unit.catchup_frontier(),
            });
        }
        let mut state = self.save_studio_source_reusing(
            server,
            unit,
            observed,
            &before,
            WritePurpose::Ordinary,
            rng,
            &mut budget.storage,
            WriteStep::new(WriteTag::Source),
            hooks,
            version,
        )?;
        let result = StudioPageAdmission {
            accepted,
            duplicates,
            frontier: state.unit.catchup_frontier(),
        };
        self.retain_received_studio_source(group, device, state);
        Ok(result)
    }
}

#[cfg(test)]
mod hint_tests {
    use super::*;
    use catcoms_replication::studio::StudioExpiry;
    use rand_chacha::ChaCha20Rng;
    use rand_core::SeedableRng;

    #[test]
    fn only_the_first_changed_index_suggests_one_visible_object() {
        let device = MlsDevice::generate().unwrap();
        let group = ServerGroup::create(&device).unwrap();
        let channel = [7; 16];
        let target = StudioTarget::Index { channel };
        let mut state = EpochStudioState {
            unit: StudioEpoch::new(&group, target, device.device_id()).unwrap(),
            source: None,
        };
        assert_eq!(state.first_index_hint(true, 1), None);
        let mut rng = ChaCha20Rng::seed_from_u64(318);
        let edit = |state: &mut EpochStudioState, nonce, op: IndexOp, rng: &mut ChaCha20Rng| {
            let domain = DomainOp {
                nonce: [nonce; 16],
                doc_type: state.unit.document().doc_type,
                logical_key: state.unit.document().logical_key.clone(),
                body: op.encode().unwrap(),
            };
            state
                .unit
                .edit_or_reseal(&device, &group, rng, &domain, 100)
                .unwrap();
        };
        for (id, kind) in [(2, StudioKind::Flipnote), (1, StudioKind::Score)] {
            edit(
                &mut state,
                id,
                IndexOp::PutObject {
                    object: [id; 16],
                    kind,
                    title: "test".into(),
                    created_by: device.device_id(),
                    ts: 100,
                    expiry: StudioExpiry::Never,
                },
                &mut rng,
            );
        }
        assert_eq!(state.first_index_hint(false, 2), None);
        assert_eq!(state.first_index_hint(true, 0), None);
        assert_eq!(
            state.first_index_hint(true, 2),
            Some(StudioTarget::Score {
                channel,
                object: [1; 16]
            })
        );
        edit(
            &mut state,
            3,
            IndexOp::TombstoneObject { object: [1; 16] },
            &mut rng,
        );
        assert_eq!(
            state.first_index_hint(true, 3),
            Some(StudioTarget::Flipnote {
                channel,
                object: [2; 16]
            })
        );
    }
}
