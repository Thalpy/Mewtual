//! A connected file read selects one immutable variant in the group's attested
//! index. The caller retains the checked Discovery contact and exact Noise
//! connection. Neither a file listing nor a transport peer ID grants access.
use super::*;
use catcoms_rt::{WORKSPACE_FILE_REQUEST_MAX_BYTES, WORKSPACE_FILE_RESPONSE_MAX_BYTES};
use history::V2JoinedMemberHistoryAccess;

const QUERY: &[u8] = b"mewtual/workspace/file-page/v1";
const REPLY: &[u8] = b"mewtual/workspace/file-answer/v1";
const QUERY_KEY: &str = "mewtual/workspace/file-page-request-key/v1";
const REPLY_KEY: &str = "mewtual/workspace/file-page-response-key/v1";
pub const WORKSPACE_PAGE_BYTES: usize = 256 * 1024;
const MAX_CHUNK: usize = crate::file_service::read::MAX_SOURCE_CHUNK;
const _: () =
    assert!(REPLY.len() + OVERHEAD + 4 + WORKSPACE_PAGE_BYTES <= WORKSPACE_FILE_RESPONSE_MAX_BYTES);
const _: () = assert!(QUERY.len() + OVERHEAD + 3 * 32 + 8 < WORKSPACE_FILE_REQUEST_MAX_BYTES);

/// The requester's *set* of manifests may differ from the provider's. Bind the
/// exact signed variant and encrypted chunk on wire and recheck the local set at promotion.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct WorkspaceFileWindow {
    pub file: [u8; 32],
    pub manifest: [u8; 32],
    pub index: u32,
    pub ciphertext: [u8; 32],
    pub offset: u32,
}
catcoms_rt::redacted_debug! {WorkspaceFileWindow;OpenBinding;PreparedWorkspaceFilePage;OpenedWorkspaceFilePage;WorkspaceFilePage;}
impl WorkspaceFileWindow {
    fn valid(&self) -> Result<(), SyncError> {
        if self.offset as usize >= MAX_CHUNK
            || !(self.offset as usize).is_multiple_of(WORKSPACE_PAGE_BYTES)
        {
            return Err(SyncError::Malformed);
        }
        Ok(())
    }
}
struct OpenBinding {
    scope: V2MemberEnvelopeScopeData,
    route: V2MemberDependencyRoute,
    exact: [u8; 32],
    window: WorkspaceFileWindow,
}
pub(super) fn key(
    group: &ServerGroup,
    device: &MlsDevice,
    scope: &V2MemberEnvelopeScopeData,
    route: V2MemberDependencyRoute,
    purpose: &'static str,
) -> Result<Zeroizing<[u8; 32]>, SyncError> {
    require_route(route)?;
    let base = member_exporter_key(group, device, scope, purpose)?;
    let mut key = blake3::Hasher::new_keyed(&base);
    key.update(route.requester.as_bytes())
        .update(route.provider.as_bytes());
    Ok(Zeroizing::new(*key.finalize().as_bytes()))
}
impl OpenBinding {
    fn response_key(
        &self,
        group: &ServerGroup,
        device: &MlsDevice,
        scope: &V2MemberEnvelopeScopeData,
        route: V2MemberDependencyRoute,
    ) -> Result<Zeroizing<[u8; 32]>, SyncError> {
        if self.scope != *scope || self.route != route {
            return Err(SyncError::JoinRejected);
        }
        let base = key(group, device, scope, route, REPLY_KEY)?;
        Ok(Zeroizing::new(
            *blake3::keyed_hash(&base, &self.exact).as_bytes(),
        ))
    }
}
pub struct PreparedWorkspaceFilePage {
    binding: OpenBinding,
    wire: Vec<u8>,
}
impl PreparedWorkspaceFilePage {
    pub fn wire_data(&self) -> &[u8] {
        &self.wire
    }
}
pub struct OpenedWorkspaceFilePage(OpenBinding);
impl OpenedWorkspaceFilePage {
    pub fn window(&self) -> WorkspaceFileWindow {
        self.0.window
    }
}
/// Authenticated page only. Physical cache promotion also requires the original manifest
/// and a successful open under its complete AEAD and plaintext/ciphertext addresses.
pub struct WorkspaceFilePage {
    pub window: WorkspaceFileWindow,
    pub total: usize,
    pub bytes: Vec<u8>,
}
impl V2JoinedMemberHistoryAccess<'_> {
    pub fn prepare_file_page(
        &self,
        provider: PeerId,
        window: WorkspaceFileWindow,
        rng: &mut impl CryptoRngCore,
    ) -> Result<PreparedWorkspaceFilePage, SyncError> {
        window.valid()?;
        let route = V2MemberDependencyRoute {
            requester: self.local,
            provider,
        };
        let key = key(self.group, self.device, &self.scope, route, QUERY_KEY)?;
        let mut body = Vec::with_capacity(104);
        body.extend(window.file);
        body.extend(window.manifest);
        body.extend(window.ciphertext);
        body.extend(window.index.to_be_bytes());
        body.extend(window.offset.to_be_bytes());
        let wire = seal_frame(&key, QUERY, &body, rng)?;
        let binding = OpenBinding {
            scope: self.scope,
            route,
            exact: *blake3::hash(&wire).as_bytes(),
            window,
        };
        Ok(PreparedWorkspaceFilePage { binding, wire })
    }

    pub fn open_file_page(
        &self,
        provider: PeerId,
        request: &PreparedWorkspaceFilePage,
        wire: &[u8],
    ) -> Result<WorkspaceFilePage, SyncError> {
        let route = V2MemberDependencyRoute {
            requester: self.local,
            provider,
        };
        let key = request
            .binding
            .response_key(self.group, self.device, &self.scope, route)?;
        let body = open_frame(
            &key,
            parse_frame(wire, REPLY, WORKSPACE_FILE_RESPONSE_MAX_BYTES)?,
        )?;
        let (length, bytes) = body.split_first_chunk::<4>().ok_or(SyncError::Malformed)?;
        let total = u32::from_be_bytes(*length) as usize;
        let window = request.binding.window;
        let available = total
            .checked_sub(window.offset as usize)
            .ok_or(SyncError::Malformed)?;
        if total > MAX_CHUNK || available == 0 || bytes.len() != available.min(WORKSPACE_PAGE_BYTES)
        {
            return Err(SyncError::Malformed);
        }
        Ok(WorkspaceFilePage {
            window,
            total,
            bytes: bytes.to_vec(),
        })
    }
}

