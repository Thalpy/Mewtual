//! Bind ciphertext from the original native actor to the actual registered row.
catcoms_rt::redacted_debug! {
    NativeTextJoinedMemberIngressPreparation;
    NativeTextJoinedMemberReceiver;
    NativeTextJoinedReceivedOriginal;
    NativeTextJoinedMemberLedger;
    NativeTextJoinedMemberProjection;
    NativeTextJoinedArchivedActions;
}

use super::*;
use crate::store::persistence::governance_layout::joined::review_receive::{
    pinned_founder, SelectedReceivedApproval,
};
use crate::store::persistence::v2_member_outbox::{member_outbox_key, MemberSavedOriginal};
use crate::store::persistence::v2_member_transport::{
    receive_ledger_refusal, replay_local_member_dependencies,
};
use crate::store::persistence::v2_shared_history::{
    PreparedSharedHistoryRecord, SharedHistoryActionPage, SharedHistoryActionQuery,
    SharedHistoryProjectionLease, SharedHistoryReplay, SharedHistoryReplayCredit,
    SharedHistoryScope, SharedHistoryTargetSelection, ARCHIVED_LEDGER_LIMITS,
    ARCHIVED_PROJECTION_WORK, SHARED_HISTORY_RECORD_FEE,
};
use crate::store::{NativeTextArchiveSaved, ServerStore};
use catcoms_net::{
    NativeChatMemberFrame, NativeChatMemberFrameObservation, NativeChatMemberGossip,
    NativeChatMemberGossipError, NativeChatMemberGossipEvent, NativeChatMemberIngress,
};
use catcoms_replication::chat::{
    owner_bodies::ReviewStreamRecord, ActionId, ActionState, Body, ChatLedger,
    GuardedMessageProjection, GuardedProjection, LedgerLimits, ProjectionGroupView, ProjectionView,
    Realm, SignedAction, V2GeneralPrefixVerifier, V2OrdinaryReceiveStatus, MAX_ACTION_BYTES,
    MAX_PARENTS,
};
use catcoms_rt::Topic;
use catcoms_sync::owner_v2::{SelectedV2MemberEnvelope, MAX_V2_MEMBER_TRANSPORT_BYTES};
use catcoms_sync::PreparedV2JoinedPrefix;

mod archive_discovery;
mod contact;
mod contact_recovery;
mod dependencies;
mod discovery;
mod founder_consent;
mod governing;
mod history_discovery;
mod removed_review;
mod review_delivery;
mod workspace_wiki;
pub(super) use archive_discovery::ArchiveRelayState;
pub use contact_recovery::NativeTextJoinedSavedContactApprovals;
pub use dependencies::{
    NativeTextJoinedArchiveDependency, NativeTextJoinedArchiveReplay,
    NativeTextJoinedDependencyAttachRefusal, NativeTextJoinedDependencyExchange,
    NativeTextJoinedDependencyProvider, NativeTextJoinedDependencyResponse,
};
pub use discovery::{
    NativeTextJoinedDiscovery, NativeTextJoinedDiscoveryExchange, NativeTextJoinedDiscoveryReply,
};
pub(super) use discovery::{PassiveHistoryPeers, PASSIVE_DISCOVERY_PEERS};
pub(super) use founder_consent::FounderRouteConsentState;
pub use founder_consent::{
    NativeTextFounderRouteApproval, NativeTextFounderRouteAttempt, NativeTextFounderRouteGesture,
};
pub use governing::{
    NativeTextJoinedGoverningExchange, NativeTextJoinedGoverningIncoming,
    NativeTextJoinedGoverningPollObservation, NativeTextJoinedGoverningProvider,
    NativeTextJoinedGoverningResponse,
};
pub use history_discovery::{
    NativeTextJoinedHistoryExchange, NativeTextJoinedHistoryPage, NativeTextJoinedHistoryResponse,
};
pub use review_delivery::{
    NativeTextJoinedReviewExchange, NativeTextJoinedReviewResponse,
    NativeTextJoinedReviewedActions, NativeTextJoinedReviewedPage,
};

const INGRESS_FEE: usize = 8 * 1024;
// Padded plaintext, canonical signed action and its original frame may overlap.
const OPEN_FEE: usize = 4 * MAX_V2_MEMBER_TRANSPORT_BYTES + 4096;
const MAX_RECEIVED_ACTIONS: usize = 64;
const MAX_RECEIVED_BYTES: usize = 1024 * 1024;
const RECEIVE_WORK: usize = 4 * MAX_RECEIVED_ACTIONS + MAX_PARENTS;
const PROJECTION_FEE: usize = 2 * MAX_ACTION_BYTES + 32 * 1024;
// Allow two copies of canonical originals and separately budget the ledger
// entries, dependency edges, authority sets, tokens, and bounded work indices.
const LEDGER_FEE: usize = 2 * MAX_RECEIVED_BYTES
    + MAX_RECEIVED_ACTIONS * (MAX_PARENTS + 2) * 256
    + V2GeneralPrefixVerifier::ordinary_authorization_temporary_layout_bytes()
    + 16 * 1024;

/// One subscription can attach after the metadata slot and SDK loan leave.
pub struct NativeTextJoinedMemberIngressPreparation {
    ingress: NativeChatMemberIngress,
    topic: Topic,
    signal: RequestCancellation,
    invocation: watch::Sender<bool>,
}

pub struct NativeTextJoinedMemberReceiver {
    _invocation: watch::Sender<bool>,
    receiver: NativeChatMemberGossip,
}

impl NativeTextJoinedMemberIngressPreparation {
    #[cfg(test)]
    pub(in crate::store::critical_namespaces::native_registry) fn topic_for_test(&self) -> Topic {
        self.topic.clone()
    }

    pub async fn open(self) -> Result<NativeTextJoinedMemberReceiver, NativeChatMemberGossipError> {
        let receiver = self
            .ingress
            .open(self.topic, MAX_V2_MEMBER_TRANSPORT_BYTES, self.signal)
            .await?;
        Ok(NativeTextJoinedMemberReceiver {
            _invocation: self.invocation,
            receiver,
        })
    }
}

impl NativeTextJoinedMemberReceiver {
    pub async fn next(&mut self) -> Option<NativeChatMemberGossipEvent> {
        self.receiver.next().await
    }
}

/// An opened original and its paid buffer. The receiver ledger still checks
/// the actual Core Admission and dependencies before revealing the action.
pub struct NativeTextJoinedReceivedOriginal {
    opened: SelectedV2MemberEnvelope,
    selection: NativeTextJoinedRowSelection,
    origin: ReceiveOrigin,
    _fee: CatalogReadReservation,
}

enum ReceiveOrigin {
    Gossip(NativeChatMemberFrameObservation),
    Dependency {
        route: catcoms_net::NativeChatMemberDependencyObservation,
        frame_depth: Option<u8>,
        signal: RequestCancellation,
        _invocation: watch::Sender<bool>,
    },
}

impl ReceiveOrigin {
    fn is_current_cached(&self) -> bool {
        match self {
            Self::Gossip(frame) => frame.is_current_cached(),
            Self::Dependency { route, signal, .. } => {
                route.is_current_cached() && !signal.is_cancelled()
            }
        }
    }
}

impl NativeTextJoinedReceivedOriginal {
    #[cfg(all(test, any(windows, target_os = "linux")))]
    pub(in crate::store::critical_namespaces::native_registry) fn signing_dependency_for_test(
        &self,
    ) -> crate::store::V2MemberDependency<'_> {
        crate::store::V2MemberDependency {
            action: self.opened.action_data(),
            admission: self.opened.admission_data(),
        }
    }

    pub fn is_for_original_row_cached(&self, selection: &NativeTextJoinedRowSelection) -> bool {
        self.selection.same_original(selection)
            && selection.is_current_cached()
            && self.origin.is_current_cached()
            && self.opened.is_current_cached()
    }

    /// Exact routing ID to use for dependency recovery, before projection.
    pub fn action_id_data(&self) -> catcoms_replication::chat::ActionId {
        self.opened.action_data().id()
    }

    #[cfg(all(test, any(windows, target_os = "linux")))]
    pub(in crate::store::critical_namespaces::native_registry) fn original_digest_for_test(
        &self,
    ) -> blake3::Hash {
        blake3::hash(self.opened.original_data())
    }

    pub fn projection_target_data(&self) -> ActionId {
        let action = self.opened.action_data();
        action.spec().body.create().unwrap_or_else(|| action.id())
    }
}

