//! Passive discovery on an existing authenticated native connection. The
//! exact selected MLS exporter protects the signed contact proof. The proof
//! separately binds the Admission to the peer on that connection.
use super::*;
use crate::{V2MemberContactData, V2_MEMBER_CONTACT_BYTES};
use catcoms_replication::chat::{
    owner_header::OwnerBodyId, V2GeneralPrefixVerifier, V2LiveMemberObservation,
};
use catcoms_rt::{NativeChatKeyEnds, NativeChatPreparedKeyCut, NativeChatSourceObservation};

const REQUEST: &[u8] = b"md-v1\0";
const REPLY: &[u8] = b"md-reply-v1\0";
const REQUEST_KEY: &str = "mewtual/chat/member-discovery-request-key/v1";
const REPLY_KEY: &str = "mewtual/chat/member-discovery-reply-key/v1";
const EXACT: &str = "mewtual/chat/member-discovery-exact-request/v1";
type Proof = [u8; V2MemberContactData::CONNECTED_PROOF_BYTES];
const REQUEST_BYTES: usize = REQUEST.len() + OVERHEAD + size_of::<Proof>();
const REPLY_BYTES: usize = REPLY.len() + OVERHEAD + size_of::<Proof>();
// One additional byte is the outer native discovery kind.
const _: () = assert!(REQUEST_BYTES < catcoms_rt::CHAT_V2_DISCOVERY_REQUEST_MAX_BYTES);
const _: () = assert!(REPLY_BYTES <= catcoms_rt::CHAT_V2_DISCOVERY_RESPONSE_MAX_BYTES);

catcoms_rt::redacted_debug! {
    DiscoveryEndpoint<'_>;
    PreparedV2MemberDiscovery;
    OpenedV2MemberDiscovery;
    DiscoveredV2Member;
}

/// A current Admission verified against one real transport peer. This is an
/// observation, so the host checks the original connection and row again
/// before installing ephemeral history eligibility.
pub struct DiscoveredV2Member {
    admission: OwnerFactId,
    observation: V2LiveMemberObservation,
    peer: PeerId,
    local: (OwnerFactId, PeerId),
}

impl DiscoveredV2Member {
    pub fn admission_data(&self) -> OwnerFactId {
        self.admission
    }

    pub fn peer_data(&self) -> PeerId {
        self.peer
    }

    pub fn is_live_cached(&self) -> bool {
        self.observation.is_live_cached()
    }

    pub(in crate::owner_v2) fn require_recipient(
        &self,
        verifier: &V2GeneralPrefixVerifier,
        local: (OwnerFactId, PeerId),
    ) -> Result<(), SyncError> {
        if self.local != local || !self.observation.is_current_in(verifier) {
            return Err(SyncError::JoinRejected);
        }
        Ok(())
    }
}

struct Binding {
    scope: V2MemberEnvelopeScopeData,
    route: V2MemberDependencyRoute,
    digest: [u8; 32],
}

pub struct PreparedV2MemberDiscovery {
    binding: Binding,
    wire: Vec<u8>,
}

impl PreparedV2MemberDiscovery {
    pub fn wire_data(&self) -> &[u8] {
        &self.wire
    }
}

pub struct OpenedV2MemberDiscovery {
    binding: Binding,
    requester: DiscoveredV2Member,
}

impl OpenedV2MemberDiscovery {
    pub fn recognizes(wire: &[u8]) -> bool {
        wire.len() == REQUEST_BYTES && Decoder::new(wire).get_bytes() == Ok(REQUEST)
    }

    pub fn requester_data(&self) -> &DiscoveredV2Member {
        &self.requester
    }

    /// Take the checked requester for an ephemeral host grant after preparing
    /// the reply. The host still owns the original connection and row checks.
    pub fn into_requester(self) -> DiscoveredV2Member {
        self.requester
    }
}

pub(crate) struct DiscoveryEndpoint<'a> {
    pub(crate) group: &'a ServerGroup,
    pub(crate) device: &'a MlsDevice,
    pub(crate) verifier: &'a V2GeneralPrefixVerifier,
    pub(crate) route: V2MemberDependencyRoute,
    pub(crate) local: OwnerFactId,
}