/// Provider keys remain borrowed from this original node. Construction verifies that the
/// signed Discovery grant names this provider, its selected admission and live verifier.
pub struct WorkspacePeerResponder<'a> {
    pub(super) group: &'a ServerGroup,
    pub(super) device: &'a MlsDevice,
    pub(super) scope: V2MemberEnvelopeScopeData,
    pub(super) route: V2MemberDependencyRoute,
    pub(super) requester: catcoms_crypto::DeviceId,
}
catcoms_rt::redacted_debug! {WorkspacePeerResponder<'_>;}
impl<'a> V2FounderMemberDependencyAccess<'a> {
    pub fn peer_responder(
        &self,
        verifier: &V2GeneralPrefixVerifier,
        peer: &discovery::DiscoveredV2Member,
    ) -> Result<WorkspacePeerResponder<'a>, SyncError> {
        let route = self.require_history_requester(verifier, peer)?;
        let slot = verifier
            .replay_data()
            .slot(
                catcoms_replication::chat::owner_header::OwnerBodyId::from_bytes(
                    *peer.admission_data().as_bytes(),
                ),
            )
            .ok_or(SyncError::JoinRejected)?;
        Ok(WorkspacePeerResponder {
            requester: catcoms_crypto::DeviceId::from_public_key_bytes(&slot.image.subject),
            group: self.group,
            device: self.device,
            scope: self.scope,
            route,
        })
    }
}
impl<'a> V2JoinedMemberHistoryAccess<'a> {
    pub(crate) fn peer_responder(
        self,
        verifier: &V2GeneralPrefixVerifier,
        own: OwnerFactId,
        peer: &discovery::DiscoveredV2Member,
    ) -> Result<WorkspacePeerResponder<'a>, SyncError> {
        peer.require_recipient(verifier, (own, self.local))?;
        let slot = verifier
            .replay_data()
            .slot(
                catcoms_replication::chat::owner_header::OwnerBodyId::from_bytes(
                    *peer.admission_data().as_bytes(),
                ),
            )
            .ok_or(SyncError::JoinRejected)?;
        Ok(WorkspacePeerResponder {
            requester: catcoms_crypto::DeviceId::from_public_key_bytes(&slot.image.subject),
            group: self.group,
            device: self.device,
            scope: self.scope,
            route: V2MemberDependencyRoute {
                requester: peer.peer_data(),
                provider: self.local,
            },
        })
    }
}
impl WorkspacePeerResponder<'_> {
    // The receiving direction is intrinsic to this verified contact. Reversing
    // it selects our local endpoint as requester and only this grant's peer as
    // provider. The general history and governance interfaces stay private.
    fn requester(&self) -> V2JoinedMemberHistoryAccess<'_> {
        V2JoinedMemberHistoryAccess {
            group: self.group,
            device: self.device,
            scope: self.scope,
            local: self.route.provider,
        }
    }
    pub fn request_file(
        &self,
        window: WorkspaceFileWindow,
        rng: &mut impl CryptoRngCore,
    ) -> Result<PreparedWorkspaceFilePage, SyncError> {
        self.requester()
            .prepare_file_page(self.route.requester, window, rng)
    }
    pub fn open_requested_file(
        &self,
        request: &PreparedWorkspaceFilePage,
        wire: &[u8],
    ) -> Result<WorkspaceFilePage, SyncError> {
        self.requester()
            .open_file_page(self.route.requester, request, wire)
    }
    pub fn request_studio(
        &self,
        pull: &super::studio_page::WorkspaceStudioPull,
        rng: &mut impl CryptoRngCore,
    ) -> Result<super::studio_page::PreparedWorkspaceStudioPage, SyncError> {
        self.requester().prepare_studio_pull(
            self.route.requester,
            &pull.query(),
            pull.pixel.as_deref().copied(),
            rng,
        )
    }
    pub fn open_requested_studio(
        &self,
        request: &super::studio_page::PreparedWorkspaceStudioPage,
        wire: &[u8],
    ) -> Result<super::studio_page::WorkspaceStudioPage, SyncError> {
        self.requester()
            .open_studio_answer(self.route.requester, request, wire)
    }
    pub fn open_file_page_request(
        &self,
        wire: &[u8],
    ) -> Result<OpenedWorkspaceFilePage, SyncError> {
        let route = self.route;
        let key = key(self.group, self.device, &self.scope, route, QUERY_KEY)?;
        let body = open_frame(
            &key,
            parse_frame(wire, QUERY, WORKSPACE_FILE_REQUEST_MAX_BYTES)?,
        )?;
        let body: &[u8; 104] = body
            .as_slice()
            .try_into()
            .map_err(|_| SyncError::Malformed)?;
        let window = WorkspaceFileWindow {
            file: body[..32].try_into().unwrap(),
            manifest: body[32..64].try_into().unwrap(),
            ciphertext: body[64..96].try_into().unwrap(),
            index: u32::from_be_bytes(body[96..100].try_into().unwrap()),
            offset: u32::from_be_bytes(body[100..].try_into().unwrap()),
        };
        window.valid()?;
        Ok(OpenedWorkspaceFilePage(OpenBinding {
            scope: self.scope,
            route,
            exact: *blake3::hash(wire).as_bytes(),
            window,
        }))
    }
    /// The app supplies only bytes from a still-listed, content-verified read.
    /// The original proof cannot be reused to answer a different offset or epoch.
    pub fn seal_file_page(
        &self,
        request: &OpenedWorkspaceFilePage,
        content: &catcoms_storage::BlobReadResult,
        rng: &mut impl CryptoRngCore,
    ) -> Result<Vec<u8>, SyncError> {
        let route = self.route;
        let key = request
            .0
            .response_key(self.group, self.device, &self.scope, route)?;
        if !content.is_current() || content.cid().as_bytes() != &request.window().ciphertext {
            return Err(SyncError::JoinRejected);
        }
        let bytes = content.bytes();
        let start = request.window().offset as usize;
        if bytes.len() > MAX_CHUNK || start >= bytes.len() {
            return Err(SyncError::Malformed);
        }
        let page = &bytes[start..bytes.len().min(start + WORKSPACE_PAGE_BYTES)];
        let mut body = Vec::with_capacity(4 + page.len());
        body.extend((bytes.len() as u32).to_be_bytes());
        body.extend_from_slice(page);
        seal_frame(&key, REPLY, &body, rng)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rand_chacha::ChaCha20Rng;
    use rand_core::SeedableRng;
    #[test]
    fn reply_requires_the_exact_window_connection_and_live_scope() {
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
        let end = WorkspaceFileWindow {
            file: [11; 32],
            manifest: [12; 32],
            ciphertext: [13; 32],
            index: 1,
            offset: WORKSPACE_PAGE_BYTES as u32,
        };
        let original = request.prepare_file_page(provider, end, &mut rng).unwrap();
        let route = V2MemberDependencyRoute {
            requester: local,
            provider,
        };
        let key = original
            .binding
            .response_key(&root, &founder, &scope, route)
            .unwrap();
        let valid = [
            ((WORKSPACE_PAGE_BYTES + 3) as u32).to_be_bytes().as_slice(),
            b"end",
        ]
        .concat();
        let response = seal_frame(&key, REPLY, &valid, &mut rng).unwrap();
        assert_eq!(
            request
                .open_file_page(provider, &original, &response)
                .unwrap()
                .bytes,
            b"end"
        );
        let different = request.prepare_file_page(provider, end, &mut rng).unwrap();
        assert!(request
            .open_file_page(provider, &different, &response)
            .is_err());
        assert!(request
            .open_file_page(PeerId::from_u64(13), &original, &response)
            .is_err());
        let changed = V2JoinedMemberHistoryAccess {
            scope: V2MemberEnvelopeScopeData {
                channel: 76,
                ..scope
            },
            ..request
        };
        assert!(changed
            .open_file_page(provider, &original, &response)
            .is_err());
        assert!(request
            .prepare_file_page(provider, WorkspaceFileWindow { offset: 1, ..end }, &mut rng)
            .is_err());
        // Valid authentication does not authorize an oversized length or a short/overlong tail.
        for size in [
            0,
            WORKSPACE_PAGE_BYTES,
            WORKSPACE_PAGE_BYTES + 2,
            WORKSPACE_PAGE_BYTES + 4,
            MAX_CHUNK + 1,
        ] {
            let invalid = [(size as u32).to_be_bytes().as_slice(), b"end"].concat();
            let wire = seal_frame(&key, REPLY, &invalid, &mut rng).unwrap();
            assert!(request.open_file_page(provider, &original, &wire).is_err());
        }
    }
}
