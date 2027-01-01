//! Bind one received session to the exact native founder runtime and mesh.
catcoms_rt::redacted_debug! {
    [R: CryptoRngCore] NativeTextFounderMemberIngressPreparation<R>;
    [R: CryptoRngCore] NativeTextFounderMemberReceiver<R>;
    [R: CryptoRngCore] NativeTextFounderDependencyProvider<R>;
}

use super::super::super::governed::{
    NativeTextFounderReviewExchange, NativeTextFounderReviewReply, NativeTextFounderReviewResult,
    NativeTextFounderReviewSweep,
};
use super::*;
use crate::store::critical_namespaces::native_registry::founder_review_intake::{
    FounderReviewCommand, FounderReviewOutcome,
};
use crate::store::persistence::v2_member_transport::founder_history::{
    FounderHistoryProvider, FOUNDER_DISCOVERY_STATE_FEE,
};
use crate::store::persistence::v2_member_transport::{
    FounderReceiveOperation, FounderReceiveOutcome, FounderReceiveSession,
    NativeTextFounderDependencyResponse, NativeTextFounderFrameOutcome, NativeTextFounderReceived,
};
use crate::store::persistence::v2_shared_history::SharedHistoryActionQuery;
use crate::store::{NativeTextFounderAudit, NativeTextJoinedArchivedActions};
use catcoms_net::{
    NativeChatDiscovery, NativeChatMemberDependencyIncoming, NativeChatMemberDependencyRequests,
    NativeChatMemberFrame, NativeChatMemberGossip, NativeChatMemberGossipError,
    NativeChatMemberGossipEvent, NativeChatMemberIngress,
};
use catcoms_replication::chat::owner_facts::OwnerFactId;
use catcoms_replication::chat::ActionId;
use catcoms_rt::{
    Clock, NativeChatKeyEnds, NativeChatKeyPurpose, RequestAuthority, SystemClock, Topic,
};
use catcoms_sync::owner_v2::{
    OpenedV2MemberDiscovery, OpenedV2MemberHistoryRequest, V2RemovedReviewQuery,
    MAX_V2_MEMBER_TRANSPORT_BYTES,
};
use catcoms_sync::V2_MEMBER_CONTACT_BYTES;
use std::time::Duration;
use tokio::sync::watch;

mod archive_recovery;
use crate::store::NativeTextFounderArchivePeers;

struct IngressPayment {
    _fee: CatalogReadReservation,
}

impl std::fmt::Debug for IngressPayment {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("FounderIngressPayment")
            .finish_non_exhaustive()
    }
}

pub struct NativeTextFounderMemberIngressPreparation<R: CryptoRngCore> {
    channel: u128,
    topic: Topic,
    ingress: NativeChatMemberIngress,
    row: NativeTextRuntimeSelection<catcoms_net::MeshService, R>,
    session: FounderReceiveSession,
    owner: watch::Sender<bool>,
    _fee: Arc<IngressPayment>,
}

pub struct NativeTextFounderMemberReceiver<R: CryptoRngCore> {
    _owner: watch::Sender<bool>,
    receiver: NativeChatMemberGossip,
    channel: u128,
    ingress: NativeChatMemberIngress,
    row: NativeTextRuntimeSelection<catcoms_net::MeshService, R>,
    session: FounderReceiveSession,
}

#[derive(Debug)]
struct DependencyScope(
    RequestCancellation,
    Option<catcoms_replication::chat::V2LiveMemberObservation>,
    Option<Arc<dyn RequestAuthority>>,
);

#[async_trait::async_trait]
impl RequestAuthority for DependencyScope {
    fn authorized(&self) -> bool {
        !self.0.is_cancelled()
            && self
                .1
                .as_ref()
                .is_none_or(|requester| requester.is_live_cached())
            && self.2.as_ref().is_none_or(|grant| grant.authorized())
    }

    async fn revoked(&self) {
        if !self.authorized() {
            return;
        }
        // The original founder publication observation also retires on
        // selected epoch changes. The requester test repeats at delivery.
        let mut retiring = self.0.clone();
        if let Some(grant) = &self.2 {
            tokio::select! {
                _ = retiring.cancelled() => {}
                _ = grant.revoked() => {}
            }
        } else {
            retiring.cancelled().await;
        }
    }
}

pub struct NativeTextFounderDependencyProvider<R: CryptoRngCore> {
    _owner: watch::Sender<bool>,
    row: NativeTextRuntimeSelection<catcoms_net::MeshService, R>,
    channel: u128,
    signal: RequestCancellation,
    requests: NativeChatMemberDependencyRequests,
    discovery: Option<FounderDiscoveryRequests>,
    discovery_pool: CriticalCatalogReadPool,
}

struct FounderDiscoveryRequests {
    _owner: watch::Sender<bool>,
    lane: NativeChatDiscovery,
    requests: NativeChatMemberDependencyRequests,
    state: Arc<FounderHistoryProvider>,
    files_attached: bool,
    studio_attached: bool,
}