impl DiscoveryEndpoint<'_> {
    fn scope(&self) -> Result<V2MemberEnvelopeScopeData, SyncError> {
        // The isolated exporter purpose makes this a group-level proof. It
        // carries no channel or address and cannot open channel traffic.
        V2MemberEnvelopeScopeData::for_selected_prefix(self.verifier, 0)
    }

    fn route_key(&self, purpose: &'static str) -> Result<Zeroizing<[u8; 32]>, SyncError> {
        require_route(self.route)?;
        let base = member_exporter_key(self.group, self.device, &self.scope()?, purpose)?;
        let mut key = blake3::Hasher::new_keyed(&base);
        key.update(self.route.requester.as_bytes());
        key.update(self.route.provider.as_bytes());
        Ok(Zeroizing::new(*key.finalize().as_bytes()))
    }

    fn binding(&self, wire: &[u8]) -> Result<Binding, SyncError> {
        Ok(Binding {
            scope: self.scope()?,
            route: self.route,
            digest: blake3::derive_key(EXACT, wire),
        })
    }

    fn reply_key(&self, request: &Binding) -> Result<Zeroizing<[u8; 32]>, SyncError> {
        if request.scope != self.scope()? || request.route != self.route {
            return Err(SyncError::JoinRejected);
        }
        let base = self.route_key(REPLY_KEY)?;
        Ok(Zeroizing::new(
            *blake3::keyed_hash(&base, &request.digest).as_bytes(),
        ))
    }

    fn prove_local(
        &self,
        peer: PeerId,
        contact: &V2MemberContactData<'_>,
    ) -> Result<Proof, SyncError> {
        if self.local != contact.require_review_holder(self.verifier, peer)? {
            return Err(SyncError::JoinRejected);
        }
        Ok(contact.connected_proof())
    }

    fn open_proof(
        &self,
        peer: PeerId,
        local_peer: PeerId,
        proof: &[u8],
    ) -> Result<DiscoveredV2Member, SyncError> {
        let proof: &Proof = proof.try_into().map_err(|_| SyncError::Malformed)?;
        let observation = V2MemberContactData::require_connected_proof(self.verifier, peer, proof)?;
        let admission =
            OwnerFactId::from_bytes(*proof.first_chunk::<32>().ok_or(SyncError::Malformed)?);
        if admission == self.local || !observation.is_live_cached() {
            return Err(SyncError::JoinRejected);
        }
        Ok(DiscoveredV2Member {
            admission,
            observation,
            peer,
            local: (self.local, local_peer),
        })
    }

    pub(crate) fn prepare(
        &self,
        local: &V2MemberContactData<'_>,
        rng: &mut impl CryptoRngCore,
    ) -> Result<PreparedV2MemberDiscovery, SyncError> {
        let proof = self.prove_local(self.route.requester, local)?;
        let key = self.route_key(REQUEST_KEY)?;
        let wire = seal_frame(&key, REQUEST, &proof, rng)?;
        Ok(PreparedV2MemberDiscovery {
            binding: self.binding(&wire)?,
            wire,
        })
    }

    pub(crate) fn open_request(&self, wire: &[u8]) -> Result<OpenedV2MemberDiscovery, SyncError> {
        let key = self.route_key(REQUEST_KEY)?;
        let proof = open_frame(&key, parse_frame(wire, REQUEST, REQUEST_BYTES)?)?;
        let requester = self.open_proof(self.route.requester, self.route.provider, &proof)?;
        Ok(OpenedV2MemberDiscovery {
            binding: self.binding(wire)?,
            requester,
        })
    }

    pub(crate) fn seal_reply(
        &self,
        request: &OpenedV2MemberDiscovery,
        local: &V2MemberContactData<'_>,
        rng: &mut impl CryptoRngCore,
    ) -> Result<Vec<u8>, SyncError> {
        if !request.requester.is_live_cached() {
            return Err(SyncError::JoinRejected);
        }
        let key = self.reply_key(&request.binding)?;
        let proof = self.prove_local(self.route.provider, local)?;
        seal_frame(&key, REPLY, &proof, rng)
    }

    pub(crate) fn open_reply(
        &self,
        request: &PreparedV2MemberDiscovery,
        wire: &[u8],
    ) -> Result<DiscoveredV2Member, SyncError> {
        let key = self.reply_key(&request.binding)?;
        let proof = open_frame(&key, parse_frame(wire, REPLY, REPLY_BYTES)?)?;
        self.open_proof(self.route.provider, self.route.requester, &proof)
    }
}