/// Paid current ledger for one channel in the original selected joined row.
/// The durable history owner can replay verified originals into a fresh view.
pub struct NativeTextJoinedMemberLedger {
    _invocation: watch::Sender<bool>,
    view: ProjectionView,
    ledger: ChatLedger,
    selection: NativeTextJoinedRowSelection,
    signal: RequestCancellation,
    _fee: CatalogReadReservation,
}

/// Same native files, selected Core view and installed SDK in one synchronous
/// physical read. No capability borrows these parts across an await.
struct ReceiverSource<'a, R: CryptoRngCore> {
    metadata: &'a MetadataWork,
    node: &'a ClosedV2JoinedNode<catcoms_net::MeshService, R>,
    prefix: &'a PreparedV2JoinedPrefix,
    view: &'a ProjectionGroupView,
    store: &'a ServerStore,
    warm: Option<&'a JoinedPendingIo>,
    registration: NativeTextJoinedRegistrationData,
    rejoin_predecessor: Option<catcoms_sync::SelectedRejoinRemoval>,
    founder: Option<PeerId>,
    founder_hint: &'a Arc<OnceLock<PeerId>>,
}

struct PaidReceiverLedger {
    view: ProjectionView,
    ledger: ChatLedger,
    // Receipt checks can fail after replay. Drop all paid state before
    // making its memory available to another caller on either path.
    fee: CatalogReadReservation,
}

pub(in crate::store::critical_namespaces::native_registry) struct NativeTextJoinedSharedHistoryRecord
{
    pub(in crate::store::critical_namespaces::native_registry) action: ActionId,
    pub(in crate::store::critical_namespaces::native_registry) manifest:
        catcoms_storage::private_chat_page::PrivateChatPageId,
    pub(in crate::store::critical_namespaces::native_registry) bundle: Zeroizing<Vec<u8>>,
    _fee: CatalogReadReservation,
}

impl NativeTextJoinedMemberLedger {
    pub fn is_current_cached(&self) -> bool {
        !self.signal.is_cancelled() && self.selection.is_current_cached()
    }

    pub fn read_message_projection(
        &self,
        create: ActionId,
    ) -> Result<Option<NativeTextJoinedMemberProjection>, V2MemberSaveRefusal> {
        if !self.is_current_cached() {
            return Err(V2MemberSaveRefusal::Stale);
        }
        if self.ledger.action(create).is_none() {
            return Ok(None);
        }
        self.prepare_message_projection(create).map(Some)
    }

    /// Prepare the exact view and bounded body outside the final UI guard.
    /// One paid query can borrow this ledger at a time.
    pub fn prepare_message_projection(
        &self,
        create: ActionId,
    ) -> Result<NativeTextJoinedMemberProjection, V2MemberSaveRefusal> {
        use V2MemberSaveRefusal as Refusal;
        if self.signal.is_cancelled() {
            return Err(Refusal::Cancelled);
        }
        let fee = self
            ._fee
            .reserve_more(PROJECTION_FEE)
            .map_err(|_| Refusal::Busy)?;
        let projection = self
            .ledger
            .guarded_projection(create, RECEIVE_WORK)
            .map_err(|_| Refusal::Failed)?;
        Ok(NativeTextJoinedMemberProjection {
            projection,
            signal: self.signal.clone(),
            archive: None,
            _fee: fee,
        })
    }
}

pub struct NativeTextJoinedMemberProjection {
    projection: GuardedMessageProjection,
    signal: RequestCancellation,
    archive: Option<Box<SharedHistoryProjectionLease>>,
    _fee: CatalogReadReservation,
}

pub struct NativeTextJoinedArchivedActions(pub(in crate::store) SharedHistoryActionPage);

impl NativeTextJoinedArchivedActions {
    /// Finite sweep bound for both requesters, derived from the supported
    /// archive size. Ordinary inventory filters after paging raw records.
    pub const MAX_INVENTORY_PAGES: usize =
        crate::store::persistence::v2_shared_history::MAX_SHARED_HISTORY_RECORDS
            .div_ceil(catcoms_sync::owner_v2::V2_ARCHIVE_HISTORY_PAGE_SIZE);

    /// A positive observation refers to the checked inventory snapshot.
    /// Absence is no promise that another variable-sized append will fit.
    pub fn at_capacity(&self) -> bool {
        self.0.at_capacity
    }

    pub fn actions(&self) -> &[ActionId] {
        &self.0.actions
    }

    pub fn has_more(&self) -> bool {
        self.0.more
    }
}

impl NativeTextJoinedMemberProjection {
    /// A detached reviewed copy can be read but cannot supply a new
    /// ordinary reply parent. A selected ordinary original takes priority.
    pub fn is_reviewed_only(&self) -> bool {
        self.archive
            .as_ref()
            .is_some_and(|archive| archive.review.is_some())
    }

    /// Exact member of the replayed target's selected archive action set.
    /// Historical dependencies and local outbox entries cannot satisfy it.
    pub fn archived_includes(&self, action: ActionId) -> bool {
        self.archive
            .as_ref()
            .is_some_and(|archive| archive.selected.includes(action))
    }

    pub(in crate::store::critical_namespaces::native_registry) fn from_live(
        projection: GuardedMessageProjection,
        signal: RequestCancellation,
        fee: CatalogReadReservation,
    ) -> Self {
        Self {
            projection,
            signal,
            archive: None,
            _fee: fee,
        }
    }

    pub(in crate::store::critical_namespaces::native_registry) fn from_archive(
        projection: GuardedMessageProjection,
        signal: RequestCancellation,
        fee: CatalogReadReservation,
        archive: Box<SharedHistoryProjectionLease>,
    ) -> Self {
        Self {
            projection,
            signal,
            archive: Some(archive),
            _fee: fee,
        }
    }

    /// Resolve inside the already acquired outer native UI guard.
    pub fn with_publication<T>(
        &self,
        publish: impl FnOnce(&GuardedProjection) -> T,
    ) -> Result<T, V2MemberSaveRefusal> {
        use V2MemberSaveRefusal as Refusal;
        let guarded = || {
            self.projection
                .with_publication(|result| {
                    if self.signal.is_cancelled() {
                        return Err(Refusal::Cancelled);
                    }
                    Ok(publish(result))
                })
                .map_err(|_| Refusal::Stale)?
        };
        match &self.archive {
            Some(archive) => archive
                .with_publication(guarded)
                .map_err(|_| Refusal::Stale)?,
            None => guarded(),
        }
    }
}

impl<R: CryptoRngCore> NativeTextJoinedSelectionPreparation<R> {
    pub fn governed_roster(
        self,
        selection: &NativeTextJoinedRowSelection,
        caller: &RequestCancellation,
    ) -> Result<crate::store::NativeTextRoster, V2MemberSaveRefusal> {
        self.with_member_receiver(selection, caller, |source| {
            let verifier = source
                .prefix
                .selected_member_verifier()
                .map_err(|_| V2MemberSaveRefusal::Unavailable)?;
            let replay = verifier.replay_data();
            let own = source.prefix.own_admission_data();
            if source
                .node
                .selected_join_data()
                .map_err(|_| V2MemberSaveRefusal::Unavailable)?
                != (replay.header().id(), own, replay.mls_epoch_data())
            {
                return Err(V2MemberSaveRefusal::Stale);
            }
            let own =
                catcoms_replication::chat::owner_header::OwnerBodyId::from_bytes(*own.as_bytes());
            let original_a1 =
                crate::store::critical_namespaces::joined_pin::require_a1_founder_route_profile(
                    source.store,
                )
                .is_ok();
            crate::store::NativeTextRoster::from_selected(source.store, replay, own)
                .map(|roster| roster.with_founder_route_option(original_a1))
                .map_err(|_| V2MemberSaveRefusal::Failed)
        })
    }

    pub fn archived_action_page(
        self,
        selection: &NativeTextJoinedRowSelection,
        channel: u128,
        after: Option<ActionId>,
        limit: usize,
        caller: &RequestCancellation,
    ) -> Result<Option<NativeTextJoinedArchivedActions>, V2MemberSaveRefusal> {
        self.with_member_receiver(selection, caller, |source| {
            source
                .archived_actions(
                    channel,
                    SharedHistoryActionQuery {
                        target: None,
                        after,
                        limit,
                    },
                )
                .map(|page| page.map(NativeTextJoinedArchivedActions))
        })
    }

