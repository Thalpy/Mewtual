//! One owned warm startup chain and a joined-aware cold opener. A resumed
//! native join uses its exact covered request or its completed Welcome.
use super::*;
use catcoms_app::store::{
    ArchiveBootstrapCatalogPolicy, CanonicalFilenameInventoryPolicy, CriticalCatalogReadPool,
    NativeIndexPolicy, NativeIndexStore, NativeIndexUpgrade, NativeRegistryInstallation,
    NativeRegistryPolicy, NativeRegistryStore, NativeTextGovernanceUpgrade,
    NativeTextJoinedRecovery, NativeTextJoinedStorage, NativeTextJoinedVaultUpgrade,
    NativeTextVaultUpgrade, V2CurrentLayoutPolicy, V2MemberOutboxPolicy,
};

pub(super) enum Bootstrap {
    Fresh,
    Existing,
    Installing(Box<NativeRegistryInstallation>),
    Registry(NativeRegistryStore),
    Upgrading2(Box<NativeIndexUpgrade>),
    Index2(NativeIndexStore),
    Upgrading3(Box<NativeTextVaultUpgrade>),
    Governing(Box<NativeTextGovernanceUpgrade>),
    Joining(Box<NativeTextJoinedVaultUpgrade>),
    Ready(StartupReady),
    Mounted,
    /// This process lost its original warm continuation during preparation.
    Failed,
}

// Only one ready bundle exists in the startup plan. Keep its size bounded
// without allocating a second container on every ordinary vault open.
const _: () = assert!(size_of::<StartupReady>() <= NativeUiInvocationBudget::metadata_bytes());
#[expect(
    clippy::large_enum_variant,
    reason = "the active vault is the common startup path"
)]
pub(super) enum StartupReady {
    Active(super::sources::ReadyBundle),
    Retired(super::sources::ReadyRetired),
}

pub(super) type Atoms = (
    (Arc<AtomicU64>, Arc<AtomicU64>, Arc<AtomicBool>),
    (Arc<AtomicU64>, Arc<AtomicBool>),
);
pub(super) struct NativeRowBudget {
    budget: NativeUiInvocationBudget,
    instance: u64,
    #[cfg(test)]
    review_layout_fixture: ReviewLayoutFixture,
}
impl NativeRowBudget {
    pub(super) async fn capture(state: &AppState) -> Self {
        Self {
            budget: state.servers.lock().await.native_budget(),
            instance: state.next_server_instance.fetch_add(1, Ordering::Relaxed),
            #[cfg(test)]
            review_layout_fixture: *state.native_text.review_layout_fixture.lock().unwrap(),
        }
    }
}
const FAILED: &str = "Vault startup did not complete. Its files have been kept.";
/// Reached only after the secret authenticated the selected index. Do not
/// suggest another secret, and do not claim that this build can recover it.
pub(super) const CREATION_INTERRUPTED: &str = "Your vault secret is correct, but creating a server in this vault was interrupted before it finished. This version cannot open the vault again yet. Its files were left in place.";

pub(super) fn current_policy() -> Result<V2CurrentLayoutPolicy, catcoms_app::AppError> {
    // Independent logical accounts, not allocated heaps or available disk.
    // Execution configuration is needed by the subsequent actual founder path;
    // DATA grammar alone must never be mistaken for permission to execute it.
    V2CurrentLayoutPolicy::new(
        ArchiveBootstrapCatalogPolicy::new(
            CriticalCatalogReadPool::new(1024 * 1024 * 1024)?,
            1024 * 1024 * 1024,
        )?
        .with_bootstrap_source_data_read()
        .with_checkpoint_join_execution(2, 10_000)?,
        CanonicalFilenameInventoryPolicy::new(16, 144 * 1024 * 1024 + 1064)?,
        1024 * 1024 * 1024,
    )?
    .with_member_outbox(member_outbox_policy()?)
}

