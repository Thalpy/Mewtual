//! One authenticated directory link. A bucket is a separate kind/context
//! keyed by its exact range. This DATA does not authorize a mount or reader.
use super::*;
use crate::store::persistence::v2_text::TextRootData;

const TAG: &[u8] = b"catcoms/private-chat-shared-archive-directory/v2\0";
const BYTES: usize = 4 + TAG.len() + 36 + 118 + 1;
const _: () = assert!(BYTES <= MAX_VALUE_BYTES);

#[derive(Clone, Copy, PartialEq, Eq)]
pub(in crate::store) struct SharedArchiveDirectoryValueData {
    pub(in crate::store) range: [u8; 32],
    pub(in crate::store) root: NodeRefData,
    /// True only after an actual Body::Create for this target was selected.
    /// A mutation arriving first must not manufacture a Create listing.
    pub(in crate::store) has_create: bool,
}
catcoms_rt::redacted_debug! { SharedArchiveDirectoryValueData; }
impl SharedArchiveDirectoryValueData {
    pub(super) fn require_key(self, context: PrivateIndexContextData, key: [u8; 32]) -> Result<()> {
        if self.range != key
            || !matches!(
                context.kind,
                PrivateIndexKindData::SharedArchiveTargetDirectory
                    | PrivateIndexKindData::SharedArchiveAdmissionDirectory
            )
            || (context.kind == PrivateIndexKindData::SharedArchiveAdmissionDirectory
                && self.has_create)
        {
            return Err(PrivateIndexError::Context);
        }
        self.root
            .summary
            .validate_data(NodePlacementData::Root)
            .map_err(|_| PrivateIndexError::Bound)
    }
    pub(super) fn encode(self) -> Result<Zeroizing<Vec<u8>>> {
        let mut e = Encoder::with_capacity(BYTES);
        e.put_bytes(TAG).map_err(|_| PrivateIndexError::Bound)?;
        e.put_bytes(&self.range)
            .map_err(|_| PrivateIndexError::Bound)?;
        TextRootData::Present(self.root)
            .encode(&mut e)
            .map_err(|_| PrivateIndexError::Bound)?;
        e.put_u8(u8::from(self.has_create));
        Ok(Zeroizing::new(e.finish()))
    }
    pub(super) fn decode(raw: &[u8]) -> Result<Self> {
        if raw.len() != BYTES {
            return Err(PrivateIndexError::Malformed);
        }
        let mut d = Decoder::new(raw);
        if d.get_bytes().map_err(|_| PrivateIndexError::Malformed)? != TAG {
            return Err(PrivateIndexError::Malformed);
        }
        let range = b32(&mut d)?;
        let TextRootData::Present(root) =
            TextRootData::decode(&mut d).map_err(|_| PrivateIndexError::Malformed)?
        else {
            return Err(PrivateIndexError::Malformed);
        };
        let has_create = match d.get_u8().map_err(|_| PrivateIndexError::Malformed)? {
            0 => false,
            1 => true,
            _ => return Err(PrivateIndexError::Malformed),
        };
        d.finish().map_err(|_| PrivateIndexError::Malformed)?;
        Ok(Self {
            range,
            root,
            has_create,
        })
    }
}
