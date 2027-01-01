//! Live ordinary text from the recovered founder's exact reserved mesh.
catcoms_rt::redacted_debug! {
    NativeTextColdFounderMemberIngress;
    NativeTextColdFounderMemberReceiver;
}

use super::*;
use crate::store::persistence::native_registry::network::NetworkDependency;
use crate::store::persistence::v2_member_transport::founder_history::{
    prepare_discovery_reply, prepare_outbox_inventory_reply, read_selected_outbox_inventory,
    FounderHistoryProvider, MemberContactKeys, FOUNDER_DISCOVERY_REPLY_FEE,
};
use crate::store::persistence::v2_member_transport::{
    archive_founder_member, first_founder_missing, prepare_founder_dependency_exchange,
    prepare_founder_dependency_reply, project_founder_member, FounderDependencyReply,
    FounderReceiveLedger, FounderReceiveSession, NativeTextFounderDependencyResponse,
    NativeTextFounderFrameOutcome, FOUNDER_DEPENDENCY_REPLY_FEE, FOUNDER_RECEIVE_LEDGER_FEE,
    FOUNDER_RECEIVE_WORK,
};
use crate::store::{
    NativeTextFounderReceived, NativeTextJoinedMemberProjection, V2MemberSaveRefusal,
};
use catcoms_net::{
    NativeChatMemberDependencyExchange, NativeChatMemberDependencyIncoming, NativeChatMemberFrame,
    NativeChatMemberGossip, NativeChatMemberGossipError, NativeChatMemberGossipEvent,
    NativeChatMemberIngress,
};
use catcoms_replication::chat::{ActionId, ActionState, V2OrdinaryReceiveStatus, MAX_ACTION_BYTES};
use catcoms_rt::Topic;
use catcoms_sync::owner_v2::{
    OpenedV2ReviewDelivery, V2MemberPublicationObservation, MAX_V2_MEMBER_TRANSPORT_BYTES,
};

const INGRESS_FEE: usize = 2 * MAX_V2_MEMBER_TRANSPORT_BYTES + 8192;
const FRAME_FEE: usize = 5 * MAX_V2_MEMBER_TRANSPORT_BYTES + 4096;

pub(super) fn receive_refusal(failure: V2MemberSaveRefusal) -> AppError {
    match failure {
        V2MemberSaveRefusal::Busy => AppError::ChatV2ArchiveBusy,
        V2MemberSaveRefusal::ReceiveCapacity => AppError::ChatV2ReceiveCapacity,
        _ => refused(),
    }
}

/// Name an error met before the message was authenticated. A brief local
/// shortage may be retried. Everything else stays `Failed`, which names nobody.
fn before_proof(error: AppError) -> V2MemberSaveRefusal {
    V2MemberSaveRefusal::from_store(&error, V2MemberSaveRefusal::Failed)
}

/// Name an error met after the message was authenticated. This founder's own
/// state changed underneath it, which says nothing against the sender.
fn after_proof(error: AppError) -> V2MemberSaveRefusal {
    V2MemberSaveRefusal::from_store(&error, V2MemberSaveRefusal::Stale)
}

#[derive(Debug)]
struct ProjectionScope {
    receiver: RequestCancellation,
    caller: RequestCancellation,
}

#[async_trait::async_trait]
impl RequestAuthority for ProjectionScope {
    fn authorized(&self) -> bool {
        !self.receiver.is_cancelled() && !self.caller.is_cancelled()
    }

    async fn revoked(&self) {
        let (mut receiver, mut caller) = (self.receiver.clone(), self.caller.clone());
        tokio::select! {
            _ = receiver.cancelled() => {},
            _ = caller.cancelled() => {},
        }
    }
}

pub struct NativeTextColdFounderMemberIngress {
    ingress: NativeChatMemberIngress,
    original: Arc<NetworkDependency>,
    topic: Topic,
    channel: u128,
    owner: watch::Sender<()>,
    session: FounderReceiveSession,
}

