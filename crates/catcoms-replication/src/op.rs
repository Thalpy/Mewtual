//! Replicated operations: an inner-signed CRDT delta ([`SignedOp`]) and its
//! transport-encrypted form ([`SealedOp`]).
//!
//! The **inner signature** is the load-bearing fix from the design review: each
//! op is signed by its author's device key over `(doc, author_pubkey, delta)`,
//! independently of how it is sealed. So when a catch-up peer decrypts history
//! and re-seals it under the current epoch, the original authorship still
//! verifies; a malicious re-sealer cannot forge or attribute ops it did not
//! author. The author's public key is carried in the op (and must content-address
//! its `author_device`), so authorship is verifiable without consulting a roster.
//!
//! **Size quantization (P10).** A [`SealedOp`] is padded to a bucket *before* it is sealed and
//! unpadded *after* it is opened, so the only length a forwarder can measure is the bucket's.
//! This matters because gossipsub is signed: a switchboard member (rung 2 of
//! `docs/design-zeroconf-reachability.md`) forwarding a message sees publisher, topic, sequence,
//! timestamp and, without this, a size that is the message's length plus a constant. The ladder
//! and its costs are documented on [`catcoms_storage::pad::OP_PAD_FLOOR`].
//!
//! The padding is a **transport** concern only. Legacy [`SignedOp::encode`] bytes are unchanged;
//! P1 operations use an explicit trailing v2 domain envelope. In either case re-sealing on
//! catch-up re-pads the same unpadded op, and checkpoint determinism operates on those unpadded
//! bytes. The frame is deterministic, so it draws nothing from the injected RNG seam.

use catcoms_crypto::{seal, unseal, verify_with_public_bytes, DeviceId, SealedBlob};
use catcoms_mls::{MlsDevice, ServerGroup};
use catcoms_rt::CryptoRngCore;
use catcoms_storage::pad::{self, OP_PAD_CEILING, OP_PAD_FLOOR};
use catcoms_wire::{Decoder, DocType, Encoder};

use crate::epoch::{DomainOp, MAX_SIGNED_EPOCH_OP_BYTES};
use crate::ReplError;

const OP_DOMAIN: &str = "catcoms/op/v1";
const DOMAIN_OP_DOMAIN: &str = "catcoms/op/v2";

mod inspection;
pub use inspection::{
    FrameReadError, InspectionSignature, InspectionSignatureLimit, SignedOpFrame,
    MAX_INSPECTION_FRAME_CHUNK, MAX_INSPECTION_SIGNATURE_BYTES,
};

/// P1 writers already emit raw Automerge changes. Accepting kind-2 compressed deltas would
/// charge the compressed bytes while the parser inflates without a bound. Gate this at v2
/// signing/decoding/verification so every later change parse (including restored logs and close
/// reconstruction) inherits the same raw-byte bound. Legacy v1 representation is unchanged.
fn check_domain_delta(delta: &[u8], doc_type: DocType) -> Result<(), ReplError> {
    if delta.len() > MAX_SIGNED_EPOCH_OP_BYTES {
        return Err(ReplError::EpochBound);
    }
    if delta.len() < 10 || delta[..4] != [0x85, 0x6f, 0x4a, 0x83] || delta[8] != 1 {
        return Err(ReplError::Malformed);
    }
    crate::bounded_change::check(
        delta,
        if doc_type == DocType::DocRegistry {
            7
        } else {
            crate::bounded_change::MAX_ACTIONS
        },
    )
}

#[cfg(test)]
mod domain_framing_tests {
    use super::*;
    use automerge::transaction::{CommitOptions, Transactable};
    use automerge::{ActorId, AutoCommit, ROOT};