/// One file responder on the original member mesh. Losing the discovery scope
/// revokes this observation, including any disk task running on another thread.
pub struct NativeWorkspaceFileProvider<R: CryptoRngCore> {
    row: NativeTextRuntimeSelection<catcoms_net::MeshService, R>,
    channel: u128,
    signal: RequestCancellation,
    state: Arc<FounderHistoryProvider>,
}
catcoms_rt::redacted_debug! {[R:CryptoRngCore] NativeWorkspaceFileProvider<R>;}
impl<R: CryptoRngCore> NativeTextFounderDependencyProvider<R> {
    pub fn take_file_requests(
        &mut self,
    ) -> Option<(
        NativeChatMemberDependencyRequests,
        NativeWorkspaceFileProvider<R>,
    )> {
        self.take_workspace_requests(false)
    }
    pub fn take_studio_requests(
        &mut self,
    ) -> Option<(
        NativeChatMemberDependencyRequests,
        NativeWorkspaceFileProvider<R>,
    )> {
        self.take_workspace_requests(true)
    }
    fn take_workspace_requests(
        &mut self,
        studio: bool,
    ) -> Option<(
        NativeChatMemberDependencyRequests,
        NativeWorkspaceFileProvider<R>,
    )> {
        if self.discovery.is_none() {
            self.discovery = self.try_attach_discovery();
        }
        let discovery = self.discovery.as_mut()?;
        let attached = if studio {
            &mut discovery.studio_attached
        } else {
            &mut discovery.files_attached
        };
        if *attached {
            return None;
        }
        let signal = discovery.state.file_scope();
        let lane = self.row.original.dependency_lane.as_ref()?;
        let authority = Arc::new(DependencyScope(signal.clone(), None, None));
        let requests = if studio {
            lane.attach_studio_pages(authority)
        } else {
            lane.attach_file_pages(authority)
        }
        .ok()?;
        *attached = true;
        Some((
            requests,
            NativeWorkspaceFileProvider {
                row: self.row.clone(),
                channel: self.channel,
                state: discovery.state.clone(),
                signal,
            },
        ))
    }
    /// Observe this provider's original signed holder grants for ordinary
    /// archive recovery. The holder independently checks each request.
    pub fn archive_peers(&self) -> Option<NativeTextFounderArchivePeers> {
        self.discovery
            .as_ref()
            .map(|discovery| NativeTextFounderArchivePeers::observe(&discovery.state))
    }

    /// Identify the current original Discovery responder for native
    /// scheduling. The serving path still validates the exact request.
    /// After a successful response, wake founder replay at most twice per
    /// currently authorized peer connection. This creates no routing grant.
    pub fn take_workspace_replay(
        &self,
        peer: catcoms_rt::PeerId,
        connection: &catcoms_rt::ConnectionLease,
        discovery_reply: bool,
    ) -> bool {
        self.discovery.as_ref().is_some_and(|d| {
            d.state
                .take_workspace_replay(peer, connection, discovery_reply)
        })
    }

    pub fn owns_discovery_request(&self, request: &NativeChatMemberDependencyIncoming) -> bool {
        self.discovery
            .as_ref()
            .is_some_and(|discovery| discovery.lane.owns_request(request))
    }

    pub async fn next(&mut self) -> Option<NativeChatMemberDependencyIncoming> {
        loop {
            if self.row.original.member_discovery.is_none() {
                return self.requests.next().await;
            }
            if self.discovery.is_none() && !self.signal.is_cancelled() {
                self.discovery = self.try_attach_discovery();
            }
            if let Some(discovery) = self.discovery.as_mut() {
                let incoming = tokio::select! {
                    incoming = self.requests.next() => return incoming,
                    incoming = discovery.requests.next() => incoming,
                };
                if incoming.is_some() {
                    return incoming;
                }
                self.discovery = None;
            }
            // Discovery pays and attaches independently. Either resource
            // may be busy while established exact dependency serving works.
            tokio::select! {
                incoming = self.requests.next() => return incoming,
                _ = SystemClock.sleep(Duration::from_millis(500)) => {}
            }
        }
    }

    fn try_attach_discovery(&self) -> Option<FounderDiscoveryRequests> {
        let (lane, listener) = self.row.original.member_discovery.as_ref()?;
        let fee = self
            .discovery_pool
            .try_reserve(FOUNDER_DISCOVERY_STATE_FEE)
            .ok()?;
        let (_owner, live) = watch::channel(false);
        let signal = RequestCancellation::new(live, None)
            .with_authority(Arc::new(DependencyScope(self.signal.clone(), None, None)));
        let requests = lane
            .try_attach(Arc::new(DependencyScope(signal.clone(), None, None)))
            .ok()?;
        Some(FounderDiscoveryRequests {
            _owner,
            lane: lane.clone(),
            requests,
            files_attached: false,
            studio_attached: false,
            state: Arc::new(FounderHistoryProvider::new(*listener, signal, fee)),
        })
    }
}

impl<R: CryptoRngCore> NativeTextFounderMemberIngressPreparation<R> {
    pub async fn open(
        self,
    ) -> Result<NativeTextFounderMemberReceiver<R>, NativeChatMemberGossipError> {
        let signal = self.session.signal.clone().retain_custody(self._fee);
        let receiver = self
            .ingress
            .clone()
            .open(self.topic, MAX_V2_MEMBER_TRANSPORT_BYTES, signal)
            .await?;
        Ok(NativeTextFounderMemberReceiver {
            _owner: self.owner,
            receiver,
            channel: self.channel,
            ingress: self.ingress,
            row: self.row,
            session: self.session,
        })
    }
}

impl<R: CryptoRngCore> NativeTextFounderMemberReceiver<R> {
    pub async fn next(&mut self) -> Option<NativeChatMemberGossipEvent> {
        self.receiver.next().await
    }
}

