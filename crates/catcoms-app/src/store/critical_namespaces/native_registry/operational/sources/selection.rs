//! Paid original-runtime selection for native text operations. Numeric row
//! IDs and recovered index DATA cannot construct this association. It owns no
//! Entry, issuer, runtime body, physical lease or positive key permission.
use super::*;
use std::sync::Weak;

pub(super) type FounderDiscoveryListener = (catcoms_net::NativeChatDiscovery, ([u8; 38], u16));

/// Association issued only by the actual retained, durably activated runtime.
/// Clone copies a paid metadata handle; native must separately bound/fund its
/// invocation wrappers. Selection alone authorizes no SDK, read, sign or save.
pub struct NativeTextRuntimeSelection<T: MeshTransport, R: CryptoRngCore> {
    pub(super) original: Arc<Selection<T, R>>,
}

pub(super) struct Selection<T: MeshTransport, R: CryptoRngCore> {
    pub(super) scope: Arc<Scope>,
    pub(super) runtime: Weak<RuntimeCell<T, R>>,
    pub(super) status: crate::store::NativeCreationStatusData,
    pub(super) invocation: [u8; 32],
    pub(super) request: [u8; 32],
    pub(super) join_ingress: Option<catcoms_net::NativeChatJoinIngress>,
    pub(super) governing_ingress: Option<catcoms_net::NativeChatJoinIngress>,
    pub(super) workspace_ingress: Option<catcoms_net::NativeWorkspaceIngress>,
    pub(super) member_ingress: Option<catcoms_net::NativeChatMemberIngress>,
    pub(super) dependency_lane: Option<catcoms_net::NativeChatMemberDependencies>,
    pub(super) member_discovery: Option<FounderDiscoveryListener>,
    pub(super) source_close: catcoms_rt::NativeChatSourceClose,
    pub(super) recovered_founder: bool,
    // LAST: actual weak RuntimeCell allocation and all copied metadata must
    // remain paid even after the whole canonical Sources/SDK has been dropped.
    pub(super) _metadata: Arc<RuntimeMetadata>,
}

impl<T: MeshTransport, R: CryptoRngCore> Clone for NativeTextRuntimeSelection<T, R> {
    fn clone(&self) -> Self {
        Self {
            original: self.original.clone(),
        }
    }
}
impl<T: MeshTransport, R: CryptoRngCore> std::fmt::Debug for NativeTextRuntimeSelection<T, R> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("NativeTextRuntimeSelection { .. }")
    }
}
impl<T: MeshTransport, R: CryptoRngCore> NativeTextRuntimeSelection<T, R> {
    pub(super) fn from_stored(
        job: &NativeTextCreationJob<T, R>,
        status: crate::store::NativeCreationStatusData,
    ) -> Self {
        // The caller has just checked the actual covered row, retained whole
        // driver and current original UI/source. No decoded constructor exists.
        let body = job.loan.body.as_ref().expect("original stored runtime");
        let request = body.request.as_ref().expect("original canonical request");
        Self {
            original: Arc::new(Selection {
                scope: job.command.scope.clone(),
                runtime: Arc::downgrade(&job.loan.cell),
                status,
                invocation: request.invocation,
                request: request.digest,
                join_ingress: body
                    .network
                    .as_ref()
                    .and_then(|network| network.join_ingress.clone()),
                governing_ingress: body
                    .network
                    .as_ref()
                    .and_then(|network| network.governing_ingress.clone()),
                workspace_ingress: body
                    .network
                    .as_ref()
                    .and_then(|network| network.workspace_ingress.clone()),
                member_ingress: body
                    .network
                    .as_ref()
                    .and_then(|network| network.member_ingress.clone()),
                dependency_lane: body
                    .network
                    .as_ref()
                    .and_then(|network| network.dependency_lane.clone()),
                member_discovery: body
                    .network
                    .as_ref()
                    .and_then(|network| network.member_discovery.clone()),
                source_close: body.source_close.clone(),
                recovered_founder: false,
                _metadata: body._metadata.clone(),
            }),
        }
    }

    /// Local index DATA only, not an authenticated native server credential.
    pub fn id_data(&self) -> u64 {
        self.original.status.id
    }

    pub fn request_data(&self) -> [u8; 32] {
        self.original.request
    }

    /// The original creation invocation identifies the same desktop context after restart.
    pub fn context_data(&self) -> [u8; 32] {
        self.original.invocation
    }

