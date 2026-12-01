//! The only writer that may traverse an in-progress first Add. The
//! ordinary genesis reader still requires all Add journal names absent.
use super::repair::absent;
use super::*;
use catcoms_rt::RequestCancellation;

pub(in crate::store) enum ColdAddParent<'a> {
    First(&'a mut HeldColdFounderGenesis),
    Governed(&'a mut HeldColdFounderAdd),
}

impl ColdAddParent<'_> {
    pub(in crate::store) fn writer_verifier(&self) -> Result<&V2GeneralPrefixVerifier, AppError> {
        match self {
            Self::First(parent) => parent.writer_verifier(),
            Self::Governed(parent) => Ok(parent.member_parts()?.0),
        }
    }
    pub(in crate::store::persistence::v2_text) fn require_current(
        &mut self,
        store: &ServerStore,
        source: &RetainedBootstrapSourceData,
    ) -> Result<(OwnerHeaderId, u64), AppError> {
        match self {
            Self::First(parent) => parent.require_current(store, source).map(|head| (head, 0)),
            Self::Governed(parent) => parent.require_current(store, source),
        }
    }

    pub(in crate::store::persistence::v2_text) fn writer_parent_data(
        &self,
    ) -> (
        TextContextIdData,
        TextHeadIdData,
        ArchiveHeadId,
        OwnerHeaderId,
        &[u8],
    ) {
        match self {
            Self::First(parent) => {
                let files = &parent.files;
                (
                    files.context,
                    TextHeadIdData::of_data(&files.head.frame),
                    files.initial_archive,
                    files.header,
                    &files.head.frame,
                )
            }
            Self::Governed(parent) => parent.writer_parent_data(),
        }
    }

    pub(in crate::store::persistence::v2_text) fn first_archive_data(
        &self,
    ) -> Option<(&[u8], u64)> {
        match self {
            Self::First(parent) => Some((
                &parent.files.pages.archive.1.frame,
                parent.files.initial_generation,
            )),
            Self::Governed(_) => None,
        }
    }

    pub(in crate::store::persistence::v2_text) fn with_writer(
        &mut self,
        store: &ServerStore,
        source: &RetainedBootstrapSourceData,
        caller: &RequestCancellation,
        write: impl FnOnce(
            &ColdGovernedWriteScope<'_>,
            &mut dyn FnMut() -> Result<(), AppError>,
        ) -> Result<(), AppError>,
    ) -> Result<(), AppError> {
        match self {
            Self::First(parent) => parent.with_first_selection(
                store,
                source,
                caller,
                |scope, head, _, require_founder| {
                    let path = fixed_child(scope.directory_data().0, "head.bin")?;
                    let mut require = || {
                        require_founder()?;
                        require_exact_held(&path, head)
                    };
                    require()?;
                    write(scope, &mut require)
                },
            ),
            Self::Governed(parent) => {
                parent.with_cold_governed_writer(store, source, caller, write)
            }
        }
    }

    pub(in crate::store::persistence::v2_text) fn with_selection<T>(
        &mut self,
        store: &ServerStore,
        source: &RetainedBootstrapSourceData,
        caller: &RequestCancellation,
        select: impl FnOnce(
            &ColdGovernedWriteScope<'_>,
            &mut OpenedTextControl,
            &mut V2GeneralPrefixVerifier,
            &mut dyn FnMut() -> Result<(), AppError>,
        ) -> Result<T, AppError>,
    ) -> Result<T, AppError> {
        match self {
            Self::First(parent) => parent.with_first_selection(store, source, caller, select),
            Self::Governed(parent) => {
                parent.with_cold_governed_selection(store, source, caller, select)
            }
        }
    }
}

impl HeldColdFounderGenesis {
    pub(in crate::store) fn writer_verifier(&self) -> Result<&V2GeneralPrefixVerifier, AppError> {
        Ok(&self.core.as_ref().ok_or_else(refused)?.verifier)
    }

    pub(in crate::store) fn derive_first_add_selection(
        &mut self,
        sdk: &catcoms_sync::owner_v2::PreparedV2FounderRecoveredGenesis,
        source: &RetainedBootstrapSourceData,
    ) -> Result<catcoms_replication::chat::V2GeneralCandidate, AppError> {
        self.files.origin.original.require_same_original(source)?;
        let core = self.core.as_mut().ok_or_else(refused)?;
        Ok(sdk.derive_first_add_selection(&mut core.verifier, source.data())?)
    }

    fn with_first_selection<T>(
        &mut self,
        store: &ServerStore,
        source: &RetainedBootstrapSourceData,
        caller: &RequestCancellation,
        select: impl FnOnce(
            &ColdGovernedWriteScope<'_>,
            &mut OpenedTextControl,
            &mut V2GeneralPrefixVerifier,
            &mut dyn FnMut() -> Result<(), AppError>,
        ) -> Result<T, AppError>,
    ) -> Result<T, AppError> {
        self.files.origin.original.require_same_original(source)?;
        let parent = (
            self.files.context,
            TextHeadIdData::of_data(&self.files.head.frame),
        );
        let root = store.archive_bootstrap_root.lock().map_err(|_| refused())?;
        let scope = ColdGovernedWriteScope {
            store,
            source,
            root: root.as_ref().ok_or_else(refused)?,
            native: caller,
            parent,
        };
        let target = scope.directory_data().0;
        let mut require = || {
            scope.require_current(parent)?;
            self.files.origin.require_original_names(source)?;
            self.files.pages.require_named()?;
            // The paid writer checks its own base Stage by file identity.
            // All other fixed stages and all suffixed competitors are absent.
            for name in ABSENT
                .into_iter()
                .filter(|name| *name != selected_head::NAME)
            {
                absent(&fixed_child(target, name)?)?;
            }
            require_successor_stages_absent(target, parent.1)?;
            scope.require_live_cached(parent)
        };
        require()?;
        select(
            &scope,
            &mut self.files.head,
            &mut self.core.as_mut().ok_or_else(refused)?.verifier,
            &mut require,
        )
    }

    /// Rebind the exact selected archive without consuming the genesis
    /// side. Native Source reproof may still fail after this returns.
    pub(in crate::store) fn prepare_selected_first_transfer(
        &mut self,
        store: &ServerStore,
        source: &RetainedBootstrapSourceData,
        pin: [u8; 32],
        (head, installed): (TextHeadIdData, V2InstalledFounderAddData),
    ) -> Result<PreparedColdFirstTransfer<'_>, AppError> {
        let replay = self.writer_verifier()?.replay_data();
        if installed.epoch != 1
            || replay.mls_epoch_data() != 1
            || replay.header().id() != installed.header
            || replay.header().spec().state != installed.state
        {
            return Err(refused());
        }
        let mut next = HeldColdFounderAdd::capture(store, source, pin)?;
        next.require_installed_parent(source, head, installed)?;
        next.require_current(store, source)?;
        Ok(PreparedColdFirstTransfer {
            original: self,
            next,
        })
    }
}

pub(in crate::store) struct PreparedColdFirstTransfer<'a> {
    original: &'a mut HeldColdFounderGenesis,
    next: HeldColdFounderAdd,
}

impl PreparedColdFirstTransfer<'_> {
    /// Move both graphs after the caller finishes its original Source
    /// reproof. A refusal preserves the original Core.
    pub(in crate::store) fn complete<T>(
        mut self,
        take_sdk: impl FnOnce() -> Result<T, AppError>,
    ) -> Result<(HeldColdFounderAdd, T), AppError> {
        let sdk = take_sdk()?;
        self.next.core = self.original.core.take();
        Ok((self.next, sdk))
    }
}