pub struct NativeTextColdFounderMemberReceiver {
    _owner: watch::Sender<()>,
    receiver: NativeChatMemberGossip,
    ingress: NativeChatMemberIngress,
    original: Arc<NetworkDependency>,
    channel: u128,
    session: FounderReceiveSession,
}

impl NativeTextColdFounderMemberIngress {
    pub async fn open(
        self,
    ) -> Result<NativeTextColdFounderMemberReceiver, NativeChatMemberGossipError> {
        let receiver = self
            .ingress
            .clone()
            .open(
                self.topic,
                MAX_V2_MEMBER_TRANSPORT_BYTES,
                self.session.signal.clone(),
            )
            .await?;
        Ok(NativeTextColdFounderMemberReceiver {
            _owner: self.owner,
            receiver,
            ingress: self.ingress,
            original: self.original,
            channel: self.channel,
            session: self.session,
        })
    }
}

impl NativeTextColdFounderMemberReceiver {
    pub async fn next(&mut self) -> Option<NativeChatMemberGossipEvent> {
        self.receiver.next().await
    }
}

impl NativeTextColdFounderSource {
    /// Leave the shared account one byte short of receiving one frame.
    #[cfg(test)]
    pub(in crate::store::critical_namespaces::native_registry) fn spend_frame_credit_for_test(
        &self,
    ) -> CatalogReadReservation {
        self.work
            .with_recovered_founder_store(&self.selection, &self.source, |store| {
                let policy = store
                    .archive_bootstrap_policy
                    .as_ref()
                    .ok_or_else(refused)?;
                let pool = &policy.pending.pool;
                pool.try_reserve(pool.capacity() - pool.charged_for_test() - (FRAME_FEE - 1))
            })
            .unwrap()
    }

    pub(in crate::store::critical_namespaces::native_registry) fn run_archive_recovery(
        &mut self,
        channel: u128,
        operation: crate::store::persistence::v2_member_transport::founder_history::recovery::FounderArchiveOperation<'_>,
        (session, lane): (
            &FounderReceiveSession,
            &catcoms_net::NativeChatMemberDependencies,
        ),
        caller: &RequestCancellation,
        rng: &mut impl CryptoRngCore,
    ) -> Result<crate::store::persistence::v2_member_transport::FounderReceiveOutcome, AppError>
    {
        self.restore_first_add(caller)?;
        let scope = self.history_scope(channel)?;
        let (mount, fee) = self
            .work
            .recovered_founder_resources(operation.work_bytes())?;
        let (verifier, _) = self.governed.as_ref().ok_or_else(refused)?.member_parts()?;
        let sdk = self.sdk.as_ref().ok_or_else(refused)?;
        let access = sdk.select_member_dependency_access(verifier, channel, self.local.0, mount)?;
        let result =
            self.work
                .with_recovered_founder_store(&self.selection, &self.source, |store| {
                    if !store.has_mounted_shared_history()? {
                        return Err(refused());
                    }
                    operation
                        .run(
                            (access, verifier),
                            (session, lane),
                            |action| {
                                Ok(store
                                    .read_selected_shared_history_record(scope, action)
                                    .is_ok_and(|record| record.is_some()))
                            },
                            fee,
                            rng,
                        )
                        .map_err(receive_refusal)
                })?;
        self.restore_first_add(caller)?;
        Ok(result)
    }

    pub(in crate::store::critical_namespaces::native_registry) fn sign_member_contact(
        &mut self,
        channel: u128,
        listener: (&[u8; 38], u16),
        keys: MemberContactKeys<'_>,
        caller: &RequestCancellation,
    ) -> Result<[u8; catcoms_sync::V2_MEMBER_CONTACT_BYTES], AppError> {
        self.restore_first_add(caller)?;
        let (peer, port) = self.runtime_member_discovery()?.1;
        if listener != (&peer, port) {
            return Err(refused());
        }
        let (mount, _fee) = self
            .work
            .recovered_founder_resources(FOUNDER_DISCOVERY_REPLY_FEE)?;
        let (verifier, _) = self.governed.as_ref().ok_or_else(refused)?.member_parts()?;
        let sdk = self.sdk.as_mut().ok_or_else(refused)?;
        sdk.bind_native_member_discovery_source(verifier, self.source.data(), keys.0, keys.1)?;
        let provider =
            sdk.select_member_dependency_access(verifier, channel, self.local.0, mount)?;
        let card = provider.sign_member_contact_native(verifier, listener, keys)?;
        self.restore_first_add(caller).map_err(|_| refused())?;
        Ok(card)
    }

