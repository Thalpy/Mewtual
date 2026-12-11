//! One paid founder receiver ledger in the original selected text host.
use super::*;
use crate::store::persistence::v2_member_transport::founder_history::{
    prepare_discovery_reply, prepare_outbox_inventory_reply, read_selected_outbox_inventory,
    FOUNDER_DISCOVERY_REPLY_FEE,
};
use crate::store::persistence::v2_member_transport::{
    first_founder_missing, original_review_anchor, prepare_founder_dependency_exchange,
    prepare_founder_dependency_reply, prepare_founder_review_delivery_reply,
    project_founder_member, FounderReceiveOperation, FounderReceiveOutcome, NativeTextFounderAudit,
    NativeTextFounderFrameOutcome, NativeTextFounderReceived, FOUNDER_DEPENDENCY_REPLY_FEE,
    FOUNDER_RECEIVE_LEDGER_FEE as LEDGER_FEE, FOUNDER_RECEIVE_WORK as WORK_LIMIT,
};
use crate::store::persistence::v2_shared_history::SharedHistoryActionQuery;
use catcoms_replication::chat::{ActionState, V2OrdinaryReceiveStatus};
use catcoms_sync::owner_v2::{OpenedV2ReviewDelivery, REVIEW_STREAM_CARRIER};

mod archive;
mod review;
use archive::FounderHistory;

impl V2MemberLane {
    fn read_live_projection(
        &self,
        channel: u128,
        create: ActionId,
        pool: &crate::store::critical_namespaces::read_pool::CriticalCatalogReadPool,
    ) -> Result<FounderReceiveOutcome, V2MemberSaveRefusal> {
        use V2MemberSaveRefusal as Refusal;
        let Some(received) = self.received.as_ref().filter(|received| {
            !received.session.signal.is_cancelled()
                && received.ledger.realm().channel() == channel
                && received.ledger.action(create).is_some()
        }) else {
            return Ok(FounderReceiveOutcome::Read(None));
        };
        let fee = pool
            .try_reserve(2 * MAX_ACTION_BYTES + 32 * 1024)
            .map_err(|_| Refusal::Busy)?;
        let projection = received
            .ledger
            .guarded_projection(create, WORK_LIMIT)
            .map_err(|_| Refusal::Failed)?;
        Ok(FounderReceiveOutcome::Read(Some((
            projection,
            received.session.signal.clone(),
            fee,
        ))))
    }
}