impl V2FounderMemberDependencyAccess<'_> {
    // The retained founder access and the exact host verifier have to
    // select the same original Admission, group and governing position.
    pub(super) fn discovery_founder(
        &self,
        verifier: &V2GeneralPrefixVerifier,
    ) -> Result<OwnerFactId, SyncError> {
        let member = self.member.admission_data();
        let id = member.admission_id();
        if !self.observation.is_current_cached()
            || self.scope
                != V2MemberEnvelopeScopeData::for_selected_prefix(verifier, self.scope.channel)?
            || !self.member.same_original(
                &verifier
                    .admission(id)
                    .map_err(|_| SyncError::JoinRejected)?,
            )
            || member.spec().subject != verifier.replay_data().profile().spec().founder
        {
            return Err(SyncError::JoinRejected);
        }
        Ok(id)
    }

    fn discovery_endpoint<'a>(
        &'a self,
        verifier: &'a V2GeneralPrefixVerifier,
        requester: PeerId,
    ) -> Result<DiscoveryEndpoint<'a>, SyncError> {
        Ok(DiscoveryEndpoint {
            group: self.group,
            device: self.device,
            verifier,
            route: self.route_data(requester),
            local: self.discovery_founder(verifier)?,
        })
    }

    /// Prove the remote's current signed device card against the actual
    /// requester on the original attached TCP actor.
    pub fn open_member_discovery_request(
        &self,
        verifier: &V2GeneralPrefixVerifier,
        requester: PeerId,
        wire: &[u8],
    ) -> Result<OpenedV2MemberDiscovery, SyncError> {
        self.discovery_endpoint(verifier, requester)?
            .open_request(wire)
    }

    /// Sign only the canonical selected founder card using the original
    /// native source's separately admitted MemberContact key cut.
    pub fn sign_member_contact_native(
        &self,
        verifier: &V2GeneralPrefixVerifier,
        (peer, port): (&[u8; 38], u16),
        keys: (
            &NativeChatSourceObservation,
            &mut NativeChatPreparedKeyCut,
            &mut NativeChatKeyEnds,
        ),
    ) -> Result<[u8; V2_MEMBER_CONTACT_BYTES], SyncError> {
        if !self.native.is_some_and(|bound| bound.same_original(keys.0)) {
            return Err(SyncError::JoinRejected);
        }
        let founder = self.discovery_founder(verifier)?;
        let card = V2MemberContactData::sign_for_selected_native(
            self.device,
            verifier,
            OwnerBodyId::from_bytes(*founder.as_bytes()),
            self.member.admission_data().spec().subject,
            (self.local, peer, port),
            keys,
        )?;
        if !self.observation.is_current_cached() {
            return Err(SyncError::JoinRejected);
        }
        Ok(card)
    }

    /// Return the existing signed Discovery response. No positive request
    /// authority survives unless App retains the exact connection and proof.
    pub fn seal_member_discovery_reply(
        &self,
        verifier: &V2GeneralPrefixVerifier,
        request: &OpenedV2MemberDiscovery,
        card: &V2MemberContactData<'_>,
        rng: &mut impl CryptoRngCore,
    ) -> Result<Vec<u8>, SyncError> {
        let requester = request.requester_data();
        let endpoint = self.discovery_endpoint(verifier, requester.peer_data())?;
        requester.require_recipient(verifier, (endpoint.local, self.local))?;
        let reply = endpoint.seal_reply(request, card, rng)?;
        if !self.observation.is_current_cached() {
            return Err(SyncError::JoinRejected);
        }
        Ok(reply)
    }
}
