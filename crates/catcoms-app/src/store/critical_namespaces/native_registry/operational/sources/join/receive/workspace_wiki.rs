//! Vault-backed Wiki reads and founder updates for a registered joined row.
use super::*;
use crate::store::persistence::workspace_wiki::WikiBinding;

impl<R: CryptoRngCore> NativeTextJoinedSelectionPreparation<R> {
    /// The installed Discovery worker owns a single file ingress on its original
    /// connected row. Lock, removal or replacement retires both registrations.
    pub fn open_workspace_files(
        &self,
        selection: &NativeTextJoinedRowSelection,
        caller: &RequestCancellation,
        discovery: &NativeTextJoinedDiscovery,
    ) -> Result<catcoms_net::NativeChatMemberDependencyRequests, V2MemberSaveRefusal> {
        if !discovery.for_file_row(selection) || caller.is_cancelled() {
            return Err(V2MemberSaveRefusal::Stale);
        }
        self.with_member_receiver(selection, caller, |_| Ok(()))?;
        self.dependency_lane()
            .map_err(|_| V2MemberSaveRefusal::Unavailable)?
            .attach_file_pages(discovery.file_authority())
            .map_err(|_| V2MemberSaveRefusal::Busy)
    }

    /// Open the exact grant and listing in a short joined membership turn. The returned
    /// disk task and the final response retain the original connection and physical mount.
    pub fn joined_workspace_file_page(
        &self,
        selection: &NativeTextJoinedRowSelection,
        channel: u128,
        caller: &RequestCancellation,
        incoming: &mut Option<catcoms_net::NativeChatMemberDependencyIncoming>,
        cached: Option<&Arc<crate::store::NativeWorkspaceSourceRead>>,
        rng: &mut impl CryptoRngCore,
    ) -> Result<Option<crate::store::NativeWorkspaceSourceTask>, V2MemberSaveRefusal> {
        use super::dependencies::ScopeAuthority;
        use crate::store::persistence::v2_member_transport::{
            founder_history::workspace_files as files, FounderReceiveOutcome as Outcome,
        };
        use V2MemberSaveRefusal as Refusal;
        let request = incoming.as_ref().ok_or(Refusal::Cancelled)?;
        let (peer, _) = request.current_data().ok_or(Refusal::Cancelled)?;
        if !self
            .dependency_lane()
            .map_err(|_| Refusal::Unavailable)?
            .owns_file_page(request)
        {
            return Err(Refusal::Stale);
        }
        let connection = request.observe_connection().ok_or(Refusal::Cancelled)?;
        let result = self.with_selected_wiki(
            selection,
            caller,
            catcoms_replication::WorkspaceDocument::Files,
            |source, binding, require, negative| {
                require()?;
                let verifier = source.prefix.selected_member_verifier()?;
                let (_, scope, grant) = selection
                    .original
                    .passive_history_peers
                    .try_lock()
                    .map_err(|_| AppError::ChatV2RegistryBusy)?
                    .file_holder(peer, &connection, verifier.replay_data())
                    .ok_or_else(crate::store::critical_namespaces::refused)?;
                let endpoint =
                    source
                        .node
                        .workspace_peer_responder(source.prefix, channel, grant.remote())?;
                let observed = source.node.observe_member_publication(source.prefix)?;
                let (_mount, fee) = source
                    .metadata
                    .joined_transport_resources(files::REPLY_BYTES)?;
                let selected = files::SelectedFilePeer {
                    endpoint,
                    grant,
                    observed,
                    scope: negative
                        .clone()
                        .require_also(Arc::new(ScopeAuthority(scope))),
                };
                let result = files::serve_selected(
                    selected,
                    request,
                    cached,
                    (source.store, binding.clone()),
                    fee,
                    rng,
                )
                .map_err(|e| match e {
                    Refusal::Busy => AppError::ChatV2RegistryBusy,
                    _ => crate::store::critical_namespaces::refused(),
                })?;
                require()?;
                Ok(result)
            },
        )?;
        match result {
            Outcome::ReleaseFileRead => Ok(None),
            Outcome::FileRead(task) => Ok(Some(task)),
            Outcome::Dependency(reply) => {
                let mut scope = reply.observation.constrain(caller.clone());
                scope = scope.require_also(reply.approval.ok_or(Refusal::Stale)?);
                incoming
                    .take()
                    .ok_or(Refusal::Cancelled)?
                    .respond(
                        reply.wire,
                        Arc::new(ScopeAuthority(scope)),
                        Arc::new(reply.fee),
                    )
                    .map_err(|_| Refusal::Cancelled)?;
                Ok(None)
            }
            _ => Err(Refusal::Failed),
        }
    }

