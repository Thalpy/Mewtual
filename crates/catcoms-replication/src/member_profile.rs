//! One replaceable presentation record per current admission. Signatures bind
//! the complete group/profile origin, admission, monotonic revision and content.
//! A carrier can relay an original but cannot change its author or presentation.
mod media;
use super::{ReplError, SignedOp, WorkspaceDocument};
use base64::{engine::general_purpose::STANDARD, Engine as _};
use catcoms_mls::MlsDevice;
use catcoms_wire::{Decoder, DocType, Encoder};
use serde::{Deserialize, Serialize};

pub const DOCUMENT: u128 = u128::from_be_bytes(*b"mewtual-profile1");
pub const MAX_RECORD: usize = 480 * 1024;

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProfileContent {
    pub name: String,
    pub color: String,
    pub font: String,
    pub effect: String,
    pub description: String,
    pub bubble: String,
    pub avatar: String,
    pub banner: String,
}
catcoms_rt::redacted_debug! {ProfileContent; ProfileRevision;}

fn image(value: &str, max: usize) -> bool {
    if value.is_empty() {
        return true;
    }
    if value.len() > max.div_ceil(3) * 4 {
        return false;
    }
    STANDARD
        .decode(value)
        .is_ok_and(|bytes| bytes.len() <= max && media::bounded(&bytes))
}
impl ProfileContent {
    pub fn validate(&self) -> Result<(), ReplError> {
        if self.name.trim().is_empty()
            || self.name.len() > 256
            || self.name.chars().any(char::is_control)
            || self.color.len() != 7
            || !self.color.starts_with('#')
            || !self.color[1..].bytes().all(|c| c.is_ascii_hexdigit())
            || self.font.len() > 40
            || self.effect.len() > 8192
            || self.description.len() > 1120
            || self.bubble.len() > 8192
            || !image(&self.avatar, 64 * 1024)
            || !image(&self.banner, 256 * 1024)
        {
            return Err(ReplError::Malformed);
        }
        Ok(())
    }
}

pub struct ProfileRevision {
    pub admission: [u8; 32],
    pub sequence: u64,
    pub content: ProfileContent,
    op: SignedOp,
}

