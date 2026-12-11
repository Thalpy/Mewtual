//! A connected member can ask a peer for one of its own signed revisions.
//! The narrow founder pin can use this exchange without acquiring a general
//! archive grant. It has no cursor, catalogue, parent traversal or forwarding.
use super::*;
use crate::owner_v2::{DiscoveredV2Member, V2JoinedMemberHistoryAccess};
use catcoms_replication::chat::Body;

pub struct PreparedAuthorCopyRequest(PreparedV2MemberDependencyRequest);
pub struct OpenedAuthorCopyRequest(OpenedV2MemberDependencyRequest);
pub struct VerifiedAuthorCopy {
    holder: OwnerFactId,
    revision: ActionId,
    digest: [u8; 32],
}

impl VerifiedAuthorCopy {
    /// The authenticated holder and full canonical signed revision it returned.
    pub fn evidence(&self) -> (OwnerFactId, ActionId, [u8; 32]) {
        (self.holder, self.revision, self.digest)
    }
}

catcoms_rt::redacted_debug! {
    AuthorCopyEndpoint<'_>; PreparedAuthorCopyRequest; OpenedAuthorCopyRequest; VerifiedAuthorCopy;
}

impl PreparedAuthorCopyRequest {
    pub fn wire_data(&self) -> &[u8] {
        self.0.wire_data()
    }
}

impl OpenedAuthorCopyRequest {
    pub fn recognizes(wire: &[u8]) -> bool {
        let mut decoder = Decoder::new(wire);
        decoder.get_bytes().ok() == Some(COPY_REQUEST_TAG)
    }
    pub fn action(&self) -> ActionId {
        self.0.action_id_data()
    }
}

pub struct AuthorCopyEndpoint<'a> {
    access: V2JoinedMemberHistoryAccess<'a>,
    verifier: &'a V2GeneralPrefixVerifier,
    own: OwnerFactId,
    remote: &'a DiscoveredV2Member,
}

impl<'a> V2JoinedMemberHistoryAccess<'a> {
    /// The original Discovery proof binds both admissions and the connected peer.
    pub fn author_copy_endpoint(
        self,
        verifier: &'a V2GeneralPrefixVerifier,
        own: OwnerFactId,
        remote: &'a DiscoveredV2Member,
    ) -> Result<AuthorCopyEndpoint<'a>, SyncError> {
        remote.require_recipient(verifier, (own, self.local))?;
        Ok(AuthorCopyEndpoint {
            access: self,
            verifier,
            own,
            remote,
        })
    }
}

impl V2FounderMemberDependencyAccess<'_> {
    pub fn author_copy_endpoint<'a>(
        &'a self,
        verifier: &'a V2GeneralPrefixVerifier,
        remote: &'a DiscoveredV2Member,
    ) -> Result<AuthorCopyEndpoint<'a>, SyncError> {
        if !self.observation.is_current_cached() {
            return Err(SyncError::JoinRejected);
        }
        V2JoinedMemberHistoryAccess {
            group: self.group,
            device: self.device,
            scope: self.scope,
            local: self.local,
        }
        .author_copy_endpoint(
            verifier,
            self.member.admission_data().admission_id(),
            remote,
        )
    }
}