impl<R: CryptoRngCore> NativeTextMemberPreparation<catcoms_net::MeshService, R> {
    /// Sign the original governed founder listener. Another member may use
    /// this card to approve the founder under the ordinary contact policy.
    /// Neither sharing nor signing installs an approval.
    pub fn sign_founder_contact(
        self,
        channel: u128,
        caller: &RequestCancellation,
    ) -> Result<[u8; V2_MEMBER_CONTACT_BYTES], V2MemberSaveRefusal> {
        use V2MemberSaveRefusal as Refusal;
        let (peer, port) = self
            .row
            .original
            .member_discovery
            .as_ref()
            .map(|(_, listener)| *listener)
            .ok_or(Refusal::Unavailable)?;
        let (cell, (keys, mut contact)) = self.prepare_using_issuer(|source, command| {
            let keys = NativeFounderKeys::prepare(source, command)?;
            let contact = source
                .prepare_cut(command, NativeChatKeyPurpose::MemberContact)
                .map_err(|_| refused())?;
            Ok((keys, contact))
        })?;
        let native = keys.original.clone();
        let mut ends = NativeChatKeyEnds::new();
        let signal = connected::constrain_founder_transport(
            self.scope.clone(),
            contact.observe_current(),
            caller.clone(),
            None,
        );
        let operation = FounderReceiveOperation::ShareContact(
            (&peer, port),
            (&native, &mut contact, &mut ends),
        );
        match self
            .finish_prepared((cell, keys))?
            .run_founder_member_receive(channel, operation, &signal)?
        {
            FounderReceiveOutcome::Contact(card) => Ok(card),
            _ => Err(Refusal::Failed),
        }
    }

    pub fn attach_founder_dependency_provider(
        self,
        channel: u128,
        caller: RequestCancellation,
    ) -> Result<NativeTextFounderDependencyProvider<R>, V2MemberSaveRefusal> {
        use V2MemberSaveRefusal as Refusal;
        let row = self.row.clone();
        let lane = row
            .original
            .dependency_lane
            .as_ref()
            .ok_or(Refusal::Unavailable)?;
        let discovery_pool = self.budget.metadata.pool.clone();
        let (cell, mut keys) = self.prepare_keys()?;
        let source = keys.member_entry().1.observe_current();
        let (owner, live) = watch::channel(false);
        let caller =
            connected::constrain_founder_transport(self.scope.clone(), source, caller, Some(live));
        let FounderReceiveOutcome::Subscription(_, observation, fee) = self
            .finish_prepared((cell, keys))?
            .run_founder_member_receive(
                channel,
                FounderReceiveOperation::Subscription { workspace: false },
                &caller,
            )?
        else {
            return Err(Refusal::Failed);
        };
        let signal = observation
            .constrain(caller)
            .retain_custody(Arc::new(IngressPayment { _fee: fee }));
        let requests = lane
            .try_attach(Arc::new(DependencyScope(signal.clone(), None, None)))
            .ok_or(Refusal::Busy)?;
        Ok(NativeTextFounderDependencyProvider {
            _owner: owner,
            row,
            channel,
            signal,
            requests,
            discovery: None,
            discovery_pool,
        })
    }

    pub fn prepare_founder_workspace_exchange(
        self,
        channel: u128,
        holder: &crate::store::NativeTextFounderArchivePeer,
        query: crate::store::NativeWorkspaceQuery,
        previous: Option<&crate::store::NativeWorkspacePage>,
        caller: &RequestCancellation,
    ) -> Result<crate::store::NativeFounderWorkspaceExchange, V2MemberSaveRefusal> {
        use crate::store::persistence::v2_member_transport::founder_history::workspace_pull::PullTurn;
        match self.founder_workspace_pull(
            channel,
            PullTurn::Prepare(holder, query, previous),
            caller,
        )? {
            FounderReceiveOutcome::WorkspaceExchange(exchange) => Ok(*exchange),
            _ => Err(V2MemberSaveRefusal::Failed),
        }
    }
    pub fn open_founder_workspace_reply(
        self,
        channel: u128,
        reply: &crate::store::NativeFounderWorkspaceReply,
        caller: &RequestCancellation,
    ) -> Result<crate::store::NativeWorkspacePage, V2MemberSaveRefusal> {
        use crate::store::persistence::v2_member_transport::founder_history::workspace_pull::PullTurn;
        match self.founder_workspace_pull(channel, PullTurn::Open(reply), caller)? {
            FounderReceiveOutcome::WorkspacePage(page) => Ok(page),
            _ => Err(V2MemberSaveRefusal::Failed),
        }
    }
    fn founder_workspace_pull(
        self,
        channel: u128,
        turn:crate::store::persistence::v2_member_transport::founder_history::workspace_pull::PullTurn<'_>,
        caller: &RequestCancellation,
    ) -> Result<FounderReceiveOutcome, V2MemberSaveRefusal> {
        let lane = self
            .row
            .original
            .dependency_lane
            .clone()
            .ok_or(V2MemberSaveRefusal::Unavailable)?;
        self.finish()?.run_founder_member_receive(
            channel,
            FounderReceiveOperation::WorkspacePull(turn, &lane),
            caller,
        )
    }

