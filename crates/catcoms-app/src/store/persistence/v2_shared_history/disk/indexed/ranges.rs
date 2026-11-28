//! V2 range links share the exact selected Head and original bundle with
//! the Action tree. These five roles are closed transaction geometry, not
//! caller supplied permissions or a generic index-mutation interface.
use super::*;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) struct Roots {
    pub(super) targets: Option<NodeRefData>,
    pub(super) admissions: Option<NodeRefData>,
}
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Role {
    Action,
    TargetBucket,
    TargetDirectory,
    AdmissionBucket,
    AdmissionDirectory,
}
impl Role {
    pub(super) const ALL: [Self; RANGE_ROLES] = [
        Self::Action,
        Self::TargetBucket,
        Self::TargetDirectory,
        Self::AdmissionBucket,
        Self::AdmissionDirectory,
    ];
    pub(super) fn code(self) -> u8 {
        match self {
            Self::Action => 0,
            Self::TargetBucket => 1,
            Self::TargetDirectory => 2,
            Self::AdmissionBucket => 3,
            Self::AdmissionDirectory => 4,
        }
    }
    pub(super) fn kind(self) -> PrivateIndexKindData {
        match self {
            Self::Action => PrivateIndexKindData::SharedArchiveAction,
            Self::TargetBucket => PrivateIndexKindData::SharedArchiveTargetBucket,
            Self::TargetDirectory => PrivateIndexKindData::SharedArchiveTargetDirectory,
            Self::AdmissionBucket => PrivateIndexKindData::SharedArchiveAdmissionBucket,
            Self::AdmissionDirectory => PrivateIndexKindData::SharedArchiveAdmissionDirectory,
        }
    }
    fn range(self, row: SharedArchiveIndexValueData) -> [u8; 32] {
        match self {
            Self::TargetBucket => *row.target.as_bytes(),
            Self::AdmissionBucket => *row.admission.as_bytes(),
            _ => [0; 32],
        }
    }
    fn index(
        self,
        disk: &SharedHistoryDisk,
        key: &[u8; 32],
        row: SharedArchiveIndexValueData,
    ) -> Result<index::ActionIndex, AppError> {
        Ok(if self == Self::Action {
            index::ActionIndex::new(key, disk.indexed_layout()?, disk.scope)
        } else {
            index::ActionIndex::for_range(
                key,
                disk.indexed_layout()?,
                disk.scope,
                self,
                self.range(row),
            )
        })
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) struct Path {
    pub(super) old: Option<NodeRefData>,
    pub(super) next: NodeRefData,
    pub(super) original: usize,
    pub(super) outputs: usize,
}
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) struct Paths {
    pub(super) target_had_create: bool,
    pub(super) paths: [Path; RANGE_ROLES],
}
/// Borrowed workspace paid by the actual transaction's disk debit.
pub(super) struct Build<'a> {
    pub(super) action: NodeRefData,
    pub(super) originals: &'a mut Vec<(NodeRefData, usize)>,
    pub(super) outputs: &'a mut Vec<(NodeRefData, PreparedPrivateChatPage)>,
    pub(super) files: &'a mut Vec<HeldIndexFile>,
}
pub(super) fn require_root(root: NodeRefData, count: u64) -> Result<(), AppError> {
    root.summary
        .validate_data(NodePlacementData::Root)
        .map_err(|_| refused())?;
    if root.summary.height >= RANGE_PATH as u8
        || root.summary.keys > count
        || count > MAX_SHARED_HISTORY_RECORDS as u64
    {
        return Err(refused());
    }
    Ok(())
}
impl Paths {
    pub(super) fn require_shape(
        &self,
        originals: &[(NodeRefData, usize)],
        outputs: &[(NodeRefData, &[u8])],
    ) -> Result<(), AppError> {
        let (mut a, mut b) = (0usize, 0usize);
        for path in self.paths {
            if path.original > RANGE_PATH
                || !(1..=RANGE_OUTPUTS).contains(&path.outputs)
                || path.old.is_some() != (path.original != 0)
            {
                return Err(refused());
            }
            require_root(path.next, MAX_SHARED_HISTORY_RECORDS as u64)?;
            if let Some(old) = path.old {
                require_root(old, MAX_SHARED_HISTORY_RECORDS as u64)?;
            }
            let end_a = a.checked_add(path.original).ok_or_else(refused)?;
            let end_b = b.checked_add(path.outputs).ok_or_else(refused)?;
            let old = originals.get(a..end_a).ok_or_else(refused)?;
            let new = outputs.get(b..end_b).ok_or_else(refused)?;
            if old.first().map(|(node, _)| *node) != path.old
                || !new.iter().any(|(node, _)| *node == path.next)
            {
                return Err(refused());
            }
            a = end_a;
            b = end_b;
        }
        if a != originals.len()
            || b != outputs.len()
            || (self.target_had_create && self.paths[1].old.is_none())
        {
            return Err(refused());
        }
        Ok(())
    }
    pub(super) fn require_heads(
        &self,
        old: codec::Head,
        next: codec::Head,
    ) -> Result<(), AppError> {
        let (old_ranges, next_ranges) = (
            old.ranges.ok_or_else(refused)?,
            next.ranges.ok_or_else(refused)?,
        );
        for (i, old_root, new_root) in [
            (0, old.root, next.root),
            (2, old_ranges.targets, next_ranges.targets),
            (4, old_ranges.admissions, next_ranges.admissions),
        ] {
            if self.paths[i].old != old_root || Some(self.paths[i].next) != new_root {
                return Err(refused());
            }
        }
        for (bucket, directory) in [(1, 2), (3, 4)] {
            let path = self.paths[bucket];
            if path.next.summary.keys
                != path
                    .old
                    .map_or(0, |root| root.summary.keys)
                    .checked_add(1)
                    .ok_or_else(refused)?
            {
                return Err(refused());
            }
            let dir = self.paths[directory];
            if dir.next.summary.keys
                != dir
                    .old
                    .map_or(0, |root| root.summary.keys)
                    .checked_add(u64::from(path.old.is_none()))
                    .ok_or_else(refused)?
            {
                return Err(refused());
            }
            require_root(path.next, next.count)?;
            if let Some(root) = path.old {
                require_root(root, old.count)?;
            }
        }
        Ok(())
    }
}