    pub fn open_workspace_studio(
        &self,
        selection: &NativeTextJoinedRowSelection,
        caller: &RequestCancellation,
        discovery: &NativeTextJoinedDiscovery,
    ) -> Result<catcoms_net::NativeChatMemberDependencyRequests, V2MemberSaveRefusal> {
        if !discovery.for_file_row(selection) || caller.is_cancelled() {
            return Err(V2MemberSaveRefusal::Stale);
        }
        self.with_member_receiver(selection, caller, |_| Ok(()))?;
        self.dependency_lane()?
            .attach_studio_pages(discovery.file_authority())
            .map_err(|_| V2MemberSaveRefusal::Busy)
    }

    /// Authenticate before any creative-store I/O. No group signer or retained
    /// member turn accompanies the worker while it rebuilds the P1 source.
    pub fn open_studio_peer_request(
        &self,
        selection: &NativeTextJoinedRowSelection,
        channel: u128,
        caller: &RequestCancellation,
        incoming: &mut Option<catcoms_net::NativeChatMemberDependencyIncoming>,
    ) -> Result<crate::store::NativeStudioInbound, V2MemberSaveRefusal> {
        use crate::store::persistence::workspace_wiki::StudioQueryGrant;
        use V2MemberSaveRefusal as Refusal;
        let request = incoming.as_ref().ok_or(Refusal::Cancelled)?;
        let (peer, wire) = request.current_data().ok_or(Refusal::Cancelled)?;
        if !self.dependency_lane()?.owns_studio_page(request) {
            return Err(Refusal::Stale);
        }
        let connection = request.observe_connection().ok_or(Refusal::Cancelled)?;
        let (opened, grant, scope, fee) =
            self.with_member_receiver(selection, caller, |source| {
                let verifier = source
                    .prefix
                    .selected_member_verifier()
                    .map_err(|_| Refusal::Stale)?;
                let (_, approval, grant) = selection
                    .original
                    .passive_history_peers
                    .try_lock()
                    .map_err(|_| Refusal::Busy)?
                    .file_holder(peer, &connection, verifier.replay_data())
                    .ok_or(Refusal::Stale)?;
                let endpoint = source
                    .node
                    .workspace_peer_responder(source.prefix, channel, grant.remote())
                    .map_err(|_| Refusal::Stale)?;
                let opened = endpoint
                    .open_studio_query(wire)
                    .map_err(|_| Refusal::Stale)?;
                let (mount, fee) = source
                    .metadata
                    .joined_transport_resources(5 * catcoms_rt::WORKSPACE_STUDIO_RESPONSE_MAX_BYTES)
                    .map_err(|_| Refusal::Busy)?;
                let observed = source
                    .node
                    .observe_member_publication(source.prefix)
                    .map_err(|_| Refusal::Stale)?;
                let scope = observed
                    .constrain(caller.clone())
                    .require_also(Arc::new(dependencies::ScopeAuthority(approval)))
                    .require_also(Arc::new(dependencies::ScopeAuthority(mount)));
                Ok((Arc::new(opened), grant, scope, Arc::new(fee)))
            })?;
        StudioQueryGrant {
            opened,
            grant,
            scope,
            fee,
        }
        .admit(incoming)
    }

    pub fn finish_studio_peer_request(
        &self,
        selection: &NativeTextJoinedRowSelection,
        channel: u128,
        ticket: &mut Option<crate::store::NativeStudioInbound>,
        answer: &crate::store::NativeStudioAnswer,
        rng: &mut impl CryptoRngCore,
    ) -> Result<(), V2MemberSaveRefusal> {
        use V2MemberSaveRefusal as Refusal;
        let original = ticket.as_ref().ok_or(Refusal::Cancelled)?;
        if !Arc::ptr_eq(&original.proof.opened, &answer.0)
            || answer.scope(original.proof.scope.clone()).is_cancelled()
            || !self.dependency_lane()?.owns_studio_page(&original.request)
        {
            return Err(Refusal::Stale);
        }
        let (peer, _) = original.request.current_data().ok_or(Refusal::Cancelled)?;
        let connection = original
            .request
            .observe_connection()
            .ok_or(Refusal::Cancelled)?;
        let wire = self.with_member_receiver(selection, &original.proof.scope, |source| {
            let verifier = source
                .prefix
                .selected_member_verifier()
                .map_err(|_| Refusal::Stale)?;
            let (_, _, grant) = selection
                .original
                .passive_history_peers
                .try_lock()
                .map_err(|_| Refusal::Busy)?
                .file_holder(peer, &connection, verifier.replay_data())
                .ok_or(Refusal::Stale)?;
            if !Arc::ptr_eq(&grant, &original.proof.grant) {
                return Err(Refusal::Stale);
            }
            let endpoint = source
                .node
                .workspace_peer_responder(source.prefix, channel, grant.remote())
                .map_err(|_| Refusal::Stale)?;
            endpoint
                .seal_studio_response(&original.proof.opened, &answer.1, answer.bytes(), rng)
                .map_err(|_| Refusal::Stale)
        })?;
        let original = ticket.take().ok_or(Refusal::Cancelled)?;
        original
            .request
            .respond(
                wire.into(),
                Arc::new(dependencies::ScopeAuthority(
                    answer.scope(original.proof.scope),
                )),
                original.proof.fee,
            )
            .map_err(|_| Refusal::Cancelled)?;
        Ok(())
    }