    pub(in crate::store::critical_namespaces::native_registry) fn prepare_discovery_reply(
        &mut self,
        channel: u128,
        (incoming, session): (&NativeChatMemberDependencyIncoming, &FounderHistoryProvider),
        keys: MemberContactKeys<'_>,
        caller: &RequestCancellation,
        rng: &mut impl CryptoRngCore,
    ) -> Result<FounderDependencyReply, AppError> {
        if !self.runtime_member_discovery()?.0.owns_request(incoming) {
            return Err(refused());
        }
        self.restore_first_add(caller)?;
        let (mount, fee) = self
            .work
            .recovered_founder_resources(FOUNDER_DISCOVERY_REPLY_FEE)?;
        let (verifier, _) = self.governed.as_ref().ok_or_else(refused)?.member_parts()?;
        let sdk = self.sdk.as_mut().ok_or_else(refused)?;
        sdk.bind_native_member_discovery_source(verifier, self.source.data(), keys.0, keys.1)?;
        let provider =
            sdk.select_member_dependency_access(verifier, channel, self.local.0, mount)?;
        let reply =
            prepare_discovery_reply(provider, verifier, (incoming, session), keys, fee, rng)
                .map_err(receive_refusal)?;
        self.restore_first_add(caller)?;
        Ok(reply)
    }

    pub(in crate::store::critical_namespaces::native_registry) fn pull_workspace_page(
        &mut self,
        channel: u128,
        turn:crate::store::persistence::v2_member_transport::founder_history::workspace_pull::PullTurn<'_>,
        caller: &RequestCancellation,
        rng: &mut impl CryptoRngCore,
    ) -> Result<crate::store::persistence::v2_member_transport::FounderReceiveOutcome, AppError>
    {
        self.restore_first_add(caller)?;
        let (mount, fee) = self.work.recovered_founder_resources(turn.charge())?;
        let lane = self.runtime_dependency_lane()?;
        let (verifier, _) = self.governed.as_ref().ok_or_else(refused)?.member_parts()?;
        let provider = self
            .sdk
            .as_ref()
            .ok_or_else(refused)?
            .select_member_dependency_access(verifier, channel, self.local.0, mount)?;
        let done = turn
            .run(provider, verifier, &lane, caller, fee, rng)
            .map_err(receive_refusal)?;
        self.restore_first_add(caller)?;
        Ok(done)
    }

    pub(in crate::store::critical_namespaces::native_registry) fn serve_workspace_studio(
        &mut self,
        channel: u128,
        turn:crate::store::persistence::v2_member_transport::founder_history::workspace_studio::StudioTurn<'_>,
        grants: &FounderHistoryProvider,
        caller: &RequestCancellation,
        rng: &mut impl CryptoRngCore,
    ) -> Result<crate::store::persistence::v2_member_transport::FounderReceiveOutcome, AppError>
    {
        if !self
            .runtime_dependency_lane()?
            .owns_studio_page(turn.incoming())
        {
            return Err(refused());
        }
        self.restore_first_add(caller)?;
        let (mount, fee) = self.work.recovered_founder_resources(turn.charge())?;
        let (verifier, _) = self.governed.as_ref().ok_or_else(refused)?.member_parts()?;
        let provider = self
            .sdk
            .as_ref()
            .ok_or_else(refused)?
            .select_member_dependency_access(verifier, channel, self.local.0, mount)?;
        let done = turn
            .run(provider, verifier, grants, fee, rng)
            .map_err(receive_refusal)?;
        self.restore_first_add(caller)?;
        Ok(done)
    }