fn directory(row: PrivateIndexLeafRowData) -> Result<SharedArchiveDirectoryValueData, AppError> {
    match row.value {
        PrivateIndexValueData::SharedArchiveDirectory(value) => Ok(value),
        _ => Err(refused()),
    }
}
fn shared(row: PrivateIndexLeafRowData) -> Result<SharedArchiveIndexValueData, AppError> {
    match row.value {
        PrivateIndexValueData::SharedArchive(value) => Ok(value),
        _ => Err(refused()),
    }
}
fn replacement(range: [u8; 32], root: NodeRefData, has_create: bool) -> PrivateIndexLeafRowData {
    PrivateIndexLeafRowData {
        key: range,
        value: PrivateIndexValueData::SharedArchiveDirectory(SharedArchiveDirectoryValueData {
            range,
            root,
            has_create,
        }),
    }
}

impl SharedHistoryDisk {
    pub(super) fn prepare_range_paths(
        &self,
        key: &[u8; 32],
        old: codec::Head,
        row: SharedArchiveIndexValueData,
        is_create: bool,
        build: Build<'_>,
        rng: &mut impl CryptoRngCore,
    ) -> Result<(Roots, Paths), AppError> {
        let Build {
            action,
            originals,
            outputs,
            files,
        } = build;
        let roots = old.ranges.ok_or_else(refused)?;
        let first = Path {
            old: old.root,
            next: action,
            original: originals.len(),
            outputs: outputs.len(),
        };
        let mut paths = [first; RANGE_ROLES];
        let mut target_had_create = false;
        for (i, bucket_role, dir_role, dir_root, range) in [
            (
                1,
                Role::TargetBucket,
                Role::TargetDirectory,
                roots.targets,
                *row.target.as_bytes(),
            ),
            (
                3,
                Role::AdmissionBucket,
                Role::AdmissionDirectory,
                roots.admissions,
                *row.admission.as_bytes(),
            ),
        ] {
            let dir = dir_role.index(self, key, row)?;
            let prior = dir
                .lookup_value(dir_root, range, |id| self.indexed_page(id, files))?
                .map(directory)
                .transpose()?;
            if let Some(prior) = prior {
                require_root(prior.root, old.count)?;
            }
            if i == 1 {
                target_had_create = prior.is_some_and(|value| value.has_create);
            }
            let bucket = bucket_role.index(self, key, row)?;
            let old_root = prior.map(|value| value.root);
            let (root, pages, path) = bucket.prepare_value(
                old_root,
                None,
                PrivateIndexLeafRowData {
                    key: *row.action.as_bytes(),
                    value: PrivateIndexValueData::SharedArchive(row),
                },
                |id| self.indexed_page(id, files),
                rng,
            )?;
            paths[i] = Path {
                old: old_root,
                next: root,
                original: path.len(),
                outputs: pages.len(),
            };
            originals.extend(path);
            outputs.extend(pages);
            let value = replacement(range, root, i == 1 && (target_had_create || is_create));
            let (next, pages, path) = dir.prepare_value(
                dir_root,
                prior.map(PrivateIndexValueData::SharedArchiveDirectory),
                value,
                |id| self.indexed_page(id, files),
                rng,
            )?;
            paths[i + 1] = Path {
                old: dir_root,
                next,
                original: path.len(),
                outputs: pages.len(),
            };
            originals.extend(path);
            outputs.extend(pages);
        }
        let paths = Paths {
            target_had_create,
            paths,
        };
        let borrowed: Vec<_> = outputs
            .iter()
            .map(|(node, page)| (*node, page.as_bytes()))
            .collect();
        paths.require_shape(originals, &borrowed)?;
        Ok((
            Roots {
                targets: Some(paths.paths[2].next),
                admissions: Some(paths.paths[4].next),
            },
            paths,
        ))
    }

