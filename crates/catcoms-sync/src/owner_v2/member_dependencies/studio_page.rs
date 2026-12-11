//! Authenticated P1 page exchange on the two members' original V2 connection.
//! The outer scope proves the selected group, governing head, channel and MLS
//! epoch. The inner signed operations still undergo ordinary P1 admission.
use super::file_page::{key, WorkspacePeerResponder};
use super::history::V2JoinedMemberHistoryAccess;
use super::*;
use crate::registry_catchup::{
    decode_studio_answer, encode_studio_answer, NativeStudioQuery, StudioPageQuery,
};
use catcoms_crypto::DeviceId;
use catcoms_replication::studio::{
    catchup::{StudioPageOutcome, StudioPageRequest},
    StudioTarget,
};
use catcoms_rt::{WORKSPACE_STUDIO_REQUEST_MAX_BYTES, WORKSPACE_STUDIO_RESPONSE_MAX_BYTES};

const QUERY: &[u8] = b"mewtual/workspace/studio-page/v1";
const ANSWER: &[u8] = b"mewtual/workspace/studio-answer/v1";
const QUERY_KEY: &str = "mewtual/workspace/studio-request-key/v1";
const ANSWER_KEY: &str = "mewtual/workspace/studio-answer-key/v1";

// Old peers keep their original page grammar. A frame request uses distinct keys
// and frame tags on the same authenticated, rate-limited Studio connection.
const PIX_QUERY: &[u8] = b"mewtual/workspace/studio-pix/v1";
const PIX_ANSWER: &[u8] = b"mewtual/workspace/studio-pix-answer/v1";
const PIX_QUERY_KEY: &str = "mewtual/workspace/studio-pix-request-key/v1";
const PIX_ANSWER_KEY: &str = "mewtual/workspace/studio-pix-answer-key/v1";
const PIX_LIMIT: usize = 64 * 1024;

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct WorkspaceStudioPixel {
    pub frame: [u8; 16],
    pub operation: [u8; 32],
    pub cid: [u8; 32],
    pub bytes: u32,
}
catcoms_rt::redacted_debug! {WorkspaceStudioPixel;}

impl WorkspaceStudioPixel {
    fn valid(&self) -> bool {
        (1..=PIX_LIMIT).contains(&(self.bytes as usize))
    }
    fn matches(&self, bytes: &[u8]) -> bool {
        self.valid()
            && bytes.len() == self.bytes as usize
            && blake3::hash(bytes).as_bytes() == &self.cid
    }
    fn encode(&self, query: &[u8]) -> Vec<u8> {
        let mut out = Vec::with_capacity(84 + query.len());
        out.extend_from_slice(&self.frame);
        out.extend_from_slice(&self.operation);
        out.extend_from_slice(&self.cid);
        out.extend_from_slice(&self.bytes.to_be_bytes());
        out.extend_from_slice(query);
        out
    }
    fn decode(plain: &[u8]) -> Result<(Self, &[u8]), SyncError> {
        let (header, rest) = plain.split_at_checked(84).ok_or(SyncError::Malformed)?;
        let pixel = Self {
            frame: header[..16].try_into().unwrap(),
            operation: header[16..48].try_into().unwrap(),
            cid: header[48..80].try_into().unwrap(),
            bytes: u32::from_be_bytes(header[80..84].try_into().unwrap()),
        };
        if !pixel.valid() {
            return Err(SyncError::Malformed);
        }
        Ok((pixel, rest))
    }
}
struct PageBinding {
    scope: V2MemberEnvelopeScopeData,
    route: V2MemberDependencyRoute,
    exact: [u8; 32],
}
impl PageBinding {
    fn new(scope: V2MemberEnvelopeScopeData, route: V2MemberDependencyRoute, wire: &[u8]) -> Self {
        Self {
            scope,
            route,
            exact: *blake3::hash(wire).as_bytes(),
        }
    }
    fn answer_key(
        &self,
        group: &ServerGroup,
        device: &MlsDevice,
        scope: V2MemberEnvelopeScopeData,
        route: V2MemberDependencyRoute,
        domain: &'static str,
    ) -> Result<Zeroizing<[u8; 32]>, SyncError> {
        if self.scope != scope || self.route != route {
            return Err(SyncError::JoinRejected);
        }
        let secret = key(group, device, &scope, route, domain)?;
        Ok(Zeroizing::new(
            *blake3::keyed_hash(&secret, &self.exact).as_bytes(),
        ))
    }
}

