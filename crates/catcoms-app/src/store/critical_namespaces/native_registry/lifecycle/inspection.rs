//! Paid pre-cleaner version3 selection. Never pass an old tuple to a version3
//! owner merely because an attributable first claim could be removed.
use super::{admission::Handler, preparation, *};
use crate::store::persistence::governance_layout::joined::{
    ColdJoinedSelection, JoinedRegistrationDependency,
};
use crate::store::persistence::native_registry::lifecycle::upgrade::{
    index::{IndexCommitIo, IndexStageCleanup},
    FirstTornIo, UpgradeInventory, UpgradeIo,
};
use crate::store::persistence::native_registry::network::NetworkDependency;
use crate::store::ServerStore;
use std::sync::Arc;
use zeroize::Zeroizing;

/// Continuously held across the COMMON Current/JOIN opener, not a cached ready
/// flag. The finite lease preserves OS exclusion if opening later fails and
/// drops its Store before the evidence's last handler clone retires.
pub(super) struct Observation {
    evidence: Evidence,
    networks: Vec<Arc<NetworkDependency>>,
    joined: Option<std::sync::Arc<JoinedRegistrationDependency>>,
    _session: catcoms_storage::VaultPhysicalWorkLease,
}
enum Evidence {
    Selected {
        inventory: Box<UpgradeInventory>,
        catalog: preparation::VerifiedColdCatalog,
    },
    Repaired {
        io: Box<UpgradeIo>,
        output: Box<preparation::Output>,
    },
    IndexCommitted {
        io: Box<IndexCommitIo>,
        frame: Zeroizing<Vec<u8>>,
    },
    IndexCleaned {
        io: Box<IndexStageCleanup>,
    },
}

impl Handler {
    /// The explicit indexed cold opener is about to let COMMON select its
    /// authenticated ordinary JOIN Stage. Borrow the SAME native observation
    /// before that write; a final post-rename refusal alone would be too late
    /// to preserve the original Current when an input changed during opening.
    fn require_before_indexed_join_selection(&self, store: &ServerStore) -> Result<(), AppError> {
        self.require()?;
        let slot = self.cold.try_lock().map_err(|_| refused())?;
        let observed = slot.as_ref().ok_or_else(refused)?;
        let Evidence::Selected { inventory, catalog } = &observed.evidence else {
            return Err(refused());
        };
        catalog.require_inventory(inventory)?;
        inventory.require(store)?;
        for network in &observed.networks {
            network.require(store)?;
        }
        if let Some(joined) = &observed.joined {
            joined.require(store)?;
        }
        inventory.require(store)
    }

    pub(in crate::store) fn inspect_storage(
        &self,
        store: &ServerStore,
        joined: Option<&ColdJoinedSelection>,
    ) -> Result<(), AppError> {
        self.require()?;
        let inventory = UpgradeInventory::capture(store, self.debit(), self.pool())?;
        let layout = inventory.authenticate_expected(store)?;
        let expected = super::super::capability::NativeCapabilityData::for_current_data(
            layout,
            &layout.encode_data()?,
        )?;
        let rejoin = if self.accepts_linked_review_replay() {
            true
        } else if self.accepts_rejoin_startup() {
            let key = Zeroizing::new(store.keys.db_key()?);
            super::super::super::rejoin_namespace::has_rejoin_descriptor(
                &key,
                inventory.catalog(),
                &expected.vault,
            )?
        } else {
            false
        };
        if rejoin
            && (inventory.seed().is_some()
                || inventory.catalog_stage().is_some()
                || inventory.index_stage().is_some()
                || inventory.has_upgrade_outputs())
        {
            return Err(refused());
        }
        if let Some(raw) = inventory.seed() {
            let key = Zeroizing::new(store.keys.db_key()?);
            match preparation::Output::decode_seed(&key, expected, raw) {
                Ok(output) => {
                    let mut io = UpgradeIo::recover(store, inventory, &output.bytes())?;
                    io.advance_upgrade(store, &output.bytes())?;
                    io.require_complete(store, &output.bytes())?;
                    return self.retain_observation(Observation {
                        evidence: Evidence::Repaired {
                            io: Box::new(io),
                            output: Box::new(output),
                        },
                        networks: Vec::new(),
                        joined: None,
                        _session: store._session.retain_for_physical_work(),
                    });
                }
                Err(preparation::SeedReadError::Unauthenticated(_)) if raw.len() >= 40 => {}
                Err(_) if raw.len() < 40 => {}
                // Authenticated malformed/future syntax is not disposable.
                Err(_) => return Err(refused()),
            }
            let proof = preparation::first_torn::verify(store, &inventory)?;
            let mut cleanup = FirstTornIo::prepare(store, inventory, proof)?;
            cleanup.run(store)?;
            // Successful cleanup still selected the original version2. Refuse
            // this strict3 open; a later explicit2 opener can recover its JOIN.
            return Err(refused());
        }
        let (selected, _) = preparation::decode_selected_data(store, &inventory)?;
        let joined_dependency = if super::joined::has_native_row(&selected) {
            if !self.uses_joined_pin_layout() {
                return Err(refused());
            }
            let dependency = joined
                .ok_or_else(refused)?
                .capture_registration_dependency(store)?;
            super::joined::require_original(&selected, dependency.data())?;
            Some(dependency)
        } else {
            None
        };
        let mut networks = super::network::capture_selected(store, &selected, self)?;
        drop(selected);
        if inventory.index_stage().is_some() {
            // Normal3 WAL is mutually exclusive with JOIN/upgrade debt. Keep
            // THIS inventory through effect and final exposure, never recapture
            // equal-looking objects after repair or drop its required Stage.
            let proof = super::wal::classify(store, &inventory, joined)?;
            let evidence = if proof.decision().is_commit() {
                networks.extend(proof.retained_network());
                let frame = Zeroizing::new(inventory.index_stage().ok_or_else(refused)?.to_vec());
                let mut io = IndexCommitIo::recover(store, inventory, proof, &frame)?;
                io.commit(store, &frame)?;
                io.require_complete(store, &frame)?;
                Evidence::IndexCommitted {
                    io: Box::new(io),
                    frame,
                }
            } else {
                let mut io = IndexStageCleanup::prepare(store, inventory, proof)?;
                io.run(store)?;
                io.require_complete(store)?;
                Evidence::IndexCleaned { io: Box::new(io) }
            };
            return self.retain_observation(Observation {
                evidence,
                networks,
                joined: joined_dependency,
                _session: store._session.retain_for_physical_work(),
            });
        }
        let catalog = require_selected(store, &inventory)?;
        self.retain_observation(Observation {
            evidence: Evidence::Selected {
                inventory: Box::new(inventory),
                catalog,
            },
            networks,
            joined: joined_dependency,
            _session: store._session.retain_for_physical_work(),
        })
    }