impl ProfileRevision {
    pub fn original(&self) -> &SignedOp {
        &self.op
    }
    pub fn order(&self) -> (u64, [u8; 32]) {
        (self.sequence, self.op.hash())
    }
    pub fn sign(
        group: &[u8],
        profile: &[u8; 32],
        admission: [u8; 32],
        sequence: u64,
        content: &ProfileContent,
        device: &MlsDevice,
    ) -> Result<Self, ReplError> {
        content.validate()?;
        if sequence == 0 {
            return Err(ReplError::Malformed);
        }
        let origin = WorkspaceDocument::Profiles.origin(group, profile);
        let mut e = Encoder::new();
        e.put_str(&origin)
            .map_err(|_| ReplError::Malformed)?
            .put_bytes(&admission)
            .map_err(|_| ReplError::Malformed)?
            .put_u64(sequence);
        e.put_bytes(&serde_json::to_vec(content).map_err(|_| ReplError::Malformed)?)
            .map_err(|_| ReplError::Malformed)?;
        let op = SignedOp::sign(device, DocType::Profile, DOCUMENT, e.finish())?;
        if op.encode().len() > MAX_RECORD {
            return Err(ReplError::EpochBound);
        }
        Ok(Self {
            admission,
            sequence,
            content: content.clone(),
            op,
        })
    }
    /// Membership must additionally match admission and full signer at the use site.
    pub fn verify(group: &[u8], profile: &[u8; 32], op: SignedOp) -> Result<Self, ReplError> {
        if op.doc_type != DocType::Profile
            || op.doc_id != DOCUMENT
            || op.domain_op.is_some()
            || op.author_pubkey.len() != 32
            || op.delta.len() > MAX_RECORD
            || op.encode().len() > MAX_RECORD
            || !op.verify()
        {
            return Err(ReplError::BadSignature);
        }
        let mut d = Decoder::new(&op.delta);
        if d.get_str().map_err(|_| ReplError::Malformed)?
            != WorkspaceDocument::Profiles.origin(group, profile)
        {
            return Err(ReplError::EpochScope);
        }
        let admission = d
            .get_bytes()
            .map_err(|_| ReplError::Malformed)?
            .try_into()
            .map_err(|_| ReplError::Malformed)?;
        let sequence = d.get_u64().map_err(|_| ReplError::Malformed)?;
        let data = d.get_bytes().map_err(|_| ReplError::Malformed)?;
        d.finish().map_err(|_| ReplError::Malformed)?;
        let content: ProfileContent =
            serde_json::from_slice(data).map_err(|_| ReplError::Malformed)?;
        content.validate()?;
        if sequence == 0 || serde_json::to_vec(&content).map_err(|_| ReplError::Malformed)? != data
        {
            return Err(ReplError::Malformed);
        }
        Ok(Self {
            admission,
            sequence,
            content,
            op,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use catcoms_mls::ServerGroup;
    use rand_chacha::ChaCha20Rng;
    use rand_core::SeedableRng;

    #[test]
    fn full_size_media_fits_one_mesh_packet_and_cannot_move_between_groups() {
        let d = MlsDevice::generate().unwrap();
        let group = ServerGroup::create(&d).unwrap();
        let gid = group.group_id_ref();
        let media = |size| {
            let mut b = STANDARD
                .decode("R0lGODlhAQABAIAAAAAAAP///ywAAAAAAQABAAACAUwAOw==")
                .unwrap();
            b.resize(size, 42);
            STANDARD.encode(b)
        };
        let mut content = ProfileContent {
            name: "Rowan".into(),
            color: "#00aa22".into(),
            font: "system".into(),
            effect: "none".into(),
            description: "Hello".into(),
            bubble: "".into(),
            avatar: media(64 * 1024),
            banner: media(256 * 1024),
        };
        assert!(ProfileRevision::sign(gid, &[1; 32], [2; 32], 0, &content, &d).is_err());
        let rev = ProfileRevision::sign(gid, &[1; 32], [2; 32], 1, &content, &d).unwrap();
        let sealed = crate::SealedOp::seal(
            rev.original(),
            &group,
            &d,
            &mut ChaCha20Rng::seed_from_u64(1),
        )
        .unwrap();
        assert!(sealed.encode().len() <= catcoms_rt::MAX_PUBLISH_ONCE_BYTES);
        let key = group
            .channel_secret(&d, DocType::Profile, DOCUMENT)
            .unwrap();
        let open = || sealed.open(&key).unwrap();
        assert!(ProfileRevision::verify(b"other", &[1; 32], open()).is_err());
        assert!(ProfileRevision::verify(gid, &[3; 32], open()).is_err());
        let mut altered = open();
        altered.delta[5] ^= 1;
        assert!(ProfileRevision::verify(gid, &[1; 32], altered).is_err());
        assert_eq!(
            ProfileRevision::verify(gid, &[1; 32], open())
                .unwrap()
                .content,
            content
        );
        let valid = STANDARD
            .decode("R0lGODlhAQABAIAAAAAAAP///ywAAAAAAQABAAACAUwAOw==")
            .unwrap();
        assert!(media::bounded(&valid));
        assert!(!media::bounded(&valid[..valid.len() - 1]));
        let mut outside = valid.clone();
        let descriptor = outside.iter().position(|b| *b == 0x2c).unwrap();
        outside[descriptor + 5] = 2;
        assert!(!media::bounded(&outside)); // second pixel falls outside the declared one-pixel screen
        let mut giant = STANDARD.decode(media(64)).unwrap();
        giant[6..10].fill(255);
        content.banner = STANDARD.encode(giant);
        assert!(content.validate().is_err());
        content.banner = media(256 * 1024 + 1);
        assert!(content.validate().is_err());
        content.banner = STANDARD.encode(b"<svg/>");
        assert!(content.validate().is_err());
    }
}