/// A pull repeats the same bounded starting frontier for each continuation.
#[derive(Clone, Debug)]
pub struct WorkspaceStudioPull {
    pub target: StudioTarget,
    pub doc_id: u128,
    pub pixel: Option<std::sync::Arc<WorkspaceStudioPixel>>,
    pub frontier: std::sync::Arc<catcoms_replication::studio::catchup::StudioFrontier>,
    pub cursor: Option<[u8; catcoms_replication::studio::catchup::STUDIO_CURSOR_BYTES]>,
}
impl WorkspaceStudioPull {
    pub fn query(&self) -> StudioPageQuery<'_> {
        StudioPageQuery {
            target: self.target,
            doc_id: self.doc_id,
            heads: &self.frontier.heads,
            seed: self.frontier.seed,
            cursor: self.cursor.as_ref().map(|c| c.as_slice()),
        }
    }
}

/// Keep the exact paid request across suspension. Responses to a different
/// request, route, epoch or channel cannot be interpreted using this handle.
pub struct PreparedWorkspaceStudioPage {
    binding: PageBinding,
    target: StudioTarget,
    doc_id: u128,
    pixel: Option<WorkspaceStudioPixel>,
    wire: Vec<u8>,
}
impl PreparedWorkspaceStudioPage {
    pub fn wire_data(&self) -> &[u8] {
        &self.wire
    }
}
pub struct OpenedWorkspaceStudioQuery {
    binding: PageBinding,
    query: NativeStudioQuery,
    pub pixel: Option<WorkspaceStudioPixel>,
    requester: DeviceId,
}
impl OpenedWorkspaceStudioQuery {
    pub fn target(&self) -> StudioTarget {
        self.query.target()
    }
    /// The requester's full device identity comes from the selected Discovery admission.
    pub fn request(&self) -> StudioPageRequest<'_> {
        self.query.request(self.requester)
    }
}
pub struct WorkspaceStudioPage {
    pub target: StudioTarget,
    pub doc_id: u128,
    pub outcome: StudioPageOutcome,
    pub pixel: Option<(WorkspaceStudioPixel, Zeroizing<Vec<u8>>)>,
}
catcoms_rt::redacted_debug! {PreparedWorkspaceStudioPage;OpenedWorkspaceStudioQuery;WorkspaceStudioPage;}

impl V2JoinedMemberHistoryAccess<'_> {
    pub fn prepare_studio_query(
        &self,
        provider: PeerId,
        query: &StudioPageQuery<'_>,
        rng: &mut impl CryptoRngCore,
    ) -> Result<PreparedWorkspaceStudioPage, SyncError> {
        self.prepare_studio_pull(provider, query, None, rng)
    }
    pub fn prepare_studio_pull(
        &self,
        provider: PeerId,
        query: &StudioPageQuery<'_>,
        pixel: Option<WorkspaceStudioPixel>,
        rng: &mut impl CryptoRngCore,
    ) -> Result<PreparedWorkspaceStudioPage, SyncError> {
        if pixel.is_some_and(|p| {
            !p.valid()
                || !matches!(query.target, StudioTarget::Flipnote { .. })
                || !query.heads.is_empty()
                || query.seed.is_some()
                || query.cursor.is_some()
        }) {
            return Err(SyncError::Malformed);
        }
        if query.target.channel() != self.scope.channel.to_be_bytes() {
            return Err(SyncError::JoinRejected);
        }
        let route = V2MemberDependencyRoute {
            requester: self.local,
            provider,
        };
        let (domain, tag) = if pixel.is_some() {
            (PIX_QUERY_KEY, PIX_QUERY)
        } else {
            (QUERY_KEY, QUERY)
        };
        let secret = key(self.group, self.device, &self.scope, route, domain)?;
        let bytes = NativeStudioQuery::encode(query)?;
        let bytes = match pixel {
            Some(p) => p.encode(&bytes),
            None => bytes,
        };
        let wire = seal_frame(&secret, tag, &bytes, rng)?;
        if wire.len() >= WORKSPACE_STUDIO_REQUEST_MAX_BYTES {
            return Err(SyncError::Malformed);
        }
        Ok(PreparedWorkspaceStudioPage {
            binding: PageBinding::new(self.scope, route, &wire),
            wire,
            pixel,
            target: query.target,
            doc_id: query.doc_id,
        })
    }
    pub fn open_studio_answer(
        &self,
        provider: PeerId,
        original: &PreparedWorkspaceStudioPage,
        wire: &[u8],
    ) -> Result<WorkspaceStudioPage, SyncError> {
        let route = V2MemberDependencyRoute {
            requester: self.local,
            provider,
        };
        let (domain, tag, limit) = if original.pixel.is_some() {
            (PIX_ANSWER_KEY, PIX_ANSWER, PIX_LIMIT + 256)
        } else {
            (ANSWER_KEY, ANSWER, WORKSPACE_STUDIO_RESPONSE_MAX_BYTES)
        };
        let secret =
            original
                .binding
                .answer_key(self.group, self.device, self.scope, route, domain)?;
        let payload = open_frame(&secret, parse_frame(wire, tag, limit)?)?;
        if let Some(pixel) = original.pixel {
            if !payload.is_empty() && !pixel.matches(&payload) {
                return Err(SyncError::Malformed);
            }
            return Ok(WorkspaceStudioPage {
                target: original.target,
                doc_id: original.doc_id,
                outcome: StudioPageOutcome::Restart,
                pixel: Some((pixel, payload)),
            });
        }
        let logical = original.target.document(self.group.group_id_ref())?;
        let outcome = decode_studio_answer(
            &payload,
            logical.doc_type,
            original.doc_id,
            self.scope.epoch,
        )?;
        Ok(WorkspaceStudioPage {
            target: original.target,
            doc_id: original.doc_id,
            outcome,
            pixel: None,
        })
    }
}

