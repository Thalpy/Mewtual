//! Bounded Head and exact admitted output framing. Full successor
//! validation rederives the COW delta; decoding supplies no authority.
use super::*;
const HEAD_TAG: &[u8] = b"catcoms/private-chat-indexed-history-head/v1\0";
const HEAD_KEY: &str = "catcoms/private-chat-indexed-history-head-key/v1";
const WAL_TAG: &[u8] = b"catcoms/private-chat-indexed-history-wal/v1\0";
const RANGES_HEAD_TAG: &[u8] = b"catcoms/private-chat-indexed-history-head/v2\0";
const RANGES_HEAD_KEY: &str = "catcoms/private-chat-indexed-history-head-key/v2";
const RANGES_WAL_TAG: &[u8] = b"catcoms/private-chat-indexed-history-wal/v2\0";

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) struct Head {
    pub(super) scope: Option<[u8; 32]>,
    pub(super) generation: u64,
    pub(super) count: u64,
    /// Exact retained immutable bundle and currently selected index bytes.
    /// Replaced pages remain in the bounded transaction workspace until
    /// their exact retirement; they are never silently refunded on failure.
    pub(super) bytes: u64,
    pub(super) previous: [u8; 32],
    pub(super) transaction: [u8; 32],
    pub(super) root: Option<NodeRefData>,
    pub(super) ranges: Option<ranges::Roots>,
}
impl Head {
    pub(super) fn empty() -> Self {
        Self {
            scope: None,
            generation: 0,
            count: 0,
            bytes: 0,
            previous: [0; 32],
            transaction: [0; 32],
            root: None,
            ranges: None,
        }
    }
    pub(super) fn empty_ranges() -> Self {
        Self {
            ranges: Some(ranges::Roots {
                targets: None,
                admissions: None,
            }),
            ..Self::empty()
        }
    }
    pub(super) fn format(self) -> IndexedHistoryFormat {
        if self.ranges.is_some() {
            IndexedHistoryFormat::RangesV2
        } else {
            IndexedHistoryFormat::ActionV1
        }
    }
    pub(super) fn require_scope(self, scope: SharedHistoryScope) -> Result<(), AppError> {
        if self.scope.is_some_and(|id| id != scope.id()) {
            return Err(refused());
        }
        self.shape()
    }
    fn shape(self) -> Result<(), AppError> {
        match self.root {
            None if self
                != if self.ranges.is_some() {
                    Self::empty_ranges()
                } else {
                    Self::empty()
                } =>
            {
                Err(refused())
            }
            Some(root)
                if self.scope.is_none()
                    || self.generation != self.count
                    || root.summary.keys != self.count
                    || self.count == 0
                    || self.bytes == 0
                    || self.previous == [0; 32]
                    || self.transaction == [0; 32] =>
            {
                Err(refused())
            }
            _ => {
                if let Some(ranges) = self.ranges {
                    for root in [self.root, ranges.targets, ranges.admissions] {
                        if self.count == 0 {
                            if root.is_some() {
                                return Err(refused());
                            }
                        } else {
                            ranges::require_root(root.ok_or_else(refused)?, self.count)?;
                        }
                    }
                }
                Ok(())
            }
        }
    }
    pub(super) fn seal(
        self,
        key: &[u8; 32],
        layout: IndexedHistoryLayout,
        rng: &mut dyn CryptoRngCore,
    ) -> Result<Zeroizing<Vec<u8>>, AppError> {
        self.shape()?;
        let format = self.format();
        let mut e = Encoder::with_capacity(format.head_cap());
        wire(e.put_bytes(if self.ranges.is_some() {
            RANGES_HEAD_TAG
        } else {
            HEAD_TAG
        }))?
        .put_u16(if self.ranges.is_some() { 2 } else { 1 });
        wire(e.put_bytes(&layout.0))?;
        e.put_u8(u8::from(self.scope.is_some()));
        if let Some(scope) = self.scope {
            wire(e.put_bytes(&scope))?;
        }
        e.put_u64(self.generation)
            .put_u64(self.count)
            .put_u64(self.bytes);
        wire(e.put_bytes(&self.previous))?;
        wire(e.put_bytes(&self.transaction))?;
        self.root
            .map_or(TextRootData::Empty, TextRootData::Present)
            .encode(&mut e)?;
        if let Some(ranges) = self.ranges {
            for root in [ranges.targets, ranges.admissions] {
                root.map_or(TextRootData::Empty, TextRootData::Present)
                    .encode(&mut e)?;
            }
        }
        let derived = head_key(key, layout, format);
        let bytes = Zeroizing::new(frame(&catcoms_crypto::seal(
            &derived,
            &Zeroizing::new(e.finish()),
            rng,
        )?));
        if bytes.len() > format.head_cap() {
            return Err(refused());
        }
        Ok(bytes)
    }
    pub(super) fn open(
        key: &[u8; 32],
        layout: IndexedHistoryLayout,
        bytes: &[u8],
    ) -> Result<Self, AppError> {
        Self::open_format(key, layout, bytes, IndexedHistoryFormat::ActionV1)
    }
    pub(super) fn open_format(
        key: &[u8; 32],
        layout: IndexedHistoryLayout,
        bytes: &[u8],
        format: IndexedHistoryFormat,
    ) -> Result<Self, AppError> {
        if bytes.len() > format.head_cap() {
            return Err(refused());
        }
        let plain = Zeroizing::new(catcoms_crypto::unseal(
            &head_key(key, layout, format),
            &unframe(bytes)?,
        )?);
        let mut d = Decoder::new(&plain);
        if wire(d.get_bytes())?
            != if format == IndexedHistoryFormat::RangesV2 {
                RANGES_HEAD_TAG
            } else {
                HEAD_TAG
            }
            || wire(d.get_u16())?
                != if format == IndexedHistoryFormat::RangesV2 {
                    2
                } else {
                    1
                }
            || digest(&mut d)? != layout.0
        {
            return Err(refused());
        }
        let scope = match wire(d.get_u8())? {
            0 => None,
            1 => Some(digest(&mut d)?),
            _ => return Err(refused()),
        };
        let generation = wire(d.get_u64())?;
        let count = wire(d.get_u64())?;
        let bytes = wire(d.get_u64())?;
        let previous = digest(&mut d)?;
        let transaction = digest(&mut d)?;
        let root = match TextRootData::decode(&mut d)? {
            TextRootData::Empty => None,
            TextRootData::Present(root) => Some(root),
        };
        let ranges = if format == IndexedHistoryFormat::RangesV2 {
            let mut get = || -> Result<Option<NodeRefData>, AppError> {
                Ok(match TextRootData::decode(&mut d)? {
                    TextRootData::Empty => None,
                    TextRootData::Present(root) => Some(root),
                })
            };
            Some(ranges::Roots {
                targets: get()?,
                admissions: get()?,
            })
        } else {
            None
        };
        wire(d.finish())?;
        let head = Self {
            scope,
            generation,
            count,
            bytes,
            previous,
            transaction,
            root,
            ranges,
        };
        head.shape()?;
        Ok(head)
    }
}
fn head_key(
    key: &[u8; 32],
    layout: IndexedHistoryLayout,
    format: IndexedHistoryFormat,
) -> Zeroizing<[u8; 32]> {
    let family = Zeroizing::new(blake3::derive_key(
        if format == IndexedHistoryFormat::RangesV2 {
            RANGES_HEAD_KEY
        } else {
            HEAD_KEY
        },
        key,
    ));
    Zeroizing::new(*blake3::keyed_hash(&family, &layout.0).as_bytes())
}