/// The queue limits come from the store, never from literals here. A copy in this file once
/// kept shipping half of the documented backlog after the store had raised it.
fn member_outbox_policy() -> Result<V2MemberOutboxPolicy, catcoms_app::AppError> {
    V2MemberOutboxPolicy::with_default_quota(
        CriticalCatalogReadPool::new(64 * 1024 * 1024)?,
        super::super::server_table::NATIVE_ROWS,
        1024 * 1024 * 1024,
    )
}

#[cfg(test)]
#[test]
fn shipped_outbox_keeps_the_documented_offline_backlog() {
    // docs/MESSAGE-FLOW.md and docs/HANDOVER.md promise this number to users.
    assert_eq!(member_outbox_policy().unwrap().max_pending(), 512);
    current_policy().expect("the shipped policy funds every native row");
}

impl Bootstrap {
    pub(super) fn advance(
        &mut self,
        directory: &Path,
        secret: &[u8],
        (atoms, retired_atoms): Atoms,
        budget: NativeUiInvocationBudget,
        source_policy: catcoms_app::store::NativeTextSourcePolicy,
        row: NativeRowBudget,
    ) -> Result<(), String> {
        if secret.is_empty() || secret.len() > MAX_SECRET {
            return Err("Enter a valid vault secret.".into());
        }
        let mut rng = OsCryptoRng;
        loop {
            // Before any potentially unwinding work, the slot is terminal. No
            // error/panic may turn a partially written vault back into Fresh.
            let phase = std::mem::replace(self, Self::Failed);
            match phase {
                Self::Fresh => {
                    if let Some(parent) = directory.parent() {
                        std::fs::create_dir_all(parent).map_err(|_| FAILED)?;
                    }
                    match std::fs::create_dir(directory) {
                        Ok(()) => {}
                        Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {
                            *self = Self::Existing;
                            continue;
                        }
                        Err(_) => return Err(FAILED.into()),
                    }
                    let current = current_policy().map_err(|_| FAILED)?;
                    let policy = NativeRegistryPolicy::new(
                        CriticalCatalogReadPool::new(NativeRegistryPolicy::required_capacity())
                            .map_err(|_| FAILED)?,
                        NativeRegistryPolicy::required_persistent_capacity(),
                    )
                    .map_err(|_| FAILED)?;
                    // The Root constructor retains the same physical session,
                    // keys and lower lineage through all namespace declarations.
                    // A failure before its owning plan exists remains terminal.
                    let original = NativeRegistryInstallation::prepare_fresh(
                        directory, secret, &mut rng, current, policy,
                    )
                    .map_err(|_| FAILED)?;
                    *self = Self::Installing(Box::new(original));
                }
                Self::Existing => {
                    let result = (|| {
                        const EXISTING: &str = "Could not unlock the existing Chat V2 vault.";
                        let open = |rng: &mut OsCryptoRng| {
                            let current = current_policy().map_err(|_| FAILED)?;
                            #[cfg(test)]
                            if row.review_layout_fixture == ReviewLayoutFixture::LinkedRejoin {
                                return NativeTextJoinedStorage::open_for_linked_rejoin_review(
                                    directory, secret, rng, current,
                                )
                                .map_err(|_| EXISTING);
                            }
                            NativeTextJoinedStorage::open_for_native_startup(
                                directory, secret, rng, current,
                            )
                            .map_err(|error| match error {
                                catcoms_app::AppError::ChatV2LocalDeparture =>
                                    "You left this conversation on this device. Its saved chat history is still here.",
                                _ => EXISTING,
                            })
                        };
                        let mut storage = open(&mut rng)?;
                        // A founder can need two successive declarations.
                        // A joined vault needs at most its recipient journal.
                        for _ in 0..2 {
                            #[cfg(test)]
                            if row.review_layout_fixture != ReviewLayoutFixture::Normal {
                                break;
                            }
                            let changed = storage
                                .select_review_storage_before_founder_startup(&mut rng)
                                .map_err(|_| EXISTING)?
                                || storage
                                    .select_review_storage_before_joined_startup(&mut rng)
                                    .map_err(|_| EXISTING)?;
                            if !changed {
                                break;
                            }
                            // The write used the original exclusive vault
                            // mount. Transfer no source when replacing it.
                            drop(storage);
                            storage = open(&mut rng)?;
                        }
                        match storage.row_count_data().map_err(|_| EXISTING)? {
                            0 => {
                                let vault = storage
                                    .into_native_vault_without_registered_row(atoms, budget)
                                    .map_err(|_| EXISTING)?;
                                super::sources::ReadyBundle::new(vault, &source_policy)
                                    .map(StartupReady::Active)
                            }
                            1 => {
                                let (_owner, signal) = tokio::sync::watch::channel(false);
                                let negative = catcoms_rt::RequestCancellation::new(signal, None);
                                if storage
                                    .recovered_join_registration_data()
                                    .map_err(|_| EXISTING)?
                                    .is_none()
                                {
                                    let founder = storage.prepare_recovered_founder().map_err(
                                        |(_, error)| match error {
                                            catcoms_app::AppError::ChatV2FounderCreationInterrupted => {
                                                CREATION_INTERRUPTED
                                            }
                                            _ => EXISTING,
                                        },
                                    )?;
                                    let name = founder.registration_data().1.to_owned();
                                    let display =
                                        founder.display_name_data().map_err(|_| EXISTING)?;
                                    let (vault, sources, selection, authentication) = founder
                                        .into_recovered_native_sources(
                                            atoms,
                                            budget,
                                            &source_policy,
                                            secret,
                                            catcoms_app::store::NativeTextCreationInputs::new(
                                                rng,
                                                OsCryptoRng,
                                                Box::new(SystemClock),
                                            ),
                                            &negative,
                                        )
                                        .map_err(|_| EXISTING)?;
                                    return super::sources::ReadyBundle::recovered_founder(
                                        vault,
                                        sources,
                                        selection,
                                        authentication,
                                        (&name, &display),
                                        &row.budget,
                                        row.instance,
                                    )
                                    .map(StartupReady::Active);
                                }
                                let recovered = storage
                                    .into_native_startup_membership(
                                        (atoms, Some(retired_atoms)),
                                        budget.clone(),
                                        &source_policy,
                                        &negative,
                                        (rng, Box::new(SystemClock)),
                                        (OsCryptoRng, Box::new(SystemClock)),
                                    )
                                    .map_err(|error| match error {
                                        catcoms_app::AppError::ChatV2MembershipRemoved => {
                                            "This device was removed from this Chat V2 server."
                                        }
                                        _ => EXISTING,
                                    })?;
                                match recovered {
                                    NativeTextJoinedRecovery::Active(vault, sources) => {
                                        super::sources::ReadyBundle::recovered(
                                            vault,
                                            sources,
                                            secret,
                                            &budget,
                                            &row.budget,
                                            row.instance,
                                        )
                                        .map(StartupReady::Active)
                                    }
                                    NativeTextJoinedRecovery::Removed(vault) => {
                                        super::sources::ReadyRetired::new(vault, secret, &budget)
                                            .map(StartupReady::Retired)
                                    }
                                }
                            }
                            _ => Err(EXISTING.into()),
                        }
                    })();
                    return match result {
                        Ok(ready) => {
                            *self = Self::Ready(ready);
                            Ok(())
                        }
                        Err(error) => {
                            *self = Self::Existing;
                            Err(error)
                        }
                    };
                }
                Self::Installing(mut original) => {
                    if original.retry().is_err() {
                        *self = Self::Installing(original);
                        return Err(FAILED.into());
                    }
                    match (*original).into_native_registry() {
                        Ok(owner) => *self = Self::Registry(owner),
                        Err(original) => {
                            *self = Self::Installing(Box::new(original));
                            return Err(FAILED.into());
                        }
                    }
                }
                Self::Registry(owner) => {
                    let policy = NativeIndexPolicy::new(
                        CriticalCatalogReadPool::new(NativeIndexPolicy::required_capacity())
                            .map_err(|_| FAILED)?,
                        NativeIndexPolicy::required_persistent_capacity(),
                    )
                    .map_err(|_| FAILED)?;
                    // This old preparation consumes its private owner on
                    // refusal. Failed remains terminal; never silently reopen.
                    *self = Self::Upgrading2(Box::new(
                        NativeIndexUpgrade::prepare(owner, policy, &mut rng).map_err(|_| FAILED)?,
                    ));
                }
                Self::Upgrading2(mut original) => {
                    if original.retry().is_err() {
                        *self = Self::Upgrading2(original);
                        return Err(FAILED.into());
                    }
                    match (*original).into_index_store() {
                        Ok(owner) => *self = Self::Index2(owner),
                        Err(original) => {
                            *self = Self::Upgrading2(Box::new(original));
                            return Err(FAILED.into());
                        }
                    }
                }
                Self::Index2(owner) => {
                    match NativeTextVaultUpgrade::prepare(
                        owner,
                        atoms.0.clone(),
                        atoms.1.clone(),
                        atoms.2.clone(),
                        budget.clone(),
                    ) {
                        Ok(original) => *self = Self::Upgrading3(Box::new(original)),
                        Err(refusal) => {
                            let (owner, _) = refusal.into_parts();
                            *self = Self::Index2(owner);
                            return Err(FAILED.into());
                        }
                    }
                }
                Self::Upgrading3(mut original) => {
                    if original.retry(&mut rng).is_err() {
                        *self = Self::Upgrading3(original);
                        return Err(FAILED.into());
                    }
                    match (*original).prepare_governance() {
                        Ok(original) => *self = Self::Governing(Box::new(original)),
                        Err(original) => {
                            *self = Self::Upgrading3(Box::new(original));
                            return Err(FAILED.into());
                        }
                    }
                }
                Self::Governing(mut original) => {
                    if let Err(_error) = original.retry(&mut rng) {
                        #[cfg(test)]
                        eprintln!("native startup refused during governed selection: {_error}");
                        *self = Self::Governing(original);
                        return Err(FAILED.into());
                    }
                    match (*original).prepare_joined_vault() {
                        Ok(original) => *self = Self::Joining(Box::new(original)),
                        Err(original) => {
                            #[cfg(test)]
                            eprintln!("native startup refused the original governed handoff");
                            *self = Self::Governing(Box::new(original));
                            return Err(FAILED.into());
                        }
                    }
                }
                Self::Joining(mut original) => {
                    if let Err(_error) = original.retry_with_shared_history(&mut rng) {
                        #[cfg(test)]
                        eprintln!("native startup refused during joined selection: {_error}");
                        *self = Self::Joining(original);
                        return Err(FAILED.into());
                    }
                    match (*original).into_vault() {
                        Ok(owner) => {
                            *self = Self::Ready(StartupReady::Active(
                                super::sources::ReadyBundle::new(owner, &source_policy)?,
                            ))
                        }
                        Err(original) => {
                            #[cfg(test)]
                            eprintln!("native startup refused the original joined handoff");
                            *self = Self::Joining(Box::new(original));
                            return Err(FAILED.into());
                        }
                    }
                }
                Self::Ready(owner) => {
                    *self = Self::Ready(owner);
                    return Ok(());
                }
                Self::Mounted => {
                    *self = Self::Mounted;
                    return Ok(());
                }
                Self::Failed => return Err(FAILED.into()),
            }
        }
    }

    pub(super) fn take_ready(&mut self) -> Option<StartupReady> {
        match std::mem::replace(self, Self::Mounted) {
            Self::Ready(owner) => Some(owner),
            other => {
                *self = other;
                None
            }
        }
    }
}