impl<T: MeshTransport, R: CryptoRngCore> PreparedV2TextHost<T, R> {
    pub(in crate::store) fn run_founder_member_receive(
        &mut self,
        layout: &V2CurrentLayoutStore,
        channel: u128,
        operation: FounderReceiveOperation<'_>,
        caller: &RequestCancellation,
        rng: &mut impl CryptoRngCore,
        access: FounderAccess<'_>,
    ) -> Result<FounderReceiveOutcome, V2MemberSaveRefusal> {
        use V2MemberSaveRefusal as Refusal;
        access
            .require(&self.origin)
            .map_err(|_| Refusal::Unavailable)?;
        if caller.is_cancelled() {
            return Err(Refusal::Cancelled);
        }
        let Some(governed) = self
            .governed_add
            .as_deref_mut()
            .filter(|add| add.installed.is_some())
        else {
            return match operation {
                FounderReceiveOperation::Read(_) => Ok(FounderReceiveOutcome::Read(None)),
                FounderReceiveOperation::ArchivePage(_) => {
                    Ok(FounderReceiveOutcome::ArchivePage(None))
                }
                FounderReceiveOperation::ArchiveMessage(_)
                | FounderReceiveOperation::TargetMessage(_) => {
                    Ok(FounderReceiveOutcome::ArchiveMessage(None))
                }
                _ => Err(Refusal::Unavailable),
            };
        };
        let store = layout.checked_store().map_err(|_| Refusal::Unavailable)?;
        let lane = self.member.as_deref_mut().ok_or(Refusal::Unavailable)?;
        lane.validate_accounts(store)
            .map_err(|_| Refusal::Unavailable)?;
        let verifier = lane.verifier.as_ref().ok_or(Refusal::Unavailable)?;
        check_governed_member(&self.owner, governed, &lane.domain, verifier, store)
            .map_err(|_| Refusal::Stale)?;
        let pool = &store
            .archive_bootstrap_policy
            .as_ref()
            .ok_or(Refusal::Unavailable)?
            .pending
            .pool;
        match operation {
            FounderReceiveOperation::Subscription { workspace } => {
                let bytes = 8 * 1024
                    + if workspace {
                        catcoms_net::MEMBER_DISCOVERY_RESERVATION
                    } else {
                        0
                    };
                let fee = pool.try_reserve(bytes).map_err(|_| Refusal::Busy)?;
                let (topic, observation) = self
                    .owner
                    .prepare_governed_member_subscription(store, verifier, channel, workspace)
                    .map_err(|_| Refusal::Unavailable)?;
                Ok(FounderReceiveOutcome::Subscription(topic, observation, fee))
            }
            FounderReceiveOperation::Discovery(incoming, session, keys) => {
                let fee = pool
                    .try_reserve(FOUNDER_DISCOVERY_REPLY_FEE)
                    .map_err(|_| Refusal::Busy)?;
                let provider = self
                    .owner
                    .select_governed_dependency_access(store, verifier, channel)
                    .map_err(|_| Refusal::Unavailable)?;
                let reply = prepare_discovery_reply(
                    provider,
                    verifier,
                    (incoming, session),
                    keys,
                    fee,
                    rng,
                )?;
                check_governed_member(&self.owner, governed, &lane.domain, verifier, store)
                    .map_err(|_| Refusal::Stale)?;
                Ok(FounderReceiveOutcome::Dependency(reply))
            }
            FounderReceiveOperation::ShareContact(listener, keys) => {
                let _fee = pool
                    .try_reserve(FOUNDER_DISCOVERY_REPLY_FEE)
                    .map_err(|_| Refusal::Busy)?;
                let provider = self
                    .owner
                    .select_governed_dependency_access(store, verifier, channel)
                    .map_err(|_| Refusal::Unavailable)?;
                let card = provider
                    .sign_member_contact_native(verifier, listener, keys)
                    .map_err(|_| Refusal::Failed)?;
                check_governed_member(&self.owner, governed, &lane.domain, verifier, store)
                    .map_err(|_| Refusal::Stale)?;
                Ok(FounderReceiveOutcome::Contact(card))
            }
            FounderReceiveOperation::ArchiveRecovery(operation, session, transport) => {
                if !store
                    .has_mounted_shared_history()
                    .map_err(|_| Refusal::Busy)?
                {
                    return Err(Refusal::Unavailable);
                }
                let fee = pool
                    .try_reserve(operation.work_bytes())
                    .map_err(|_| Refusal::Busy)?;
                let provider = self
                    .owner
                    .select_governed_dependency_access(store, verifier, channel)
                    .map_err(|_| Refusal::Unavailable)?;
                let result = operation.run(
                    (provider, verifier),
                    (session, transport),
                    |action| {
                        let history = FounderHistory::new(
                            store,
                            verifier,
                            self.owner.borrow_current().map_err(|_| Refusal::Stale)?,
                            channel,
                            lane.admission,
                            lane.outbox_context(),
                        )?;
                        Ok(store
                            .read_selected_shared_history_record(history.scope, action)
                            .is_ok_and(|record| record.is_some()))
                    },
                    fee,
                    rng,
                )?;
                check_governed_member(&self.owner, governed, &lane.domain, verifier, store)
                    .map_err(|_| Refusal::Stale)?;
                Ok(result)
            }
            FounderReceiveOperation::WorkspacePull(turn, net) => {
                let fee = pool.try_reserve(turn.charge()).map_err(|_| Refusal::Busy)?;
                let provider = self
                    .owner
                    .select_governed_dependency_access(store, verifier, channel)
                    .map_err(|_| Refusal::Unavailable)?;
                let done = turn.run(provider, verifier, net, caller, fee, rng)?;
                check_governed_member(&self.owner, governed, &lane.domain, verifier, store)
                    .map_err(|_| Refusal::Stale)?;
                Ok(done)
            }
            FounderReceiveOperation::StudioPage(turn, grants) => {
                let fee = pool.try_reserve(turn.charge()).map_err(|_| Refusal::Busy)?;
                let provider = self
                    .owner
                    .select_governed_dependency_access(store, verifier, channel)
                    .map_err(|_| Refusal::Unavailable)?;
                let done = turn.run(provider, verifier, grants, fee, rng)?;
                check_governed_member(&self.owner, governed, &lane.domain, verifier, store)
                    .map_err(|_| Refusal::Stale)?;
                Ok(done)
            }
            FounderReceiveOperation::FilePage(turn) => {
                use crate::store::persistence::{
                    v2_member_transport::founder_history::workspace_files,
                    workspace_wiki::WikiBinding,
                };
                let fee = pool
                    .try_reserve(workspace_files::REPLY_BYTES)
                    .map_err(|_| Refusal::Busy)?;
                let owner = self.owner.borrow_current().map_err(|_| Refusal::Stale)?;
                let seed = owner.source().data();
                let binding = WikiBinding::new(
                    seed.context.spec_data().group,
                    seed.profile.id().as_bytes(),
                    lane.admission.as_bytes(),
                    &seed.profile.spec().founder,
                )
                .map_err(|_| Refusal::Stale)?
                .for_document(catcoms_replication::WorkspaceDocument::Files)
                .for_founder();
                let provider = self
                    .owner
                    .select_governed_dependency_access(store, verifier, channel)
                    .map_err(|_| Refusal::Unavailable)?;
                let done =
                    workspace_files::serve(provider, verifier, turn, (store, binding), fee, rng)?;
                check_governed_member(&self.owner, governed, &lane.domain, verifier, store)
                    .map_err(|_| Refusal::Stale)?;
                Ok(done)
            }
            FounderReceiveOperation::OwnHistory(incoming, session) => {
                let copy =
                    crate::store::persistence::v2_member_transport::founder_history::is_author_copy(
                        incoming,
                    );
                let fee = pool
                    .try_reserve(if copy {
                        FOUNDER_DEPENDENCY_REPLY_FEE
                    } else {
                        FOUNDER_DISCOVERY_REPLY_FEE
                    })
                    .map_err(|_| Refusal::Busy)?;
                let provider = self
                    .owner
                    .select_governed_dependency_access(store, verifier, channel)
                    .map_err(|_| Refusal::Unavailable)?;
                let context = lane.outbox_context().ok_or(Refusal::Unavailable)?;
                let reply = if copy {
                    let history = FounderHistory::new(
                        store,
                        verifier,
                        self.owner
                            .borrow_current()
                            .map_err(|_| Refusal::Unavailable)?,
                        channel,
                        lane.admission,
                        lane.outbox_context(),
                    )?;
                    crate::store::persistence::v2_member_transport::founder_history::author_copy_reply(provider, verifier,
                        (incoming, session), (store, history.scope), fee, rng)
                } else {
                    prepare_outbox_inventory_reply(
                        provider,
                        verifier,
                        (incoming, session),
                        fee,
                        rng,
                        |cursor| {
                            read_selected_outbox_inventory(
                                store,
                                context,
                                (lane.admission, channel),
                                cursor,
                            )
                        },
                    )
                }?;
                check_governed_member(&self.owner, governed, &lane.domain, verifier, store)
                    .map_err(|_| Refusal::Stale)?;
                Ok(FounderReceiveOutcome::Dependency(reply))
            }
            FounderReceiveOperation::Dependency(incoming) => {
                let fee = pool
                    .try_reserve(FOUNDER_DEPENDENCY_REPLY_FEE)
                    .map_err(|_| Refusal::Busy)?;
                let (_, wire) = incoming.current_data().ok_or(Refusal::Cancelled)?;
                if OpenedV2ReviewDelivery::recognizes(wire) {
                    let provider = self
                        .owner
                        .select_governed_dependency_access(store, verifier, REVIEW_STREAM_CARRIER)
                        .map_err(|_| Refusal::Unavailable)?;
                    let original = self.owner.borrow_current().map_err(|_| Refusal::Stale)?;
                    let pin = original_review_anchor(original.source().source());
                    let reply = prepare_founder_review_delivery_reply(
                        store,
                        (&pin, verifier, &lane.retired_history),
                        provider,
                        (incoming, caller),
                        fee,
                        |anchor| {
                            check_governed_member_at(
                                &self.owner,
                                governed,
                                &lane.domain,
                                verifier,
                                store,
                                anchor,
                            )
                        },
                        rng,
                    )
                    .map_err(|_| Refusal::Failed)?;
                    return Ok(FounderReceiveOutcome::Dependency(reply));
                }
                let provider = self
                    .owner
                    .select_governed_dependency_access(store, verifier, channel)
                    .map_err(|_| Refusal::Unavailable)?;
                let reply = prepare_founder_dependency_reply(
                    provider,
                    incoming,
                    fee,
                    caller,
                    rng,
                    |id, rng| {
                        let history = FounderHistory::new(
                            store,
                            verifier,
                            self.owner
                                .borrow_current()
                                .map_err(|_| Refusal::Unavailable)?,
                            channel,
                            lane.admission,
                            lane.outbox_context(),
                        )?;
                        let mount = store
                            .member_outbox_mount()
                            .map_err(|_| Refusal::Unavailable)?;
                        let key = member_outbox_key(store).map_err(|_| Refusal::Unavailable)?;
                        history.saved(&mount, &key, id, rng)
                    },
                )?;
                check_governed_member(&self.owner, governed, &lane.domain, verifier, store)
                    .map_err(|_| Refusal::Stale)?;
                Ok(FounderReceiveOutcome::Dependency(reply))
            }
            FounderReceiveOperation::Frame(frame, session, carrier, admit_mutation) => {
                if session.signal.is_cancelled() {
                    return Err(Refusal::Cancelled);
                }
                let _fee = pool
                    .try_reserve(FOUNDER_TRANSPORT_FEE)
                    .map_err(|_| Refusal::Busy)?;
                let (topic, _, data) = frame.current_data().ok_or(Refusal::Stale)?;
                let original = self
                    .owner
                    .open_governed_member_frame(store, verifier, channel, topic, data)
                    .map_err(|_| Refusal::Failed)?;
                let outbox = lane.outbox_context();
                let received = FounderReceiveLedger::capture(
                    &mut lane.received,
                    session,
                    (&lane.group, channel),
                    || pool.try_reserve(LEDGER_FEE).map_err(|_| Refusal::Busy),
                    |ledger| {
                        lane.domain
                            .begin_channel_view(ledger)
                            .map_err(|_| Refusal::Unavailable)
                    },
                )?;
                if session.signal.is_cancelled() || frame.current_data().is_none() {
                    return Err(Refusal::Stale);
                }
                let history = FounderHistory::new(
                    store,
                    verifier,
                    self.owner
                        .borrow_current()
                        .map_err(|_| Refusal::Unavailable)?,
                    channel,
                    lane.admission,
                    outbox,
                )?;
                let mut require_current = || {
                    check_governed_member(&self.owner, governed, &lane.domain, verifier, store)
                        .map_err(|_| Refusal::Stale)?;
                    if session.signal.is_cancelled() || frame.current_data().is_none() {
                        return Err(Refusal::Stale);
                    }
                    Ok(())
                };
                let status = project_founder_member(
                    &original,
                    (verifier, &lane.retired_history),
                    &mut received.ledger,
                    &received.view,
                    (store, history.scope, admit_mutation),
                    |id| {
                        let mount = store
                            .member_outbox_mount()
                            .map_err(|_| Refusal::Unavailable)?;
                        let key = member_outbox_key(store).map_err(|_| Refusal::Unavailable)?;
                        history.saved(&mount, &key, id, rng)
                    },
                    &mut require_current,
                );
                if status == Err(Refusal::ReceiveCapacity) {
                    require_current()?;
                    // Mounted chat only. Drop both cache and payment before
                    // the caller reoffers this exact frame or reply.
                    lane.received = None;
                    return Err(Refusal::ReceiveCapacity);
                }
                let status = status?;
                if let (Some(carrier), Some(id)) = (carrier, first_founder_missing(&status)) {
                    require_current()?;
                    let fee = pool
                        .try_reserve(FOUNDER_DEPENDENCY_REPLY_FEE)
                        .map_err(|_| Refusal::Busy)?;
                    let access = self
                        .owner
                        .select_governed_dependency_access(store, verifier, channel)
                        .map_err(|_| Refusal::Unavailable)?;
                    let request = prepare_founder_dependency_exchange(
                        (access, verifier),
                        carrier,
                        (session, None),
                        &original,
                        id,
                        fee,
                        rng,
                    )?;
                    require_current()?;
                    return Ok(FounderReceiveOutcome::Frame(
                        NativeTextFounderFrameOutcome::NeedsDependency(request),
                    ));
                }
                if status != V2OrdinaryReceiveStatus::Retained(ActionState::Valid) {
                    return Ok(FounderReceiveOutcome::Frame(
                        NativeTextFounderFrameOutcome::Unresolved,
                    ));
                }
                let archived = history
                    .save(&original, &received.ledger, rng, || {
                        require_current().map_err(|_| refused())
                    })
                    .unwrap_or(Some(false));
                require_current()?;
                Ok(FounderReceiveOutcome::Frame(
                    NativeTextFounderFrameOutcome::Retained(
                        NativeTextFounderReceived::from_original(&original, archived),
                    ),
                ))
            }
            FounderReceiveOperation::Recover(response, session, carrier, admit_mutation) => {
                response.require_current(session)?;
                if response.is_archive_recovery()
                    && !store
                        .has_mounted_shared_history()
                        .map_err(|_| Refusal::Busy)?
                {
                    return Err(Refusal::Unavailable);
                }
                let _fee = pool
                    .try_reserve(FOUNDER_TRANSPORT_FEE)
                    .map_err(|_| Refusal::Busy)?;
                let access = self
                    .owner
                    .select_governed_dependency_access(store, verifier, channel)
                    .map_err(|_| Refusal::Unavailable)?;
                let Some(original) = response.open(access, verifier, session)? else {
                    return Ok(FounderReceiveOutcome::Recovered(
                        NativeTextFounderFrameOutcome::Unresolved,
                    ));
                };
                let outbox = lane.outbox_context();
                let received = FounderReceiveLedger::capture(
                    &mut lane.received,
                    session,
                    (&lane.group, channel),
                    || pool.try_reserve(LEDGER_FEE).map_err(|_| Refusal::Busy),
                    |ledger| {
                        lane.domain
                            .begin_channel_view(ledger)
                            .map_err(|_| Refusal::Unavailable)
                    },
                )?;
                let history = FounderHistory::new(
                    store,
                    verifier,
                    self.owner
                        .borrow_current()
                        .map_err(|_| Refusal::Unavailable)?,
                    channel,
                    lane.admission,
                    outbox,
                )?;
                let mut require_current = || {
                    check_governed_member(&self.owner, governed, &lane.domain, verifier, store)
                        .map_err(|_| Refusal::Stale)?;
                    response.require_current(session)
                };
                let status = project_founder_member(
                    &original,
                    (verifier, &lane.retired_history),
                    &mut received.ledger,
                    &received.view,
                    (store, history.scope, admit_mutation),
                    |id| {
                        let mount = store
                            .member_outbox_mount()
                            .map_err(|_| Refusal::Unavailable)?;
                        let key = member_outbox_key(store).map_err(|_| Refusal::Unavailable)?;
                        history.saved(&mount, &key, id, rng)
                    },
                    &mut require_current,
                );
                if status == Err(Refusal::ReceiveCapacity) {
                    require_current()?;
                    // Mounted chat only. Drop both cache and payment before
                    // the caller reoffers this exact frame or reply.
                    lane.received = None;
                    return Err(Refusal::ReceiveCapacity);
                }
                let status = status?;
                if let (Some(carrier), Some(id)) = (carrier, first_founder_missing(&status)) {
                    require_current()?;
                    let fee = pool
                        .try_reserve(FOUNDER_DEPENDENCY_REPLY_FEE)
                        .map_err(|_| Refusal::Busy)?;
                    let access = self
                        .owner
                        .select_governed_dependency_access(store, verifier, channel)
                        .map_err(|_| Refusal::Unavailable)?;
                    let request = prepare_founder_dependency_exchange(
                        (access, verifier),
                        carrier,
                        (session, Some(response)),
                        &original,
                        id,
                        fee,
                        rng,
                    )?;
                    require_current()?;
                    return Ok(FounderReceiveOutcome::Recovered(
                        NativeTextFounderFrameOutcome::NeedsDependency(request),
                    ));
                }
                if status != V2OrdinaryReceiveStatus::Retained(ActionState::Valid) {
                    return Ok(FounderReceiveOutcome::Recovered(
                        NativeTextFounderFrameOutcome::Unresolved,
                    ));
                }
                let archived = history
                    .save(&original, &received.ledger, rng, || {
                        require_current().map_err(|_| refused())
                    })
                    .unwrap_or(Some(false));
                require_current()?;
                Ok(FounderReceiveOutcome::Recovered(
                    NativeTextFounderFrameOutcome::Retained(
                        NativeTextFounderReceived::from_original(&original, archived),
                    ),
                ))
            }
            FounderReceiveOperation::Read(create) => {
                lane.read_live_projection(channel, create, pool)
            }
            FounderReceiveOperation::ArchivePage(query) => {
                let history = FounderHistory::new(
                    store,
                    verifier,
                    self.owner
                        .borrow_current()
                        .map_err(|_| Refusal::Unavailable)?,
                    channel,
                    lane.admission,
                    lane.outbox_context(),
                )?;
                history
                    .page(SharedHistoryActionQuery {
                        target: None,
                        ..query
                    })
                    .map(FounderReceiveOutcome::ArchivePage)
            }
            FounderReceiveOperation::ArchiveMessage(create)
            | FounderReceiveOperation::TargetMessage(create) => {
                let archived = store
                    .has_mounted_shared_history()
                    .map_err(|_| Refusal::Busy)?;
                if !archived && matches!(operation, FounderReceiveOperation::TargetMessage(_)) {
                    return lane.read_live_projection(channel, create, pool);
                }
                let (_, observation) = self
                    .owner
                    .prepare_governed_member_subscription(store, verifier, channel, false)
                    .map_err(|_| Refusal::Stale)?;
                let scope = observation.constrain(caller.clone());
                let history = FounderHistory::new(
                    store,
                    verifier,
                    self.owner
                        .borrow_current()
                        .map_err(|_| Refusal::Unavailable)?,
                    channel,
                    lane.admission,
                    lane.outbox_context(),
                )?;
                let result = history.message(
                    &lane.domain,
                    &lane.retired_history,
                    create,
                    scope,
                    rng,
                    pool,
                )?;
                check_governed_member(&self.owner, governed, &lane.domain, verifier, store)
                    .map_err(|_| Refusal::Stale)?;
                Ok(FounderReceiveOutcome::ArchiveMessage(result))
            }
            FounderReceiveOperation::SelectedTarget(action) => {
                let (_, observation) = self
                    .owner
                    .prepare_governed_member_subscription(store, verifier, channel, false)
                    .map_err(|_| Refusal::Stale)?;
                let signal = observation.constrain(caller.clone());
                let history = FounderHistory::new(
                    store,
                    verifier,
                    self.owner
                        .borrow_current()
                        .map_err(|_| Refusal::Unavailable)?,
                    channel,
                    lane.admission,
                    lane.outbox_context(),
                )?;
                if signal.is_cancelled() {
                    return Err(Refusal::Cancelled);
                }
                let target = store
                    .selected_shared_history_target(history.scope, action)
                    .map_err(|_| Refusal::Failed)?;
                check_governed_member(&self.owner, governed, &lane.domain, verifier, store)
                    .map_err(|_| Refusal::Stale)?;
                if signal.is_cancelled() {
                    return Err(Refusal::Cancelled);
                }
                Ok(FounderReceiveOutcome::SelectedTarget(target))
            }
            FounderReceiveOperation::Audit(query) => {
                let (_, observation) = self
                    .owner
                    .prepare_governed_member_subscription(store, verifier, channel, false)
                    .map_err(|_| Refusal::Stale)?;
                let signal = observation.constrain(caller.clone());
                let history = FounderHistory::new(
                    store,
                    verifier,
                    self.owner
                        .borrow_current()
                        .map_err(|_| Refusal::Unavailable)?,
                    channel,
                    lane.admission,
                    lane.outbox_context(),
                )?;
                let page = store
                    .selected_shared_history_audit_page(history.scope, query, &signal)
                    .map_err(|_| Refusal::Failed)?;
                check_governed_member(&self.owner, governed, &lane.domain, verifier, store)
                    .map_err(|_| Refusal::Stale)?;
                Ok(FounderReceiveOutcome::Audit(NativeTextFounderAudit::new(
                    page, signal,
                )))
            }
            FounderReceiveOperation::HeldAudit(after, limit) => {
                let fee = pool.try_reserve(8 * 1024).map_err(|_| Refusal::Busy)?;
                let (_, observation) = self
                    .owner
                    .prepare_governed_member_subscription(store, verifier, channel, false)
                    .map_err(|_| Refusal::Stale)?;
                let signal = observation.constrain(caller.clone());
                let original = self.owner.borrow_current().map_err(|_| Refusal::Stale)?;
                let pin = original_review_anchor(original.source().source());
                let history = FounderHistory::new(
                    store,
                    verifier,
                    original,
                    channel,
                    lane.admission,
                    lane.outbox_context(),
                )?;
                let page = review::read_warm_founder_review(
                    store,
                    history.scope,
                    (&pin, verifier, &lane.retired_history),
                    (after, limit),
                    signal,
                    |anchor| {
                        check_governed_member_at(
                            &self.owner,
                            governed,
                            &lane.domain,
                            verifier,
                            store,
                            anchor,
                        )
                    },
                )
                .map_err(|_| Refusal::Unavailable)?;
                Ok(FounderReceiveOutcome::HeldAudit(Box::new(
                    page.with_runtime_fee(fee),
                )))
            }
            FounderReceiveOperation::RemovedReview(operation, transport) => {
                let FounderAccess::Native(keys) = access else {
                    return Err(Refusal::Unavailable);
                };
                let original = self.owner.borrow_current().map_err(|_| Refusal::Stale)?;
                let history = FounderHistory::new(
                    store,
                    verifier,
                    original,
                    channel,
                    lane.admission,
                    lane.outbox_context(),
                )?;
                let result = review::run_warm_removed_review(
                    (store, &history),
                    (&self.owner, lane, verifier),
                    &keys.original,
                    (operation, transport),
                    caller,
                    || {
                        keys.preflight(&self.origin)?;
                        check_governed_member(&self.owner, governed, &lane.domain, verifier, store)
                    },
                    rng,
                )
                .map_err(|error| match error {
                    AppError::ChatV2ArchiveBusy => Refusal::Busy,
                    _ => Refusal::Failed,
                })?;
                Ok(FounderReceiveOutcome::RemovedReview(result))
            }
        }
    }
}