pub(super) struct Wal<'a> {
    pub(super) old: &'a [u8],
    pub(super) next: &'a [u8],
    pub(super) record: SelectedHistoryRecord,
    pub(super) bundle: &'a [u8],
    pub(super) original: Vec<(NodeRefData, usize)>,
    pub(super) outputs: Vec<(NodeRefData, &'a [u8])>,
    pub(super) paths: Option<ranges::Paths>,
}
impl<'a> Wal<'a> {
    pub(super) fn encode(
        old: &[u8],
        next: &[u8],
        record: SelectedHistoryRecord,
        bundle: &[u8],
        original: &[(NodeRefData, usize)],
        outputs: &[(NodeRefData, PreparedPrivateChatPage)],
    ) -> Result<Zeroizing<Vec<u8>>, AppError> {
        Self::encode_paths(old, next, record, bundle, original, outputs, None)
    }
    pub(super) fn encode_paths(
        old: &[u8],
        next: &[u8],
        record: SelectedHistoryRecord,
        bundle: &[u8],
        original: &[(NodeRefData, usize)],
        outputs: &[(NodeRefData, PreparedPrivateChatPage)],
        paths: Option<ranges::Paths>,
    ) -> Result<Zeroizing<Vec<u8>>, AppError> {
        let (head_cap, path_cap, output_cap, cap) = limits(paths.is_some());
        if old.len() > head_cap
            || next.len() > head_cap
            || bundle.len() > MAX_SHARED_HISTORY_BUNDLE
            || !(1..=output_cap).contains(&outputs.len())
        {
            return Err(refused());
        }
        let mut e = Encoder::with_capacity(cap);
        wire(e.put_bytes(if paths.is_some() {
            RANGES_WAL_TAG
        } else {
            WAL_TAG
        }))?
        .put_u16(if paths.is_some() { 2 } else { 1 });
        for field in [
            old,
            next,
            record.action.as_bytes(),
            record.manifest.as_bytes(),
            bundle,
        ] {
            wire(e.put_bytes(field))?;
        }
        put_paths(&mut e, paths)?;
        if original.len() > path_cap {
            return Err(refused());
        }
        e.put_u8(original.len() as u8);
        for (node, bytes) in original {
            TextRootData::Present(*node).encode(&mut e)?;
            e.put_u64(*bytes as u64);
        }
        e.put_u8(outputs.len() as u8);
        for (node, page) in outputs {
            TextRootData::Present(*node).encode(&mut e)?;
            wire(e.put_bytes(page.as_bytes()))?;
        }
        if let Some(paths) = paths {
            let borrowed: Vec<_> = outputs
                .iter()
                .map(|(node, page)| (*node, page.as_bytes()))
                .collect();
            paths.require_shape(original, &borrowed)?;
        }
        if e.len() > cap {
            return Err(refused());
        }
        Ok(Zeroizing::new(e.finish()))
    }
    pub(super) fn decode(bytes: &'a [u8]) -> Result<Self, AppError> {
        if bytes.len() > WAL_CAP.max(RANGES_WAL_PLAIN_CAP) {
            return Err(refused());
        }
        let mut d = Decoder::new(bytes);
        let tag = wire(d.get_bytes())?;
        let range_mode = if tag == WAL_TAG {
            false
        } else if tag == RANGES_WAL_TAG {
            true
        } else {
            return Err(refused());
        };
        if wire(d.get_u16())? != if range_mode { 2 } else { 1 } {
            return Err(refused());
        }
        let (head_cap, path_cap, output_cap, cap) = limits(range_mode);
        if bytes.len() > cap {
            return Err(refused());
        }
        let old = wire(d.get_bytes())?;
        let next = wire(d.get_bytes())?;
        let record = SelectedHistoryRecord {
            action: ActionId::from_bytes(digest(&mut d)?),
            manifest: PrivateChatPageId::from_bytes(digest(&mut d)?),
        };
        let bundle = wire(d.get_bytes())?;
        if old.is_empty()
            || old.len() > head_cap
            || next.is_empty()
            || next.len() > head_cap
            || bundle.is_empty()
            || bundle.len() > MAX_SHARED_HISTORY_BUNDLE
        {
            return Err(refused());
        }
        let paths = get_paths(&mut d, range_mode)?;
        let n = usize::from(wire(d.get_u8())?);
        if n > path_cap {
            return Err(refused());
        }
        let mut original = Vec::with_capacity(n);
        for _ in 0..n {
            let TextRootData::Present(node) = TextRootData::decode(&mut d)? else {
                return Err(refused());
            };
            let size = usize::try_from(wire(d.get_u64())?).map_err(|_| refused())?;
            if size == 0
                || size > MAX_INDEX_FRAME_BYTES
                || original
                    .iter()
                    .any(|(old, _): &(NodeRefData, usize)| old.page == node.page)
            {
                return Err(refused());
            }
            original.push((node, size));
        }
        let n = usize::from(wire(d.get_u8())?);
        if !(1..=output_cap).contains(&n) {
            return Err(refused());
        }
        let mut outputs = Vec::with_capacity(n);
        for _ in 0..n {
            let TextRootData::Present(node) = TextRootData::decode(&mut d)? else {
                return Err(refused());
            };
            let frame = wire(d.get_bytes())?;
            if frame.is_empty()
                || frame.len() > MAX_INDEX_FRAME_BYTES
                || original.iter().any(|(old, _)| old.page == node.page)
                || outputs
                    .iter()
                    .any(|(old, _): &(NodeRefData, &[u8])| old.page == node.page)
            {
                return Err(refused());
            }
            outputs.push((node, frame));
        }
        wire(d.finish())?;
        if let Some(paths) = paths {
            paths.require_shape(&original, &outputs)?;
        }
        Ok(Self {
            old,
            next,
            record,
            bundle,
            original,
            outputs,
            paths,
        })
    }