    pub(super) fn verify_range_paths(
        &self,
        key: &[u8; 32],
        heads: (codec::Head, codec::Head),
        row: SharedArchiveIndexValueData,
        is_create: bool,
        wal: &codec::Wal<'_>,
        files: &mut Vec<HeldIndexFile>,
    ) -> Result<(), AppError> {
        let (old, next) = heads;
        let paths = wal.paths.as_ref().ok_or_else(refused)?;
        paths.require_heads(old, next)?;
        let (mut a, mut b) = (0, 0);
        for (i, role) in Role::ALL.into_iter().enumerate() {
            let path = paths.paths[i];
            let (expected, value) = match role {
                Role::Action | Role::TargetBucket | Role::AdmissionBucket => (
                    None,
                    PrivateIndexLeafRowData {
                        key: *row.action.as_bytes(),
                        value: PrivateIndexValueData::SharedArchive(row),
                    },
                ),
                Role::TargetDirectory | Role::AdmissionDirectory => {
                    let range = if i == 2 {
                        *row.target.as_bytes()
                    } else {
                        *row.admission.as_bytes()
                    };
                    let bucket = paths.paths[i - 1];
                    let prior = role
                        .index(self, key, row)?
                        .lookup_value(path.old, range, |id| self.indexed_page(id, files))?
                        .map(directory)
                        .transpose()?;
                    if prior.map(|value| value.root) != bucket.old
                        || (i == 2
                            && prior.is_some_and(|value| value.has_create)
                                != paths.target_had_create)
                    {
                        return Err(refused());
                    }
                    (
                        prior.map(PrivateIndexValueData::SharedArchiveDirectory),
                        replacement(
                            range,
                            bucket.next,
                            i == 2 && (paths.target_had_create || is_create),
                        ),
                    )
                }
            };
            let old_refs = role.index(self, key, row)?.verify_value(
                path.old,
                path.next,
                expected,
                value,
                &wal.outputs[b..b + path.outputs],
                |id| self.indexed_page(id, files),
            )?;
            if !old_refs
                .iter()
                .copied()
                .eq(wal.original[a..a + path.original]
                    .iter()
                    .map(|(node, _)| *node))
            {
                return Err(refused());
            }
            a += path.original;
            b += path.outputs;
        }
        Ok(())
    }

    /// Reprove both exact secondary links without requiring them for an
    /// independent canonical point read. Complete save/GC always calls this.
    pub(super) fn require_range_links(
        &self,
        key: &[u8; 32],
        head: codec::Head,
        row: SharedArchiveIndexValueData,
        expected: Option<(&Paths, bool)>,
        files: &mut Vec<HeldIndexFile>,
    ) -> Result<bool, AppError> {
        let Some(roots) = head.ranges else {
            return Ok(true);
        };
        let mut has_create = false;
        for (dir_role, bucket_role, root, range) in [
            (
                Role::TargetDirectory,
                Role::TargetBucket,
                roots.targets,
                *row.target.as_bytes(),
            ),
            (
                Role::AdmissionDirectory,
                Role::AdmissionBucket,
                roots.admissions,
                *row.admission.as_bytes(),
            ),
        ] {
            let value = dir_role
                .index(self, key, row)?
                .lookup_value(root, range, |id| self.indexed_page(id, files))?
                .map(directory)
                .transpose()?
                .ok_or_else(refused)?;
            require_root(value.root, head.count)?;
            if dir_role == Role::TargetDirectory {
                has_create = value.has_create;
            }
            if let Some((paths, is_create)) = expected {
                let i = if dir_role == Role::TargetDirectory {
                    1
                } else {
                    3
                };
                if value.root != paths.paths[i].next
                    || (i == 1 && value.has_create != (paths.target_had_create || is_create))
                {
                    return Err(refused());
                }
            }
            if bucket_role
                .index(self, key, row)?
                .lookup_value(Some(value.root), *row.action.as_bytes(), |id| {
                    self.indexed_page(id, files)
                })?
                .map(shared)
                .transpose()?
                != Some(row)
            {
                return Err(refused());
            }
        }
        Ok(has_create)
    }