    /// Rebuild a bounded projection for one exact archived Create under the
    /// current joined SDK and governing view. The view outlives the response
    /// so the renderer must still enter the normal publication guard.
    pub fn archived_message_projection(
        self,
        selection: &NativeTextJoinedRowSelection,
        channel: u128,
        create: ActionId,
        caller: RequestCancellation,
        rng: &mut impl CryptoRngCore,
    ) -> Result<Option<NativeTextJoinedMemberProjection>, V2MemberSaveRefusal> {
        self.received_archive_lookup(selection, channel, create, caller, rng)
            .map(|(_, projection)| projection)
    }

    /// Distinguish a mounted archive miss from a layout with no archive.
    /// Only the latter may fall back to an older live receive ledger.
    pub fn received_archive_lookup(
        self,
        selection: &NativeTextJoinedRowSelection,
        channel: u128,
        create: ActionId,
        caller: RequestCancellation,
        rng: &mut impl CryptoRngCore,
    ) -> Result<(bool, Option<NativeTextJoinedMemberProjection>), V2MemberSaveRefusal> {
        let mut replay = SharedHistoryReplayCredit::default();
        let (ledger, (mounted, selected)) = self
            .prepare_member_ledger_with(
                selection,
                channel,
                (
                    caller.clone(),
                    ReceiverView::LocalArchive,
                    LedgerRegistryProof::Full,
                ),
                |_| Ok(Some(())),
                |source, ledger, view, (), _| match source.replay_archived_target(
                    ledger,
                    view,
                    create,
                    &caller,
                    &mut replay,
                    rng,
                )? {
                    SharedHistoryTargetSelection::Unmounted => Ok((false, None)),
                    SharedHistoryTargetSelection::Replayed(selected) => {
                        Ok((true, Some((selected, None))))
                    }
                    SharedHistoryTargetSelection::Empty(ordinary) => {
                        let receipt = source.replay_reviewed_target(
                            ledger,
                            view,
                            create,
                            &caller,
                            &mut replay,
                            rng,
                        )?;
                        Ok((true, receipt.map(|receipt| (ordinary, Some(receipt)))))
                    }
                },
            )?
            .ok_or(V2MemberSaveRefusal::Unavailable)?;
        let Some((selected, review)) = selected else {
            return Ok((mounted, None));
        };
        use V2MemberSaveRefusal as Refusal;
        if ledger.signal.is_cancelled() {
            return Err(Refusal::Cancelled);
        }
        let payment = ledger
            ._fee
            .reserve_more(PROJECTION_FEE)
            .map_err(|_| Refusal::Busy)?;
        let projection = ledger
            .ledger
            .guarded_projection(create, ARCHIVED_PROJECTION_WORK)
            .map_err(|_| Refusal::Failed)?;
        Ok((
            true,
            Some(NativeTextJoinedMemberProjection::from_archive(
                projection,
                ledger.signal,
                payment,
                Box::new(SharedHistoryProjectionLease {
                    selected,
                    _view: ledger.view,
                    _ledger: ledger.ledger,
                    review,
                    _invocation: Some(ledger._invocation),
                    _fee: ledger._fee,
                    _replay: replay,
                }),
            )),
        ))
    }

    #[cfg(test)]
    pub(in crate::store::critical_namespaces::native_registry) fn mesh_peer_name_for_test(
        self,
    ) -> Option<String> {
        self.original.tcp.upgrade()?.peer_name_for_test()
    }

    pub fn prepare_member_ingress(
        self,
        selection: &NativeTextJoinedRowSelection,
        channel: u128,
        caller: RequestCancellation,
    ) -> Result<NativeTextJoinedMemberIngressPreparation, V2MemberSaveRefusal> {
        use V2MemberSaveRefusal as Refusal;
        let ingress = self.require_member_ingress()?;
        let (topic, observed, authentication, fee) =
            self.with_member_receiver(selection, &caller, |source| {
                let ReceiverSource {
                    metadata,
                    node,
                    prefix,
                    ..
                } = source;
                let fee = metadata
                    .reserve_join_node(INGRESS_FEE)
                    .map_err(|_| Refusal::Busy)?;
                let topic = node
                    .selected_member_topic_data(prefix, channel)
                    .map_err(|_| Refusal::Unavailable)?;
                let observed = node
                    .observe_member_publication(prefix)
                    .map_err(|_| Refusal::Unavailable)?;
                let authentication = metadata
                    .authentication_negative()
                    .map_err(|_| Refusal::Unavailable)?;
                Ok((topic, observed, authentication, fee))
            })?;
        let (invocation, live) = watch::channel(false);
        let authority = Arc::new(JoinEffect {
            scope: self.original.scope,
            ui: self.original.command.ui.into_effect_negative(),
            authentication,
            invocation: live,
            caller: caller.clone(),
            row: Some(selection.clone()),
        });
        let signal = caller
            .with_authority(authority)
            .retain_custody(Arc::new(JoinFramePayment { _fee: fee }));
        let signal = observed.constrain(signal);
        Ok(NativeTextJoinedMemberIngressPreparation {
            ingress,
            topic,
            signal,
            invocation,
        })
    }

    pub fn prepare_workspace_subscription(
        self,
        selection: &NativeTextJoinedRowSelection,
        channel: u128,
        caller: RequestCancellation,
    ) -> Result<crate::store::NativeWorkspaceSubscription, V2MemberSaveRefusal> {
        use V2MemberSaveRefusal as Refusal;
        let ingress = self
            .original
            .tcp
            .upgrade()
            .ok_or(Refusal::Unavailable)?
            .capture_workspace_ingress()
            .map_err(|_| Refusal::Unavailable)?;
        let (issuer, _) = self.workspace_keys(selection, &caller)?;
        let row = Arc::downgrade(&selection.original);
        let contacts: catcoms_net::WorkspaceContactLookup = Arc::new(move |peer, connection| {
            let row = row.upgrade()?;
            let table = row.passive_history_peers.try_lock().ok()?;
            table.workspace_contact(peer, connection)
        });
        let (topic, observed, authentication, fee, publisher) =
            self.with_member_receiver(selection, &caller, |source| {
                let ReceiverSource {
                    metadata,
                    node,
                    prefix,
                    ..
                } = source;
                let fee = metadata
                    .reserve_join_node(INGRESS_FEE + catcoms_net::MEMBER_DISCOVERY_RESERVATION)
                    .map_err(|_| Refusal::Busy)?;
                let topic = node
                    .selected_workspace_route(prefix, channel)
                    .map_err(|_| Refusal::Unavailable)?;
                let observed = node
                    .observe_member_publication(prefix)
                    .map_err(|_| Refusal::Unavailable)?;
                let authentication = metadata
                    .authentication_negative()
                    .map_err(|_| Refusal::Unavailable)?;
                Ok((
                    topic,
                    observed,
                    authentication,
                    fee,
                    // A cold member can know its selected MLS head before any
                    // founder route is present. Ordinary publishers still need
                    // their own signed Discovery grants on their actual carriers.
                    source
                        .founder
                        .or_else(|| source.founder_hint.get().copied()),
                ))
            })?;
        let (invocation, live) = watch::channel(false);
        let authority = Arc::new(JoinEffect {
            scope: self.original.scope,
            ui: self.original.command.ui.into_effect_negative(),
            authentication,
            invocation: live,
            caller: caller.clone(),
            row: Some(selection.clone()),
        });
        let signal = caller
            .with_authority(authority)
            .retain_custody(Arc::new(JoinFramePayment { _fee: fee }));
        let signal = observed.constrain(signal);
        Ok(crate::store::NativeWorkspaceSubscription {
            publisher,
            issuer,
            contacts,
            ingress,
            discovery: topic.discovery,
            topic: topic.topic,
            scope: signal,
            owner: invocation,
        })
    }

    pub fn open_member_frame(
        &self,
        selection: &NativeTextJoinedRowSelection,
        channel: u128,
        frame: &NativeChatMemberFrame,
        caller: &RequestCancellation,
    ) -> Result<NativeTextJoinedReceivedOriginal, V2MemberSaveRefusal> {
        self.open_member_frame_for(selection, channel, frame, caller)
    }