    /// Authenticated by the candidate Head. Excluding only that Head avoids
    /// a circular digest while binding every byte used for output and GC.
    pub(super) fn commitment(
        old: &[u8],
        record: SelectedHistoryRecord,
        bundle: &[u8],
        original: &[(NodeRefData, usize)],
        outputs: &[(NodeRefData, &[u8])],
    ) -> Result<[u8; 32], AppError> {
        Self::commitment_paths(old, record, bundle, original, outputs, None)
    }
    pub(super) fn commitment_paths(
        old: &[u8],
        record: SelectedHistoryRecord,
        bundle: &[u8],
        original: &[(NodeRefData, usize)],
        outputs: &[(NodeRefData, &[u8])],
        paths: Option<ranges::Paths>,
    ) -> Result<[u8; 32], AppError> {
        let (_, path_cap, output_cap, cap) = limits(paths.is_some());
        let mut e = Encoder::with_capacity(cap);
        for field in [
            if paths.is_some() {
                RANGES_WAL_TAG
            } else {
                WAL_TAG
            },
            old,
            record.action.as_bytes(),
            record.manifest.as_bytes(),
            bundle,
        ] {
            wire(e.put_bytes(field))?;
        }
        put_paths(&mut e, paths)?;
        if original.len() > path_cap || !(1..=output_cap).contains(&outputs.len()) {
            return Err(refused());
        }
        e.put_u8(original.len() as u8);
        for (node, size) in original {
            TextRootData::Present(*node).encode(&mut e)?;
            e.put_u64(*size as u64);
        }
        e.put_u8(outputs.len() as u8);
        for (node, bytes) in outputs {
            TextRootData::Present(*node).encode(&mut e)?;
            wire(e.put_bytes(bytes))?;
        }
        if let Some(paths) = paths {
            paths.require_shape(original, outputs)?;
        }
        if e.len() > cap {
            return Err(refused());
        }
        Ok(*blake3::hash(&Zeroizing::new(e.finish())).as_bytes())
    }
}

