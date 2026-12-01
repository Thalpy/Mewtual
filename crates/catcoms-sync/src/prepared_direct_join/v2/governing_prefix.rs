//! Bounded full-prefix data for a Welcome after the first governing Add.
catcoms_rt::redacted_debug! {
    V2GoverningJoinStepData<'_>;
    V2JoinDeliveryData<'_>;
    V2GoverningJoinDeliveryData<'_>;
}

use super::first_add_proof::FIRST_JOIN_DELIVERY_TAG;
use super::*;
use catcoms_replication::chat::{
    cold_records::{encode_header_row, HeaderRow},
    owner_bodies::{AppendBody, RemovalBody},
    owner_facts::OwnerFactId,
    owner_header::{HeaderKind, OwnerHeaderId, SignedOwnerHeader},
    owner_profile::{AdmissionBody, AdmissionOrigin, SignedOwnerProfile},
    owner_state::transition::{ReplayBody, ReplayMath},
    ProjectionGroupView, V2ProjectionOrigin,
};

const TAG: &[u8] = b"mewtual/chat/governing-join-prefix/v2\0";
const DELIVERY_TAG: &[u8] = b"mewtual/chat/governing-join-delivery/v2\0";
const DELIVERY_OVERHEAD: usize = 4 + DELIVERY_TAG.len() + 2 + 2 * 4;
pub const MAX_V2_GOVERNING_JOIN_STEPS: usize = 64;
pub const MAX_V2_GOVERNING_JOIN_PREFIX_BYTES: usize = 512 * 1024;
pub const MAX_V2_GOVERNING_JOIN_DELIVERY_BYTES: usize = catcoms_rt::CHAT_V2_JOIN_RESPONSE_MAX_BYTES;

/// One signed governing successor and the exact resulting public image.
pub struct V2GoverningJoinStepData<'a> {
    pub header: &'a SignedOwnerHeader,
    pub image: &'a [u8],
    pub body: ReplayBody<'a>,
}

enum BodyData {
    Admission(AdmissionBody),
    Append(AppendBody),
    Removal(RemovalBody),
}

impl BodyData {
    fn read(kind: HeaderKind, raw: &[u8]) -> Result<Self, SyncError> {
        let invalid = |_| SyncError::JoinRejected;
        match kind {
            HeaderKind::Admission => AdmissionBody::decode(raw)
                .map(Self::Admission)
                .map_err(invalid),
            HeaderKind::AcceptanceAppend => {
                AppendBody::decode(raw).map(Self::Append).map_err(invalid)
            }
            HeaderKind::Removal => RemovalBody::decode(raw).map(Self::Removal).map_err(invalid),
            HeaderKind::ReviewDecision => Err(SyncError::JoinRejected),
        }
    }

    fn replay_data(&self) -> ReplayBody<'_> {
        match self {
            Self::Admission(body) => ReplayBody::Admission(body),
            Self::Append(body) => ReplayBody::Append(body),
            Self::Removal(body) => ReplayBody::Removal(body),
        }
    }
}

/// Complete ordered records from the pinned genesis to a later membership
/// step. Welcome pairing separately requires the exact final Admission.
pub struct V2GoverningJoinPrefixData<'a> {
    first: V2FirstAddProofData<'a>,
    successors: Vec<(HeaderRow<'a>, BodyData)>,
    bytes: usize,
}

impl fmt::Debug for V2GoverningJoinPrefixData<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("V2GoverningJoinPrefixData")
            .finish_non_exhaustive()
    }
}

