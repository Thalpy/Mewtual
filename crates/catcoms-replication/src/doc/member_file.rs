//! A member may introduce an ordinary file listing while its founder is offline.
//! The network carries a signed v0.20 change, but only the one canonical ADD
//! is admissible. Never apply arbitrary member-authored file-index changes.
use super::*;
use crate::file_index::*;
use automerge::{transaction::CommitOptions, ObjType};
use catcoms_storage::{filecrypto::file_entry_attestation_payload, FileManifest};

const TAG: &str = "mewtual/file-add/1/";
catcoms_rt::redacted_debug! {MemberFileFields<'_>;}
pub struct MemberFileFields<'a> {
    pub name: &'a str,
    pub path: &'a str,
    pub manifest: &'a [u8],
    pub expires_ms: u64,
}
/// Created only by canonical semantic replay. Network ingress must additionally
/// establish the exact live V2 Admission/MLS member before publishing the change.
pub struct VerifiedMemberFile {
    pub(super) op: SignedOp,
    base: Box<Change>,
    admission: [u8; 32],
    total: u64,
    expiry: u64,
}
catcoms_rt::redacted_debug! { VerifiedMemberFile; }

fn invalid(_: automerge::AutomergeError) -> ReplError {
    ReplError::Malformed
}

fn origin(group: &[u8], profile: &[u8; 32], admission: &[u8; 32]) -> String {
    format!(
        "{TAG}{}/{}",
        crate::WorkspaceDocument::Files.origin(group, profile),
        blake3::Hash::from(*admission).to_hex()
    )
}

// Every independent add depends on exactly this deterministic schema change.
// It prevents simultaneous uploads or years of uploads from creating a separate
// root List per file, and carries no user content or membership authority.
fn seed(group: &[u8], profile: &[u8; 32]) -> Result<(AutoCommit, Change), ReplError> {
    let mut hash = blake3::Hasher::new_derive_key("mewtual/member-file/schema-actor/v1");
    hash.update(profile).update(group);
    let mut doc =
        AutoCommit::new().with_actor(ActorId::from(hash.finalize().as_bytes().as_slice()));
    doc.put_object(ROOT, FILES, ObjType::List)
        .map_err(invalid)?;
    doc.commit_with(CommitOptions::default().with_message("mewtual/file-index/list/v1"));
    let change = doc.get_last_local_change().ok_or(ReplError::Malformed)?;
    Ok((doc, change))
}

impl MemberFileFields<'_> {
    fn check(&self) -> Result<u64, ReplError> {
        if self.name.is_empty()
            || self.name.len() > MAX_FILE_NAME_BYTES
            || self.path.len() > MAX_FILE_PATH_BYTES
            || self.manifest.len() > MAX_FILE_REF_BYTES
            || self.name.chars().any(char::is_control)
            || (!self.path.is_empty()
                && self.path.split('/').any(|part| {
                    part.is_empty()
                        || part == "."
                        || part == ".."
                        || part.trim() != part
                        || part.chars().any(char::is_control)
                }))
        {
            return Err(ReplError::Malformed);
        }
        let manifest = FileManifest::decode(self.manifest).map_err(|_| ReplError::Malformed)?;
        manifest
            .validate_layout()
            .map_err(|_| ReplError::Malformed)?;
        if manifest.mime.len() > MAX_FILE_MIME_BYTES || manifest.encode() != self.manifest {
            return Err(ReplError::Malformed);
        }
        Ok(manifest.total_size)
    }
    fn canonical(
        &self,
        mut doc: AutoCommit,
        tag: &str,
        author: &str,
        signer: &[u8],
        signature: &[u8; 64],
    ) -> Result<Change, ReplError> {
        // Content-derived actor prevents different seq=1 changes occupying the
        // same actor, even when a signer reuses all of its public identifiers.
        let mut hash = blake3::Hasher::new_derive_key("mewtual/member-file/add-actor/v1");
        for field in [
            tag.as_bytes(),
            signer,
            self.name.as_bytes(),
            self.path.as_bytes(),
            self.manifest,
            &self.expires_ms.to_be_bytes(),
            signature.as_slice(),
        ] {
            hash.update(&(field.len() as u64).to_be_bytes())
                .update(field);
        }
        doc.set_actor(ActorId::from(hash.finalize().as_bytes().as_slice()));
        write_file_entry(
            &mut doc,
            self.name,
            author,
            self.path,
            self.manifest,
            FileExpiry::At(self.expires_ms),
            Some((signer, signature)),
        )
        .map_err(invalid)?;
        doc.commit_with(CommitOptions::default().with_message(tag));
        doc.get_last_local_change().ok_or(ReplError::Malformed)
    }
}