fn limits(ranges: bool) -> (usize, usize, usize, usize) {
    if ranges {
        (
            INDEXED_RANGES_HEAD_CAP,
            RANGE_TOTAL_PATH,
            RANGE_TOTAL_OUTPUTS,
            RANGES_WAL_PLAIN_CAP,
        )
    } else {
        (INDEXED_HEAD_CAP, MAX_PATH, MAX_OUTPUTS, WAL_CAP)
    }
}
fn put_paths(e: &mut Encoder, paths: Option<ranges::Paths>) -> Result<(), AppError> {
    if let Some(paths) = paths {
        e.put_u8(u8::from(paths.target_had_create));
        for (role, path) in ranges::Role::ALL.into_iter().zip(paths.paths) {
            if path.original > RANGE_PATH || !(1..=RANGE_OUTPUTS).contains(&path.outputs) {
                return Err(refused());
            }
            e.put_u8(role.code());
            path.old
                .map_or(TextRootData::Empty, TextRootData::Present)
                .encode(e)?;
            TextRootData::Present(path.next).encode(e)?;
            e.put_u8(path.original as u8).put_u8(path.outputs as u8);
        }
    }
    Ok(())
}
fn get_paths(d: &mut Decoder<'_>, range_mode: bool) -> Result<Option<ranges::Paths>, AppError> {
    if !range_mode {
        return Ok(None);
    }
    let target_had_create = match wire(d.get_u8())? {
        0 => false,
        1 => true,
        _ => return Err(refused()),
    };
    let mut paths = Vec::with_capacity(RANGE_ROLES);
    for role in ranges::Role::ALL {
        if wire(d.get_u8())? != role.code() {
            return Err(refused());
        }
        let old = match TextRootData::decode(d)? {
            TextRootData::Empty => None,
            TextRootData::Present(root) => Some(root),
        };
        let TextRootData::Present(next) = TextRootData::decode(d)? else {
            return Err(refused());
        };
        let original = usize::from(wire(d.get_u8())?);
        let outputs = usize::from(wire(d.get_u8())?);
        if original > RANGE_PATH || !(1..=RANGE_OUTPUTS).contains(&outputs) {
            return Err(refused());
        }
        paths.push(ranges::Path {
            old,
            next,
            original,
            outputs,
        });
    }
    Ok(Some(ranges::Paths {
        target_had_create,
        paths: paths.try_into().map_err(|_| refused())?,
    }))
}