    fn founder_studio_turn(
        self,
        provider: &NativeWorkspaceFileProvider<R>,
        turn: crate::store::persistence::v2_member_transport::founder_history::workspace_studio::StudioTurn<'_>,
    ) -> Result<FounderReceiveOutcome, V2MemberSaveRefusal> {
        if !self.row.same_original(&provider.row)
            || provider.signal.is_cancelled()
            || !self
                .row
                .original
                .dependency_lane
                .as_ref()
                .is_some_and(|lane| lane.owns_studio_page(turn.incoming()))
        {
            return Err(V2MemberSaveRefusal::Stale);
        }
        self.finish()?.run_founder_member_receive(
            provider.channel,
            FounderReceiveOperation::StudioPage(turn, &provider.state),
            &provider.signal,
        )
    }
    pub fn open_founder_studio_request(
        self,
        provider: &NativeWorkspaceFileProvider<R>,
        incoming: &mut Option<NativeChatMemberDependencyIncoming>,
    ) -> Result<crate::store::NativeStudioInbound, V2MemberSaveRefusal> {
        use crate::store::persistence::v2_member_transport::founder_history::workspace_studio::StudioTurn;
        let request = incoming.as_ref().ok_or(V2MemberSaveRefusal::Cancelled)?;
        match self.founder_studio_turn(provider, StudioTurn::Open(request))? {
            FounderReceiveOutcome::StudioOpened(grant) => grant.admit(incoming),
            _ => Err(V2MemberSaveRefusal::Failed),
        }
    }
    pub fn finish_founder_studio_request(
        self,
        provider: &NativeWorkspaceFileProvider<R>,
        ticket: &mut Option<crate::store::NativeStudioInbound>,
        answer: &crate::store::NativeStudioAnswer,
    ) -> Result<(), V2MemberSaveRefusal> {
        use crate::store::persistence::v2_member_transport::founder_history::workspace_studio::StudioTurn;
        let original = ticket.as_ref().ok_or(V2MemberSaveRefusal::Cancelled)?;
        match self.founder_studio_turn(provider, StudioTurn::Finish(original, answer))? {
            FounderReceiveOutcome::StudioSealed(wire) => {
                let original = ticket.take().ok_or(V2MemberSaveRefusal::Cancelled)?;
                original
                    .request
                    .respond(
                        wire.into(),
                        Arc::new(DependencyScope(
                            answer.scope(original.proof.scope),
                            None,
                            None,
                        )),
                        original.proof.fee,
                    )
                    .map_err(|_| V2MemberSaveRefusal::Cancelled)?;
                Ok(())
            }
            _ => Err(V2MemberSaveRefusal::Failed),
        }
    }

    /// The first turn prepares an affine disk task. After its completion the next
    /// turn reopens the exact wire on the same connection and submits under its grant.
    pub fn workspace_file_page(
        self,
        provider: &NativeWorkspaceFileProvider<R>,
        incoming: &mut Option<NativeChatMemberDependencyIncoming>,
        cached: Option<&Arc<crate::store::NativeWorkspaceSourceRead>>,
    ) -> Result<Option<crate::store::NativeWorkspaceSourceTask>, V2MemberSaveRefusal> {
        use V2MemberSaveRefusal as Refusal;
        let request = incoming.as_ref().ok_or(Refusal::Cancelled)?;
        if !self.row.same_original(&provider.row)
            || provider.signal.is_cancelled()
            || !self
                .row
                .original
                .dependency_lane
                .as_ref()
                .is_some_and(|lane| lane.owns_file_page(request))
        {
            return Err(Refusal::Stale);
        }
        let turn=crate::store::persistence::v2_member_transport::founder_history::workspace_files::PageTurn{
            incoming:request,grants:&provider.state,cached};
        match self.finish()?.run_founder_member_receive(
            provider.channel,
            FounderReceiveOperation::FilePage(turn),
            &provider.signal,
        )? {
            FounderReceiveOutcome::ReleaseFileRead => Ok(None),
            FounderReceiveOutcome::FileRead(task) => Ok(Some(task)),
            FounderReceiveOutcome::Dependency(reply) => {
                let signal = reply.observation.constrain(provider.signal.clone());
                incoming
                    .take()
                    .ok_or(Refusal::Cancelled)?
                    .respond(
                        reply.wire,
                        Arc::new(DependencyScope(signal, reply.requester, reply.approval)),
                        Arc::new(IngressPayment { _fee: reply.fee }),
                    )
                    .map_err(|_| Refusal::Cancelled)?;
                Ok(None)
            }
            _ => Err(Refusal::Failed),
        }
    }

    pub fn serve_founder_dependency_request(
        self,
        provider: &NativeTextFounderDependencyProvider<R>,
        incoming: NativeChatMemberDependencyIncoming,
    ) -> Result<(), V2MemberSaveRefusal> {
        use V2MemberSaveRefusal as Refusal;
        if !self.row.same_original(&provider.row) {
            return Err(Refusal::Stale);
        }
        let (_, wire) = incoming.current_data().ok_or(Refusal::Cancelled)?;
        let discovery = provider.discovery.as_ref();
        let outcome = if provider.owns_discovery_request(&incoming) {
            if !OpenedV2MemberDiscovery::recognizes(wire) {
                return Err(Refusal::Stale);
            }
            let state = &discovery.ok_or(Refusal::Stale)?.state;
            self.require_current()?;
            if provider.signal.is_cancelled() {
                return Err(Refusal::Cancelled);
            }
            // A fresh founder has no remote members before the first governing
            // Head. Once a member joins, its first workspace edit may arrive
            // before this founder has any chat outbox or local documents.
            if self.row.lacks_installed_governing_head() {
                return Err(Refusal::Unavailable);
            }
            let (cell, (keys, mut contact)) = self.prepare_using_issuer(|source, command| {
                let keys = NativeFounderKeys::prepare(source, command)?;
                let contact = source
                    .prepare_cut(command, NativeChatKeyPurpose::MemberContact)
                    .map_err(|_| refused())?;
                Ok((keys, contact))
            })?;
            let native = keys.original.clone();
            let mut ends = NativeChatKeyEnds::new();
            self.finish_prepared((cell, keys))?
                .run_founder_member_receive(
                    provider.channel,
                    FounderReceiveOperation::Discovery(
                        &incoming,
                        state,
                        (&native, &mut contact, &mut ends),
                    ),
                    &provider.signal,
                )?
        } else {
            if !self
                .row
                .original
                .dependency_lane
                .as_ref()
                .is_some_and(|lane| lane.owns_request(&incoming))
            {
                return Err(Refusal::Stale);
            }
            let operation = if OpenedV2MemberHistoryRequest::recognizes(wire)
                || catcoms_sync::owner_v2::OpenedAuthorCopyRequest::recognizes(wire)
            {
                let state = &discovery.ok_or(Refusal::Stale)?.state;
                FounderReceiveOperation::OwnHistory(&incoming, state)
            } else {
                FounderReceiveOperation::Dependency(&incoming)
            };
            self.finish()?.run_founder_member_receive(
                provider.channel,
                operation,
                &provider.signal,
            )?
        };
        let FounderReceiveOutcome::Dependency(reply) = outcome else {
            return Err(Refusal::Failed);
        };
        let signal = reply.observation.constrain(provider.signal.clone());
        incoming
            .respond(
                reply.wire,
                Arc::new(DependencyScope(signal, reply.requester, reply.approval)),
                Arc::new(IngressPayment { _fee: reply.fee }),
            )
            .map_err(|_| Refusal::Cancelled)
    }