fn label(actor: &DeviceId) -> String {
    actor.as_bytes()[..4]
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}
impl VerifiedMemberFile {
    pub fn create(
        fields: MemberFileFields<'_>,
        group: &[u8],
        profile: &[u8; 32],
        admission: &[u8; 32],
        device: &MlsDevice,
    ) -> Result<Self, ReplError> {
        let total = fields.check()?;
        let author = label(&device.device_id());
        let signature = device.sign(&file_entry_attestation_payload(
            group,
            fields.name,
            &author,
            fields.path,
            fields.manifest,
        ))?;
        let (doc, base) = seed(group, profile)?;
        let change = fields.canonical(
            doc,
            &origin(group, profile, admission),
            &author,
            &device.public_key_bytes(),
            &signature,
        )?;
        let op = SignedOp::sign(device, DocType::FileIndex, 0, change.raw_bytes().to_vec())?;
        Ok(Self {
            op,
            base: Box::new(base),
            admission: *admission,
            total,
            expiry: fields.expires_ms,
        })
    }

    pub fn verify(op: SignedOp, group: &[u8], profile: &[u8; 32]) -> Result<Self, ReplError> {
        if op.doc_type != DocType::FileIndex
            || op.doc_id != 0
            || op.domain_op.is_some()
            || op.delta.len() > MAX_FILE_REF_BYTES + 8192
        {
            return Err(ReplError::Malformed);
        }
        crate::bounded_change::check_projection(&op.delta, 12)?;
        if !op.verify() {
            return Err(ReplError::BadSignature);
        }
        let change = Change::from_bytes(op.delta.clone()).map_err(|_| ReplError::Malformed)?;
        let tag = change.message().ok_or(ReplError::Malformed)?;
        let (_, suffix) = tag.rsplit_once('/').ok_or(ReplError::Malformed)?;
        let admission = *blake3::Hash::from_hex(suffix)
            .map_err(|_| ReplError::Malformed)?
            .as_bytes();
        if origin(group, profile, &admission) != *tag {
            return Err(ReplError::EpochScope);
        }
        let (mut view, base) = seed(group, profile)?;
        if change.seq() != 1 || change.deps() != [base.hash()] {
            return Err(ReplError::EpochScope);
        }
        let clean = view.clone();
        view.apply_changes([change.clone()]).map_err(invalid)?;
        let rows = file_index_positions(&view).map_err(invalid)?;
        let [(_, _, Some(row))] = rows.as_slice() else {
            return Err(ReplError::Malformed);
        };
        let name = bounded_file_string(&view, row, F_NAME, MAX_FILE_NAME_BYTES)
            .ok_or(ReplError::Malformed)?;
        let path = bounded_file_string(&view, row, F_PATH, MAX_FILE_PATH_BYTES)
            .ok_or(ReplError::Malformed)?;
        let bytes = bounded_file_bytes(&view, row, F_REF, MAX_FILE_REF_BYTES)
            .ok_or(ReplError::Malformed)?;
        let FileExpiry::At(expires_ms) = expiry_field(&view, row) else {
            return Err(ReplError::Malformed);
        };
        let signature: [u8; 64] = bounded_file_bytes(&view, row, F_SIGNATURE, 64)
            .and_then(|b| b.try_into().ok())
            .ok_or(ReplError::Malformed)?;
        let author = label(&op.author_device);
        if !catcoms_crypto::verify_with_public_bytes(
            &op.author_pubkey,
            &file_entry_attestation_payload(group, &name, &author, &path, &bytes),
            &signature,
        ) {
            return Err(ReplError::BadSignature);
        }
        let fields = MemberFileFields {
            name: &name,
            path: &path,
            manifest: &bytes,
            expires_ms,
        };
        let total = fields.check()?;
        let expected = fields.canonical(clean, tag, &author, &op.author_pubkey, &signature)?;
        if expected.raw_bytes() != change.raw_bytes() {
            return Err(ReplError::EpochScope);
        }
        Ok(Self {
            op,
            base: Box::new(base),
            admission,
            total,
            expiry: expires_ms,
        })
    }
    pub fn admission(&self) -> [u8; 32] {
        self.admission
    }
    pub fn signer(&self) -> &[u8] {
        &self.op.author_pubkey
    }
    pub fn total_size(&self) -> u64 {
        self.total
    }
    pub fn expires_ms(&self) -> u64 {
        self.expiry
    }
    pub fn hash(&self) -> [u8; 32] {
        self.op.hash()
    }
    pub fn seal(
        &self,
        group: &ServerGroup,
        device: &MlsDevice,
        rng: &mut impl CryptoRngCore,
    ) -> Result<Vec<u8>, ReplError> {
        Ok(SealedOp::seal(&self.op, group, device, rng)?.encode())
    }
    pub fn apply(self, replica: &mut EncryptedDoc) -> Result<bool, ReplError> {
        replica.check_doc(DocType::FileIndex, 0)?;
        if replica.applied.contains(&self.hash()) {
            return Ok(false);
        }
        replica
            .workspace_budget(crate::WorkspaceDocument::Files)?
            .charge(&self.op.delta)?;
        self.apply_verified(replica)?;
        Ok(true)
    }
    // The only derived actor exception lives here, after exact semantic replay.
    // General signed operations retain their existing actor and authority checks.
    pub(super) fn apply_verified(self, replica: &mut EncryptedDoc) -> Result<(), ReplError> {
        if replica.doc.get_change_by_hash(&self.base.hash()).is_none() {
            replica.doc.apply_changes([*self.base]).map_err(invalid)?;
        }
        replica
            .doc
            .load_incremental(&self.op.delta)
            .map_err(invalid)?;
        if !replica.record(self.op) {
            return Err(ReplError::Malformed);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rand_core::SeedableRng;
    fn manifest() -> Vec<u8> {
        let mut rng = rand_chacha::ChaCha20Rng::seed_from_u64(731);
        let (chunk, _) =
            catcoms_storage::seal_file(b"shared", "text/plain", &[7; 32], &mut rng).unwrap();
        FileManifest {
            plaintext_cid: chunk.plaintext_cid,
            total_size: chunk.size,
            mime: chunk.mime.clone(),
            chunks: vec![chunk],
        }
        .encode()
    }
    #[test]
    fn member_adds_use_one_schema_root_and_converge_in_either_order_after_reopen() {
        let device = MlsDevice::generate().unwrap();
        let admission = [42; 32];
        let profile = [71; 32];
        let bytes = manifest();
        let make = |name| {
            VerifiedMemberFile::create(
                MemberFileFields {
                    name,
                    path: "shared",
                    manifest: &bytes,
                    expires_ms: 1234,
                },
                b"group",
                &profile,
                &admission,
                &device,
            )
            .unwrap()
            .op
        };
        let first = make("file.txt");
        let other = make("other.txt");
        let receive = |ops: [SignedOp; 2]| {
            let mut replica = EncryptedDoc::new(DocType::FileIndex, 0, &device.device_id());
            for op in ops {
                let verified = VerifiedMemberFile::verify(op, b"group", &profile).unwrap();
                assert_eq!(verified.admission(), admission);
                assert!(verified.apply(&mut replica).unwrap());
            }
            assert!(
                !VerifiedMemberFile::verify(first.clone(), b"group", &profile)
                    .unwrap()
                    .apply(&mut replica)
                    .unwrap()
            );
            let kind = crate::WorkspaceDocument::Files;
            let snapshot = replica.workspace_document_log(kind).unwrap();
            let mut reopened = EncryptedDoc::restore_workspace_document_log(
                kind,
                &snapshot,
                &device.device_id(),
                b"group",
                &profile,
            )
            .unwrap();
            assert_eq!(file_index_lists(reopened.doc()).unwrap().len(), 1);
            assert_eq!(file_index_positions(reopened.doc()).unwrap().len(), 2);
            reopened.heads()
        };
        assert_eq!(
            receive([first.clone(), other.clone()]),
            receive([other, first.clone()])
        );
        assert!(VerifiedMemberFile::verify(first.clone(), b"other", &profile).is_err());
        assert!(VerifiedMemberFile::verify(first, b"group", &[0; 32]).is_err());
    }
    #[test]
    fn founder_witness_recovers_a_predecessor_after_the_original_uploader_leaves() {
        let founder = MlsDevice::generate().unwrap();
        let uploader = MlsDevice::generate().unwrap();
        let group = ServerGroup::create(&founder).unwrap();
        let scope = group.group_id_ref();
        let profile = [17; 32];
        let admission = [3; 32];
        let bytes = manifest();
        let kind = crate::WorkspaceDocument::Files;
        let signer = founder.public_key_bytes().try_into().unwrap();
        let source = VerifiedMemberFile::create(
            MemberFileFields {
                name: "old member.txt",
                path: "",
                manifest: &bytes,
                expires_ms: 500,
            },
            scope,
            &profile,
            &admission,
            &uploader,
        )
        .unwrap();
        let witness =
            WitnessedWorkspaceEdit::certify(AuthenticatedEdit::File(source), &founder).unwrap();
        let certificate = witness.certificate().clone();
        let mut active = EncryptedDoc::new(DocType::FileIndex, 0, &founder.device_id());
        witness.apply(&mut active, true).unwrap();
        let mut rng = rand_chacha::ChaCha20Rng::seed_from_u64(831);
        let edit = active
            .edit_workspace_document(kind, &founder, &group, &profile, &mut rng, |doc| {
                write_file_entry(
                    doc,
                    "founder.txt",
                    "founder",
                    "",
                    &bytes,
                    FileExpiry::At(500),
                    None,
                )
            })
            .unwrap();
        let incoming =
            || VerifiedFounderWorkspace::open(&edit, &group, &founder, &signer, &profile).unwrap();
        let mut fresh = EncryptedDoc::new(DocType::FileIndex, 0, &founder.device_id());
        assert!(incoming().apply(&mut fresh).is_err());
        assert_eq!(fresh.op_count(), 0);
        assert!(
            WitnessedWorkspaceEdit::verify(certificate.clone(), scope, &profile, &[0; 32]).is_err()
        );
        let checked =
            WitnessedWorkspaceEdit::verify(certificate, scope, &profile, &signer).unwrap();
        checked.apply(&mut fresh, false).unwrap();
        assert!(incoming().apply(&mut fresh).unwrap());
        let saved = fresh.workspace_document_log(kind).unwrap();
        let restored = EncryptedDoc::restore_workspace_document_log(
            kind,
            &saved,
            &founder.device_id(),
            scope,
            &profile,
        )
        .unwrap();
        assert_eq!(file_index_positions(restored.doc()).unwrap().len(), 2);
        assert_eq!(restored.op_count(), 3);
    }
    #[test]
    fn member_add_rejects_a_valid_signature_over_extra_state() {
        let device = MlsDevice::generate().unwrap();
        let (mut candidate, _) = seed(b"group", &[5; 32]).unwrap();
        let tag = origin(b"group", &[5; 32], &[7; 32]);
        let bytes = manifest();
        let author = label(&device.device_id());
        let sig = device
            .sign(&file_entry_attestation_payload(
                b"group", "file", &author, "", &bytes,
            ))
            .unwrap();
        candidate.set_actor(ActorId::from(device.device_id().as_bytes().as_slice()));
        write_file_entry(
            &mut candidate,
            "file",
            &author,
            "",
            &bytes,
            FileExpiry::At(5),
            Some((&device.public_key_bytes(), &sig)),
        )
        .unwrap();
        candidate.put(ROOT, "max_file_bytes", u64::MAX).unwrap();
        candidate.commit_with(CommitOptions::default().with_message(tag));
        let op = SignedOp::sign(
            &device,
            DocType::FileIndex,
            0,
            candidate
                .get_last_local_change()
                .unwrap()
                .raw_bytes()
                .to_vec(),
        )
        .unwrap();
        assert!(VerifiedMemberFile::verify(op, b"group", &[5; 32]).is_err());
    }
}