    /// Store a founder-authored workspace update in the selected membership's
    /// replica. Duplicate deliveries leave the sealed record untouched.
    pub fn receive_founder_workspace_document(
        &self,
        selection: &NativeTextJoinedRowSelection,
        caller: &RequestCancellation,
        journals: &[crate::store::NativeWorkspaceJournal; 4],
        wire: &[u8],
        rng: &mut impl CryptoRngCore,
    ) -> Result<Option<catcoms_replication::WorkspaceDocument>, V2MemberSaveRefusal> {
        if wire.len() > catcoms_storage::pad::OP_PAD_CEILING + 1024 {
            return Err(V2MemberSaveRefusal::Failed);
        }
        self.with_selected_wiki(
            selection,
            caller,
            catcoms_replication::WorkspaceDocument::Wiki,
            |source, binding, require, _| {
                require()?;
                // Authenticate the incoming member, signed origin, and bounded
                // Automerge change before unsealing or replaying any vault journal.
                let (_mount, _work) = source
                    .metadata
                    .joined_transport_resources(4 * 1024 * 1024)
                    .map_err(|_| AppError::ChatV2RegistryBusy)?;
                let original = source.node.receive_founder_wiki(source.prefix, wire)?;
                // Only authenticated inner and outer document types select storage.
                // The base binding above is the unmodified selected admission.
                let kind = original.kind();
                let binding = &binding.clone().for_document(kind);
                let journal = &journals[kind.index()];
                let hash = original.hash();
                if source
                    .store
                    .has_workspace_original(binding, journal, require, &hash)?
                {
                    return journal
                        .finish_receive(hash, Ok(false))
                        .map(|changed| changed.then_some(kind));
                }
                let saved =
                    source
                        .store
                        .with_workspace_wiki(binding, require, rng, |replica, _| {
                            replica.receive_original(
                                catcoms_sync::workspace_wiki::WorkspaceOriginal::Founder(original),
                            )
                        });
                journal
                    .finish_receive(hash, saved)
                    .map(|changed| changed.then_some(kind))
            },
        )
    }

    /// Use the exact physical row and its original native issuer. A replayed
    /// command aimed at a different registration cannot borrow its key.
    pub fn workspace_wiki(
        &self,
        selection: &NativeTextJoinedRowSelection,
        caller: &RequestCancellation,
        action: crate::store::NativeWikiAction<'_>,
        clock: &dyn catcoms_rt::Clock,
        rng: &mut impl CryptoRngCore,
    ) -> Result<crate::store::NativeWikiReply, V2MemberSaveRefusal> {
        use V2MemberSaveRefusal as Refusal;
        // A read needs no signing cut, including immediately after unlocking.
        let mut keys = match action.read() {
            Some(_) => None,
            _ => Some(self.workspace_keys(selection, caller)?),
        };
        self.with_selected_wiki(
            selection,
            caller,
            action.kind(),
            |source, binding, require, negative| {
                let gate = source.node.observe_member_publication(source.prefix)?;
                let mut reply = if let Some(history) = action.read() {
                    source.store.capture_wiki_read(
                        binding,
                        require,
                        history,
                        clock.now_ms(),
                        negative,
                    )?
                } else {
                    source.store.run_selected_workspace(
                        binding,
                        require,
                        crate::store::persistence::workspace_wiki::WikiRequest {
                            action,
                            now: clock.now_ms(),
                            caller: negative,
                        },
                        rng,
                        |doc, edit, rng| {
                            let (original, cut) = keys
                                .as_mut()
                                .ok_or_else(crate::store::critical_namespaces::refused)?;
                            let mut ends = NativeChatKeyEnds::new();
                            Ok(source.node.save_workspace_wiki(
                                source.prefix,
                                doc,
                                edit,
                                (original, cut, &mut ends),
                                rng,
                            )?)
                        },
                    )?
                };
                reply.bind_member(gate);
                Ok(reply)
            },
        )
        .and_then(|reply| {
            self.original
                .require_current(caller)
                .map_err(|_| Refusal::Cancelled)?;
            Ok(reply)
        })
    }