    pub fn prepare_founder_member_ingress(
        self,
        channel: u128,
        caller: RequestCancellation,
    ) -> Result<NativeTextFounderMemberIngressPreparation<R>, V2MemberSaveRefusal> {
        use V2MemberSaveRefusal as Refusal;
        let ingress = self
            .row
            .original
            .member_ingress
            .clone()
            .ok_or(Refusal::Unavailable)?;
        let row = self.row.clone();
        let (cell, mut keys) = self.prepare_keys()?;
        let source = keys.member_entry().1.observe_current();
        let (owner, live) = watch::channel(false);
        let caller =
            connected::constrain_founder_transport(self.scope.clone(), source, caller, Some(live));
        let result = self
            .finish_prepared((cell, keys))?
            .run_founder_member_receive(
                channel,
                FounderReceiveOperation::Subscription { workspace: false },
                &caller,
            )?;
        let FounderReceiveOutcome::Subscription(topic, observation, fee) = result else {
            return Err(Refusal::Failed);
        };
        let signal = observation.constrain(caller);
        if signal.is_cancelled() {
            return Err(Refusal::Cancelled);
        }
        Ok(NativeTextFounderMemberIngressPreparation {
            channel,
            topic: topic.topic,
            ingress,
            row,
            owner,
            session: FounderReceiveSession {
                identity: Arc::new(()),
                signal,
            },
            _fee: Arc::new(IngressPayment { _fee: fee }),
        })
    }

    pub fn prepare_workspace_subscription(
        self,
        channel: u128,
        current_contacts: std::sync::Weak<std::sync::Mutex<Option<NativeTextFounderArchivePeers>>>,
        caller: RequestCancellation,
    ) -> Result<crate::store::NativeWorkspaceSubscription, V2MemberSaveRefusal> {
        use V2MemberSaveRefusal as Refusal;
        let ingress = self
            .row
            .original
            .workspace_ingress
            .clone()
            .ok_or(Refusal::Unavailable)?;

        let (cell, mut keys) = self.prepare_keys()?;
        let founder = keys.member_entry().0.clone();
        let source = keys.member_entry().1.observe_current();
        let (owner, live) = watch::channel(false);
        let caller =
            connected::constrain_founder_transport(self.scope.clone(), source, caller, Some(live));
        let result = self
            .finish_prepared((cell, keys))?
            .run_founder_member_receive(
                channel,
                FounderReceiveOperation::Subscription { workspace: true },
                &caller,
            )?;
        let FounderReceiveOutcome::Subscription(topic, observation, fee) = result else {
            return Err(Refusal::Failed);
        };
        let signal = observation.constrain(caller);
        if signal.is_cancelled() {
            return Err(Refusal::Cancelled);
        }
        Ok(crate::store::NativeWorkspaceSubscription {
            publisher: None,
            issuer: founder,
            contacts: Arc::new(move |peer, connection| {
                let current = current_contacts.upgrade()?;
                let peers = current.try_lock().ok()?;
                peers.as_ref()?.workspace_contact(peer, connection)
            }),
            ingress,
            discovery: topic.discovery,
            topic: topic.topic,
            owner,
            scope: signal.retain_custody(Arc::new(IngressPayment { _fee: fee })),
        })
    }

    pub fn receive_founder_member(
        self,
        receiver: &NativeTextFounderMemberReceiver<R>,
        frame: &NativeChatMemberFrame,
        admit_mutation: &dyn crate::store::FounderArchiveAdmission,
    ) -> Result<Option<NativeTextFounderReceived>, V2MemberSaveRefusal> {
        Ok(self
            .receive_founder_frame(receiver, frame, false, admit_mutation)?
            .retained())
    }

    pub fn receive_founder_member_with_recovery(
        self,
        receiver: &NativeTextFounderMemberReceiver<R>,
        frame: &NativeChatMemberFrame,
        admit_mutation: &dyn crate::store::FounderArchiveAdmission,
    ) -> Result<NativeTextFounderFrameOutcome, V2MemberSaveRefusal> {
        self.receive_founder_frame(receiver, frame, true, admit_mutation)
    }

    fn receive_founder_frame(
        self,
        receiver: &NativeTextFounderMemberReceiver<R>,
        frame: &NativeChatMemberFrame,
        recovery: bool,
        admit_mutation: &dyn crate::store::FounderArchiveAdmission,
    ) -> Result<NativeTextFounderFrameOutcome, V2MemberSaveRefusal> {
        use V2MemberSaveRefusal as Refusal;
        if !self.row.same_original(&receiver.row) || !receiver.ingress.owns_frame(frame) {
            return Err(Refusal::Stale);
        }
        let carrier = if recovery {
            self.row
                .original
                .dependency_lane
                .as_ref()
                .and_then(|lane| lane.capture_frame_request(&frame.observe()))
        } else {
            None
        };
        match self.finish()?.run_founder_member_receive(
            receiver.channel,
            FounderReceiveOperation::Frame(frame, &receiver.session, carrier, admit_mutation),
            &receiver.session.signal,
        )? {
            FounderReceiveOutcome::Frame(action) => Ok(action),
            _ => Err(Refusal::Failed),
        }
    }

