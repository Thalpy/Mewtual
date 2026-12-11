//! Retain the exact Discovery grant across detached Studio reconstruction. The
//! closing membership turn independently selects the grant again. Egress stays
//! pending until the caller has also rechecked its original native row.
use super::workspace_files::FilePeer;
use super::*;
use crate::store::persistence::workspace_wiki::StudioQueryGrant;
use crate::store::{NativeStudioAnswer, NativeStudioInbound};

pub(in crate::store) const RESPONSE_FEE: usize =
    5 * catcoms_rt::WORKSPACE_STUDIO_RESPONSE_MAX_BYTES;

pub(in crate::store) enum StudioTurn<'a> {
    Open(&'a NativeChatMemberDependencyIncoming),
    Finish(&'a NativeStudioInbound, &'a NativeStudioAnswer),
}
impl StudioTurn<'_> {
    pub(in crate::store) fn incoming(&self) -> &NativeChatMemberDependencyIncoming {
        match self {
            Self::Open(request) => request,
            Self::Finish(original, _) => &original.request,
        }
    }
    pub(in crate::store) fn charge(&self) -> usize {
        match self {
            Self::Open(_) => RESPONSE_FEE,
            // The original fee still pays for the page and encrypted response.
            Self::Finish(..) => 1,
        }
    }
    pub(in crate::store) fn run(
        self,
        access: V2FounderMemberDependencyAccess<'_>,
        verifier: &V2GeneralPrefixVerifier,
        session: &FounderHistoryProvider,
        fee: CatalogReadReservation,
        rng: &mut impl CryptoRngCore,
    ) -> Result<FounderReceiveOutcome, Refusal> {
        let request = self.incoming();
        let (peer, wire) = request.current_data().ok_or(Refusal::Cancelled)?;
        let connection = request.observe_connection().ok_or(Refusal::Cancelled)?;
        let grant = session.approved(peer, &connection)?;
        let endpoint = access
            .peer_responder(verifier, grant.remote())
            .map_err(|_| Refusal::Stale)?;
        match self {
            Self::Open(_) => {
                let opened = Arc::new(
                    endpoint
                        .open_studio_query(wire)
                        .map_err(|_| Refusal::Stale)?,
                );
                let scope = access
                    .into_observation()
                    .constrain(session.file_scope())
                    .require_also(grant.clone());
                if scope.is_cancelled() {
                    return Err(Refusal::Cancelled);
                }
                Ok(FounderReceiveOutcome::StudioOpened(Box::new(
                    StudioQueryGrant {
                        opened,
                        grant,
                        scope,
                        fee: Arc::new(fee),
                    },
                )))
            }
            Self::Finish(original, answer) => {
                let grant: Arc<dyn FilePeer> = grant;
                if answer.scope(original.proof.scope.clone()).is_cancelled()
                    || !Arc::ptr_eq(&original.proof.grant, &grant)
                    || !Arc::ptr_eq(&original.proof.opened, &answer.0)
                {
                    return Err(Refusal::Stale);
                }
                let wire = endpoint
                    .seal_studio_response(&original.proof.opened, &answer.1, answer.bytes(), rng)
                    .map_err(|_| Refusal::Stale)?;
                Ok(FounderReceiveOutcome::StudioSealed(wire))
            }
        }
    }
}