    pub(in crate::store::critical_namespaces::native_registry) fn serve_workspace_file(
        &mut self,
        channel: u128,
        turn:crate::store::persistence::v2_member_transport::founder_history::workspace_files::PageTurn<'_>,
        caller: &RequestCancellation,
        rng: &mut impl CryptoRngCore,
    ) -> Result<crate::store::persistence::v2_member_transport::FounderReceiveOutcome, AppError>
    {
        use crate::store::persistence::{
            v2_member_transport::founder_history::workspace_files, workspace_wiki::WikiBinding,
        };
        if !self
            .runtime_dependency_lane()?
            .owns_file_page(turn.incoming)
        {
            return Err(refused());
        }
        self.restore_first_add(caller)?;
        let (mount, fee) = self
            .work
            .recovered_founder_resources(workspace_files::REPLY_BYTES)?;
        let (verifier, _) = self.governed.as_ref().ok_or_else(refused)?.member_parts()?;
        let original = self.source.data().genesis_public_data();
        let profile = original.profile_data();
        let binding = WikiBinding::new(
            &profile.spec().group,
            profile.id().as_bytes(),
            original.admission_data().id().as_bytes(),
            &profile.spec().founder,
        )?
        .for_document(catcoms_replication::WorkspaceDocument::Files)
        .for_founder();
        let provider = self
            .sdk
            .as_ref()
            .ok_or_else(refused)?
            .select_member_dependency_access(verifier, channel, self.local.0, mount)?;
        let result =
            self.work
                .with_recovered_founder_store(&self.selection, &self.source, |store| {
                    workspace_files::serve(provider, verifier, turn, (store, binding), fee, rng)
                        .map_err(receive_refusal)
                })?;
        self.restore_first_add(caller)?;
        Ok(result)
    }