    pub fn recover_founder_dependency(
        self,
        receiver: &NativeTextFounderMemberReceiver<R>,
        response: &NativeTextFounderDependencyResponse,
        admit_mutation: &dyn crate::store::FounderArchiveAdmission,
    ) -> Result<bool, V2MemberSaveRefusal> {
        Ok(self
            .recover_founder_dependency_with_followup(receiver, response, false, admit_mutation)?
            .retained()
            .is_some())
    }

    pub fn recover_founder_dependency_with_followup(
        self,
        receiver: &NativeTextFounderMemberReceiver<R>,
        response: &NativeTextFounderDependencyResponse,
        followup: bool,
        admit_mutation: &dyn crate::store::FounderArchiveAdmission,
    ) -> Result<NativeTextFounderFrameOutcome, V2MemberSaveRefusal> {
        use V2MemberSaveRefusal as Refusal;
        if !self.row.same_original(&receiver.row) {
            return Err(Refusal::Stale);
        }
        response.require_current(&receiver.session)?;
        let carrier = if followup {
            self.row
                .original
                .dependency_lane
                .as_ref()
                .and_then(|lane| response.capture_followup(lane))
        } else {
            None
        };
        match self.finish()?.run_founder_member_receive(
            receiver.channel,
            FounderReceiveOperation::Recover(response, &receiver.session, carrier, admit_mutation),
            &receiver.session.signal,
        )? {
            FounderReceiveOutcome::Recovered(retained) => Ok(retained),
            _ => Err(Refusal::Failed),
        }
    }

    pub fn read_founder_member_projection(
        self,
        channel: u128,
        action: ActionId,
        caller: &RequestCancellation,
    ) -> Result<Option<NativeTextJoinedMemberProjection>, V2MemberSaveRefusal> {
        match self.finish()?.run_founder_member_receive(
            channel,
            FounderReceiveOperation::Read(action),
            caller,
        )? {
            FounderReceiveOutcome::Read(projected) => {
                Ok(projected.map(|(projection, signal, fee)| {
                    NativeTextJoinedMemberProjection::from_live(projection, signal, fee)
                }))
            }
            FounderReceiveOutcome::RecoveredProjection(projected) => Ok(projected),
            _ => Err(V2MemberSaveRefusal::Failed),
        }
    }

    pub fn archived_founder_action_page(
        self,
        channel: u128,
        after: Option<ActionId>,
        limit: usize,
        caller: &RequestCancellation,
    ) -> Result<Option<NativeTextJoinedArchivedActions>, V2MemberSaveRefusal> {
        let query = SharedHistoryActionQuery {
            target: None,
            after,
            limit,
        };
        match self.finish()?.run_founder_member_receive(
            channel,
            FounderReceiveOperation::ArchivePage(query),
            caller,
        )? {
            FounderReceiveOutcome::ArchivePage(page) => {
                Ok(page.map(NativeTextJoinedArchivedActions))
            }
            _ => Err(V2MemberSaveRefusal::Failed),
        }
    }

    pub fn archived_founder_message_projection(
        self,
        channel: u128,
        action: ActionId,
        caller: &RequestCancellation,
    ) -> Result<Option<NativeTextJoinedMemberProjection>, V2MemberSaveRefusal> {
        self.founder_target_projection(
            channel,
            FounderReceiveOperation::ArchiveMessage(action),
            caller,
        )
    }

    /// Refresh one received message. The selected archive takes precedence
    /// over a live revision, even when its selected effect is Delete.
    pub fn read_founder_target_projection(
        self,
        channel: u128,
        action: ActionId,
        caller: &RequestCancellation,
    ) -> Result<Option<NativeTextJoinedMemberProjection>, V2MemberSaveRefusal> {
        self.founder_target_projection(
            channel,
            FounderReceiveOperation::TargetMessage(action),
            caller,
        )
    }

    fn founder_target_projection(
        self,
        channel: u128,
        operation: FounderReceiveOperation<'_>,
        caller: &RequestCancellation,
    ) -> Result<Option<NativeTextJoinedMemberProjection>, V2MemberSaveRefusal> {
        let (cell, mut keys) = self.prepare_keys()?;
        let source = keys.member_entry().1.observe_current();
        let caller = connected::constrain_founder_transport(
            self.scope.clone(),
            source,
            caller.clone(),
            None,
        );
        match self
            .finish_prepared((cell, keys))?
            .run_founder_member_receive(channel, operation, &caller)?
        {
            FounderReceiveOutcome::ArchiveMessage(result) => Ok(result.map(|original| {
                NativeTextJoinedMemberProjection::from_archive(
                    original.projection,
                    original.signal,
                    original.fee,
                    original.lease,
                )
            })),
            FounderReceiveOutcome::Read(projected) => {
                Ok(projected.map(|(projection, signal, fee)| {
                    NativeTextJoinedMemberProjection::from_live(projection, signal, fee)
                }))
            }
            FounderReceiveOutcome::RecoveredProjection(projected) => Ok(projected),
            _ => Err(V2MemberSaveRefusal::Failed),
        }
    }