    #[test]
    fn compressed_p1_changes_reject_at_decode_before_any_automerge_parse() {
        let device = MlsDevice::generate().unwrap();
        let mut doc =
            AutoCommit::new().with_actor(ActorId::from(device.device_id().as_bytes().to_vec()));
        doc.put(ROOT, "v", 1u64).unwrap();
        doc.commit_with(CommitOptions::default().with_message("x".repeat(5 * 1024 * 1024)));
        let mut change = doc.get_last_local_change().unwrap();
        let compressed = change.bytes().into_owned();
        assert_eq!(compressed[8], 2);
        assert!(compressed.len() < MAX_SIGNED_EPOCH_OP_BYTES);
        let domain = DomainOp {
            nonce: [1; 16],
            doc_type: DocType::DocRegistry,
            logical_key: vec![1],
            body: b"{}".to_vec(),
        };
        assert!(SignedOp::sign_domain(
            &device,
            DocType::DocRegistry,
            1,
            compressed.clone(),
            &domain
        )
        .is_err());
        // Construct the attacker's otherwise correctly signed v2 envelope without using the
        // conforming signing helper, so rejection proves enforcement on receive, not just send.
        let encoded_domain = domain.encode().unwrap();
        let public = device.public_key_bytes();
        let signature = device
            .sign(&signing_payload(
                DocType::DocRegistry,
                1,
                &public,
                &compressed,
                Some(&encoded_domain),
            ))
            .unwrap();
        let forged = SignedOp {
            doc_type: DocType::DocRegistry,
            doc_id: 1,
            author_device: device.device_id(),
            author_pubkey: public,
            delta: compressed.clone(),
            domain_op: Some(encoded_domain),
            signature,
        };
        assert!(matches!(
            SignedOp::decode(&forged.encode()),
            Err(ReplError::Malformed)
        ));
        assert!(!forged.verify());
        // This change does not migrate or tighten the existing v1 wire grammar.
        let legacy = SignedOp::sign(&device, DocType::Channel, 1, compressed).unwrap();
        assert!(SignedOp::decode(&legacy.encode()).unwrap().verify());
    }
}

/// A CRDT delta authored and inner-signed by one device.
///
/// A legacy v1 signature binds type/id/key/change bytes, not the originating MLS group or
/// authored epoch. Re-encryption by a current member does not prove historical group tenure;
/// callers must not present this envelope alone as a group-scoped moderation audit proof.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SignedOp {
    /// Which kind of document this op belongs to.
    pub doc_type: DocType,
    /// Which document instance.
    pub doc_id: u128,
    /// The author device's content-addressed id (== hash of `author_pubkey`).
    pub author_device: DeviceId,
    /// The author's Ed25519 public key (raw bytes), so authorship is verifiable
    /// without a roster.
    pub author_pubkey: Vec<u8>,
    /// The opaque automerge change bytes.
    pub delta: Vec<u8>,
    /// Canonical P1 domain-operation envelope. Absent for the original v1 document types; present
    /// for epoch-managed Studio and registry documents and covered by the v2 signature.
    pub domain_op: Option<Vec<u8>>,
    /// The author's signature over the canonical payload.
    pub signature: [u8; 64],
}

fn signing_payload(
    doc_type: DocType,
    doc_id: u128,
    author_pubkey: &[u8],
    delta: &[u8],
    domain_op: Option<&[u8]>,
) -> Vec<u8> {
    let mut e = Encoder::new();
    e.put_str(if domain_op.is_some() {
        DOMAIN_OP_DOMAIN
    } else {
        OP_DOMAIN
    })
    .expect("label fits");
    e.put_u16(doc_type.tag());
    e.put_u128(doc_id);
    e.put_bytes(author_pubkey).expect("pubkey fits");
    e.put_bytes(delta).expect("delta fits");
    if let Some(domain_op) = domain_op {
        e.put_bytes(domain_op).expect("domain operation fits");
    }
    let bytes = e.finish();
    #[cfg(test)]
    inspection::record_signing_preimage(bytes.len());
    bytes
}

impl SignedOp {
    /// Author and sign an op over `delta` for `(doc_type, doc_id)`.
    pub fn sign(
        device: &MlsDevice,
        doc_type: DocType,
        doc_id: u128,
        delta: Vec<u8>,
    ) -> Result<Self, ReplError> {
        let author_pubkey = device.public_key_bytes();
        let payload = signing_payload(doc_type, doc_id, &author_pubkey, &delta, None);
        let signature = device.sign(&payload)?;
        Ok(Self {
            doc_type,
            doc_id,
            author_device: device.device_id(),
            author_pubkey,
            delta,
            domain_op: None,
            signature,
        })
    }