    pub(super) fn range_old_page_index(
        &self,
        key: &[u8; 32],
        wal: &codec::Wal<'_>,
        row: SharedArchiveIndexValueData,
        offset: usize,
    ) -> Result<(index::ActionIndex, NodeRefData, usize), AppError> {
        let paths = wal.paths.as_ref().ok_or_else(refused)?;
        let mut start = 0;
        for (role, path) in Role::ALL.into_iter().zip(paths.paths) {
            if offset < start + path.original {
                return Ok((role.index(self, key, row)?, path.next, offset - start));
            }
            start += path.original;
        }
        Err(refused())
    }
}

/// Narrowing DATA only. No Admission or target label grants authority.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(in crate::store) enum IndexedRangeQuery {
    CreateTargets,
    Target(ActionId),
    #[cfg(test)]
    Admission(OwnerFactId),
}
catcoms_rt::redacted_debug! { IndexedRangeQuery; }
pub(in crate::store) type IndexedRangePage = IndexedActionPage;
impl IndexedRangeQuery {
    pub(super) fn matches(self, row: SharedArchiveIndexValueData) -> bool {
        match self {
            Self::CreateTargets => row.action == row.target,
            Self::Target(target) => row.target == target,
            #[cfg(test)]
            Self::Admission(admission) => row.admission == admission,
        }
    }
}
impl SharedHistoryDisk {
    pub(super) fn indexed_range_index(
        &self,
        key: &[u8; 32],
        query: IndexedRangeQuery,
    ) -> Result<index::ActionIndex, AppError> {
        let (role, range) = match query {
            IndexedRangeQuery::CreateTargets => (Role::TargetDirectory, [0; 32]),
            IndexedRangeQuery::Target(id) => (Role::TargetBucket, *id.as_bytes()),
            #[cfg(test)]
            IndexedRangeQuery::Admission(id) => (Role::AdmissionBucket, *id.as_bytes()),
        };
        Ok(index::ActionIndex::for_range(
            key,
            self.indexed_layout()?,
            self.scope,
            role,
            range,
        ))
    }
    pub(super) fn indexed_range_root(
        &self,
        key: &[u8; 32],
        head: codec::Head,
        query: IndexedRangeQuery,
        files: &mut Vec<HeldIndexFile>,
    ) -> Result<Option<NodeRefData>, AppError> {
        let roots = head.ranges.ok_or_else(refused)?;
        let (role, root, range) = match query {
            IndexedRangeQuery::CreateTargets => return Ok(roots.targets),
            IndexedRangeQuery::Target(id) => (Role::TargetDirectory, roots.targets, *id.as_bytes()),
            #[cfg(test)]
            IndexedRangeQuery::Admission(id) => {
                (Role::AdmissionDirectory, roots.admissions, *id.as_bytes())
            }
        };
        let index =
            index::ActionIndex::for_range(key, self.indexed_layout()?, self.scope, role, [0; 32]);
        let found = index
            .lookup_value(root, range, |id| self.indexed_page(id, files))?
            .map(directory)
            .transpose()?;
        if let Some(value) = found {
            require_root(value.root, head.count)?;
        }
        Ok(found.map(|value| value.root))
    }
    /// The old whole-result interface remains capped, but its v2 execution
    /// now visits only the selected target/directory range. No archive-wide
    /// locator catalogue is built as a prerequisite for a narrow query.
    pub(super) fn indexed_range_actions(
        &self,
        key: &[u8; 32],
        query: IndexedRangeQuery,
        session: &VaultSessionGuard,
    ) -> Result<Vec<ActionId>, AppError> {
        let mut ids = Vec::with_capacity(self.quota.records);
        let mut page = self
            .indexed_range_page(
                key,
                None,
                query,
                session,
                self.pool
                    .try_reserve_classified(INDEXED_ACTION_PAGE_WORK_FEE, || {
                        AppError::ChatV2ArchiveBusy
                    })?,
            )
            .map_err(page_error)?;
        loop {
            if ids
                .len()
                .checked_add(page.rows_data().len())
                .is_none_or(|n| n > self.quota.records)
            {
                return Err(refused());
            }
            ids.extend(page.rows_data().iter().map(|row| row.action));
            if !page.has_more_data() {
                break;
            }
            page = self
                .indexed_range_page(
                    key,
                    Some(&page),
                    query,
                    session,
                    self.pool
                        .try_reserve_classified(INDEXED_ACTION_PAGE_WORK_FEE, || {
                            AppError::ChatV2ArchiveBusy
                        })?,
                )
                .map_err(page_error)?;
        }
        page.require_current_data(session).map_err(page_error)?;
        Ok(ids)
    }
}
