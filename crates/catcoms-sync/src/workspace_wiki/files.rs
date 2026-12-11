//! Scoped access to the original group's file cipher and file-index signer. The
//! desktop supplies host-owned jobs, never a signer, wrapping key or raw document.
use super::{WikiKeyEntry, WikiSaveResult};
use crate::{fingerprint, SyncError};
use automerge::{transaction::Transactable, AutoCommit, ObjId, ScalarValue};
use catcoms_mls::{MlsDevice, ServerGroup};
use catcoms_replication::{file_index::*, EncryptedDoc, WorkspaceDocument};
use catcoms_rt::{CryptoRngCore, NativeChatKeyPurpose, NativeChatPreparedKeyCut};
use catcoms_storage::{filecrypto::file_entry_attestation_payload, FileManifest, FileRef};

pub trait FileOperation: std::fmt::Debug + Sync {
    fn run(&self, access: &mut FileAccess<'_>) -> Result<(), SyncError>;
}

/// This loan cannot outlive the selected MLS owner, its drain or the original
/// signed index candidate. Only a successful file listing can mark it changed.
pub struct FileAccess<'a> {
    device: &'a MlsDevice,
    group: &'a ServerGroup,
    profile: &'a [u8; 32],
    file_key: &'a [u8; 32],
    replica: &'a mut EncryptedDoc,
    cut: &'a NativeChatPreparedKeyCut,
    rng: &'a mut dyn CryptoRngCore,
    changed: bool,
    member_admission: Option<[u8; 32]>,
}
catcoms_rt::redacted_debug! { FileAccess<'_>; }
impl FileAccess<'_> {
    fn current(&self) -> Result<(), SyncError> {
        if self.cut.is_cancelled() {
            Err(SyncError::JoinRejected)
        } else {
            Ok(())
        }
    }
    /// The elected host also uses this injected stream for its private saved-files ledger.
    pub fn storage_rng(&mut self) -> &mut dyn CryptoRngCore {
        self.rng
    }
    pub fn heads(&mut self) -> Vec<[u8; 32]> {
        self.replica.heads()
    }
    pub fn doc(&self) -> &AutoCommit {
        self.replica.doc()
    }
    pub fn group(&self) -> &[u8] {
        self.group.group_id_ref()
    }
    pub fn signer(&self) -> Vec<u8> {
        self.device.public_key_bytes().to_vec()
    }
    pub fn author(&self) -> String {
        fingerprint(&self.device.device_id())
    }

    pub fn seal_chunk(
        &mut self,
        bytes: &[u8],
        mime: &str,
    ) -> Result<(FileRef, Vec<u8>), SyncError> {
        self.current()?;
        if bytes.len() > catcoms_storage::CHUNK_PAD_CEILING || mime.len() > MAX_FILE_MIME_BYTES {
            return Err(SyncError::Malformed);
        }
        Ok(catcoms_storage::seal_file(
            bytes,
            mime,
            self.file_key,
            &mut self.rng,
        )?)
    }

    /// Called only for a host-selected signed listing or a chunk held by the
    /// original upload token. The IPC surface accepts neither a key nor a FileRef.
    pub fn open_chunk(
        &self,
        cipher: &[u8],
        reference: &FileRef,
    ) -> Result<zeroize::Zeroizing<Vec<u8>>, SyncError> {
        self.current()?;
        if reference.size > catcoms_storage::CHUNK_PAD_CEILING as u64 {
            return Err(SyncError::Malformed);
        }
        Ok(zeroize::Zeroizing::new(catcoms_storage::open_file(
            cipher,
            reference,
            self.file_key,
        )?))
    }

    /// A delete removes every listing of the selected CID. Expiry applies to
    /// one original row in this folder. Ordinary members may change expiry only on rows for
    /// which their full key signed the exact group, path, name and reference.
    pub fn change_listing(
        &mut self,
        cid: &catcoms_storage::Cid,
        version: &[u8; 32],
        expiry: Option<(&str, FileExpiry, [u8; 32])>,
    ) -> Result<(), SyncError> {
        self.current()?;
        if self.member_admission.is_some() && expiry.is_none() {
            return Err(SyncError::Unauthorized);
        }
        let doc = self.doc();
        let mut matching = Vec::new();
        let mut selected = false;
        let signer = self.signer();
        let author = self.author();
        for (list, index, row) in file_index_positions(doc).map_err(|_| SyncError::Malformed)? {
            let Some(row) = row else {
                continue;
            };
            let Some(reference) = bounded_file_bytes(doc, &row, F_REF, MAX_FILE_REF_BYTES) else {
                continue;
            };
            if !FileManifest::decode_or_legacy(&reference).is_ok_and(|m| m.plaintext_cid == *cid) {
                continue;
            }
            if let Some((path, _, id)) = expiry {
                if file_listing_id(&row) != id {
                    continue;
                }
                if bounded_file_string(doc, &row, F_PATH, MAX_FILE_PATH_BYTES).as_deref()
                    != Some(path)
                {
                    continue;
                }
                if self.member_admission.is_some() {
                    let name = bounded_file_string(doc, &row, F_NAME, MAX_FILE_NAME_BYTES)
                        .ok_or(SyncError::Malformed)?;
                    if bounded_file_bytes(doc, &row, F_SIGNER_KEY, 32).as_ref() != Some(&signer)
                        || bounded_file_string(doc, &row, F_AUTHOR, MAX_FILE_AUTHOR_BYTES).as_ref()
                            != Some(&author)
                        || !bounded_file_bytes(doc, &row, F_SIGNATURE, 64)
                            .and_then(|s| s.try_into().ok())
                            .is_some_and(|signature| {
                                catcoms_crypto::verify_with_public_bytes(
                                    &signer,
                                    &file_entry_attestation_payload(
                                        self.group(),
                                        &name,
                                        &author,
                                        path,
                                        &reference,
                                    ),
                                    &signature,
                                )
                            })
                    {
                        return Err(SyncError::Unauthorized);
                    }
                }
            }
            selected |= file_manifest_version(&reference) == *version;
            if expiry.is_none_or(|(_, value, _)| expiry_field(doc, &row) != value) {
                matching.push((list, index, row));
            }
        }
        if !selected {
            return Err(SyncError::JoinRejected);
        }
        if matching.is_empty() {
            return Ok(());
        }
        self.replica.edit_workspace_document(
            WorkspaceDocument::Files,
            self.device,
            self.group,
            self.profile,
            &mut self.rng,
            |doc| {
                for (list, index, row) in matching.into_iter().rev() {
                    if let Some((_, value, _)) = expiry {
                        put_expiry(doc, &row, value)?;
                    } else {
                        doc.delete(&list, index)?;
                    }
                }
                Ok(())
            },
        )?;
        self.changed = true;
        Ok(())
    }

    /// Attest exactly the selected group, normalized path, name and verified
    /// manifest. Replacing a row additionally requires its previous full signature.
    pub fn publish(
        &mut self,
        name: &str,
        path: &str,
        manifest: &FileManifest,
        expiry: FileExpiry,
        replacement: Option<ObjId>,
    ) -> Result<(), SyncError> {
        self.current()?;
        manifest.validate_layout()?;
        let bytes = manifest.encode();
        if self.changed
            || name.len() > MAX_FILE_NAME_BYTES
            || path.len() > MAX_FILE_PATH_BYTES
            || bytes.len() > MAX_FILE_REF_BYTES
            || manifest.mime.len() > MAX_FILE_MIME_BYTES
        {
            return Err(SyncError::Malformed);
        }
        let key = self.signer();
        let author = self.author();
        if let Some(row) = &replacement {
            if owned_slot(
                self.doc(),
                self.group(),
                &key,
                &author,
                name,
                path,
                &manifest.plaintext_cid,
            )
            .as_ref()
                != Some(row)
            {
                return Err(SyncError::JoinRejected);
            }
        } else if file_index_positions(self.doc())
            .map_err(|_| SyncError::Malformed)?
            .len()
            >= MAX_FILE_ENTRIES
        {
            return Err(SyncError::Malformed);
        }
        if let (Some(admission), None) = (&self.member_admission, &replacement) {
            let FileExpiry::At(expires_ms) = expiry else {
                return Err(SyncError::Malformed);
            };
            let addition = catcoms_replication::VerifiedMemberFile::create(
                catcoms_replication::MemberFileFields {
                    name,
                    path,
                    manifest: &bytes,
                    expires_ms,
                },
                self.group(),
                self.profile,
                admission,
                self.device,
            )?;
            self.changed = addition.apply(self.replica)?;
            return Ok(());
        }
        let signature = self.device.sign(&file_entry_attestation_payload(
            self.group(),
            name,
            &author,
            path,
            &bytes,
        ))?;
        self.replica.edit_workspace_document(
            WorkspaceDocument::Files,
            self.device,
            self.group,
            self.profile,
            &mut self.rng,
            |doc| {
                if let Some(row) = replacement {
                    doc.put(&row, F_REF, ScalarValue::Bytes(bytes))?;
                    doc.put(&row, F_SIGNER_KEY, ScalarValue::Bytes(key))?;
                    doc.put(&row, F_SIGNATURE, ScalarValue::Bytes(signature.to_vec()))?;
                    Ok(())
                } else {
                    write_file_entry(
                        doc,
                        name,
                        &author,
                        path,
                        &bytes,
                        expiry,
                        Some((&key, &signature)),
                    )
                }
            },
        )?;
        self.changed = true;
        Ok(())
    }
}

pub(super) fn run(
    job: &dyn FileOperation,
    replica: &mut EncryptedDoc,
    original: (&MlsDevice, &ServerGroup, &[u8; 32]),
    file_key: &[u8; 32],
    member_admission: Option<&[u8; 32]>,
    keys: WikiKeyEntry<'_>,
    rng: &mut impl CryptoRngCore,
) -> Result<WikiSaveResult, SyncError> {
    let (device, group, profile) = original;
    let (source, cut, ends) = keys;
    if replica.doc_type() != WorkspaceDocument::Files.doc_type()
        || replica.doc_id() != 0
        || replica.doc().get_actor().to_bytes() != device.device_id().as_bytes()
    {
        return Err(SyncError::JoinRejected);
    }
    cut.enter(source, NativeChatKeyPurpose::WorkspaceDocument, ends)
        .map_err(|_| SyncError::JoinRejected)?;
    let mut access = FileAccess {
        device,
        group,
        profile,
        file_key,
        replica,
        cut,
        rng,
        changed: false,
        member_admission: member_admission.copied(),
    };
    job.run(&mut access)?;
    access.current()?;
    Ok(WikiSaveResult {
        body_target: None,
        network: None,
        proposed: false,
        changed: access.changed,
    })
}