    fn retain_observation(&self, observation: Observation) -> Result<(), AppError> {
        let mut slot = self.cold.try_lock().map_err(|_| refused())?;
        if slot.is_some() {
            return Err(refused());
        }
        *slot = Some(observation);
        drop(slot);
        #[cfg(test)]
        super::super::operational::upgrade_source::owning::observe_edge(
            super::super::operational::upgrade_source::owning::Edge::AfterInspection,
        );
        Ok(())
    }

    /// Consume the original inspection only after the common opener completes.
    /// Never replace it with a fresh capture that could adopt equal new files.
    pub(in crate::store::critical_namespaces::native_registry) fn finish_cold(
        &self,
        store: &ServerStore,
    ) -> Result<Vec<Arc<NetworkDependency>>, AppError> {
        let mut observation = {
            self.cold
                .try_lock()
                .map_err(|_| refused())?
                .take()
                .ok_or_else(refused)?
        };
        (|| {
            for network in &observation.networks {
                network.require(store)?;
            }
            if let Some(joined) = &observation.joined {
                joined.require_finished_cold(store)?;
            }
            match &observation.evidence {
                Evidence::Selected { inventory, catalog } => {
                    inventory.require_after_join(store, catalog)
                }
                Evidence::Repaired { io, output } => io.require_complete(store, &output.bytes()),
                Evidence::IndexCommitted { io, frame } => io.require_complete(store, frame),
                Evidence::IndexCleaned { io } => io.require_complete(store),
            }
        })()?;
        let networks = std::mem::take(&mut observation.networks);
        drop(observation); // No cell/catalog/Current guard; files then session.
        Ok(networks)
    }
}

impl ServerStore {
    pub(in crate::store) fn require_original_indexed_join_native(&self) -> Result<(), AppError> {
        let Some(super::super::preparation::NativeRegistryHandler::GovernanceOpening(handler)) =
            self.current_layout_policy
                .as_ref()
                .and_then(|policy| policy.native_registry.as_ref())
        else {
            return Err(refused());
        };
        if handler.indexed_history_format().is_none() {
            return Err(refused());
        }
        handler.require_before_indexed_join_selection(self)
    }
}

fn require_selected(
    store: &ServerStore,
    inventory: &UpgradeInventory,
) -> Result<preparation::VerifiedColdCatalog, AppError> {
    if inventory.seed().is_some()
        || inventory.has_upgrade_outputs()
        || inventory.index_stage().is_some()
    {
        // Normal3 Stage is handled only by the dedicated branch above. Never
        // reuse the smaller version2 decoder/cleanup classifications here.
        return Err(refused());
    }
    let (_, catalog) = preparation::authenticate_selected(store, inventory)?;
    inventory.require(store)?;
    Ok(catalog)
}
