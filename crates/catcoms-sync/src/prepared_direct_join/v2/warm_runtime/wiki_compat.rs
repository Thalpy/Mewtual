//! Wire compatibility between the original Wiki and the MLS group selected by
//! a V2 Welcome. This fixture lives beside the closed node so production code
//! does not need an accessor to its SDK, signer or exporter.
use super::*;
use catcoms_replication::wiki::{
    effective_wiki_history, effective_wiki_map, read_wiki_pending_all, save_wiki_revision,
    write_wiki_page, write_wiki_review_days, WikiPageName, WikiRevision, DAY_MS, WIKI_DOC,
};
use catcoms_replication::{EncryptedDoc, SealedOp};
use catcoms_wire::DocType;
use rand_chacha::ChaCha20Rng;
use rand_core::SeedableRng;

impl<T: MeshTransport, R: CryptoRngCore> ClosedV2JoinedNode<T, R> {
    /// The caller supplies the founder from the very same completed Add used
    /// for its signed text round trip. The second reader reopened its Welcome.
    pub(crate) fn assert_workspace_wiki_round_trip(
        &self,
        prefix: &PreparedV2JoinedPrefix,
        reopened: &Self,
        reopened_prefix: &PreparedV2JoinedPrefix,
        founder: (&ServerGroup, &MlsDevice),
    ) {
        self.member_prefix(prefix).unwrap();
        reopened.member_prefix(reopened_prefix).unwrap();
        assert!(self.member_prefix(reopened_prefix).is_err());
        let (group, device) = founder;
        assert_eq!(group.group_id_ref(), self.node.group.group_id_ref());
        let mut rng = ChaCha20Rng::seed_from_u64(0x5749_4b49);
        let mut original = EncryptedDoc::new(DocType::Wiki, WIKI_DOC, &device.device_id());
        let peer = &self.node.device;
        let mut replica = EncryptedDoc::new(DocType::Wiki, WIKI_DOC, &peer.device_id());
        let home = WikiPageName::parse("Home").unwrap();
        let first = WikiRevision {
            id: "first".into(),
            author: crate::fingerprint(&device.device_id()),
            ts: 1,
            body: "One".into(),
            kind: "edit".into(),
            ..WikiRevision::default()
        };
        let profile = self
            .member_prefix(prefix)
            .unwrap()
            .replay_data()
            .profile()
            .id();
        let sent = original
            .edit_workspace_wiki(device, group, profile.as_bytes(), &mut rng, |doc| {
                write_wiki_review_days(doc, 1)?;
                assert!(!save_wiki_revision(doc, home, first.clone(), false)?);
                Ok(())
            })
            .unwrap();
        let received = SealedOp::decode(&sent.encode()).unwrap();
        assert!(self
            .receive_founder_wiki(reopened_prefix, &sent.encode())
            .is_err());
        assert!(self
            .receive_founder_wiki(prefix, &received.encode())
            .unwrap()
            .apply(&mut replica)
            .unwrap());
        assert!(!self
            .receive_founder_wiki(prefix, &received.encode())
            .unwrap()
            .apply(&mut replica)
            .unwrap());
        assert_eq!(effective_wiki_map(replica.doc(), 1)["Home"], "One");
        assert_eq!(effective_wiki_history(replica.doc(), "Home", 1), [first]);

        // Save and reopen the original document format; the reopened member
        // must author the next edit as the same device the V2 Welcome admitted.
        let saved = replica.snapshot().unwrap();
        let peer = &reopened.node.device;
        let mut replica = EncryptedDoc::restore_for_actor(&saved, &peer.device_id()).unwrap();
        let member_edit = WikiRevision {
            id: "member-edit".into(),
            author: crate::fingerprint(&peer.device_id()),
            ts: 2,
            body: "One, two".into(),
            kind: "edit".into(),
            ..WikiRevision::default()
        };
        let reply = replica
            .edit(peer, &reopened.node.group, &mut rng, |doc| {
                assert!(save_wiki_revision(doc, home, member_edit.clone(), true)?);
                Ok(())
            })
            .unwrap();
        let received = SealedOp::decode(&reply.encode()).unwrap();
        assert!(self.receive_founder_wiki(prefix, &reply.encode()).is_err());
        let applied = original
            .ingest_tracked(&received, group, device)
            .unwrap()
            .unwrap();
        assert_eq!(applied.author_device, peer.device_id());
        let deadline = member_edit.ts + DAY_MS;
        // Both devices can resolve the same edit offline on the exact deadline.
        // Reading cannot write another revision or discard its original proposer.
        for copy in [&original, &replica] {
            let doc = copy.doc();
            let pending = read_wiki_pending_all(doc);
            assert_eq!(pending.len(), 1);
            assert_eq!(pending[0].author, member_edit.author);
            assert_eq!(effective_wiki_map(doc, deadline - 1)["Home"], "One");
            assert_eq!(effective_wiki_map(doc, deadline)["Home"], "One, two");
            let history = effective_wiki_history(doc, "Home", deadline);
            assert_eq!(history.len(), 2);
            assert_eq!(history[1].kind, "auto");
            assert_eq!(history[1].id, member_edit.id);
            assert_eq!(history[1].ts, deadline);
        }
    }

    /// A real Remove advances the founder's document key. Even trying to
    /// open the new ciphertext with the evicted device's retained old key
    /// fails independently of the selected-admission check.
    pub(crate) fn assert_removed_member_cannot_read_workspace_wiki(
        &self,
        prefix: &PreparedV2JoinedPrefix,
        founder: (&ServerGroup, &MlsDevice),
    ) {
        assert!(self.member_prefix(prefix).is_err());
        let (group, device) = founder;
        assert_eq!(group.group_id_ref(), self.node.group.group_id_ref());
        assert!(group.epoch() > self.node.group.epoch());
        let mut doc = EncryptedDoc::new(DocType::Wiki, WIKI_DOC, &device.device_id());
        let sent = doc
            .edit(device, group, &mut ChaCha20Rng::seed_from_u64(13), |doc| {
                write_wiki_page(
                    doc,
                    WikiPageName::parse("Members").unwrap(),
                    "After removal",
                )
            })
            .unwrap();
        let current_key = zeroize::Zeroizing::new(
            group
                .channel_secret(device, DocType::Wiki, WIKI_DOC)
                .unwrap(),
        );
        assert!(sent.open(&current_key).unwrap().verify());
        let old_key = zeroize::Zeroizing::new(
            self.node
                .group
                .channel_secret(&self.node.device, DocType::Wiki, WIKI_DOC)
                .unwrap(),
        );
        assert!(sent.open(&old_key).is_err());
    }
}