    fn open_member_frame_for(
        &self,
        selection: &NativeTextJoinedRowSelection,
        channel: u128,
        frame: &NativeChatMemberFrame,
        caller: &RequestCancellation,
    ) -> Result<NativeTextJoinedReceivedOriginal, V2MemberSaveRefusal> {
        use V2MemberSaveRefusal as Refusal;
        let ingress = self.require_member_ingress()?;
        if !ingress.owns_frame(frame) {
            return Err(Refusal::Stale);
        }
        // Opening does not select a history record or mutate the ledger.
        // Keep the same authenticated A1 registry held through decryption;
        // its physical names and link are checked before the original leaves.
        self.with_held_registry_receiver(selection, caller, |source| {
            let ReceiverSource {
                metadata,
                node,
                prefix,
                ..
            } = source;
            let (topic, _, bytes) = frame.current_data().ok_or(Refusal::Stale)?;
            let fee = metadata
                .reserve_join_node(OPEN_FEE)
                .map_err(|_| Refusal::Busy)?;
            let opened = node
                .open_selected_member_envelope(prefix, channel, topic, bytes)
                .map_err(|_| Refusal::Failed)?;
            if frame.current_data().is_none() {
                return Err(Refusal::Stale);
            }
            Ok(NativeTextJoinedReceivedOriginal {
                opened,
                selection: selection.clone(),
                origin: ReceiveOrigin::Gossip(frame.observe()),
                _fee: fee,
            })
        })
    }

    pub fn prepare_member_ledger(
        self,
        selection: &NativeTextJoinedRowSelection,
        channel: u128,
        caller: RequestCancellation,
    ) -> Result<NativeTextJoinedMemberLedger, V2MemberSaveRefusal> {
        self.prepare_member_ledger_with(
            selection,
            channel,
            (caller, ReceiverView::Live, LedgerRegistryProof::Full),
            |_| Ok(Some(())),
            |_, _, _, (), _| Ok(()),
        )?
        .map(|(ledger, ())| ledger)
        .ok_or(V2MemberSaveRefusal::Unavailable)
    }