impl AuthorCopyEndpoint<'_> {
    fn route(&self, serving: bool) -> Result<V2MemberDependencyRoute, SyncError> {
        self.remote
            .require_recipient(self.verifier, (self.own, self.access.local))?;
        let (local, remote) = (self.access.local, self.remote.peer_data());
        let (requester, provider) = if serving {
            (remote, local)
        } else {
            (local, remote)
        };
        Ok(V2MemberDependencyRoute {
            requester,
            provider,
        })
    }

    pub fn request(
        &self,
        action: ActionId,
        rng: &mut impl CryptoRngCore,
    ) -> Result<PreparedAuthorCopyRequest, SyncError> {
        PreparedV2MemberDependencyRequest::prepare_for(
            self.access.group,
            self.access.device,
            self.access.scope,
            self.route(false)?,
            action,
            DependencyPurpose::AuthorCopy,
            rng,
        )
        .map(PreparedAuthorCopyRequest)
    }

    pub fn open_request(&self, wire: &[u8]) -> Result<OpenedAuthorCopyRequest, SyncError> {
        OpenedV2MemberDependencyRequest::open_for(
            self.access.group,
            self.access.device,
            self.access.scope,
            self.route(true)?,
            wire,
            DependencyPurpose::AuthorCopy,
        )
        .map(OpenedAuthorCopyRequest)
    }

    /// Foreign and missing records give the same encrypted empty response. Always
    /// revalidate the signed delegation before exposing any selected bytes.
    pub fn answer(
        &self,
        query: &OpenedAuthorCopyRequest,
        saved: Option<(OwnerFactId, &[u8])>,
        rng: &mut impl CryptoRngCore,
    ) -> Result<Vec<u8>, SyncError> {
        query
            .0
             .0
            .require_selected(&self.access.scope, self.route(true)?)?;
        let eligible = saved.filter(|(author, _)| *author == self.remote.admission_data());
        let envelope = if let Some((author, bytes)) = eligible {
            let signed = SignedAction::decode(bytes).map_err(|_| SyncError::Malformed)?;
            if matches!(&signed.spec().body, Body::Create { .. } | Body::Edit { .. })
                && signed.id() == query.action()
                && require_live_relay_author(self.verifier, author, &signed).is_ok()
            {
                Some(archive_relay::encode_original(
                    &self.access.scope,
                    query.action(),
                    author,
                    bytes,
                )?)
            } else {
                None
            }
        } else {
            None
        };
        self.route(true)?;
        query.0.seal_payload(
            self.access.group,
            self.access.device,
            envelope.as_ref().map_or(&[], |bytes| bytes.as_slice()),
            rng,
        )
    }

    pub fn open_answer(
        &self,
        request: &PreparedAuthorCopyRequest,
        wire: &[u8],
    ) -> Result<Option<VerifiedAuthorCopy>, SyncError> {
        let Some(opened) = request.0.open_reply(
            self.access.group,
            self.access.device,
            &self.access.scope,
            self.route(false)?,
            wire,
        )?
        else {
            return Ok(None);
        };
        if opened.admission_data() != self.own
            || !matches!(
                &opened.action_data().spec().body,
                Body::Create { .. } | Body::Edit { .. }
            )
        {
            return Err(SyncError::Malformed);
        }
        require_live_relay_author(self.verifier, self.own, opened.action_data())?;
        self.route(false)?;
        Ok(Some(VerifiedAuthorCopy {
            holder: self.remote.admission_data(),
            revision: opened.action_data().id(),
            digest: *blake3::hash(opened.original_data()).as_bytes(),
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use catcoms_replication::chat::owner_header::OwnerHeaderId;
    use rand_chacha::ChaCha20Rng;
    use rand_core::SeedableRng;

    #[test]
    fn copy_requests_and_answers_never_cross_history_purposes_or_connections() {
        let author = MlsDevice::generate().unwrap();
        let holder = MlsDevice::generate().unwrap();
        let mut group = ServerGroup::create(&author).unwrap();
        let id = group.group_id();
        let package = holder.key_package_for_invite(&id, [1; 16]).unwrap();
        let added = group.add_member(&author, package).unwrap();
        let remote = ServerGroup::join(&holder, &added.welcome).unwrap();
        let scope = V2MemberEnvelopeScopeData {
            group: id.try_into().unwrap(),
            profile: OwnerFactId::from_bytes([2; 32]),
            governing: OwnerHeaderId::from_bytes([3; 32]),
            epoch: group.epoch(),
            channel: 3,
        };
        let route = V2MemberDependencyRoute {
            requester: PeerId::from_u64(1),
            provider: PeerId::from_u64(2),
        };
        let mut rng = ChaCha20Rng::seed_from_u64(17);
        let mut copy = None;
        let action = ActionId::from_bytes([9; 32]);
        for kind in [
            DependencyPurpose::OwnOriginal,
            DependencyPurpose::ArchiveRelay,
            DependencyPurpose::AuthorCopy,
        ] {
            let query = PreparedV2MemberDependencyRequest::prepare_for(
                &group, &author, scope, route, action, kind, &mut rng,
            )
            .unwrap();
            assert_eq!(
                OpenedAuthorCopyRequest::recognizes(query.wire_data()),
                matches!(kind, DependencyPurpose::AuthorCopy)
            );
            for open in [
                DependencyPurpose::OwnOriginal,
                DependencyPurpose::ArchiveRelay,
                DependencyPurpose::AuthorCopy,
            ] {
                let opened = OpenedV2MemberDependencyRequest::open_for(
                    &remote,
                    &holder,
                    scope,
                    route,
                    query.wire_data(),
                    open,
                );
                assert_eq!(opened.is_ok(), open.request().0 == kind.request().0);
            }
            if matches!(kind, DependencyPurpose::AuthorCopy) {
                copy = Some(query);
            }
        }
        let copy = copy.unwrap();
        let opened = OpenedV2MemberDependencyRequest::open_for(
            &remote,
            &holder,
            scope,
            route,
            copy.wire_data(),
            DependencyPurpose::AuthorCopy,
        )
        .unwrap();
        assert!(opened
            .seal_reply(&remote, &holder, &scope, route, None, &mut rng)
            .is_err());
        assert!(opened
            .seal_archive_reply(&remote, &holder, &scope, route, None, &mut rng)
            .is_err());
        let answer = opened
            .seal_payload(&remote, &holder, &[], &mut rng)
            .unwrap();
        assert!(copy
            .open_reply(&group, &author, &scope, route, &answer)
            .unwrap()
            .is_none());
        let other = PreparedV2MemberDependencyRequest::prepare_for(
            &group,
            &author,
            scope,
            route,
            action,
            DependencyPurpose::AuthorCopy,
            &mut rng,
        )
        .unwrap();
        assert!(other
            .open_reply(&group, &author, &scope, route, &answer)
            .is_err());
        let changed = V2MemberDependencyRoute {
            provider: PeerId::from_u64(3),
            ..route
        };
        assert!(copy
            .open_reply(&group, &author, &scope, changed, &answer)
            .is_err());
    }
}