    /// Author and sign an epoch-managed operation. The canonical domain envelope is bound to the
    /// exact Automerge change, so an intermediary cannot substitute replay semantics while keeping
    /// a valid change signature.
    pub fn sign_domain(
        device: &MlsDevice,
        doc_type: DocType,
        doc_id: u128,
        delta: Vec<u8>,
        domain_op: &DomainOp,
    ) -> Result<Self, ReplError> {
        if domain_op.doc_type != doc_type {
            return Err(ReplError::EpochScope);
        }
        check_domain_delta(&delta, doc_type)?;
        let encoded_domain = domain_op.encode()?;
        let author_pubkey = device.public_key_bytes();
        let payload = signing_payload(
            doc_type,
            doc_id,
            &author_pubkey,
            &delta,
            Some(&encoded_domain),
        );
        let signature = device.sign(&payload)?;
        Ok(Self {
            doc_type,
            doc_id,
            author_device: device.device_id(),
            author_pubkey,
            delta,
            domain_op: Some(encoded_domain),
            signature,
        })
    }

    /// Verify the op is authentically authored: the public key content-addresses
    /// the claimed device, and the signature is valid over the payload.
    pub fn verify(&self) -> bool {
        if DeviceId::from_public_key_bytes(&self.author_pubkey) != self.author_device {
            return false;
        }
        if let Some(domain_op) = &self.domain_op {
            if check_domain_delta(&self.delta, self.doc_type).is_err() {
                return false;
            }
            let Ok(domain_op) = DomainOp::decode(domain_op) else {
                return false;
            };
            if domain_op.doc_type != self.doc_type {
                return false;
            }
        }
        let payload = signing_payload(
            self.doc_type,
            self.doc_id,
            &self.author_pubkey,
            &self.delta,
            self.domain_op.as_deref(),
        );
        verify_with_public_bytes(&self.author_pubkey, &payload, &self.signature)
    }

    /// Canonical plaintext encoding (also the bytes that get sealed). The
    /// `author_device` is omitted; it is recomputed from `author_pubkey`.
    pub fn encode(&self) -> Vec<u8> {
        #[cfg(test)]
        inspection::record_full_encode();
        let mut e = Encoder::new();
        e.put_u16(self.doc_type.tag());
        e.put_u128(self.doc_id);
        e.put_bytes(&self.author_pubkey).expect("pubkey fits");
        e.put_bytes(&self.delta).expect("delta fits");
        e.put_bytes(&self.signature).expect("64 fits");
        if let Some(domain_op) = &self.domain_op {
            // The legacy frame ends after the signature. A trailing version byte therefore makes
            // v2 unambiguous while preserving byte-for-byte v1 snapshots and hashes.
            e.put_u8(2);
            e.put_bytes(domain_op).expect("domain operation fits");
        }
        e.finish()
    }

    /// Decode an op produced by [`SignedOp::encode`].
    pub fn decode(bytes: &[u8]) -> Result<Self, ReplError> {
        let mut d = Decoder::new(bytes);
        let tag = d.get_u16().map_err(|_| ReplError::Malformed)?;
        let doc_type = DocType::from_tag(tag).ok_or(ReplError::Malformed)?;
        let doc_id = d.get_u128().map_err(|_| ReplError::Malformed)?;
        let author_pubkey = d.get_bytes().map_err(|_| ReplError::Malformed)?.to_vec();
        let delta = d.get_bytes().map_err(|_| ReplError::Malformed)?.to_vec();
        let signature: [u8; 64] = d
            .get_bytes()
            .map_err(|_| ReplError::Malformed)?
            .try_into()
            .map_err(|_| ReplError::Malformed)?;
        let domain_op = if d.is_empty() {
            None
        } else {
            if d.get_u8().map_err(|_| ReplError::Malformed)? != 2 {
                return Err(ReplError::Malformed);
            }
            let encoded = d.get_bytes().map_err(|_| ReplError::Malformed)?.to_vec();
            let parsed = DomainOp::decode(&encoded)?;
            if parsed.doc_type != doc_type {
                return Err(ReplError::EpochScope);
            }
            Some(encoded)
        };
        d.finish().map_err(|_| ReplError::Malformed)?;
        if domain_op.is_some() {
            check_domain_delta(&delta, doc_type)?;
        }
        Ok(Self {
            doc_type,
            doc_id,
            author_device: DeviceId::from_public_key_bytes(&author_pubkey),
            author_pubkey,
            delta,
            domain_op,
            signature,
        })
    }