    pub(in crate::store::critical_namespaces::native_registry) fn prepare_own_history_reply(
        &mut self,
        channel: u128,
        incoming: &NativeChatMemberDependencyIncoming,
        session: &FounderHistoryProvider,
        caller: &RequestCancellation,
        rng: &mut impl CryptoRngCore,
    ) -> Result<FounderDependencyReply, AppError> {
        if !self.runtime_dependency_lane()?.owns_request(incoming) {
            return Err(refused());
        }
        self.restore_first_add(caller)?;
        let copy = crate::store::persistence::v2_member_transport::founder_history::is_author_copy(
            incoming,
        );
        let scope = if copy {
            Some(self.history_scope(channel)?)
        } else {
            None
        };
        let (mount, fee) = self.work.recovered_founder_resources(if copy {
            FOUNDER_DEPENDENCY_REPLY_FEE
        } else {
            FOUNDER_DISCOVERY_REPLY_FEE
        })?;
        let (verifier, _) = self.governed.as_ref().ok_or_else(refused)?.member_parts()?;
        let provider = self
            .sdk
            .as_ref()
            .ok_or_else(refused)?
            .select_member_dependency_access(verifier, channel, self.local.0, mount)?;
        let context = history::outbox_context(&self.selection, &self.source)?.id();
        let admission = self
            .source
            .data()
            .genesis_public_data()
            .admission_data()
            .admission_id();
        let reply =
            self.work
                .with_recovered_founder_store(&self.selection, &self.source, |store| {
                    if let Some(scope) = scope {
                        return crate::store::persistence::v2_member_transport::founder_history::author_copy_reply(provider,
                            verifier, (incoming, session), (store, scope), fee, rng).map_err(receive_refusal);
                    }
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
                                (admission, channel),
                                cursor,
                            )
                        },
                    )
                    .map_err(receive_refusal)
                })?;
        self.restore_first_add(caller)?;
        Ok(reply)
    }

    pub(in crate::store::critical_namespaces::native_registry) fn prepare_dependency_reply(
        &mut self,
        channel: u128,
        incoming: &NativeChatMemberDependencyIncoming,
        caller: &RequestCancellation,
        rng: &mut impl CryptoRngCore,
    ) -> Result<FounderDependencyReply, AppError> {
        if !self.runtime_dependency_lane()?.owns_request(incoming) {
            return Err(refused());
        }
        self.restore_first_add(caller)?;
        if incoming
            .current_data()
            .is_some_and(|(_, wire)| OpenedV2ReviewDelivery::recognizes(wire))
        {
            return self.prepare_review_delivery_reply(incoming, caller, rng);
        }
        let scope = self.history_scope(channel)?;
        let (mount, fee) = self
            .work
            .recovered_founder_resources(FOUNDER_DEPENDENCY_REPLY_FEE)?;
        let (verifier, _) = self.governed.as_ref().ok_or_else(refused)?.member_parts()?;
        let provider = self
            .sdk
            .as_ref()
            .ok_or_else(refused)?
            .select_member_dependency_access(verifier, channel, self.local.0, mount)?;
        let reply =
            self.work
                .with_recovered_founder_store(&self.selection, &self.source, |store| {
                    let context = history::outbox_context(&self.selection, &self.source);
                    prepare_founder_dependency_reply(
                        provider,
                        incoming,
                        fee,
                        caller,
                        rng,
                        |id, rng| {
                            history::saved_dependency(store, context, &self.source, scope, id, rng)
                        },
                    )
                    .map_err(|_| refused())
                })?;
        self.restore_first_add(caller)?;
        Ok(reply)
    }

    pub fn prepare_member_ingress(
        &mut self,
        channel: u128,
        caller: RequestCancellation,
    ) -> Result<NativeTextColdFounderMemberIngress, AppError> {
        let mesh = self.actor.as_ref().ok_or_else(refused)?.borrow()?;
        let ingress = mesh.native_chat_member_ingress().ok_or_else(refused)?;
        let (topic, observation, fee) = self.prepare_member_subscription(channel, &caller)?;
        let (mount, _) = self.work.recovered_founder_resources(4096)?;
        let caller = observation.constrain(caller);
        let (owner, lifetime) = watch::channel(());
        let scope = Arc::new(IngressScope {
            lifetime,
            mount,
            caller,
        });
        let signal = scope
            .caller
            .clone()
            .with_authority(scope.clone())
            .retain_custody(Arc::new(JoinFramePayment { _fee: fee }));
        self.restore_first_add(&signal)?;
        Ok(NativeTextColdFounderMemberIngress {
            ingress,
            original: self.selection.network.clone(),
            topic,
            channel,
            owner,
            session: FounderReceiveSession {
                identity: Arc::new(()),
                signal,
            },
        })
    }

    pub(in crate::store::critical_namespaces::native_registry) fn prepare_member_subscription(
        &mut self,
        channel: u128,
        caller: &RequestCancellation,
    ) -> Result<
        (
            Topic,
            V2MemberPublicationObservation,
            CatalogReadReservation,
        ),
        AppError,
    > {
        let (route, observation, fee) = self.prepare_subscription_for(channel, caller, false)?;
        Ok((route.topic, observation, fee))
    }

    pub(in crate::store::critical_namespaces::native_registry) fn prepare_subscription_for(
        &mut self,
        channel: u128,
        caller: &RequestCancellation,
        workspace: bool,
    ) -> Result<
        (
            catcoms_sync::owner_v2::SubscriptionRoute,
            V2MemberPublicationObservation,
            CatalogReadReservation,
        ),
        AppError,
    > {
        self.restore_first_add(caller)?;
        let (mount, fee) = self.work.recovered_founder_resources(
            INGRESS_FEE
                + if workspace {
                    catcoms_net::MEMBER_DISCOVERY_RESERVATION
                } else {
                    0
                },
        )?;
        let (verifier, _) = self.governed.as_ref().ok_or_else(refused)?.member_parts()?;
        let sdk = self.sdk.as_ref().ok_or_else(refused)?;
        let (topic, observation) = if workspace {
            sdk.prepare_workspace_route(verifier, channel, mount)?
        } else {
            let (topic, observation) = sdk.prepare_member_topic(verifier, channel, mount)?;
            (topic.into(), observation)
        };
        self.restore_first_add(caller)?;
        Ok((topic, observation, fee))
    }

    pub fn receive_member_frame(
        &mut self,
        receiver: &NativeTextColdFounderMemberReceiver,
        frame: &NativeChatMemberFrame,
        admit_mutation: &dyn crate::store::FounderArchiveAdmission,
        rng: &mut impl CryptoRngCore,
    ) -> Result<Option<NativeTextFounderReceived>, AppError> {
        if !Arc::ptr_eq(&receiver.original, &self.selection.network)
            || !receiver.ingress.owns_frame(frame)
        {
            return Err(refused());
        }
        Ok(self
            .receive_selected_member_frame(
                receiver.channel,
                &receiver.session,
                frame,
                (None, admit_mutation),
                rng,
            )
            .map_err(receive_refusal)?
            .retained())
    }

    /// Receive one live frame. The refusal keeps local causes apart from a bad
    /// frame: `Busy` is worth another try, and `Failed` covers every signature
    /// and membership failure.
    pub(in crate::store::critical_namespaces::native_registry) fn receive_selected_member_frame(
        &mut self,
        channel: u128,
        session: &FounderReceiveSession,
        frame: &NativeChatMemberFrame,
        (carrier, admit_mutation): (
            Option<NativeChatMemberDependencyExchange>,
            &dyn crate::store::FounderArchiveAdmission,
        ),
        rng: &mut impl CryptoRngCore,
    ) -> Result<NativeTextFounderFrameOutcome, V2MemberSaveRefusal> {
        use V2MemberSaveRefusal as Refusal;
        if session.signal.is_cancelled() {
            return Err(Refusal::Cancelled);
        }
        let ingress = self.runtime_ingress().map_err(before_proof)?.1;
        if !ingress.owns_frame(frame) {
            return Err(Refusal::Stale);
        }
        self.restore_first_add(&session.signal)
            .map_err(before_proof)?;
        let scope = self.history_scope(channel).map_err(before_proof)?;
        let governing = self.governed.as_ref().ok_or(Refusal::Failed)?;
        let (verifier, group) = governing.member_parts().map_err(before_proof)?;
        let retired = governing.retired_member_history().map_err(before_proof)?;
        let sdk = self.sdk.as_ref().ok_or(Refusal::Failed)?;
        let (mount, _payment) = self
            .work
            .recovered_founder_resources(FRAME_FEE)
            .map_err(before_proof)?;
        let (topic, _, wire) = frame.current_data().ok_or(Refusal::Stale)?;
        let original = sdk
            .open_member_envelope(verifier, channel, topic, wire, mount)
            .map_err(|_| Refusal::Failed)?;
        let selection = &self.selection;
        let source = &self.source;
        let work = &self.work;
        let ledger = FounderReceiveLedger::capture(
            &mut self.received,
            session,
            (&scope.group, channel),
            || {
                work.recovered_founder_resources(FOUNDER_RECEIVE_LEDGER_FEE)
                    .map(|(_, fee)| fee)
                    .map_err(|_| V2MemberSaveRefusal::Busy)
            },
            |ledger| {
                ledger
                    .begin_projection_view_in(group)
                    .map_err(|_| Refusal::Unavailable)
            },
        )?;
        let check_lifetime = || {
            if session.signal.is_cancelled() || frame.current_data().is_none() {
                return Err(Refusal::Stale);
            }
            work.require_recovered_founder_source(selection, source)
                .map_err(after_proof)
        };
        let status = work
            .with_recovered_founder_store(selection, source, |store| {
                Ok(project_founder_member(
                    &original,
                    (verifier, retired),
                    &mut ledger.ledger,
                    &ledger.view,
                    (store, scope, admit_mutation),
                    |id| {
                        let context = history::outbox_context(selection, source);
                        history::saved_dependency(store, context, source, scope, id, rng)
                    },
                    check_lifetime,
                ))
            })
            .map_err(after_proof)?;
        if status == Err(Refusal::ReceiveCapacity) {
            check_lifetime()?;
            self.received = None;
        }
        let status = status?;
        if let (Some(carrier), Some(id)) = (carrier, first_founder_missing(&status)) {
            check_lifetime()?;
            let (mount, fee) = self
                .work
                .recovered_founder_resources(FOUNDER_DEPENDENCY_REPLY_FEE)
                .map_err(after_proof)?;
            let access = sdk
                .select_member_dependency_access(verifier, channel, self.local.0, mount)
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
            self.restore_first_add(&session.signal)
                .map_err(after_proof)?;
            return Ok(NativeTextFounderFrameOutcome::NeedsDependency(request));
        }
        if status != V2OrdinaryReceiveStatus::Retained(ActionState::Valid) {
            return Ok(NativeTextFounderFrameOutcome::Unresolved);
        }
        self.restore_first_add(&session.signal)
            .map_err(after_proof)?;
        let ledger = self
            .received
            .as_ref()
            .filter(|ledger| Arc::ptr_eq(&ledger.session.identity, &session.identity))
            .ok_or(Refusal::Stale)?;
        let governed = self.governed.as_mut().ok_or(Refusal::Stale)?;
        let archive =
            self.work
                .with_recovered_founder_store(&self.selection, &self.source, |store| {
                    governed.with_checked_member_parts(
                        store,
                        &self.source,
                        |verifier, _, _, require| {
                            archive_founder_member(
                                (store, scope),
                                &original,
                                (&ledger.ledger, verifier),
                                rng,
                                |dependency, rng| {
                                    let context =
                                        history::outbox_context(&self.selection, &self.source);
                                    history::saved_dependency(
                                        store,
                                        context,
                                        &self.source,
                                        scope,
                                        dependency,
                                        rng,
                                    )
                                },
                                || {
                                    if session.signal.is_cancelled()
                                        || frame.current_data().is_none()
                                    {
                                        return Err(refused());
                                    }
                                    require()
                                },
                            )
                        },
                    )
                });
        self.restore_first_add(&session.signal)
            .map_err(after_proof)?;
        if !ingress.owns_frame(frame) {
            return Err(Refusal::Stale);
        }
        Ok(NativeTextFounderFrameOutcome::Retained(
            NativeTextFounderReceived::from_original(&original, archive),
        ))
    }

    pub(in crate::store::critical_namespaces::native_registry) fn recover_selected_dependency(
        &mut self,
        channel: u128,
        session: &FounderReceiveSession,
        response: &NativeTextFounderDependencyResponse,
        (carrier, admit_mutation): (
            Option<NativeChatMemberDependencyExchange>,
            &dyn crate::store::FounderArchiveAdmission,
        ),
        rng: &mut impl CryptoRngCore,
    ) -> Result<NativeTextFounderFrameOutcome, V2MemberSaveRefusal> {
        use V2MemberSaveRefusal as Refusal;
        // A response that is no longer current is `Stale`.
        let require_response = || response.require_current(session);
        require_response()?;
        self.restore_first_add(&session.signal)
            .map_err(before_proof)?;
        let scope = self.history_scope(channel).map_err(before_proof)?;
        let governing = self.governed.as_ref().ok_or(Refusal::Failed)?;
        let (verifier, group) = governing.member_parts().map_err(before_proof)?;
        let retired = governing.retired_member_history().map_err(before_proof)?;
        let sdk = self.sdk.as_ref().ok_or(Refusal::Failed)?;
        let (mount, _fee) = self
            .work
            .recovered_founder_resources(FRAME_FEE)
            .map_err(before_proof)?;
        let access = sdk
            .select_member_dependency_access(verifier, channel, self.local.0, mount)
            .map_err(|_| Refusal::Failed)?;
        let Some(original) = response.open(access, verifier, session)? else {
            return Ok(NativeTextFounderFrameOutcome::Unresolved);
        };
        let selection = &self.selection;
        let source = &self.source;
        let work = &self.work;
        let ledger = FounderReceiveLedger::capture(
            &mut self.received,
            session,
            (&scope.group, channel),
            || {
                work.recovered_founder_resources(FOUNDER_RECEIVE_LEDGER_FEE)
                    .map(|(_, fee)| fee)
                    .map_err(|_| V2MemberSaveRefusal::Busy)
            },
            |ledger| {
                ledger
                    .begin_projection_view_in(group)
                    .map_err(|_| Refusal::Unavailable)
            },
        )?;
        let check_lifetime = || {
            require_response()?;
            work.require_recovered_founder_source(selection, source)
                .map_err(after_proof)?;
            require_response()
        };
        let status = work
            .with_recovered_founder_store(selection, source, |store| {
                if response.is_archive_recovery() && !store.has_mounted_shared_history()? {
                    return Ok(Err(Refusal::Unavailable));
                }
                Ok(project_founder_member(
                    &original,
                    (verifier, retired),
                    &mut ledger.ledger,
                    &ledger.view,
                    (store, scope, admit_mutation),
                    |id| {
                        let context = history::outbox_context(selection, source);
                        history::saved_dependency(store, context, source, scope, id, rng)
                    },
                    check_lifetime,
                ))
            })
            .map_err(after_proof)?;
        if status == Err(Refusal::ReceiveCapacity) {
            check_lifetime()?;
            self.received = None;
        }
        let status = status?;
        if let (Some(carrier), Some(id)) = (carrier, first_founder_missing(&status)) {
            require_response()?;
            let (mount, fee) = work
                .recovered_founder_resources(FOUNDER_DEPENDENCY_REPLY_FEE)
                .map_err(after_proof)?;
            let access = sdk
                .select_member_dependency_access(verifier, channel, self.local.0, mount)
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
            self.restore_first_add(&session.signal)
                .map_err(after_proof)?;
            return Ok(NativeTextFounderFrameOutcome::NeedsDependency(request));
        }
        if status != V2OrdinaryReceiveStatus::Retained(ActionState::Valid) {
            return Ok(NativeTextFounderFrameOutcome::Unresolved);
        }
        self.restore_first_add(&session.signal)
            .map_err(after_proof)?;
        let ledger = self
            .received
            .as_ref()
            .filter(|ledger| Arc::ptr_eq(&ledger.session.identity, &session.identity))
            .ok_or(Refusal::Stale)?;
        let governed = self.governed.as_mut().ok_or(Refusal::Stale)?;
        let archive =
            self.work
                .with_recovered_founder_store(&self.selection, &self.source, |store| {
                    governed.with_checked_member_parts(
                        store,
                        &self.source,
                        |verifier, _, _, require| {
                            archive_founder_member(
                                (store, scope),
                                &original,
                                (&ledger.ledger, verifier),
                                rng,
                                |dependency, rng| {
                                    let context =
                                        history::outbox_context(&self.selection, &self.source);
                                    history::saved_dependency(
                                        store,
                                        context,
                                        &self.source,
                                        scope,
                                        dependency,
                                        rng,
                                    )
                                },
                                || {
                                    require_response().map_err(|_| refused())?;
                                    require()?;
                                    require_response().map_err(|_| refused())
                                },
                            )
                        },
                    )
                });
        self.restore_first_add(&session.signal)
            .map_err(after_proof)?;
        require_response()?;
        Ok(NativeTextFounderFrameOutcome::Retained(
            NativeTextFounderReceived::from_original(&original, archive),
        ))
    }

    pub fn read_member_projection(
        &mut self,
        channel: u128,
        create: ActionId,
        caller: &RequestCancellation,
    ) -> Result<Option<NativeTextJoinedMemberProjection>, AppError> {
        self.restore_first_add(caller)?;
        let Some(received) = self.received.as_ref().filter(|received| {
            !received.session.signal.is_cancelled()
                && received.ledger.realm().channel() == channel
                && received.ledger.action(create).is_some()
        }) else {
            return Ok(None);
        };
        let (_, fee) = self
            .work
            .recovered_founder_resources(2 * MAX_ACTION_BYTES + 32 * 1024)?;
        let projection = received
            .ledger
            .guarded_projection(create, FOUNDER_RECEIVE_WORK)
            .map_err(|_| refused())?;
        let signal = caller.clone().with_authority(Arc::new(ProjectionScope {
            receiver: received.session.signal.clone(),
            caller: caller.clone(),
        }));
        if signal.is_cancelled() {
            return Err(refused());
        }
        Ok(Some(NativeTextJoinedMemberProjection::from_live(
            projection, signal, fee,
        )))
    }
}