    fn prepare_member_ledger_with<T, U>(
        self,
        selection: &NativeTextJoinedRowSelection,
        channel: u128,
        (caller, mode, proof): (RequestCancellation, ReceiverView, LedgerRegistryProof),
        prepare: impl FnOnce(&ReceiverSource<'_, R>) -> Result<Option<T>, V2MemberSaveRefusal>,
        populate: impl FnOnce(
            &ReceiverSource<'_, R>,
            &mut ChatLedger,
            &ProjectionView,
            T,
            &dyn Fn() -> Result<(), V2MemberSaveRefusal>,
        ) -> Result<U, V2MemberSaveRefusal>,
    ) -> Result<Option<(NativeTextJoinedMemberLedger, U)>, V2MemberSaveRefusal> {
        use V2MemberSaveRefusal as Refusal;
        let hold_registry = matches!(proof, LedgerRegistryProof::Held);
        let Some((view, ledger, observed, authentication, result, fee)) = self
            .try_member_receiver_with_registry(selection, &caller, hold_registry, |source| {
                // Authenticate the wire reply before allocating a ledger.
                // Both phases use this same checked physical receiver and
                // its selected prefix, including after a cold reopen.
                let Some(original) = prepare(&source)? else {
                    return Ok(None);
                };
                let mut paid = source.fresh_ledger(channel, mode)?;
                let observed = source
                    .node
                    .observe_member_publication(source.prefix)
                    .map_err(|_| Refusal::Unavailable)?;
                let authentication = source
                    .metadata
                    .authentication_negative()
                    .map_err(|_| Refusal::Unavailable)?;
                // The publication invocation has no external owner until
                // this held read succeeds. Inside it, check the same live
                // command, authentication and MLS/row negatives directly.
                let require_current = || {
                    self.original
                        .require_current(&caller)
                        .map_err(|_| Refusal::Cancelled)?;
                    if !selection.is_current_cached()
                        || !authentication.is_live_cached()
                        || !observed.is_current_cached()
                    {
                        return Err(Refusal::Stale);
                    }
                    Ok(())
                };
                let result = populate(
                    &source,
                    &mut paid.ledger,
                    &paid.view,
                    original,
                    &require_current,
                )?;
                let PaidReceiverLedger { view, ledger, fee } = paid;
                Ok(Some((view, ledger, observed, authentication, result, fee)))
            })
            .map_err(MemberReceiverRefusal::into_member)?
        else {
            return Ok(None);
        };
        let (invocation, live) = watch::channel(false);
        let authority = Arc::new(JoinEffect {
            scope: self.original.scope,
            ui: self.original.command.ui.into_effect_negative(),
            authentication,
            invocation: live,
            caller: caller.clone(),
            row: Some(selection.clone()),
        });
        let signal = observed.constrain(caller.with_authority(authority));
        Ok(Some((
            NativeTextJoinedMemberLedger {
                _invocation: invocation,
                view,
                ledger,
                selection: selection.clone(),
                signal,
                _fee: fee,
            },
            result,
        )))
    }

    /// Admit a live network original into this exact channel ledger. A missing
    /// dependency leaves the child outside the ledger for bounded recovery.
    pub fn project_received_member(
        &self,
        ledger: &mut NativeTextJoinedMemberLedger,
        original: &NativeTextJoinedReceivedOriginal,
        caller: &RequestCancellation,
    ) -> Result<V2OrdinaryReceiveStatus, V2MemberSaveRefusal> {
        self.apply_received_member(ledger, original, caller, (true, None))
    }

    /// Validate a live mutation and retain it as causal evidence without
    /// changing any projection before the receiver's archive selects it.
    pub fn stage_received_member(
        &self,
        ledger: &mut NativeTextJoinedMemberLedger,
        original: &NativeTextJoinedReceivedOriginal,
        caller: &RequestCancellation,
    ) -> Result<V2OrdinaryReceiveStatus, V2MemberSaveRefusal> {
        self.apply_received_member(ledger, original, caller, (false, None))
    }

    /// Stage an original and replay every currently missing local ancestor.
    /// A prior cache rotation can make formerly Valid parents missing too.
    pub fn stage_received_member_with_history(
        &self,
        ledger: &mut NativeTextJoinedMemberLedger,
        original: &NativeTextJoinedReceivedOriginal,
        caller: &RequestCancellation,
        rng: &mut R,
    ) -> Result<V2OrdinaryReceiveStatus, V2MemberSaveRefusal> {
        let status = self.stage_received_member(ledger, original, caller)?;
        if matches!(&status, V2OrdinaryReceiveStatus::WaitingForDependencies(_)) {
            // Waiting does not import the child. Ancestor recovery can
            // reconcile an already admitted own-outbox WAL, so use the full
            // registry path before invoking any persistent recovery.
            self.apply_received_member(ledger, original, caller, (false, Some(rng)))
        } else {
            Ok(status)
        }
    }

    /// Apply one exact frame on the same paid mounted row. Waiting children
    /// retain their original carrier for an addressed dependency attempt.
    pub fn receive_member_frame(
        &self,
        ledger: &mut NativeTextJoinedMemberLedger,
        frame: &NativeChatMemberFrame,
        caller: &RequestCancellation,
    ) -> Result<(NativeTextJoinedReceivedOriginal, V2OrdinaryReceiveStatus), V2MemberSaveRefusal>
    {
        let original = self.open_member_frame_for(
            &ledger.selection,
            ledger.ledger.realm().channel(),
            frame,
            caller,
        )?;
        let status = self.project_received_member(ledger, &original, caller)?;
        Ok((original, status))
    }

    fn apply_received_member(
        &self,
        ledger: &mut NativeTextJoinedMemberLedger,
        original: &NativeTextJoinedReceivedOriginal,
        caller: &RequestCancellation,
        (publish, replay): (bool, Option<&mut R>),
    ) -> Result<V2OrdinaryReceiveStatus, V2MemberSaveRefusal> {
        use V2MemberSaveRefusal as Refusal;
        if ledger.signal.is_cancelled() || !original.is_for_original_row_cached(&ledger.selection) {
            return Err(Refusal::Stale);
        }
        // Only private in-memory staging can reuse this held read proof.
        // Projection and ancestor recovery keep the full registry checks.
        let held = !publish && replay.is_none();
        self.try_member_receiver_with_registry(&ledger.selection, caller, held, |source| {
            let verifier = source
                .prefix
                .selected_member_verifier()
                .map_err(|_| Refusal::Unavailable)?;
            if ledger.signal.is_cancelled()
                || !original.is_for_original_row_cached(&ledger.selection)
            {
                return Err(Refusal::Stale);
            }
            let retired = source
                .prefix
                .retired_history_data()
                .iter()
                .collect::<Vec<_>>();
            let view = &ledger.view;
            let apply = |working: &mut ChatLedger| {
                original
                    .opened
                    .apply_with_local_ancestry(
                        (verifier, &retired),
                        (working, view),
                        RECEIVE_WORK,
                        publish,
                    )
                    .map_err(receive_ledger_refusal)
            };
            let status = apply(&mut ledger.ledger)?;
            let (Some(rng), V2OrdinaryReceiveStatus::WaitingForDependencies(missing)) =
                (replay, &status)
            else {
                return Ok(status);
            };
            let channel = ledger.ledger.realm().channel();
            let require = || {
                if caller.is_cancelled()
                    || ledger.signal.is_cancelled()
                    || !original.is_for_original_row_cached(&ledger.selection)
                {
                    return Err(Refusal::Cancelled);
                }
                Ok(())
            };
            replay_local_member_dependencies(
                missing,
                (verifier, &retired, &mut ledger.ledger, view),
                RECEIVE_WORK,
                (source.store, source.history_scope(channel)),
                |id| source.read_dependency(channel, id, rng),
                require,
            )?;
            require()?;
            apply(&mut ledger.ledger)
        })
        .map_err(MemberReceiverRefusal::into_member)
    }

    /// Prove the original row will still read bodies from its selected archive
    /// after the local receive ledger is discarded.
    pub fn mounted_receive_archive(
        &self,
        selection: &NativeTextJoinedRowSelection,
        caller: &RequestCancellation,
    ) -> Result<bool, V2MemberSaveRefusal> {
        self.with_member_receiver(selection, caller, |source| {
            source.store.has_mounted_shared_history().map_err(|error| {
                V2MemberSaveRefusal::from_store(&error, V2MemberSaveRefusal::Unavailable)
            })
        })
    }

    /// Restore a bounded causal slice from the original row's local receipts
    /// and selected archive. Replay supplies historical dependencies only.
    pub fn replay_saved_member_dependency(
        &self,
        ledger: &mut NativeTextJoinedMemberLedger,
        action: ActionId,
        caller: &RequestCancellation,
        rng: &mut impl CryptoRngCore,
    ) -> Result<Option<V2OrdinaryReceiveStatus>, V2MemberSaveRefusal> {
        use V2MemberSaveRefusal as Refusal;
        if ledger.signal.is_cancelled() {
            return Err(Refusal::Stale);
        }
        self.with_member_receiver(&ledger.selection, caller, |source| {
            let verifier = source
                .prefix
                .selected_member_verifier()
                .map_err(|_| Refusal::Unavailable)?;
            let channel = ledger.ledger.realm().channel();
            let subscription = &ledger.signal;
            let retired = source
                .prefix
                .retired_history_data()
                .iter()
                .collect::<Vec<_>>();
            replay_local_member_dependencies(
                std::slice::from_ref(&action),
                (verifier, &retired, &mut ledger.ledger, &ledger.view),
                RECEIVE_WORK,
                (source.store, source.history_scope(channel)),
                |id| source.read_dependency(channel, id, rng),
                || {
                    if subscription.is_cancelled() || caller.is_cancelled() {
                        return Err(Refusal::Cancelled);
                    }
                    Ok(())
                },
            )
        })
    }

    /// Exercise normal local ancestry against this physical archive with an
    /// empty test outbox. Count the times a real miss reaches that outbox.
    #[cfg(feature = "native-chat-test-hooks")]
    pub fn check_local_archive_ancestry_for_test(
        &self,
        selection: &NativeTextJoinedRowSelection,
        channel: u128,
        action: ActionId,
        caller: &RequestCancellation,
    ) -> Result<(Option<V2OrdinaryReceiveStatus>, usize), V2MemberSaveRefusal> {
        use V2MemberSaveRefusal as Refusal;
        self.with_member_receiver(selection, caller, |source| {
            let mut paid = source.fresh_ledger(channel, ReceiverView::Live)?;
            let verifier = source
                .prefix
                .selected_member_verifier()
                .map_err(|_| Refusal::Unavailable)?;
            let retired = source
                .prefix
                .retired_history_data()
                .iter()
                .collect::<Vec<_>>();
            let mut outbox_reads = 0;
            let status = replay_local_member_dependencies(
                std::slice::from_ref(&action),
                (verifier, &retired, &mut paid.ledger, &paid.view),
                RECEIVE_WORK,
                (source.store, source.history_scope(channel)),
                |_| {
                    outbox_reads += 1;
                    Ok(None)
                },
                || {
                    self.original
                        .require_current(caller)
                        .map_err(|_| Refusal::Cancelled)
                },
            )?;
            Ok((status, outbox_reads))
        })
    }

    /// Find one exact selected own original for dependency catch-up. A
    /// request handler still needs a distinct current sealed response and
    /// the original requesting peer's authenticated scope.
    #[cfg(all(test, any(windows, target_os = "linux")))]
    pub(in crate::store::critical_namespaces::native_registry) fn read_member_dependency(
        self,
        selection: &NativeTextJoinedRowSelection,
        channel: u128,
        action: ActionId,
        caller: &RequestCancellation,
        rng: &mut impl CryptoRngCore,
    ) -> Result<Option<MemberSavedOriginal>, V2MemberSaveRefusal> {
        self.with_member_receiver(selection, caller, |source| {
            source.read_dependency(channel, action, rng)
        })
    }

    /// Freeze the exact admitted original into paid archive pages. Preparing
    /// these pages does not select them in the vault's shared history.
    #[cfg(all(test, any(windows, target_os = "linux")))]
    pub(in crate::store::critical_namespaces::native_registry) fn prepare_shared_history_record(
        self,
        ledger: &NativeTextJoinedMemberLedger,
        original: &NativeTextJoinedReceivedOriginal,
        caller: &RequestCancellation,
        rng: &mut impl CryptoRngCore,
    ) -> Result<NativeTextJoinedSharedHistoryRecord, V2MemberSaveRefusal> {
        require_archivable(ledger, original)?;
        self.with_member_receiver(&ledger.selection, caller, |source| {
            source.prepare_history_original(ledger, original, rng)
        })
    }

    /// Persist an exact already verified original if the row has the selected
    /// history layout. Only the disk selector supplies the saved receipt.
    pub fn archive_received_member(
        &self,
        ledger: &NativeTextJoinedMemberLedger,
        original: &NativeTextJoinedReceivedOriginal,
        caller: &RequestCancellation,
        rng: &mut impl CryptoRngCore,
    ) -> Result<Option<NativeTextArchiveSaved>, V2MemberSaveRefusal> {
        self.archive_received_member_with_admission(ledger, original, caller, rng, || true)
    }

    fn archive_received_member_with_admission(
        &self,
        ledger: &NativeTextJoinedMemberLedger,
        original: &NativeTextJoinedReceivedOriginal,
        caller: &RequestCancellation,
        rng: &mut impl CryptoRngCore,
        admit_write: impl FnOnce() -> bool,
    ) -> Result<Option<NativeTextArchiveSaved>, V2MemberSaveRefusal> {
        use V2MemberSaveRefusal as Refusal;
        require_archivable(ledger, original)?;
        self.with_member_receiver(&ledger.selection, caller, |source| {
            if !source
                .store
                .has_mounted_shared_history()
                .map_err(|error| Refusal::from_store(&error, Refusal::Unavailable))?
            {
                return Ok(None);
            }
            source.require_durable_archive_dependencies(ledger, original, caller, rng)?;
            source
                .select_history_original(ledger, original, caller, rng, admit_write)
                .map(Some)
        })
    }

    /// Construct pre-guard archive bytes for the compatibility regression.
    #[cfg(all(test, any(windows, target_os = "linux")))]
    pub(in crate::store::critical_namespaces::native_registry) fn select_legacy_archive_for_test(
        &self,
        ledger: &NativeTextJoinedMemberLedger,
        original: &NativeTextJoinedReceivedOriginal,
        caller: &RequestCancellation,
        rng: &mut impl CryptoRngCore,
    ) -> Result<NativeTextArchiveSaved, V2MemberSaveRefusal> {
        require_archivable(ledger, original)?;
        self.with_member_receiver(&ledger.selection, caller, |source| {
            source.select_history_original(ledger, original, caller, rng, || true)
        })
    }

    /// Reconcile an exact attempted archive write from the still-installed
    /// local row. An original peer's lease can end after disk selection. The
    /// result is only target data for a fresh guarded projection, not new
    /// ingress or proof that another peer holds this record.
    pub fn selected_archive_target_data(
        &self,
        selection: &NativeTextJoinedRowSelection,
        channel: u128,
        action: ActionId,
        caller: &RequestCancellation,
    ) -> Result<Option<ActionId>, V2MemberSaveRefusal> {
        use V2MemberSaveRefusal as Refusal;
        self.with_member_receiver(selection, caller, |source| {
            source
                .store
                .selected_shared_history_target(source.history_scope(channel), action)
                .map_err(|error| Refusal::from_store(&error, Refusal::Failed))
        })
    }

    /// Native acceptance evidence for the exact bytes already selected on
    /// this row. It supplies neither a transport query nor projection data.
    #[cfg(feature = "native-chat-test-hooks")]
    pub fn selected_archive_original_for_test(
        self,
        selection: &NativeTextJoinedRowSelection,
        channel: u128,
        action: ActionId,
        caller: &RequestCancellation,
    ) -> Result<Option<(OwnerFactId, [u8; 32])>, V2MemberSaveRefusal> {
        self.map_selected_archive_original_for_test(
            selection,
            channel,
            action,
            caller,
            |admission, original| {
                (
                    admission,
                    *blake3::hash(original.original_bytes()).as_bytes(),
                )
            },
        )
    }

    /// Read the Admission and signature-bearing digest used by the audit
    /// from the same checked archive original.
    #[cfg(feature = "native-chat-test-hooks")]
    pub fn selected_archive_audit_original_for_test(
        self,
        selection: &NativeTextJoinedRowSelection,
        channel: u128,
        action: ActionId,
        caller: &RequestCancellation,
    ) -> Result<Option<(OwnerFactId, [u8; 32])>, V2MemberSaveRefusal> {
        self.map_selected_archive_original_for_test(
            selection,
            channel,
            action,
            caller,
            |admission, original| (admission, *original.original_digest().as_bytes()),
        )
    }

    #[cfg(feature = "native-chat-test-hooks")]
    fn map_selected_archive_original_for_test<T>(
        self,
        selection: &NativeTextJoinedRowSelection,
        channel: u128,
        action: ActionId,
        caller: &RequestCancellation,
        inspect: impl FnOnce(
            OwnerFactId,
            &catcoms_replication::chat::cold_actions::AssembledActionOriginal,
        ) -> T,
    ) -> Result<Option<T>, V2MemberSaveRefusal> {
        self.with_member_receiver(selection, caller, |source| {
            source
                .store
                .read_selected_shared_history_record(source.history_scope(channel), action)
                .map(|record| record.map(|record| inspect(record.admission, &record.original)))
                .map_err(|_| V2MemberSaveRefusal::Failed)
        })
    }

    fn require_member_ingress(&self) -> Result<NativeChatMemberIngress, V2MemberSaveRefusal> {
        self.original
            .tcp
            .upgrade()
            .ok_or(V2MemberSaveRefusal::Unavailable)?
            .capture_member_ingress()
            .map_err(|_| V2MemberSaveRefusal::Unavailable)
    }

    /// Borrow the original selected local epoch to construct one request for
    /// its immediate successor. The caller retains its connected route.
    pub fn member_add_request_data(
        &self,
        selection: &NativeTextJoinedRowSelection,
        caller: &RequestCancellation,
    ) -> Result<catcoms_sync::V2MemberAddRequestData, V2MemberSaveRefusal> {
        self.with_member_receiver(selection, caller, |source| {
            source
                .node
                .member_add_request_data(source.prefix)
                .map_err(|_| V2MemberSaveRefusal::Unavailable)
        })
    }

    /// Recheck the actual governing selection in the native acceptance
    /// fixture using the same paid physical proof as a governing exchange.
    /// The worker's wake or cached result is never the read's authority.
    #[cfg(feature = "native-chat-test-hooks")]
    pub fn checked_governing_position_for_test(
        &self,
        selection: &NativeTextJoinedRowSelection,
        caller: &RequestCancellation,
    ) -> Result<(OwnerHeaderId, u64), V2MemberSaveRefusal> {
        self.with_held_registry_receiver(selection, caller, |source| {
            source
                .node
                .member_add_request_data(source.prefix)
                .map(|request| request.parent_data())
                .map_err(|_| V2MemberSaveRefusal::Unavailable)
        })
    }

    fn with_member_receiver<T>(
        &self,
        selection: &NativeTextJoinedRowSelection,
        caller: &RequestCancellation,
        read: impl FnOnce(ReceiverSource<'_, R>) -> Result<T, V2MemberSaveRefusal>,
    ) -> Result<T, V2MemberSaveRefusal> {
        self.try_member_receiver(selection, caller, read)
            .map_err(MemberReceiverRefusal::into_member)
    }

    fn try_member_receiver<T>(
        &self,
        selection: &NativeTextJoinedRowSelection,
        caller: &RequestCancellation,
        read: impl FnOnce(ReceiverSource<'_, R>) -> Result<T, V2MemberSaveRefusal>,
    ) -> Result<T, MemberReceiverRefusal> {
        self.try_member_receiver_with_registry(selection, caller, false, read)
    }

    fn with_held_registry_receiver<T>(
        &self,
        selection: &NativeTextJoinedRowSelection,
        caller: &RequestCancellation,
        read: impl FnOnce(ReceiverSource<'_, R>) -> Result<T, V2MemberSaveRefusal>,
    ) -> Result<T, V2MemberSaveRefusal> {
        self.try_member_receiver_with_registry(selection, caller, true, read)
            .map_err(MemberReceiverRefusal::into_member)
    }

    fn try_member_receiver_with_registry<T>(
        &self,
        selection: &NativeTextJoinedRowSelection,
        caller: &RequestCancellation,
        hold_registry_for_read: bool,
        read: impl FnOnce(ReceiverSource<'_, R>) -> Result<T, V2MemberSaveRefusal>,
    ) -> Result<T, MemberReceiverRefusal> {
        use V2MemberSaveRefusal as Refusal;
        // A captured UI command can be waiting for one of the two physical
        // preparation slots. Its next paid turn can retry. A revoked caller
        // still fails the original cancellation check.
        if !caller.is_cancelled() && self.original.is_capture_busy_cached() {
            return Err(Refusal::Busy.into());
        }
        self.original
            .require_current(caller)
            .map_err(|_| Refusal::Cancelled)?;
        if !selection.is_current_cached() {
            return Err(Refusal::Stale.into());
        }
        let metadata = self.original.work.as_ref().ok_or(Refusal::Unavailable)?;
        let pending = self
            .original
            .pending
            .upgrade()
            .ok_or(Refusal::Unavailable)?;
        let mounted = self.mounted.upgrade().ok_or(Refusal::Unavailable)?;
        let result = {
            let pending = pending
                .state
                .try_lock()
                .map_err(MemberReceiverRefusal::before_read)?;
            let slot = mounted
                .try_lock()
                .map_err(MemberReceiverRefusal::before_read)?;
            let runtime = slot
                .as_ref()
                .filter(|runtime| runtime.matches_selection(selection))
                .ok_or(Refusal::Stale)?;
            let data = runtime.registration_data().ok_or(Refusal::Unavailable)?;
            let node = runtime.node.as_ref().ok_or(Refusal::Unavailable)?;
            let use_receiver =
                |_: &crate::store::critical_namespaces::current_layout::V2CurrentLayoutStore,
                 store: &ServerStore| {
                    node.selected_join_data()
                        .map_err(|_| Refusal::Unavailable)?;
                    if node.original_join_data() != data.selected_data() {
                        return Err(Refusal::Stale);
                    }
                    let recovered = runtime
                        .recovered
                        .map(|data| store.capture_recovered_member_prefix(data))
                        .transpose()
                        .map_err(|_| Refusal::Unavailable)?;
                    let (prefix, view) = match &recovered {
                        Some(prefix) => prefix.member_parts(),
                        None => pending
                            .io
                            .as_ref()
                            .ok_or(Refusal::Unavailable)?
                            .borrow_warm_member_prefix(store)
                            .map_err(|_| Refusal::Unavailable)?,
                    };
                    read(ReceiverSource {
                        metadata,
                        node,
                        prefix,
                        view,
                        store,
                        warm: pending.io.as_ref().filter(|_| runtime.recovered.is_none()),
                        registration: data,
                        rejoin_predecessor: recovered
                            .as_ref()
                            .and_then(|prefix| prefix.rejoin_predecessor()),
                        founder: runtime.founder_contact.get().copied(),
                        founder_hint: &runtime.founder_contact,
                    })
                };
            let registration = runtime.registration.as_deref();
            let row = selection.original.row;
            if hold_registry_for_read {
                metadata.with_registered_joined_read(data, registration, row, use_receiver)?
            } else {
                metadata.with_registered_joined_member(data, registration, row, use_receiver)?
            }
        };
        self.original
            .require_current(caller)
            .map_err(|_| Refusal::Cancelled)?;
        if !selection.is_current_cached() {
            return Err(Refusal::Stale.into());
        }
        Ok(result)
    }
}

#[cfg(feature = "native-chat-test-hooks")]
impl NativeTextJoinedRowSelection {
    pub fn removed_review_catalogue_prepared_for_test(
        &self,
        head: catcoms_replication::chat::owner_header::OwnerHeaderId,
        epoch: u64,
        channel: u128,
    ) -> bool {
        self.is_current_cached()
            && self.original.archive_relay.try_lock().is_ok_and(|relay| {
                relay
                    .review
                    .has_catalogue_for_test(archive_discovery::RelayScope {
                        head,
                        epoch,
                        channel,
                    })
            })
    }
}

enum MemberReceiverRefusal {
    ContendedBeforeRead,
    Member(V2MemberSaveRefusal),
}

impl MemberReceiverRefusal {
    fn before_read<T>(error: std::sync::TryLockError<T>) -> Self {
        match error {
            std::sync::TryLockError::WouldBlock => Self::ContendedBeforeRead,
            std::sync::TryLockError::Poisoned(_) => Self::Member(V2MemberSaveRefusal::Busy),
        }
    }

    fn into_member(self) -> V2MemberSaveRefusal {
        match self {
            Self::ContendedBeforeRead => V2MemberSaveRefusal::Busy,
            Self::Member(refusal) => refusal,
        }
    }
}

impl From<V2MemberSaveRefusal> for MemberReceiverRefusal {
    fn from(refusal: V2MemberSaveRefusal) -> Self {
        Self::Member(refusal)
    }
}

enum ReceiverView {
    Live,
    LocalArchive,
}

enum LedgerRegistryProof {
    Full,
    /// A paid exact reply is staged only into private memory. A1 can
    /// reuse its held registry read while this proof owns the original.
    Held,
}

impl<R: CryptoRngCore> ReceiverSource<'_, R> {
    fn fresh_ledger(
        &self,
        channel: u128,
        mode: ReceiverView,
    ) -> Result<PaidReceiverLedger, V2MemberSaveRefusal> {
        use V2MemberSaveRefusal as Refusal;
        let fee = self
            .metadata
            .reserve_join_node(LEDGER_FEE)
            .map_err(|_| Refusal::Busy)?;
        let verifier = self
            .prefix
            .selected_member_verifier()
            .map_err(|_| Refusal::Unavailable)?;
        let group_data = &verifier.replay_data().profile().spec().group;
        let realm = Realm::new(group_data, channel).map_err(|_| Refusal::Failed)?;
        let limits = match mode {
            ReceiverView::Live => LedgerLimits {
                max_actions: MAX_RECEIVED_ACTIONS,
                max_action_bytes: MAX_RECEIVED_BYTES,
            },
            ReceiverView::LocalArchive => ARCHIVED_LEDGER_LIMITS,
        };
        let mut ledger = ChatLedger::new(realm, limits).map_err(|_| Refusal::Failed)?;
        let mut view = match mode {
            ReceiverView::Live => ledger.begin_projection_view_in(self.view),
            ReceiverView::LocalArchive => ledger.begin_local_archive_projection_view_in(self.view),
        }
        .map_err(|_| Refusal::Unavailable)?;
        if !view.try_ready() {
            return Err(Refusal::Busy);
        }
        Ok(PaidReceiverLedger { view, ledger, fee })
    }

    fn archived_actions(
        &self,
        channel: u128,
        query: SharedHistoryActionQuery,
    ) -> Result<Option<SharedHistoryActionPage>, V2MemberSaveRefusal> {
        use V2MemberSaveRefusal as Refusal;
        if !self
            .store
            .has_mounted_shared_history()
            .map_err(|error| Refusal::from_store(&error, Refusal::Unavailable))?
        {
            return Ok(None);
        }
        self.store
            .shared_history_action_page(self.history_scope(channel), query)
            .map(Some)
            .map_err(|error| Refusal::from_store(&error, Refusal::Failed))
    }

    fn replay_archived_target(
        &self,
        ledger: &mut ChatLedger,
        view: &ProjectionView,
        create: ActionId,
        caller: &RequestCancellation,
        credit: &mut SharedHistoryReplayCredit,
        rng: &mut impl CryptoRngCore,
    ) -> Result<SharedHistoryTargetSelection, V2MemberSaveRefusal> {
        let channel = ledger.realm().channel();
        SharedHistoryReplay {
            store: self.store,
            scope: self.history_scope(channel),
            verifier: self
                .prefix
                .selected_member_verifier()
                .map_err(|_| V2MemberSaveRefusal::Unavailable)?,
            caller,
        }
        .replay_target(
            ledger,
            view,
            create,
            self.prefix.retired_history_data(),
            credit,
            |action| self.read_display_dependency(channel, action, rng),
        )
    }

    /// Only the dependency walk for a target already selected on disk may
    /// borrow the original retired device's local outbox. The signed action
    /// is replayed as ancestry without authority to publish or display it.
    fn read_display_dependency(
        &self,
        channel: u128,
        action: ActionId,
        rng: &mut impl CryptoRngCore,
    ) -> Result<Option<MemberSavedOriginal>, V2MemberSaveRefusal> {
        use crate::store::persistence::v2_member_outbox::MemberOutboxRefusal;
        use V2MemberSaveRefusal as Refusal;
        let Some(predecessor) = self.rejoin_predecessor else {
            return self.read_dependency(channel, action, rng);
        };
        // Install the read-only in-memory parent on this checked mount if
        // needed. A cold reader cannot depend on a publication turn.
        let mount = self
            .store
            .member_outbox_mount()
            .map_err(|error| Refusal::from_store(&error, Refusal::Unavailable))?;
        let key = member_outbox_key(self.store).map_err(|_| Refusal::Unavailable)?;
        let context = self
            .registration
            .member_outbox_context_data()
            .map_err(|_| Refusal::Failed)?;
        let saved = mount
            .read_clean_history_action(self.store, context, &key, action)
            .map_err(|error| match error.refusal() {
                Some(
                    MemberOutboxRefusal::Busy
                    | MemberOutboxRefusal::Payment
                    | MemberOutboxRefusal::NeedsRecovery,
                ) => Refusal::Busy,
                Some(MemberOutboxRefusal::Stale) => Refusal::Stale,
                _ => Refusal::Failed,
            })?;
        if saved.as_ref().is_some_and(|saved| {
            let admission = saved.receipt().admission;
            saved.action().spec().realm.channel() != channel
                || (admission != self.registration.selected_data().1
                    && !(admission == predecessor.1
                        && self
                            .prefix
                            .retired_history_data()
                            .iter()
                            .any(|cut| cut.matches_removal_data(predecessor))))
        }) || !self
            .node
            .observe_member_publication(self.prefix)
            .is_ok_and(|original| original.is_current_cached())
        {
            return Err(Refusal::Stale);
        }
        Ok(saved)
    }

    fn history_scope(&self, channel: u128) -> SharedHistoryScope {
        let data = self.registration;
        SharedHistoryScope {
            vault: data.context.vault,
            group: data.group,
            profile: data.selected.profile,
            tenure: data.selected.initial_tenure,
            creation: data.selected.profile_creation,
            channel,
        }
    }

    /// Replay a reviewed Create only after the caller retained an empty
    /// ordinary target snapshot. Both receipts remain live for publication.
    fn replay_reviewed_target(
        &self,
        ledger: &mut ChatLedger,
        view: &ProjectionView,
        create: ActionId,
        caller: &RequestCancellation,
        credit: &mut SharedHistoryReplayCredit,
        rng: &mut impl CryptoRngCore,
    ) -> Result<Option<SelectedReceivedApproval>, V2MemberSaveRefusal> {
        use V2MemberSaveRefusal as Refusal;
        if !self
            .store
            .has_mounted_review_receiver()
            .map_err(|_| Refusal::Busy)?
        {
            return Ok(None);
        }
        let verifier = self
            .prefix
            .selected_member_verifier()
            .map_err(|_| Refusal::Unavailable)?;
        let current = verifier.replay_data();
        let binding = self
            .node
            .require_review_membership_anchor(
                self.prefix,
                (current.header().id(), current.mls_epoch_data()),
            )
            .map_err(|_| Refusal::Stale)?;
        let Some(receipt) = self
            .store
            .read_received_review_approval(binding, (ledger.realm().channel(), create))
            .map_err(|error| match error {
                AppError::ChatV2ArchiveBusy => Refusal::Busy,
                _ => Refusal::Failed,
            })?
        else {
            return Ok(None);
        };
        let pin = pinned_founder(binding);
        let record = ReviewStreamRecord::decode(&pin, &receipt.raw).map_err(|_| Refusal::Failed)?;
        let selected = record.entry_data();
        let position = selected.position_data();
        let membership = (position.membership_header, position.membership_epoch);
        for anchor in [membership, record.held_data().removal_data()] {
            if self
                .node
                .require_review_membership_anchor(self.prefix, anchor)
                .map_err(|_| Refusal::Stale)?
                != binding
            {
                return Err(Refusal::Stale);
            }
        }
        let action = SignedAction::decode(record.held_data().original_bytes_data())
            .map_err(|_| Refusal::Failed)?;
        let Body::Create { reply_to, .. } = action.spec().body else {
            return Err(Refusal::Failed);
        };
        if let Some(parent) = reply_to {
            let channel = ledger.realm().channel();
            let replay = SharedHistoryReplay {
                store: self.store,
                scope: self.history_scope(channel),
                verifier,
                caller,
            };
            match replay.replay_required_parent(
                (ledger, view),
                parent,
                self.prefix.retired_history_data(),
                credit,
                |action| self.read_dependency(channel, action, rng),
            ) {
                Ok(()) => {}
                Err(Refusal::Unavailable) => return Ok(None),
                Err(other) => return Err(other),
            };
        }
        let retired = self
            .prefix
            .retired_history_data()
            .iter()
            .collect::<Vec<_>>();
        let retired_id = record.held_data().target_data().spec().context.admission;
        let author = retired
            .iter()
            .copied()
            .find(|author| author.admission_id_data() == retired_id)
            .ok_or(Refusal::Unavailable)?;
        let result = verifier
            .project_selected_reviewed_create(
                (ledger, view),
                (&pin, membership),
                (selected, &record),
                author,
                &retired,
                ARCHIVED_PROJECTION_WORK,
            )
            .map_err(|_| Refusal::Failed)?;
        if !matches!(
            result,
            V2OrdinaryReceiveStatus::Retained(ActionState::Valid)
        ) {
            return Ok(None);
        }
        if caller.is_cancelled() {
            return Err(Refusal::Cancelled);
        }
        receipt
            .observation
            .with_publication(|| ())
            .map_err(|_| Refusal::Stale)?;
        Ok(Some(receipt))
    }

    fn prepare_history_original(
        &self,
        ledger: &NativeTextJoinedMemberLedger,
        original: &NativeTextJoinedReceivedOriginal,
        rng: &mut impl CryptoRngCore,
    ) -> Result<NativeTextJoinedSharedHistoryRecord, V2MemberSaveRefusal> {
        use V2MemberSaveRefusal as Refusal;
        let fee = self
            .metadata
            .reserve_join_node(SHARED_HISTORY_RECORD_FEE)
            .map_err(|_| Refusal::Busy)?;
        let key = member_outbox_key(self.store).map_err(|_| Refusal::Unavailable)?;
        let record = PreparedSharedHistoryRecord::prepare(
            &self.history_scope(ledger.ledger.realm().channel()),
            &key,
            original.opened.admission_data(),
            original.opened.action_data(),
            original.opened.original_data(),
            rng,
        )
        .map_err(|_| Refusal::Failed)?;
        let bundle = record.encode_bundle().map_err(|_| Refusal::Failed)?;
        require_archivable(ledger, original)?;
        Ok(NativeTextJoinedSharedHistoryRecord {
            action: record.action,
            manifest: record.manifest.id(),
            bundle,
            _fee: fee,
        })
    }

    fn select_history_original(
        &self,
        ledger: &NativeTextJoinedMemberLedger,
        original: &NativeTextJoinedReceivedOriginal,
        caller: &RequestCancellation,
        rng: &mut impl CryptoRngCore,
        admit_write: impl FnOnce() -> bool,
    ) -> Result<NativeTextArchiveSaved, V2MemberSaveRefusal> {
        use V2MemberSaveRefusal as Refusal;
        let record = self.prepare_history_original(ledger, original, rng)?;
        if caller.is_cancelled() {
            return Err(Refusal::Cancelled);
        }
        if !admit_write() {
            return Err(Refusal::Busy);
        }
        if caller.is_cancelled() {
            return Err(Refusal::Cancelled);
        }
        require_archivable(ledger, original)?;
        let selected = self
            .store
            .save_shared_history_record(
                self.history_scope(ledger.ledger.realm().channel()),
                record.action,
                record.manifest,
                &record.bundle,
                rng,
            )
            // A held archive or a short account passes, and a save that is
            // repeated finds the record it already wrote. A damaged archive
            // stays final.
            .map_err(|error| match error {
                // Nothing was written, so this is not an uncertain save.
                AppError::ChatV2ArchiveFull => Refusal::Pressure,
                error => Refusal::from_store(&error, Refusal::Failed),
            })?;
        require_archivable(ledger, original)?;
        Ok(selected)
    }

    /// A live ledger can verify an ancestor before its archive write starts.
    /// Refuse a new selection that would rely on such memory-only evidence.
    /// An older selected record can also have a missing ancestor, so walk
    /// its whole closure against this exact, already verified ledger.
    /// Cold replay opens the scoped archive first, then the selected own
    /// outbox for dependencies outside the projected target. Keep that order.
    fn require_durable_archive_dependencies(
        &self,
        ledger: &NativeTextJoinedMemberLedger,
        original: &NativeTextJoinedReceivedOriginal,
        caller: &RequestCancellation,
        rng: &mut impl CryptoRngCore,
    ) -> Result<(), V2MemberSaveRefusal> {
        use V2MemberSaveRefusal as Refusal;
        let channel = ledger.ledger.realm().channel();
        let scope = self.history_scope(channel);
        use crate::store::persistence::v2_member_transport::{
            archive_ancestry_fee, require_durable_archive_dependencies,
        };
        let _work = self
            .metadata
            .reserve_join_node(archive_ancestry_fee(MAX_RECEIVED_ACTIONS))
            .map_err(|_| Refusal::Busy)?;
        let verifier = self
            .prefix
            .selected_member_verifier()
            .map_err(|_| Refusal::Unavailable)?;
        require_durable_archive_dependencies(
            (&ledger.ledger, verifier),
            original.opened.action_data(),
            (self.store, scope),
            MAX_RECEIVED_ACTIONS,
            |dependency| self.read_dependency(channel, dependency, rng),
            || {
                if caller.is_cancelled() || ledger.signal.is_cancelled() {
                    return Err(Refusal::Cancelled);
                }
                if !original.is_for_original_row_cached(&ledger.selection) {
                    return Err(Refusal::Stale);
                }
                Ok(())
            },
        )?;
        require_archivable(ledger, original)
    }

    fn read_dependency(
        &self,
        channel: u128,
        action: ActionId,
        rng: &mut impl CryptoRngCore,
    ) -> Result<Option<MemberSavedOriginal>, V2MemberSaveRefusal> {
        use V2MemberSaveRefusal as Refusal;
        let mount = self
            .store
            .member_outbox_mount()
            .map_err(|error| Refusal::from_store(&error, Refusal::Unavailable))?;
        let key = member_outbox_key(self.store).map_err(|_| Refusal::Unavailable)?;
        let context = self
            .registration
            .member_outbox_context_data()
            .map_err(|_| Refusal::Failed)?;
        // A locked outbox or a short account passes, so it must not look like
        // a damaged one.
        let saved = mount
            .lookup_existing_action(self.store, context, &key, action, rng)
            .map_err(|error| Refusal::from(&error).busy_or(Refusal::Failed))?;
        if saved.as_ref().is_some_and(|saved| {
            saved.action().spec().realm.channel() != channel
                || saved.receipt().admission != self.registration.selected_data().1
        }) || !self
            .node
            .observe_member_publication(self.prefix)
            .is_ok_and(|original| original.is_current_cached())
        {
            return Err(Refusal::Stale);
        }
        Ok(saved)
    }
}

fn require_archivable(
    ledger: &NativeTextJoinedMemberLedger,
    original: &NativeTextJoinedReceivedOriginal,
) -> Result<(), V2MemberSaveRefusal> {
    if !ledger.is_current_cached()
        || !original.is_for_original_row_cached(&ledger.selection)
        || !ledger.ledger.matches_valid_ordinary_original(
            original.opened.action_data(),
            original.opened.admission_data(),
        )
    {
        return Err(V2MemberSaveRefusal::Stale);
    }
    Ok(())
}