    /// Cheap refusal for a poll at the same tip of this idle warm founder.
    /// A mismatch or unavailable observation must use the checked response
    /// path. The in-memory proof comparison can only omit a reply.
    pub fn is_at_cached_governing_tip(&self, proto: catcoms_rt::ProtocolId, wire: &[u8]) -> bool {
        use crate::store::critical_namespaces::native_registry::operational::governed::JOIN_PROTOCOL;
        use catcoms_rt::{CHAT_V2_GOVERNING_KIND, CHAT_V2_GOVERNING_REQUEST_MAX_BYTES};

        if proto != JOIN_PROTOCOL
            || wire.len() > CHAT_V2_GOVERNING_REQUEST_MAX_BYTES
            || !self.governing_observation_is_live()
        {
            return false;
        }
        let Some(payload) = wire.strip_prefix(&[CHAT_V2_GOVERNING_KIND]) else {
            return false;
        };
        let Ok(request) = catcoms_sync::V2MemberAddRequestData::decode(payload) else {
            return false;
        };
        self.observe_idle_warm(|driver| driver.is_at_cached_governing_tip(&request))
    }

    /// Use only after admitting the original row turn, for an operation that
    /// needs an installed Head. Work at ingress could still be answered after
    /// a concurrent Add installs.
    pub(super) fn lacks_installed_governing_head(&self) -> bool {
        !self.original.recovered_founder
            && self.observe_idle_warm(|driver| driver.lacks_installed_governing_head())
    }

    /// Only the original warm host knows whether it ever admitted a save.
    /// Observe it under the admitted row turn, after any earlier save.
    pub(super) fn founder_publication_is_idle(&self) -> bool {
        !self.original.recovered_founder
            && self.observe_idle_warm(|driver| driver.founder_publication_is_idle())
    }

    /// A recovered founder may have durable holder approvals from an earlier
    /// native session. Outgoing requests still use the current holder proof.
    pub fn is_recovered_founder_data(&self) -> bool {
        self.original.recovered_founder
    }

    fn observe_idle_warm(
        &self,
        inspect: impl FnOnce(&crate::store::PreparedFreshV2TextFounder<T, R>) -> bool,
    ) -> bool {
        if !self.governing_observation_is_live() {
            return false;
        }
        let Some(runtime) = self.original.runtime.upgrade() else {
            return false;
        };
        let Ok(slot) = runtime.state.try_lock() else {
            return false;
        };
        if slot.running || slot.retiring || slot.poisoned || slot.interrupted {
            return false;
        }
        slot.body
            .as_ref()
            .and_then(|body| body.driver.as_ref())
            .is_some_and(inspect)
            && self.governing_observation_is_live()
    }

    fn governing_observation_is_live(&self) -> bool {
        self.original.scope.is_open() && self.original.source_close.is_open()
    }

    /// Check whether a frozen retry names the original invocation and settings.
    pub fn matches_creation_request_data(&self, request: &NativeTextCreationRequest) -> bool {
        self.original.invocation == request.invocation && self.original.request == request.digest
    }

    pub fn is_recovered_from_original_vault_cached(&self, vault: &NativeTextVault) -> bool {
        self.original.recovered_founder
            && self.original.scope.is_open()
            && self.original.source_close.is_open()
            && self.original.runtime.strong_count() != 0
            && Arc::ptr_eq(&self.original.scope, &vault.sources.observe())
    }

    /// Fence this exact original Source at native row retirement. SC-only and
    /// independent of runtime/book writers; already captured cuts cannot enter
    /// after this edge. No Leave, file, SDK or transport completion is claimed.
    /// Keep this whole selection alive through the caller's guard scope and
    /// dispose of it outside guards, just like its original paid metadata.
    pub fn close_original_cached(&self) {
        self.original.source_close.close();
    }

    /// Exact original runtime allocation, scope and covered row comparison.
    /// Equality survives closure; it never establishes present-time authority.
    pub fn same_original(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.original.scope, &other.original.scope)
            && Weak::ptr_eq(&self.original.runtime, &other.original.runtime)
            && self.original.status == other.original.status
            && self.original.invocation == other.original.invocation
            && self.original.request == other.original.request
    }
}

pub(super) fn invoice<T: MeshTransport, R: CryptoRngCore>() -> usize {
    2 * std::mem::size_of::<NativeTextRuntimeSelection<T, R>>()
        + std::mem::size_of::<Selection<T, R>>()
        + 2 * std::mem::size_of::<usize>() // actual Arc allocation header
}

#[cfg(all(test, any(windows, target_os = "linux")))]
mod tests;
