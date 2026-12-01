//! Retained exact originals for a native joined-registry transaction.
use super::*;
use std::sync::Arc;

type BorrowedFile<'a> = (&'a File, &'a [u8]);
const FILES: usize = 5;
fn names() -> [&'static str; FILES] {
    [
        critical_namespaces::Slot::Current.name(),
        INDEX_NAME,
        PENDING_NAME,
        welcome::ENTRY,
        welcome::OUTCOME,
    ]
}

pub(in crate::store) struct JoinedRegistrationDependency {
    files: [OpenedArchiveObject; FILES],
    directory: GovernanceDirectoryCapture,
    mount: Arc<()>,
    data: NativeTextJoinedRegistrationData,
    indexed_join: Option<Arc<indexed_join::IndexedJoinStage>>,
    reading: std::sync::Mutex<()>,
    _lease: catcoms_storage::VaultPhysicalWorkLease,
    _fee: CatalogReadReservation,
}

impl JoinedRegistrationDependency {
    fn capture(
        store: &ServerStore,
        data: NativeTextJoinedRegistrationData,
        expected_directory: &GovernanceDirectoryCapture,
        original: [BorrowedFile<'_>; FILES],
    ) -> Result<Arc<Self>, AppError> {
        let bytes = registration_fee_bytes(original.map(|(_, bytes)| bytes.len()))?;
        let fee = Self::reserve_capture(store, bytes)?;
        Self::capture_prepaid(store, data, expected_directory, original, fee)
    }

    fn reserve_capture(
        store: &ServerStore,
        bytes: usize,
    ) -> Result<CatalogReadReservation, AppError> {
        let policy = store.governance_layout_policy.as_ref().ok_or_else(denied)?;
        policy.current.archive.pending.pool.try_reserve(bytes)
    }

    fn capture_prepaid(
        store: &ServerStore,
        data: NativeTextJoinedRegistrationData,
        expected_directory: &GovernanceDirectoryCapture,
        original: [BorrowedFile<'_>; FILES],
        fee: CatalogReadReservation,
    ) -> Result<Arc<Self>, AppError> {
        Self::capture_prepaid_with_indexed_join(
            store,
            data,
            expected_directory,
            original,
            fee,
            None,
        )
    }

    fn capture_prepaid_with_indexed_join(
        store: &ServerStore,
        data: NativeTextJoinedRegistrationData,
        expected_directory: &GovernanceDirectoryCapture,
        original: [BorrowedFile<'_>; FILES],
        fee: CatalogReadReservation,
        indexed_join: Option<Arc<indexed_join::IndexedJoinStage>>,
    ) -> Result<Arc<Self>, AppError> {
        let candidate =
            Self::open_candidate(store, data, expected_directory, original, fee, indexed_join)?;
        candidate.require(store)?;
        Ok(Arc::new(candidate))
    }

    /// Capture independent readers of the expected objects. The caller must
    /// still check the live names and stage state with `require` before using
    /// this as a registration dependency.
    fn open_candidate(
        store: &ServerStore,
        data: NativeTextJoinedRegistrationData,
        expected_directory: &GovernanceDirectoryCapture,
        original: [BorrowedFile<'_>; FILES],
        fee: CatalogReadReservation,
        indexed_join: Option<Arc<indexed_join::IndexedJoinStage>>,
    ) -> Result<Self, AppError> {
        let policy = store.governance_layout_policy.as_ref().ok_or_else(denied)?;
        let bytes = registration_fee_bytes(original.map(|(_, raw)| raw.len()))?;
        fee.validate(&policy.current.archive.pending.pool, bytes)?;
        let directory = capture_directory(store)?;
        if directory.identity != expected_directory.identity {
            return Err(denied());
        }
        let mut files = Vec::with_capacity(FILES);
        for ((file, expected), name) in original.into_iter().zip(names()) {
            let path = fixed(store, false, name)?;
            let identity = session_id(file).map_err(io)?;
            let held = read(&path, expected.len())?.ok_or_else(denied)?;
            if session_id(&held.0).map_err(io)? != identity || held.1.as_slice() != expected {
                return Err(denied());
            }
            files.push(held);
        }
        Ok(Self {
            files: files.try_into().map_err(|_| denied())?,
            directory,
            mount: store.registry_mount(),
            data,
            indexed_join,
            reading: std::sync::Mutex::new(()),
            _lease: store._session.retain_for_physical_work(),
            _fee: fee,
        })
    }

    pub(in crate::store) fn data(&self) -> NativeTextJoinedRegistrationData {
        self.data
    }

    /// Used inside native selection barriers. Never acquires a Root, native
    /// index, governance or joined-pin writer to prove these same files.
    pub(in crate::store) fn require(&self, store: &ServerStore) -> Result<(), AppError> {
        let _reading = self.reading.try_lock().map_err(|_| denied())?;
        if !Arc::ptr_eq(&self.mount, &store.registry_mount()) {
            return Err(denied());
        }
        validate_directory(store, &self.directory)?;
        absent(&fixed(store, false, INDEX_STAGE)?)?;
        absent(&fixed(store, false, governance::GOVERNANCE_SEED)?)?;
        if let Some(pair) = &self.indexed_join {
            pair.require(store)?;
        } else {
            absent(&fixed(
                store,
                false,
                critical_namespaces::Slot::Stage.name(),
            )?)?;
        }
        for (position, ((file, bytes), name)) in self.files.iter().zip(names()).enumerate() {
            if position == 0 && self.indexed_join.is_some() {
                continue;
            }
            exact_held(
                &fixed(store, false, name)?,
                file,
                session_id(file).map_err(io)?,
                bytes,
            )?;
        }
        validate_directory(store, &self.directory)
    }

    /// Only the original native cold observation uses the preselection loan.
    /// Final publication must see its explicit COMMON transition, not merely
    /// a transient absence of Stage or another equal Current.
    pub(in crate::store) fn require_finished_cold(
        &self,
        store: &ServerStore,
    ) -> Result<(), AppError> {
        if let Some(pair) = &self.indexed_join {
            pair.require_selected(store)?;
        }
        self.require(store)
    }

    fn review_catalog_candidate(
        &self,
        store: &ServerStore,
        original: &OpenedArchiveObject,
        current: &OpenedArchiveObject,
        fee: CatalogReadReservation,
    ) -> Result<Self, AppError> {
        let _reading = self.reading.try_lock().map_err(|_| denied())?;
        if self.indexed_join.is_some() {
            return Err(denied());
        }
        let [previous, index, pending, welcome, outcome] = &self.files;
        require_same_registration_file(previous, (&original.0, &original.1))?;
        if !Arc::ptr_eq(&self.mount, &store.registry_mount()) {
            return Err(denied());
        }
        // Keep the four exact source objects and their original file
        // identities. Only the typed ID12 writer can provide the new Current.
        // The final check runs under the catalog, index and receiver locks.
        Self::open_candidate(
            store,
            self.data,
            &self.directory,
            [
                (&current.0, &current.1),
                (&index.0, &index.1),
                (&pending.0, &pending.1),
                (&welcome.0, &welcome.1),
                (&outcome.0, &outcome.1),
            ],
            fee,
            None,
        )
    }

    /// Under the joined index guard, bind its independently held copies to
    /// precisely the objects the registration's final named read will check.
    fn require_index_originals(&self, index: &SelectedPinIndex) -> Result<(), AppError> {
        let [_, held_index, held_pending, held_entry, held_outcome] = &self.files;
        let pending = index.pending.as_ref().ok_or_else(denied)?;
        require_same_registration_file(held_index, (&index.selected.0, &index.selected.1))?;
        require_same_registration_file(held_pending, (&pending.original.0, &pending.original.1))?;
        // Fresh warm Welcome custody belongs to JoinedPendingIo. The index
        // also holds Welcome files when it was opened with a complete pair.
        if let Some(welcome) = &pending.welcome {
            let (entry, outcome) = welcome.registration_files()?;
            require_same_registration_file(held_entry, entry)?;
            require_same_registration_file(held_outcome, outcome)?;
        }
        Ok(())
    }
}

fn registration_fee_bytes(lengths: [usize; FILES]) -> Result<usize, AppError> {
    lengths
        .into_iter()
        .try_fold(32 * 1024usize, |total, bytes| {
            total.checked_add(bytes).ok_or_else(denied)
        })
}

fn require_same_registration_file(
    held: &OpenedArchiveObject,
    expected: BorrowedFile<'_>,
) -> Result<(), AppError> {
    if held.1.as_slice() != expected.1
        || session_id(&held.0).map_err(io)? != session_id(expected.0).map_err(io)?
    {
        return Err(denied());
    }
    Ok(())
}

impl JoinedPendingIo {
    /// This exact mounted join admitted a review declaration whose physical
    /// outcome the warm owner could not adopt. A retry must reopen it cold.
    pub(in crate::store) fn require_warm_review_catalog(&self) -> Result<(), AppError> {
        if self.review_reopen_required {
            return Err(AppError::ChatV2JoinReviewReopen);
        }
        Ok(())
    }

    /// Install the exact first review receiver while the original warm join
    /// still owns the metadata and no native row selection has been issued.
    pub(in crate::store) fn select_warm_review_receiver(
        &mut self,
        store: &ServerStore,
        original: &mut Arc<JoinedRegistrationDependency>,
        before_write: impl FnOnce() -> Result<(), AppError>,
        rng: &mut dyn catcoms_rt::CryptoRngCore,
    ) -> Result<bool, AppError> {
        self.require_warm_review_catalog()?;
        original.require(store)?;
        if self.warm_registration_data(store)? != original.data() || store.has_rejoin_evidence()? {
            return Err(denied());
        }
        let original_frame = *blake3::hash(&self.catalog.1).as_bytes();
        let mut admitted = false;
        let result = (|| {
            let mut funding = None;
            #[cfg(feature = "native-chat-test-hooks")]
            let cover_start = catcoms_rt::Clock::monotonic_ms(&catcoms_rt::SystemClock);
            let covered = store.cover_warm_review_receiver(
                &self.catalog,
                |candidate_bytes| {
                    let catalog = store
                        .pending_join_catalog
                        .try_lock()
                        .map_err(|_| denied())?;
                    require_idle_catalog(catalog.as_ref().ok_or_else(denied)?, original_frame)?;
                    drop(catalog);
                    let mut lengths = original.files.each_ref().map(|(_, raw)| raw.len());
                    lengths[0] = candidate_bytes;
                    let fee = JoinedRegistrationDependency::reserve_capture(
                        store,
                        registration_fee_bytes(lengths)?,
                    )
                    .map_err(|_| AppError::ChatV2ArchiveBusy)?;
                    let inspect = store
                        .reserve_pending_join_catalog_read()
                        .map_err(|_| AppError::ChatV2ArchiveBusy)?;
                    before_write()?;
                    funding = Some((fee, inspect));
                    admitted = true;
                    Ok(())
                },
                rng,
            );
            #[cfg(feature = "native-chat-test-hooks")]
            eprintln!(
                "Chat V2 joined selection cover review catalog at {cover_start} ms, took {} ms, ok={}",
                catcoms_rt::Clock::monotonic_ms(&catcoms_rt::SystemClock)
                    .saturating_sub(cover_start),
                covered.is_ok(),
            );
            let Some((current, receiver)) = covered? else {
                return Ok(false);
            };

            let (fee, inspect) = funding.ok_or_else(denied)?;
            #[cfg(feature = "native-chat-test-hooks")]
            let rebind_start = catcoms_rt::Clock::monotonic_ms(&catcoms_rt::SystemClock);
            // The typed writer retains the selected Current. Decode that
            // exact frame and let the registration prove it at the live name.
            let selected = store.summarize_held_pending_join_current(&current.1, &inspect)?;
            absent(&fixed(
                store,
                false,
                critical_namespaces::Slot::Stage.name(),
            )?)?;
            let catalog_mount = store.registry_mount();
            let catalog_negative = store.chat_mount.observer();
            let registration =
                Arc::new(original.review_catalog_candidate(store, &self.catalog, &current, fee)?);
            #[cfg(feature = "native-chat-test-hooks")]
            eprintln!(
                "Chat V2 joined selection capture replacement readers at {rebind_start} ms, took {} ms",
                catcoms_rt::Clock::monotonic_ms(&catcoms_rt::SystemClock)
                    .saturating_sub(rebind_start),
            );
            let mut catalog_slot = store.pending_join_catalog.lock().map_err(|_| denied())?;
            let catalog = catalog_slot.as_mut().ok_or_else(denied)?;
            let mut index_slot = store.joined_pin_index.lock().map_err(|_| denied())?;
            let index = index_slot.as_mut().ok_or_else(denied)?;
            let mut review = store.review_receive_mount.lock().map_err(|_| denied())?;
            require_idle_catalog(catalog, original_frame)?;
            if review.is_some() {
                return Err(denied());
            }
            // A join recovered before its Welcome can borrow a second held
            // Current from SelectedPinIndex. Preserve that proof's original
            // directory and require the exact same predecessor before moving it.
            let replacement = index
                .cold_catalog
                .as_ref()
                .map(|old| {
                    require_same_registration_file(
                        &old.current,
                        (&self.catalog.0, &self.catalog.1),
                    )?;
                    if old.directory.identity != self.directory.identity {
                        return Err(denied());
                    }
                    let policy = store.governance_layout_policy.as_ref().ok_or_else(denied)?;
                    old._fee
                        .validate(&policy.current.archive.pending.pool, current.1.len())?;
                    Ok((
                        current.0.try_clone().map_err(io)?,
                        Zeroizing::new(current.1.to_vec()),
                    ))
                })
                .transpose()?;
            registration.require_index_originals(index)?;
            if catalog_negative.is_cancelled()
                || !Arc::ptr_eq(&catalog_mount, &store.registry_mount())
            {
                return Err(denied());
            }
            #[cfg(test)]
            review_receive::before_warm_registration_adoption()?;
            registration.require(store)?;
            receiver.require(store)?;

            // Everything below is an infallible update of the original
            // owners under the same metadata cell. A revoked UI cannot
            // publish the row, but also cannot leave a half-installed owner.
            let retired_cold = index
                .cold_catalog
                .as_mut()
                .zip(replacement)
                .map(|(old, replacement)| std::mem::replace(&mut old.current, replacement));
            catalog.current = selected;
            let retired_current = std::mem::replace(&mut self.catalog, current);
            let retired_registration = std::mem::replace(original, registration);
            *review = Some(receiver);
            drop(review);
            drop(index_slot);
            drop(catalog_slot);
            drop((retired_cold, retired_current, retired_registration));
            Ok(true)
        })();
        self.review_reopen_required = admitted && result.is_err();
        result.map_err(|error| {
            if admitted {
                AppError::ChatV2JoinReviewReopen
            } else {
                error
            }
        })
    }

    pub(in crate::store) fn capture_registration_dependency(
        &self,
        store: &ServerStore,
    ) -> Result<Arc<JoinedRegistrationDependency>, AppError> {
        let data = self.warm_registration_data(store)?;
        let guard = store.joined_pin_index.lock().map_err(|_| denied())?;
        let index = guard.as_ref().ok_or_else(denied)?;
        let pending = self.pending.as_ref().ok_or_else(denied)?;
        let (entry, outcome) = self
            .welcome
            .as_ref()
            .ok_or_else(denied)?
            .registration_files()?;
        let proof = JoinedRegistrationDependency::capture(
            store,
            data,
            &self.directory,
            [
                (&self.catalog.0, &self.catalog.1),
                (&index.selected.0, &index.selected.1),
                (&pending.file, &self.exact),
                entry,
                outcome,
            ],
        )?;
        drop(guard);
        if self.warm_registration_data(store)? != proof.data() {
            return Err(denied());
        }
        proof.require(store)?;
        Ok(proof)
    }
}

fn require_idle_catalog(
    catalog: &critical_namespaces::pending_join::Mounted,
    original_frame: [u8; 32],
) -> Result<(), AppError> {
    if catalog.current.framed != original_frame
        || catalog.pending.is_some()
        || catalog.networks.iter().any(Option::is_some)
    {
        return Err(denied());
    }
    Ok(())
}

impl ColdJoinedSelection {
    pub(in crate::store) fn capture_registration_dependency(
        &self,
        store: &ServerStore,
    ) -> Result<Arc<JoinedRegistrationDependency>, AppError> {
        self.require(store)?;
        let pending = self.index.pending.as_ref().ok_or_else(denied)?;
        let welcome = pending.welcome.as_ref().ok_or_else(denied)?;
        let data = welcome.registration_candidate_data().ok_or_else(denied)?;
        let (request, context) = pending._pending.pending_data();
        let data = NativeTextJoinedRegistrationData::from_selection(
            request.request_bytes_data(),
            context,
            pending._pending.transport_data()?.ok_or_else(denied)?,
            data,
        )?;
        let (entry, outcome) = welcome.registration_files()?;
        let catalog = self
            .indexed_join
            .as_ref()
            .map_or((&self.current, self.bytes.as_slice()), |pair| {
                pair.original()
            });
        let files = [
            catalog,
            (&self.index.selected.0, self.index.selected.1.as_slice()),
            (&pending.original.0, pending.original.1.as_slice()),
            entry,
            outcome,
        ];
        if let Some(pair) = &self.indexed_join {
            pair.require_unselected(store)?;
        }
        let fee = JoinedRegistrationDependency::reserve_capture(
            store,
            registration_fee_bytes(files.map(|(_, b)| b.len()))?,
        )?;
        let proof = JoinedRegistrationDependency::capture_prepaid_with_indexed_join(
            store,
            data,
            &self.directory,
            files,
            fee,
            self.indexed_join.clone(),
        )?;
        self.require(store)?;
        proof.require(store)?;
        Ok(proof)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn warm_review_registration_requires_the_same_held_file_and_bytes() {
        let root = tempfile::tempdir().unwrap();
        let original = root.path().join("original");
        let foreign = root.path().join("foreign");
        let bytes = b"covered registration";
        std::fs::write(&original, bytes).unwrap();
        std::fs::write(&foreign, bytes).unwrap();
        let held = read(&original, bytes.len()).unwrap().unwrap();
        let same = File::open(original).unwrap();
        let different = File::open(foreign).unwrap();

        assert!(require_same_registration_file(&held, (&same, bytes)).is_ok());
        assert!(require_same_registration_file(&held, (&different, bytes)).is_err());
        assert!(require_same_registration_file(&held, (&same, b"different bytes")).is_err());
    }
}