    /// Parse the authenticated P1 domain operation, if this is a v2 envelope.
    pub fn parsed_domain_op(&self) -> Result<Option<DomainOp>, ReplError> {
        self.domain_op.as_deref().map(DomainOp::decode).transpose()
    }

    /// A stable content hash of the op, used for de-duplication.
    pub fn hash(&self) -> [u8; 32] {
        *blake3::hash(&self.encode()).as_bytes()
    }
}

/// A [`SignedOp`] sealed for transport under a channel key at a given epoch.
/// `doc_type`, `doc_id` and `epoch` are in the clear so the receiver can select
/// the right decryption key; the authored content is encrypted.
#[derive(Clone, Debug)]
pub struct SealedOp {
    /// Document type (cleartext routing).
    pub doc_type: DocType,
    /// Document instance (cleartext routing).
    pub doc_id: u128,
    /// The epoch whose channel key sealed this op.
    pub epoch: u64,
    /// The sealed [`SignedOp`] bytes.
    pub blob: SealedBlob,
}

impl SealedOp {
    fn padding_ceiling(kind: DocType, id: u128) -> usize {
        // A full avatar and banner fit one workspace publication. Preserve ordinary
        // document buckets, including the legacy Profile at document zero.
        if kind == DocType::Profile && id == crate::member_profile::DOCUMENT {
            128 * 1024
        } else {
            OP_PAD_CEILING
        }
    }

    /// Seal `op` under `group`'s current-epoch channel key, size-quantized (see the module
    /// header): the sealed plaintext is a padded frame, so the ciphertext length reveals the
    /// bucket rather than the op.
    pub fn seal(
        op: &SignedOp,
        group: &ServerGroup,
        device: &MlsDevice,
        rng: &mut impl CryptoRngCore,
    ) -> Result<Self, ReplError> {
        let key = group.channel_secret(device, op.doc_type, op.doc_id)?;
        let padded = pad::pad(
            &op.encode(),
            OP_PAD_FLOOR,
            Self::padding_ceiling(op.doc_type, op.doc_id),
        )
        .map_err(|_| ReplError::Malformed)?;
        let blob = seal(&key, &padded, rng)?;
        Ok(Self {
            doc_type: op.doc_type,
            doc_id: op.doc_id,
            epoch: group.epoch(),
            blob,
        })
    }

    /// Open a sealed op with the channel key for its epoch, peeling the padded frame.
    ///
    /// A malformed frame is a `Malformed` error, exactly like a malformed op: the AEAD has
    /// already established that whoever produced these bytes held the channel key, and a member
    /// that abuses that to send a non-canonical pad gets its op rejected rather than partially
    /// decoded. There is no fallback path for an unpadded payload, and there does not need to be:
    /// a `SealedOp` only ever exists in flight or in an in-memory queue, never at rest (the
    /// persisted log holds unpadded [`SignedOp`]s), so no stored state predates the frame.
    pub fn open(&self, channel_key: &[u8; 32]) -> Result<SignedOp, ReplError> {
        let plaintext = unseal(channel_key, &self.blob)?;
        let body = pad::unpad(
            &plaintext,
            OP_PAD_FLOOR,
            Self::padding_ceiling(self.doc_type, self.doc_id),
        )
        .map_err(|_| ReplError::Malformed)?;
        SignedOp::decode(body)
    }

    /// Canonical wire encoding for transport (gossip / catch-up).
    pub fn encode(&self) -> Vec<u8> {
        let mut e = Encoder::new();
        e.put_u16(self.doc_type.tag());
        e.put_u128(self.doc_id);
        e.put_u64(self.epoch);
        e.put_bytes(&self.blob.nonce).expect("24 fits");
        e.put_bytes(&self.blob.ciphertext).expect("ciphertext fits");
        e.finish()
    }