    pub(super) fn workspace_keys(
        &self,
        selection: &NativeTextJoinedRowSelection,
        caller: &RequestCancellation,
    ) -> Result<
        (
            catcoms_rt::NativeChatSourceObservation,
            catcoms_rt::NativeChatPreparedKeyCut,
        ),
        V2MemberSaveRefusal,
    > {
        use V2MemberSaveRefusal as Refusal;
        self.original
            .require_current(caller)
            .map_err(|_| Refusal::Cancelled)?;
        let original = self
            .original
            .pending
            .upgrade()
            .ok_or(Refusal::Unavailable)?;
        let mounted = self.mounted.upgrade().ok_or(Refusal::Unavailable)?;
        let metadata = self.original.work.as_ref().ok_or(Refusal::Unavailable)?;
        let mut pending = original.state.try_lock().map_err(|_| Refusal::Busy)?;
        let mut slot = mounted.try_lock().map_err(|_| Refusal::Busy)?;
        let runtime = slot
            .as_mut()
            .filter(|r| r.matches_selection(selection))
            .ok_or(Refusal::Stale)?;
        if runtime.recovered.is_some() {
            original
                .ensure_native_owner(
                    &mut pending,
                    &self.original.command,
                    &self.original._control,
                )
                .map_err(|_| Refusal::Unavailable)?;
            if !selection.is_current_cached() {
                original.close_keys();
                return Err(Refusal::Stale);
            }
        }
        let owner = pending.owner.as_ref().ok_or(Refusal::Unavailable)?;
        let native = owner.observe();
        let cut = owner
            .prepare_cut(
                &self.original.command.ui.command,
                NativeChatKeyPurpose::WorkspaceDocument,
            )
            .map_err(|_| Refusal::Unavailable)?;
        if let Some(record) = runtime.recovered {
            let data = runtime.registration_data().ok_or(Refusal::Unavailable)?;
            let node = runtime.node.as_mut().ok_or(Refusal::Unavailable)?;
            metadata.with_registered_joined_member(
                data,
                runtime.registration.as_deref(),
                selection.original.row,
                |_, store| {
                    let prefix = store
                        .capture_recovered_member_prefix(record)
                        .map_err(|_| Refusal::Stale)?;
                    node.bind_recovered_workspace_source(prefix.member_parts().0, &native, &cut)
                        .map_err(|_| Refusal::Unavailable)
                },
            )?;
        }
        Ok((native, cut))
    }

    fn with_selected_wiki<T>(
        &self,
        selection: &NativeTextJoinedRowSelection,
        caller: &RequestCancellation,
        kind: catcoms_replication::WorkspaceDocument,
        apply: impl FnOnce(
            &ReceiverSource<'_, R>,
            &WikiBinding,
            &mut dyn FnMut() -> Result<(), AppError>,
            &RequestCancellation,
        ) -> Result<T, AppError>,
    ) -> Result<T, V2MemberSaveRefusal> {
        use V2MemberSaveRefusal as Refusal;
        self.with_member_receiver(selection, caller, |source| {
            let original = source
                .node
                .observe_member_publication(source.prefix)
                .map_err(|_| Refusal::Stale)?;
            let verifier = source
                .prefix
                .selected_member_verifier()
                .map_err(|_| Refusal::Stale)?;
            let replay = verifier.replay_data();
            let own = source.prefix.own_admission_data();
            let member = verifier.admission(own).map_err(|_| Refusal::Stale)?;
            let binding = WikiBinding::new(
                &replay.profile().spec().group,
                replay.profile().id().as_bytes(),
                own.as_bytes(),
                &member.admission_data().spec().subject,
            )
            .map_err(|_| Refusal::Stale)?;
            let binding = binding
                .with_authority(replay.profile().spec().founder)
                .for_document(kind)
                .with_profile_members(
                    replay
                        .slots()
                        .map(|s| (*s.image.admission.as_bytes(), s.image.subject)),
                );
            let (mount, _fee) = source
                .metadata
                .joined_transport_resources(1024)
                .map_err(|_| Refusal::Busy)?;
            let negative = original.constrain(caller.clone());
            let mut require = || {
                if !negative.is_cancelled()
                    && selection.is_current_cached()
                    && !caller.is_cancelled()
                    && !mount.is_cancelled()
                {
                    Ok(())
                } else {
                    Err(crate::store::critical_namespaces::refused())
                }
            };
            apply(&source, &binding, &mut require, &negative).map_err(|error| match error {
                AppError::ChatV2RegistryBusy => Refusal::Busy,
                _ => Refusal::Failed,
            })
        })
    }
}