    /// Resolve an exact archive reservation under the current founder row,
    /// independent of the original peer's connection or UI projection.
    pub fn selected_founder_archive_target(
        self,
        channel: u128,
        action: ActionId,
        caller: &RequestCancellation,
    ) -> Result<Option<ActionId>, V2MemberSaveRefusal> {
        match self.finish()?.run_founder_member_receive(
            channel,
            FounderReceiveOperation::SelectedTarget(action),
            caller,
        )? {
            FounderReceiveOutcome::SelectedTarget(target) => Ok(target),
            _ => Err(V2MemberSaveRefusal::Failed),
        }
    }

    /// Read selected signed Creates, or the exact target's retained originals,
    /// under the live founder source. This cannot settle archive writes.
    pub fn audit_founder_history(
        self,
        channel: u128,
        target: Option<ActionId>,
        after: Option<ActionId>,
        limit: usize,
        caller: &RequestCancellation,
    ) -> Result<NativeTextFounderAudit, V2MemberSaveRefusal> {
        let (cell, mut keys) = self.prepare_keys()?;
        let source = keys.member_entry().1.observe_current();
        let caller = connected::constrain_founder_transport(
            self.scope.clone(),
            source,
            caller.clone(),
            None,
        );
        let query = SharedHistoryActionQuery {
            target,
            after,
            limit,
        };
        match self
            .finish_prepared((cell, keys))?
            .run_founder_member_receive(channel, FounderReceiveOperation::Audit(query), &caller)?
        {
            FounderReceiveOutcome::Audit(audit) => Ok(audit),
            _ => Err(V2MemberSaveRefusal::Failed),
        }
    }
}

impl<T: MeshTransport, R: CryptoRngCore> NativeTextMemberJob<T, R> {
    pub(super) fn run_founder_member_receive(
        mut self,
        channel: u128,
        operation: FounderReceiveOperation<'_>,
        caller: &RequestCancellation,
    ) -> Result<FounderReceiveOutcome, V2MemberSaveRefusal> {
        use V2MemberSaveRefusal as Refusal;
        self.inner
            .require_current()
            .map_err(|_| Refusal::Unavailable)?;
        let inner = &mut self.inner;
        let body = inner.loan.body.as_mut().ok_or(Refusal::Unavailable)?;
        let rng = body.rng.as_mut().ok_or(Refusal::Unavailable)?;
        let result = if let Some(founder) = body.recovered_founder.as_mut() {
            run_recovered_receive(founder, channel, operation, caller, rng)
        } else {
            body.work.run_founder_member_receive(
                body.driver.as_mut().ok_or(Refusal::Unavailable)?,
                channel,
                operation,
                caller,
                rng,
                &mut inner.keys,
            )
        };
        inner.loan.recorded = true;
        self.inner
            .require_current()
            .map_err(|_| Refusal::Cancelled)?;
        if caller.is_cancelled() {
            return Err(Refusal::Cancelled);
        }
        result
    }
}

impl<R: CryptoRngCore> NativeTextMemberPreparation<catcoms_net::MeshService, R> {
    /// Capture a review sweep on the current founder row and an explicitly
    /// approved signed contact. This only borrows an existing connection.
    pub fn start_founder_removed_review(
        self,
        channel: u128,
        admission: OwnerFactId,
        contact: [u8; V2_MEMBER_CONTACT_BYTES],
        caller: &RequestCancellation,
    ) -> Result<Arc<NativeTextFounderReviewSweep>, V2MemberSaveRefusal> {
        match self.run_removed_review(
            channel,
            FounderReviewCommand::Start(admission, &contact),
            caller,
        )? {
            FounderReviewOutcome::Sweep(sweep) => Ok(sweep),
            _ => Err(V2MemberSaveRefusal::Failed),
        }
    }

    /// Release the original restored runtime before awaiting the exact
    /// inventory or fetch request. Only its negative and payment survive.
    pub fn prepare_founder_removed_review(
        self,
        sweep: Arc<NativeTextFounderReviewSweep>,
        query: V2RemovedReviewQuery,
        caller: &RequestCancellation,
    ) -> Result<NativeTextFounderReviewExchange, V2MemberSaveRefusal> {
        match self.run_removed_review(
            sweep.channel_data(),
            FounderReviewCommand::Prepare(sweep, query),
            caller,
        )? {
            FounderReviewOutcome::Exchange(exchange) => Ok(*exchange),
            _ => Err(V2MemberSaveRefusal::Failed),
        }
    }

    /// Reacquire the original selected row before authenticating a received
    /// review reply. Exact fetches can only produce a local hold receipt.
    pub fn receive_founder_removed_review(
        self,
        reply: NativeTextFounderReviewReply,
        caller: &RequestCancellation,
    ) -> Result<NativeTextFounderReviewResult, V2MemberSaveRefusal> {
        let channel = reply.scope_data().0;
        match self.run_removed_review(channel, FounderReviewCommand::Receive(&reply), caller)? {
            FounderReviewOutcome::Received(result) => Ok(result),
            _ => Err(V2MemberSaveRefusal::Failed),
        }
    }

    fn run_removed_review(
        self,
        channel: u128,
        operation: FounderReviewCommand<'_>,
        caller: &RequestCancellation,
    ) -> Result<FounderReviewOutcome, V2MemberSaveRefusal> {
        use V2MemberSaveRefusal as Refusal;
        let lane = self
            .row
            .original
            .dependency_lane
            .clone()
            .ok_or(Refusal::Unavailable)?;
        let (cell, mut keys) = self.prepare_keys()?;
        let source = keys.member_entry().1.observe_current();
        let signal = connected::constrain_founder_transport(
            self.scope.clone(),
            source,
            caller.clone(),
            None,
        );
        let job = self.finish_prepared((cell, keys))?;
        let FounderReceiveOutcome::RemovedReview(outcome) = job.run_founder_member_receive(
            channel,
            FounderReceiveOperation::RemovedReview(operation, &lane),
            &signal,
        )?
        else {
            return Err(Refusal::Failed);
        };
        Ok(outcome)
    }
}