    /// Decode a sealed op produced by [`SealedOp::encode`].
    pub fn decode(bytes: &[u8]) -> Result<Self, ReplError> {
        let mut d = Decoder::new(bytes);
        let tag = d.get_u16().map_err(|_| ReplError::Malformed)?;
        let doc_type = DocType::from_tag(tag).ok_or(ReplError::Malformed)?;
        let doc_id = d.get_u128().map_err(|_| ReplError::Malformed)?;
        let epoch = d.get_u64().map_err(|_| ReplError::Malformed)?;
        let nonce: [u8; 24] = d
            .get_bytes()
            .map_err(|_| ReplError::Malformed)?
            .try_into()
            .map_err(|_| ReplError::Malformed)?;
        let ciphertext = d.get_bytes().map_err(|_| ReplError::Malformed)?.to_vec();
        d.finish().map_err(|_| ReplError::Malformed)?;
        Ok(Self {
            doc_type,
            doc_id,
            epoch,
            blob: SealedBlob { nonce, ciphertext },
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use catcoms_crypto::seal as raw_seal;
    use rand_chacha::ChaCha20Rng;
    use rand_core::SeedableRng;

    /// A one-member group and its device: enough to derive a channel key and seal under it.
    fn solo() -> (MlsDevice, ServerGroup) {
        let device = MlsDevice::generate().unwrap();
        let group = ServerGroup::create(&device).unwrap();
        (device, group)
    }

    /// Sign an op whose `delta` is `n` bytes, and return it sealed.
    fn sealed_of(device: &MlsDevice, group: &ServerGroup, delta: Vec<u8>) -> (SignedOp, SealedOp) {
        let mut rng = ChaCha20Rng::seed_from_u64(9);
        let op = SignedOp::sign(device, DocType::Channel, 1, delta).unwrap();
        let sealed = SealedOp::seal(&op, group, device, &mut rng).unwrap();
        (op, sealed)
    }

    #[test]
    fn a_sealed_op_round_trips_through_the_pad_to_exactly_the_original() {
        let (device, group) = solo();
        let key = group.channel_secret(&device, DocType::Channel, 1).unwrap();
        for n in [0usize, 1, 100, 400, 1_000] {
            let (op, sealed) = sealed_of(&device, &group, vec![7u8; n]);
            assert_eq!(sealed.open(&key).unwrap(), op, "an op must survive padding");
        }
    }

    #[test]
    fn the_sealed_size_is_the_bucket_not_merely_bigger() {
        // The property padding has to have. A round-trip test would pass without any padding at
        // all; this fails unless the observed length is exactly a ladder value.
        let (device, group) = solo();
        for n in [0usize, 1, 50, 100] {
            let (_, sealed) = sealed_of(&device, &group, vec![7u8; n]);
            // XChaCha20-Poly1305 ciphertext = padded plaintext + 16-byte tag; the padded
            // plaintext is the bucket + the 4-byte length footer.
            assert_eq!(
                sealed.blob.ciphertext.len(),
                OP_PAD_FLOOR + 4 + 16,
                "a {n}-byte delta must seal to the floor bucket"
            );
        }
        // A delta that pushes the op past the floor lands on the next bucket, not somewhere
        // between: the off-by-one at the boundary.
        let plain_len = SignedOp::sign(&device, DocType::Channel, 1, vec![0u8; 0])
            .unwrap()
            .encode()
            .len();
        let just_over = OP_PAD_FLOOR - plain_len + 1;
        let (_, sealed) = sealed_of(&device, &group, vec![7u8; just_over]);
        assert_eq!(sealed.blob.ciphertext.len(), 2 * OP_PAD_FLOOR + 4 + 16);
        let (_, sealed) = sealed_of(&device, &group, vec![7u8; just_over - 1]);
        assert_eq!(sealed.blob.ciphertext.len(), OP_PAD_FLOOR + 4 + 16);
    }

    #[test]
    fn two_differently_sized_ops_in_one_bucket_are_identical_on_the_wire() {
        // What a forwarder measures. Before padding these differed by 300 bytes, which is the
        // message length in the clear.
        let (device, group) = solo();
        let (_, short) = sealed_of(&device, &group, vec![1u8; 2]);
        let (_, long) = sealed_of(&device, &group, vec![1u8; 300]);
        assert_eq!(short.encode().len(), long.encode().len());
    }

    #[test]
    fn the_pad_is_not_observable_outside_the_aead() {
        // Padding is a transport wrapper only: the op's canonical encoding, its content hash and
        // therefore its signature preimage and the persisted log are all untouched, and no
        // cleartext field of the wire form carries the real length.
        let (device, group) = solo();
        let (op, sealed) = sealed_of(&device, &group, b"a distinctive delta body".to_vec());
        assert_eq!(op.encode().len(), 24 + 4 + 2 + 16 + (4 + 32) + (4 + 64));
        assert_eq!(SignedOp::decode(&op.encode()).unwrap().hash(), op.hash());
        let wire = sealed.encode();
        // The only cleartext on the wire is routing (doc type, doc id, epoch, nonce); the body
        // never appears, so the fill cannot be located and stripped.
        assert!(
            !wire
                .windows(b"a distinctive delta body".len())
                .any(|w| w == b"a distinctive delta body"),
            "the plaintext must not appear on the wire"
        );
        // And the decoded header is length-free: it is the same for both bucket-mates.
        let (_, other) = sealed_of(&device, &group, b"x".to_vec());
        let a = SealedOp::decode(&wire).unwrap();
        let b = SealedOp::decode(&other.encode()).unwrap();
        assert_eq!(
            (a.doc_type, a.doc_id, a.epoch),
            (b.doc_type, b.doc_id, b.epoch)
        );
        assert_eq!(a.blob.ciphertext.len(), b.blob.ciphertext.len());
    }

    #[test]
    fn a_hostile_or_unpadded_frame_fails_closed() {
        // The AEAD proves only that the sender held the channel key. A member that abuses that to
        // seal a non-canonical frame must be rejected, not partially decoded, and must not panic.
        let (device, group) = solo();
        let key = group.channel_secret(&device, DocType::Channel, 1).unwrap();
        let mut rng = ChaCha20Rng::seed_from_u64(5);
        let op = SignedOp::sign(&device, DocType::Channel, 1, b"body".to_vec()).unwrap();
        let plain = op.encode();

        let mut declared_too_long = vec![0u8; OP_PAD_FLOOR + 4];
        declared_too_long[..plain.len()].copy_from_slice(&plain);
        declared_too_long[OP_PAD_FLOOR..].copy_from_slice(&u32::MAX.to_be_bytes());

        let mut wrong_bucket = vec![0u8; 4 * OP_PAD_FLOOR + 4];
        wrong_bucket[..plain.len()].copy_from_slice(&plain);
        wrong_bucket[4 * OP_PAD_FLOOR..].copy_from_slice(&(plain.len() as u32).to_be_bytes());

        let mut noisy = catcoms_storage::pad::pad(&plain, OP_PAD_FLOOR, OP_PAD_CEILING).unwrap();
        noisy[OP_PAD_FLOOR - 1] = 0xAA;

        // ...and a wholly unpadded payload, i.e. what a pre-padding peer would send. There is no
        // fallback: a `SealedOp` never exists at rest, so nothing legitimate is unpadded.
        for frame in [
            declared_too_long,
            wrong_bucket,
            noisy,
            plain.clone(),
            Vec::new(),
        ] {
            let sealed = SealedOp {
                doc_type: DocType::Channel,
                doc_id: 1,
                epoch: group.epoch(),
                blob: raw_seal(&key, &frame, &mut rng).unwrap(),
            };
            assert!(
                matches!(sealed.open(&key), Err(ReplError::Malformed)),
                "a non-canonical frame must fail closed"
            );
        }
    }

    #[test]
    fn sealed_op_encode_decode_roundtrips() {
        let op = SealedOp {
            doc_type: DocType::Channel,
            doc_id: 7,
            epoch: 3,
            blob: SealedBlob {
                nonce: [1u8; 24],
                ciphertext: vec![9, 8, 7, 6],
            },
        };
        let decoded = SealedOp::decode(&op.encode()).unwrap();
        assert_eq!(decoded.doc_type, DocType::Channel);
        assert_eq!(decoded.doc_id, 7);
        assert_eq!(decoded.epoch, 3);
        assert_eq!(decoded.blob.nonce, [1u8; 24]);
        assert_eq!(decoded.blob.ciphertext, vec![9, 8, 7, 6]);
    }
}