impl WorkspacePeerResponder<'_> {
    pub fn open_studio_query(&self, wire: &[u8]) -> Result<OpenedWorkspaceStudioQuery, SyncError> {
        let (domain, encrypted, is_pixel) =
            match parse_frame(wire, QUERY, WORKSPACE_STUDIO_REQUEST_MAX_BYTES) {
                Ok(frame) => (QUERY_KEY, frame, false),
                Err(_) => (PIX_QUERY_KEY, parse_frame(wire, PIX_QUERY, 512)?, true),
            };
        let secret = key(self.group, self.device, &self.scope, self.route, domain)?;
        let plain = open_frame(&secret, encrypted)?;
        let (pixel, inner) = if is_pixel {
            let (reference, inner) = WorkspaceStudioPixel::decode(&plain)?;
            (Some(reference), inner)
        } else {
            (None, plain.as_slice())
        };
        let query = NativeStudioQuery::decode(inner)?;
        if is_pixel {
            let r = query.request(self.requester);
            if !matches!(query.target(), StudioTarget::Flipnote { .. })
                || !r.heads.is_empty()
                || r.seed.is_some()
                || r.cursor.is_some()
            {
                return Err(SyncError::Malformed);
            }
        }
        if query.target().channel() != self.scope.channel.to_be_bytes() {
            return Err(SyncError::JoinRejected);
        }
        Ok(OpenedWorkspaceStudioQuery {
            query,
            pixel,
            requester: self.requester,
            binding: PageBinding::new(self.scope, self.route, wire),
        })
    }
    /// Recheck the request's original selected member before sealing the host's P1 page.
    pub fn seal_studio_answer(
        &self,
        query: &OpenedWorkspaceStudioQuery,
        page: &StudioPageOutcome,
        rng: &mut impl CryptoRngCore,
    ) -> Result<Vec<u8>, SyncError> {
        self.seal_studio_response(query, page, None, rng)
    }
    pub fn seal_studio_response(
        &self,
        query: &OpenedWorkspaceStudioQuery,
        page: &StudioPageOutcome,
        pixels: Option<&[u8]>,
        rng: &mut impl CryptoRngCore,
    ) -> Result<Vec<u8>, SyncError> {
        let domain = if query.pixel.is_some() {
            PIX_ANSWER_KEY
        } else {
            ANSWER_KEY
        };
        let secret =
            query
                .binding
                .answer_key(self.group, self.device, self.scope, self.route, domain)?;
        if query.requester != self.requester {
            return Err(SyncError::JoinRejected);
        }
        if let Some(reference) = query.pixel {
            let bytes = pixels.unwrap_or_default();
            if !bytes.is_empty() && !reference.matches(bytes) {
                return Err(SyncError::Malformed);
            }
            return seal_frame(&secret, PIX_ANSWER, bytes, rng);
        }
        if pixels.is_some() {
            return Err(SyncError::Malformed);
        }
        let logical = query.target().document(self.group.group_id_ref())?;
        let payload = encode_studio_answer(
            page,
            logical.doc_type,
            query.request().doc_id,
            self.scope.epoch,
        )?;
        let wire = seal_frame(&secret, ANSWER, &payload, rng)?;
        if wire.len() > WORKSPACE_STUDIO_RESPONSE_MAX_BYTES {
            return Err(SyncError::Malformed);
        }
        Ok(wire)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rand_chacha::ChaCha20Rng;
    use rand_core::SeedableRng;

    #[test]
    fn studio_answers_preserve_scope_exact_query_and_the_provider_view_of_the_requester() {
        let member = MlsDevice::generate().unwrap();
        let founder = MlsDevice::generate().unwrap();
        let mut root = ServerGroup::create(&founder).unwrap();
        let id = root.group_id();
        let added = root
            .add_member(
                &founder,
                member.key_package_for_invite(&id, [3; 16]).unwrap(),
            )
            .unwrap();
        let group = ServerGroup::join(&member, &added.welcome).unwrap();
        let scope = V2MemberEnvelopeScopeData {
            group: id.try_into().unwrap(),
            profile: OwnerFactId::from_bytes([2; 32]),
            governing: catcoms_replication::chat::owner_header::OwnerHeaderId::from_bytes([4; 32]),
            epoch: root.epoch(),
            channel: 75,
        };
        let provider = PeerId::from_u64(12);
        let local = PeerId::from_u64(11);
        let request = V2JoinedMemberHistoryAccess {
            group: &group,
            device: &member,
            scope,
            local,
        };
        let mut rng = ChaCha20Rng::seed_from_u64(72);

        let target = StudioTarget::Score {
            channel: scope.channel.to_be_bytes(),
            object: [9; 16],
        };
        let query = StudioPageQuery {
            target,
            doc_id: 7,
            heads: &[],
            seed: None,
            cursor: None,
        };
        let original = request
            .prepare_studio_query(provider, &query, &mut rng)
            .unwrap();
        let responder = WorkspacePeerResponder {
            group: &root,
            device: &founder,
            scope,
            route: V2MemberDependencyRoute {
                requester: local,
                provider,
            },
            requester: member.device_id(),
        };
        let opened = responder.open_studio_query(original.wire_data()).unwrap();
        assert_eq!(opened.target(), target);
        assert_eq!(opened.request().requester, member.device_id());
        let answer = responder
            .seal_studio_answer(&opened, &StudioPageOutcome::CheckpointRequired, &mut rng)
            .unwrap();
        assert!(matches!(
            request
                .open_studio_answer(provider, &original, &answer)
                .unwrap()
                .outcome,
            StudioPageOutcome::CheckpointRequired
        ));
        let retry = request
            .prepare_studio_query(provider, &query, &mut rng)
            .unwrap();
        assert!(request
            .open_studio_answer(provider, &retry, &answer)
            .is_err());
        assert!(request
            .open_studio_answer(local, &original, &answer)
            .is_err());
        let pix = b"a scoped pixel";
        let reference = WorkspaceStudioPixel {
            frame: [7; 16],
            operation: [6; 32],
            cid: *blake3::hash(pix).as_bytes(),
            bytes: pix.len() as u32,
        };
        let frame_query = StudioPageQuery {
            target: StudioTarget::Flipnote {
                channel: scope.channel.to_be_bytes(),
                object: [10; 16],
            },
            ..query
        };
        let frame = request
            .prepare_studio_pull(provider, &frame_query, Some(reference), &mut rng)
            .unwrap();
        let read = responder.open_studio_query(frame.wire_data()).unwrap();
        assert_eq!(read.pixel, Some(reference));
        assert!(request
            .open_studio_answer(provider, &frame, &answer)
            .is_err());
        assert!(responder
            .seal_studio_response(
                &read,
                &StudioPageOutcome::Restart,
                Some(b"wrong pixels"),
                &mut rng
            )
            .is_err());
        let pixels = responder
            .seal_studio_response(&read, &StudioPageOutcome::Restart, Some(pix), &mut rng)
            .unwrap();
        let verified = request
            .open_studio_answer(provider, &frame, &pixels)
            .unwrap();
        assert_eq!(verified.pixel.unwrap().1.as_slice(), pix);
        assert!(request
            .open_studio_answer(provider, &original, &pixels)
            .is_err());
        let next = request
            .prepare_studio_pull(provider, &frame_query, Some(reference), &mut rng)
            .unwrap();
        assert!(request
            .open_studio_answer(provider, &next, &pixels)
            .is_err());
        let oversize = WorkspaceStudioPixel {
            bytes: 65537,
            ..reference
        };
        assert!(request
            .prepare_studio_pull(provider, &frame_query, Some(oversize), &mut rng)
            .is_err());
        assert!(request
            .prepare_studio_pull(provider, &query, Some(reference), &mut rng)
            .is_err());
        let changed = V2JoinedMemberHistoryAccess {
            scope: V2MemberEnvelopeScopeData {
                channel: 76,
                ..scope
            },
            ..request
        };
        assert!(changed
            .prepare_studio_query(provider, &query, &mut rng)
            .is_err());
        assert!(changed
            .open_studio_answer(provider, &original, &answer)
            .is_err());
    }
}