fn run_recovered_receive(
    founder: &mut crate::store::NativeTextColdFounderSource,
    channel: u128,
    operation: FounderReceiveOperation<'_>,
    caller: &RequestCancellation,
    rng: &mut impl CryptoRngCore,
) -> Result<FounderReceiveOutcome, V2MemberSaveRefusal> {
    // A shortage or an unfinished membership change is worth another try. A
    // received frame or reply names its own refusal, because only that code
    // knows whether the message was already authenticated.
    let named =
        |error: AppError| V2MemberSaveRefusal::from_store(&error, V2MemberSaveRefusal::Failed);
    Ok(match operation {
        FounderReceiveOperation::Subscription { workspace } => {
            let (topic, observation, fee) = founder
                .prepare_subscription_for(channel, caller, workspace)
                .map_err(named)?;
            FounderReceiveOutcome::Subscription(topic, observation, fee)
        }
        FounderReceiveOperation::Frame(frame, session, carrier, admit_mutation) => {
            FounderReceiveOutcome::Frame(founder.receive_selected_member_frame(
                channel,
                session,
                frame,
                (carrier, admit_mutation),
                rng,
            )?)
        }
        FounderReceiveOperation::Recover(response, session, carrier, admit_mutation) => {
            FounderReceiveOutcome::Recovered(founder.recover_selected_dependency(
                channel,
                session,
                response,
                (carrier, admit_mutation),
                rng,
            )?)
        }
        FounderReceiveOperation::Dependency(incoming) => FounderReceiveOutcome::Dependency(
            founder
                .prepare_dependency_reply(channel, incoming, caller, rng)
                .map_err(named)?,
        ),
        FounderReceiveOperation::Discovery(incoming, history, keys) => {
            FounderReceiveOutcome::Dependency(
                founder
                    .prepare_discovery_reply(channel, (incoming, history), keys, caller, rng)
                    .map_err(named)?,
            )
        }
        FounderReceiveOperation::ShareContact(listener, keys) => FounderReceiveOutcome::Contact(
            founder
                .sign_member_contact(channel, listener, keys, caller)
                .map_err(named)?,
        ),
        FounderReceiveOperation::ArchiveRecovery(operation, session, transport) => founder
            .run_archive_recovery(channel, operation, (session, transport), caller, rng)
            .map_err(named)?,
        FounderReceiveOperation::WorkspacePull(turn, _) => founder
            .pull_workspace_page(channel, turn, caller, rng)
            .map_err(named)?,
        FounderReceiveOperation::StudioPage(turn, grants) => founder
            .serve_workspace_studio(channel, turn, grants, caller, rng)
            .map_err(named)?,
        FounderReceiveOperation::FilePage(turn) => founder
            .serve_workspace_file(channel, turn, caller, rng)
            .map_err(named)?,
        FounderReceiveOperation::OwnHistory(incoming, history) => {
            FounderReceiveOutcome::Dependency(
                founder
                    .prepare_own_history_reply(channel, incoming, history, caller, rng)
                    .map_err(named)?,
            )
        }
        FounderReceiveOperation::Read(action) => FounderReceiveOutcome::RecoveredProjection(
            founder
                .read_member_projection(channel, action, caller)
                .map_err(named)?,
        ),
        FounderReceiveOperation::ArchivePage(query) => {
            let page = founder
                .archived_action_page(channel, query.after, query.limit, caller)
                .map_err(named)?;
            FounderReceiveOutcome::ArchivePage(page.map(|page| page.0))
        }
        FounderReceiveOperation::ArchiveMessage(action) => {
            FounderReceiveOutcome::RecoveredProjection(
                founder
                    .archived_message_projection(channel, action, caller, rng)
                    .map_err(named)?,
            )
        }
        FounderReceiveOperation::TargetMessage(action) => {
            let (mounted, archived) = founder
                .received_archive_lookup(channel, action, caller, rng)
                .map_err(named)?;
            FounderReceiveOutcome::RecoveredProjection(if mounted {
                archived
            } else {
                founder
                    .read_member_projection(channel, action, caller)
                    .map_err(named)?
            })
        }
        FounderReceiveOperation::SelectedTarget(action) => FounderReceiveOutcome::SelectedTarget(
            founder
                .selected_archive_target(channel, action, caller)
                .map_err(named)?,
        ),
        FounderReceiveOperation::Audit(query) => FounderReceiveOutcome::Audit(
            founder
                .selected_history_audit(channel, query, caller)
                .map_err(named)?,
        ),
        FounderReceiveOperation::HeldAudit(after, limit) => {
            FounderReceiveOutcome::HeldAudit(Box::new(
                founder
                    .selected_held_review_window(channel, after, limit, caller)
                    .map_err(named)?,
            ))
        }
        FounderReceiveOperation::RemovedReview(operation, _) => {
            FounderReceiveOutcome::RemovedReview(match operation {
                FounderReviewCommand::Start(admission, contact) => FounderReviewOutcome::Sweep(
                    founder
                        .start_removed_review(channel, admission, *contact, caller)
                        .map_err(named)?,
                ),
                FounderReviewCommand::Prepare(sweep, query) => {
                    FounderReviewOutcome::Exchange(Box::new(
                        founder
                            .prepare_removed_review(sweep, query, caller, rng)
                            .map_err(named)?,
                    ))
                }
                FounderReviewCommand::Receive(reply) => FounderReviewOutcome::Received(
                    founder
                        .receive_removed_review(reply, caller, rng)
                        .map_err(named)?,
                ),
            })
        }
    })
}