impl<'a> V2GoverningJoinPrefixData<'a> {
    pub fn encode(
        first: &[u8],
        successors: &[V2GoverningJoinStepData<'_>],
    ) -> Result<Vec<u8>, SyncError> {
        Self::check_encoding_inputs(first, successors.len())?;
        let malformed = |_| SyncError::Malformed;
        let mut e = Encoder::new();
        e.put_bytes(TAG).map_err(malformed)?;
        e.put_u16(VERSION);
        e.put_bytes(first).map_err(malformed)?;
        e.put_u16(successors.len() as u16);
        Self::visit_encoded_successors(first, successors, |row, body| {
            e.put_bytes(row).map_err(malformed)?;
            e.put_bytes(body).map_err(malformed)?;
            Ok(())
        })?;
        let bytes = e.finish();
        V2GoverningJoinPrefixData::decode(&bytes)?;
        Ok(bytes)
    }

    /// Check the exact legacy encoding and size without retaining a packed
    /// prefix. A local archive may keep its original records separately and
    /// assemble bytes only when it actually serves that Welcome.
    pub fn validate_encoding(
        first: &[u8],
        successors: &[V2GoverningJoinStepData<'_>],
    ) -> Result<(), SyncError> {
        Self::check_encoding_inputs(first, successors.len())?;
        Self::visit_encoded_successors(first, successors, |row, body| {
            let header = HeaderRow::decode(row).map_err(|_| SyncError::JoinRejected)?;
            BodyData::read(header.header().spec().kind, body)?;
            Ok(())
        })
    }

    fn check_encoding_inputs(first: &[u8], count: usize) -> Result<(), SyncError> {
        if !(1..MAX_V2_GOVERNING_JOIN_STEPS).contains(&count) {
            return Err(SyncError::Malformed);
        }
        V2FirstAddProofData::decode(first)?;
        Ok(())
    }

    fn visit_encoded_successors(
        first: &[u8],
        successors: &[V2GoverningJoinStepData<'_>],
        mut visit: impl FnMut(&[u8], &[u8]) -> Result<(), SyncError>,
    ) -> Result<(), SyncError> {
        let mut len = 4 + TAG.len() + 2 + 4 + first.len() + 2;
        for original in successors {
            let body = match (original.header.spec().kind, &original.body) {
                (HeaderKind::Admission, ReplayBody::Admission(body)) => body.encode(),
                (HeaderKind::AcceptanceAppend, ReplayBody::Append(body)) => body.encode(),
                (HeaderKind::Removal, ReplayBody::Removal(body)) => body.encode(),
                _ => return Err(SyncError::JoinRejected),
            };
            let row = encode_header_row(original.header, original.image)
                .map_err(|_| SyncError::JoinRejected)?;
            len += 8 + row.len() + body.len();
            if len > MAX_V2_GOVERNING_JOIN_PREFIX_BYTES {
                return Err(SyncError::Malformed);
            }
            visit(&row, &body)?;
        }
        match successors.last().map(|step| step.header.spec().kind) {
            Some(HeaderKind::Admission | HeaderKind::Removal) => Ok(()),
            _ => Err(SyncError::JoinRejected),
        }
    }

    pub fn decode(raw: &'a [u8]) -> Result<Self, SyncError> {
        if raw.len() > MAX_V2_GOVERNING_JOIN_PREFIX_BYTES {
            return Err(SyncError::Malformed);
        }
        let malformed = |_| SyncError::Malformed;
        let mut input = Decoder::new(raw);
        if input.get_bytes().map_err(malformed)? != TAG
            || input.get_u16().map_err(malformed)? != VERSION
        {
            return Err(SyncError::Malformed);
        }
        let first = V2FirstAddProofData::decode(input.get_bytes().map_err(malformed)?)?;
        let length = usize::from(input.get_u16().map_err(malformed)?);
        if !(1..MAX_V2_GOVERNING_JOIN_STEPS).contains(&length) {
            return Err(SyncError::Malformed);
        }
        let mut successors = Vec::with_capacity(length);
        for _ in 0..length {
            let header = HeaderRow::decode(input.get_bytes().map_err(malformed)?)
                .map_err(|_| SyncError::JoinRejected)?;
            let body = BodyData::read(
                header.header().spec().kind,
                input.get_bytes().map_err(malformed)?,
            )?;
            successors.push((header, body));
        }
        input.finish().map_err(malformed)?;
        if !matches!(
            successors.last(),
            Some((_, BodyData::Admission(_) | BodyData::Removal(_)))
        ) {
            return Err(SyncError::JoinRejected);
        }
        Ok(Self {
            first,
            successors,
            bytes: raw.len(),
        })
    }

    /// Recompute each exact successor from the accepted genesis. The join
    /// must name the final Admission and Header, including when another valid
    /// Add occurs earlier in the same prefix.
    pub fn verify_selected_add(
        &self,
        accepted: &GenesisAnchorBindingData,
        selected_header: OwnerHeaderId,
        selected_admission: OwnerFactId,
    ) -> Result<ReplayMath, SyncError> {
        let (last, admission) = self.last_admission()?;
        let AdmissionOrigin::Add { after_epoch, .. } = admission.spec().origin else {
            return Err(SyncError::JoinRejected);
        };
        if last.header().id() != selected_header || admission.admission_id() != selected_admission {
            return Err(SyncError::JoinRejected);
        }
        self.replay_successors(accepted, after_epoch)
    }

    /// Verify a later admission against the exact terminal observation of
    /// the previous admission. The caller separately proves that it held the
    /// removed admission and that the Remove was selected in the vault.
    pub fn verify_rejoin_ancestry(
        &self,
        accepted: &GenesisAnchorBindingData,
        selected: (OwnerHeaderId, OwnerFactId),
        removed: (OwnerHeaderId, OwnerFactId, u64),
    ) -> Result<ReplayMath, SyncError> {
        // The final step must be the selected A2 Add. Replaying the entire
        // chain proves that the exact A1 Remove is an ancestor, even if
        // other members joined or left between the two operations.
        if selected.1 == removed.1
            || !self.successors.iter().any(|(header, body)| {
                matches!(body, BodyData::Removal(removal)
                    if header.header().id() == removed.0
                        && removal.spec().frozen_tip.context.admission == removed.1
                        && removal.spec().after_epoch == removed.2)
            })
        {
            return Err(SyncError::JoinRejected);
        }
        self.verify_selected_add(accepted, selected.0, selected.1)
    }

    pub fn verify_selected_removal(
        &self,
        accepted: &GenesisAnchorBindingData,
        selected_header: OwnerHeaderId,
    ) -> Result<ReplayMath, SyncError> {
        let Some((header, BodyData::Removal(body))) = self.successors.last() else {
            return Err(SyncError::JoinRejected);
        };
        if header.header().id() != selected_header {
            return Err(SyncError::JoinRejected);
        }
        self.replay_successors(accepted, body.spec().after_epoch)
    }

    fn replay_successors(
        &self,
        accepted: &GenesisAnchorBindingData,
        after_epoch: u64,
    ) -> Result<ReplayMath, SyncError> {
        let mut replay = self.first.replay_through_add(accepted)?;
        for (header, body) in &self.successors {
            replay = replay
                .derive_successor(header.header(), body.replay_data(), header.image())
                .map_err(|_| SyncError::JoinRejected)?
                .next;
        }
        if replay.mls_epoch_data() != after_epoch {
            return Err(SyncError::JoinRejected);
        }
        Ok(replay)
    }

    pub(super) fn last_admission(&self) -> Result<(&HeaderRow<'a>, &AdmissionBody), SyncError> {
        match self.successors.last() {
            Some((header, BodyData::Admission(admission))) => Ok((header, admission)),
            _ => Err(SyncError::JoinRejected),
        }
    }

    pub(super) fn prepare_joined_prefix(
        &self,
        accepted: &GenesisAnchorBindingData,
        group: &ProjectionGroupView,
        origin: V2ProjectionOrigin,
    ) -> Result<PreparedV2JoinedPrefix, SyncError> {
        let mut prefix = self.first.prepare_joined_prefix(accepted, group, origin)?;
        for (header, body) in &self.successors {
            prefix.continue_initial_prefix(header.header(), header.image(), body.replay_data())?;
        }
        Ok(prefix)
    }

    pub(super) fn profile_data(&self) -> &SignedOwnerProfile {
        self.first.profile_data()
    }

    pub(super) fn frame_bytes(&self) -> usize {
        self.bytes
    }
}

/// The two versioned Welcome frames accepted by the original pin. A known
/// tag chooses one grammar before decoding or doing any MLS work.
pub enum V2JoinDeliveryData<'a> {
    First(V2FirstJoinDeliveryData<'a>),
    Later(V2GoverningJoinDeliveryData<'a>),
}

impl<'a> V2JoinDeliveryData<'a> {
    pub fn decode(raw: &'a [u8]) -> Result<Self, SyncError> {
        if Self::later_frame_data(raw)? {
            V2GoverningJoinDeliveryData::decode(raw).map(Self::Later)
        } else {
            V2FirstJoinDeliveryData::decode(raw).map(Self::First)
        }
    }

    /// Classify the bounded outer tag for a storage record. The caller still
    /// decodes and authenticates the original complete delivery.
    pub fn later_frame_data(raw: &[u8]) -> Result<bool, SyncError> {
        if raw.len() > MAX_V2_GOVERNING_JOIN_DELIVERY_BYTES {
            return Err(SyncError::Malformed);
        }
        let mut decoder = Decoder::new(raw);
        let tag = decoder.get_bytes().map_err(|_| SyncError::Malformed)?;
        if decoder.get_u16().map_err(|_| SyncError::Malformed)? != VERSION {
            return Err(SyncError::Malformed);
        }
        if tag == FIRST_JOIN_DELIVERY_TAG && raw.len() <= MAX_V2_FIRST_JOIN_DELIVERY_BYTES {
            Ok(false)
        } else if tag == DELIVERY_TAG {
            Ok(true)
        } else {
            Err(SyncError::Malformed)
        }
    }

    pub(super) fn response_data(&self) -> V2JoinResponseData<'_> {
        match self {
            Self::First(frame) => frame.data().0,
            Self::Later(frame) => frame.response_data(),
        }
    }

    pub(super) fn prepare_joined_prefix(
        &self,
        accepted: &GenesisAnchorBindingData,
        group: &ProjectionGroupView,
        origin: V2ProjectionOrigin,
    ) -> Result<PreparedV2JoinedPrefix, SyncError> {
        match self {
            Self::First(frame) => frame
                .data()
                .1
                .prepare_joined_prefix(accepted, group, origin),
            Self::Later(frame) => frame
                .governing_proof_data()
                .0
                .prepare_joined_prefix(accepted, group, origin),
        }
    }

    /// The exact immediate parent and child and their retained public proof.
    pub fn proof_data(&self) -> Result<((OwnerHeaderId, OwnerHeaderId), &'a [u8]), SyncError> {
        match self {
            Self::First(frame) => {
                let (proof, bytes) = frame.governing_proof_data();
                Ok((proof.header_ids_data(), bytes))
            }
            Self::Later(frame) => {
                let (proof, bytes) = frame.governing_proof_data();
                let (child, _) = proof.last_admission()?;
                Ok(((child.header().spec().parent, child.header().id()), bytes))
            }
        }
    }
}

/// A later Welcome and its complete public proof fit in one bounded Join
/// response. The original first-Add delivery retains its separate grammar.
pub struct V2GoverningJoinDeliveryData<'a> {
    response: V2JoinResponsePacketData<'a>,
    proof: V2GoverningJoinPrefixData<'a>,
    proof_bytes: &'a [u8],
    bytes: usize,
}

impl<'a> V2GoverningJoinDeliveryData<'a> {
    pub fn encode(response: &[u8], proof: &[u8]) -> Result<Vec<u8>, SyncError> {
        let length = DELIVERY_OVERHEAD
            .checked_add(response.len())
            .and_then(|length| length.checked_add(proof.len()))
            .filter(|length| *length <= MAX_V2_GOVERNING_JOIN_DELIVERY_BYTES)
            .ok_or(SyncError::Malformed)?;
        V2GoverningJoinDeliveryData::pair(response, proof)?;
        let mut out = Encoder::with_capacity(length);
        out.put_bytes(DELIVERY_TAG)
            .map_err(|_| SyncError::Malformed)?;
        out.put_u16(VERSION);
        out.put_bytes(response).map_err(|_| SyncError::Malformed)?;
        out.put_bytes(proof).map_err(|_| SyncError::Malformed)?;
        Ok(out.finish())
    }

    pub fn decode(raw: &'a [u8]) -> Result<Self, SyncError> {
        if raw.len() > MAX_V2_GOVERNING_JOIN_DELIVERY_BYTES {
            return Err(SyncError::Malformed);
        }
        let malformed = |_| SyncError::Malformed;
        let mut input = Decoder::new(raw);
        if input.get_bytes().map_err(malformed)? != DELIVERY_TAG
            || input.get_u16().map_err(malformed)? != VERSION
        {
            return Err(SyncError::Malformed);
        }
        let response = input.get_bytes().map_err(malformed)?;
        let proof = input.get_bytes().map_err(malformed)?;
        input.finish().map_err(malformed)?;
        Self::pair(response, proof)
    }

    fn pair(response: &'a [u8], proof_bytes: &'a [u8]) -> Result<Self, SyncError> {
        let bytes = DELIVERY_OVERHEAD + response.len() + proof_bytes.len();
        let response = V2JoinResponsePacketData::decode(response)?;
        let proof = V2GoverningJoinPrefixData::decode(proof_bytes)?;
        let (header, admission) = proof.last_admission()?;
        let binding = response.response_data().binding.spec_data();
        if header.header().id().as_bytes() != &binding.add_header
            || admission.admission_id().as_bytes() != &binding.admission
        {
            return Err(SyncError::JoinRejected);
        }
        Ok(Self {
            response,
            proof,
            proof_bytes,
            bytes,
        })
    }

    pub fn governing_proof_data(&self) -> (&V2GoverningJoinPrefixData<'a>, &'a [u8]) {
        (&self.proof, self.proof_bytes)
    }

    pub(super) fn response_data(&self) -> V2JoinResponseData<'_> {
        self.response.response_data()
    }

    pub(super) fn frame_bytes(&self) -> usize {
        self.bytes
    }
}