pub(super) enum OpenedWal<'a> {
    Original(&'a [u8]),
    Decrypted(Zeroizing<Vec<u8>>),
}
impl AsRef<[u8]> for OpenedWal<'_> {
    fn as_ref(&self) -> &[u8] {
        match self {
            Self::Original(bytes) => bytes,
            Self::Decrypted(bytes) => bytes,
        }
    }
}
impl SharedHistoryDisk {
    pub(super) fn indexed_wal_cap(&self) -> Result<usize, AppError> {
        Ok(self.indexed.as_ref().ok_or_else(refused)?.format.wal_cap())
    }
    pub(super) fn indexed_head_cap(&self) -> Result<usize, AppError> {
        Ok(self.indexed.as_ref().ok_or_else(refused)?.format.head_cap())
    }
    pub(super) fn open_indexed_wal<'a>(
        &self,
        key: &[u8; 32],
        bytes: &'a [u8],
    ) -> Result<OpenedWal<'a>, AppError> {
        let owner = self.indexed.as_ref().ok_or_else(refused)?;
        if bytes.len() > owner.format.wal_cap() {
            return Err(refused());
        }
        if owner.format == IndexedHistoryFormat::ActionV1 {
            return Ok(OpenedWal::Original(bytes));
        }
        let wal_key = self.range_wal_key(key)?;
        let plain = Zeroizing::new(catcoms_crypto::unseal(&wal_key, &unframe(bytes)?)?);
        if plain.len() > RANGES_WAL_PLAIN_CAP {
            return Err(refused());
        }
        Ok(OpenedWal::Decrypted(plain))
    }
    pub(super) fn seal_indexed_wal(
        &self,
        key: &[u8; 32],
        plain: Zeroizing<Vec<u8>>,
        rng: &mut impl CryptoRngCore,
    ) -> Result<Zeroizing<Vec<u8>>, AppError> {
        if self.indexed.as_ref().ok_or_else(refused)?.format == IndexedHistoryFormat::ActionV1 {
            return Ok(plain);
        }
        if plain.len() > RANGES_WAL_PLAIN_CAP {
            return Err(refused());
        }
        let wal_key = self.range_wal_key(key)?;
        let bytes = Zeroizing::new(frame(&catcoms_crypto::seal(&wal_key, &plain, rng)?));
        if bytes.len() > RANGES_WAL_CAP {
            return Err(refused());
        }
        Ok(bytes)
    }
    fn range_wal_key(&self, key: &[u8; 32]) -> Result<Zeroizing<[u8; 32]>, AppError> {
        let family = Zeroizing::new(blake3::derive_key(
            "catcoms/private-chat-indexed-history-wal-key/v2",
            key,
        ));
        let mut h = blake3::Hasher::new_keyed(&family);
        h.update(&self.indexed_layout()?.0);
        h.update(&self.scope.id());
        Ok(Zeroizing::new(*h.finalize().as_bytes()))
    }
}
