//! Founder-side reads of Files and Studio use the same peer protocol as a
//! joined member. A network wait never owns an MLS key or a member turn.
use super::recovery::NativeTextFounderArchivePeer as Holder;
use super::*;
use crate::store::NativeTextJoinedHistoryPage;
use catcoms_net::{NativeWorkspaceFileExchange, NativeWorkspaceStudioExchange};
use catcoms_replication::studio::catchup::StudioPageOutcome;
use catcoms_sync::owner_v2::{
    PreparedAuthorCopyRequest, PreparedWorkspaceFilePage, PreparedWorkspaceStudioPage,
    VerifiedAuthorCopy, WorkspaceFilePage, WorkspaceFileWindow, WorkspaceStudioPage,
    WorkspaceStudioPull,
};

#[derive(Clone)]
pub enum NativeWorkspaceQuery {
    AuthorCopy(ActionId, NativeTextCopyHolder),
    File(WorkspaceFileWindow),
    Studio(WorkspaceStudioPull),
}
enum Prepared {
    AuthorCopy(PreparedAuthorCopyRequest),
    File(PreparedWorkspaceFilePage),
    Studio(PreparedWorkspaceStudioPage),
}
enum Transport {
    AuthorCopy(catcoms_net::NativeChatMemberDependencyExchange),
    File(NativeWorkspaceFileExchange),
    Studio(NativeWorkspaceStudioExchange),
}
enum Contents {
    AuthorCopy(Option<VerifiedAuthorCopy>),
    File(WorkspaceFilePage),
    Studio(WorkspaceStudioPage),
}
struct Route {
    holder: Holder,
    signal: RequestCancellation,
    observed: NativeChatMemberDependencyObservation,
}
impl Route {
    fn current(&self) -> bool {
        self.holder.is_current_cached()
            && self.observed.is_current_cached()
            && !self.signal.is_cancelled()
    }
}
catcoms_rt::redacted_debug! {Route;}
#[async_trait::async_trait]
impl RequestAuthority for Route {
    fn authorized(&self) -> bool {
        self.current()
    }
    async fn revoked(&self) {
        let mut signal = self.signal.clone();
        while self.current() {
            tokio::select! {_=signal.cancelled()=>return,_=SystemClock.sleep(Duration::from_millis(50))=>{}}
        }
    }
}
/// Each continuation keeps both the original route and its own current caller.
struct PageScope {
    route: Arc<Route>,
    caller: RequestCancellation,
}
catcoms_rt::redacted_debug! {PageScope;}
#[async_trait::async_trait]
impl RequestAuthority for PageScope {
    fn authorized(&self) -> bool {
        self.route.current() && !self.caller.is_cancelled()
    }
    async fn revoked(&self) {
        let mut caller = self.caller.clone();
        tokio::select! {_=self.route.revoked()=>{},_=caller.cancelled()=>{}}
    }
}
pub struct NativeFounderWorkspaceExchange {
    route: Arc<Route>,
    active: RequestCancellation,
    prepared: Prepared,
    transport: Transport,
    fee: Arc<DependencyPayment>,
}
pub struct NativeFounderWorkspaceReply {
    route: Arc<Route>,
    active: RequestCancellation,
    prepared: Prepared,
    wire: bytes::Bytes,
    _fee: Arc<DependencyPayment>,
}
impl NativeFounderWorkspaceExchange {
    pub async fn receive(self) -> Result<NativeFounderWorkspaceReply, TransportError> {
        let signal = self.active.clone().retain_custody(self.fee.clone());
        let wire = match (self.transport, &self.prepared) {
            (Transport::AuthorCopy(tx), Prepared::AuthorCopy(p)) => {
                tx.request(p.wire_data(), signal).await?
            }
            (Transport::File(tx), Prepared::File(p)) => tx.request(p.wire_data(), signal).await?,
            (Transport::Studio(tx), Prepared::Studio(p)) => {
                tx.request(p.wire_data(), signal).await?
            }
            _ => return Err(TransportError::Cancelled),
        };
        if !self.route.current() || self.active.is_cancelled() {
            return Err(TransportError::Cancelled);
        }
        Ok(NativeFounderWorkspaceReply {
            route: self.route,
            active: self.active,
            prepared: self.prepared,
            wire,
            _fee: self.fee,
        })
    }
}
pub struct FounderWorkspacePage {
    scope: RequestCancellation,
    route: Arc<Route>,
    page: Contents,
    fee: CatalogReadReservation,
}
/// Either variant holds an authenticated page and its original network grant.
/// The installation code only needs its payload and its revocation authority.
pub enum NativeWorkspacePage {
    Joined(Box<NativeTextJoinedHistoryPage>),
    Founder(Box<FounderWorkspacePage>),
}
catcoms_rt::redacted_debug! {NativeWorkspacePage;NativeWorkspaceQuery;NativeFounderWorkspaceReply;NativeFounderWorkspaceExchange;FounderWorkspacePage;}
impl NativeWorkspacePage {
    pub fn is_current_cached(&self) -> bool {
        match self {
            Self::Joined(p) => p.is_current_cached(),
            Self::Founder(p) => !p.scope.is_cancelled(),
        }
    }
    pub fn file_page(&self) -> Option<&WorkspaceFilePage> {
        match self {
            Self::Joined(p) => p.file_page(),
            Self::Founder(p) if !p.scope.is_cancelled() => match &p.page {
                Contents::File(f) => Some(f),
                _ => None,
            },
            _ => None,
        }
    }
    pub fn author_copy(&self) -> Option<&VerifiedAuthorCopy> {
        if !self.is_current_cached() {
            return None;
        }
        match self {
            Self::Joined(page) => page.author_copy(),
            Self::Founder(page) => match &page.page {
                Contents::AuthorCopy(copy) => copy.as_ref(),
                _ => None,
            },
        }
    }
    pub fn studio_page(&self) -> Option<&WorkspaceStudioPage> {
        match self {
            Self::Joined(p) => p.studio_page(),
            Self::Founder(p) if !p.scope.is_cancelled() => match &p.page {
                Contents::Studio(f) => Some(f),
                _ => None,
            },
            _ => None,
        }
    }
    pub fn into_studio_continuation(self) -> Option<Self> {
        match self {
            Self::Joined(p) => p
                .into_studio_continuation()
                .map(|page| Self::Joined(Box::new(page))),
            Self::Founder(mut p) => {
                if p.scope.is_cancelled() {
                    return None;
                }
                let Contents::Studio(studio) = &mut p.page else {
                    return None;
                };
                let StudioPageOutcome::Page(batch) = &mut studio.outcome else {
                    return None;
                };
                batch.next.as_ref()?;
                batch.operations = Vec::new();
                p.fee = p.fee.retain_bytes(8192).ok()?;
                Some(Self::Founder(p))
            }
        }
    }
}
#[async_trait::async_trait]
impl RequestAuthority for NativeWorkspacePage {
    fn authorized(&self) -> bool {
        self.is_current_cached()
    }
    async fn revoked(&self) {
        match self {
            Self::Joined(p) => p.retired().await,
            Self::Founder(p) => {
                let mut signal = p.scope.clone();
                signal.cancelled().await;
            }
        }
    }
}
pub(in crate::store) enum PullTurn<'a> {
    Prepare(
        &'a Holder,
        NativeWorkspaceQuery,
        Option<&'a NativeWorkspacePage>,
    ),
    Open(&'a NativeFounderWorkspaceReply),
}
impl PullTurn<'_> {
    pub(in crate::store) fn charge(&self) -> usize {
        match self {
            Self::Prepare(_, NativeWorkspaceQuery::AuthorCopy(..), _) => {
                FOUNDER_DEPENDENCY_REPLY_FEE
            }
            Self::Prepare(_, NativeWorkspaceQuery::File(_), _) => workspace_files::REPLY_BYTES,
            Self::Prepare(_, NativeWorkspaceQuery::Studio(_), _) => {
                workspace_studio::RESPONSE_FEE + 8192
            }
            Self::Open(reply) => {
                8192 + match reply.prepared {
                    Prepared::AuthorCopy(_) => FOUNDER_DEPENDENCY_REPLY_FEE,
                    Prepared::File(_) => catcoms_rt::WORKSPACE_FILE_RESPONSE_MAX_BYTES,
                    Prepared::Studio(_) => catcoms_rt::WORKSPACE_STUDIO_RESPONSE_MAX_BYTES,
                }
            }
        }
    }
    pub(in crate::store) fn run(
        self,
        access: V2FounderMemberDependencyAccess<'_>,
        verifier: &V2GeneralPrefixVerifier,
        lane: &NativeChatMemberDependencies,
        caller: &RequestCancellation,
        fee: CatalogReadReservation,
        rng: &mut impl CryptoRngCore,
    ) -> Result<FounderReceiveOutcome, Refusal> {
        match self {
            Self::Prepare(holder, query, previous) => {
                let original = match previous {
                    Some(NativeWorkspacePage::Founder(p))
                        if !p.scope.is_cancelled() && p.route.holder.same_original(holder) =>
                    {
                        Some(p)
                    }
                    Some(_) => return Err(Refusal::Stale),
                    None => None,
                };
                let endpoint = access
                    .peer_responder(verifier, holder.remote())
                    .map_err(|_| Refusal::Stale)?;
                let (prepared, transport, connection, observed) = match query {
                    NativeWorkspaceQuery::AuthorCopy(action, selected) => {
                        if !holder.copy_holder().same_grant(&selected) {
                            return Err(Refusal::Stale);
                        }
                        if original.is_some() {
                            return Err(Refusal::Stale);
                        }
                        let tx = lane
                            .capture_archive_recovery(holder.peer())
                            .ok_or(Refusal::Unavailable)?;
                        let conn = tx.observe_connection();
                        holder.require_connection(&conn)?;
                        let obs = tx.observe_route();
                        let copy = access
                            .author_copy_endpoint(verifier, holder.remote())
                            .and_then(|endpoint| endpoint.request(action, rng))
                            .map_err(|_| Refusal::Stale)?;
                        (
                            Prepared::AuthorCopy(copy),
                            Transport::AuthorCopy(tx),
                            conn,
                            obs,
                        )
                    }
                    NativeWorkspaceQuery::File(mut window) => {
                        if let Some(page) = original {
                            let Contents::File(last) = &page.page else {
                                return Err(Refusal::Stale);
                            };
                            let offset = last.window.offset as usize + last.bytes.len();
                            if window
                                != (WorkspaceFileWindow {
                                    offset: 0,
                                    ..last.window
                                })
                                || offset >= last.total
                            {
                                return Err(Refusal::Stale);
                            }
                            window.offset = u32::try_from(offset).map_err(|_| Refusal::Stale)?;
                        } else if window.offset != 0 {
                            return Err(Refusal::Stale);
                        }
                        let tx = lane
                            .capture_file_page(holder.peer())
                            .ok_or(Refusal::Unavailable)?;
                        let conn = tx.observe_connection();
                        holder.require_connection(&conn)?;
                        let obs = tx.observe_route();
                        let p = endpoint
                            .request_file(window, rng)
                            .map_err(|_| Refusal::Stale)?;
                        (Prepared::File(p), Transport::File(tx), conn, obs)
                    }
                    NativeWorkspaceQuery::Studio(pull) => {
                        if let Some(page) = original {
                            let Contents::Studio(last) = &page.page else {
                                return Err(Refusal::Stale);
                            };
                            let StudioPageOutcome::Page(batch) = &last.outcome else {
                                return Err(Refusal::Stale);
                            };
                            if last.target != pull.target
                                || last.doc_id != pull.doc_id
                                || batch.next.is_none()
                                || batch.next.as_ref().map(|c| c.as_bytes())
                                    != pull.cursor.as_ref().map(|c| c.as_slice())
                            {
                                return Err(Refusal::Stale);
                            }
                        } else if pull.cursor.is_some() {
                            return Err(Refusal::Stale);
                        }
                        let tx = lane
                            .capture_studio_page(holder.peer())
                            .ok_or(Refusal::Unavailable)?;
                        let conn = tx.observe_connection();
                        holder.require_connection(&conn)?;
                        let obs = tx.observe_route();
                        let p = endpoint
                            .request_studio(&pull, rng)
                            .map_err(|_| Refusal::Stale)?;
                        (Prepared::Studio(p), Transport::Studio(tx), conn, obs)
                    }
                };
                holder.require_connection(&connection)?;
                let active = holder.constrain(access.into_observation().constrain(caller.clone()));
                let route = original.map(|page| page.route.clone()).unwrap_or_else(|| {
                    Arc::new(Route {
                        holder: holder.clone(),
                        signal: active.clone(),
                        observed,
                    })
                });
                if !route.current() || active.is_cancelled() {
                    return Err(Refusal::Stale);
                }
                let scope = Arc::new(PageScope {
                    route: route.clone(),
                    caller: active.clone(),
                });
                let active = active.with_authority(scope);
                Ok(FounderReceiveOutcome::WorkspaceExchange(Box::new(
                    NativeFounderWorkspaceExchange {
                        route,
                        active,
                        prepared,
                        transport,
                        fee: Arc::new(DependencyPayment { _fee: fee }),
                    },
                )))
            }
            Self::Open(reply) => {
                if !reply.route.current() || reply.active.is_cancelled() || caller.is_cancelled() {
                    return Err(Refusal::Stale);
                }
                let endpoint = access
                    .peer_responder(verifier, reply.route.holder.remote())
                    .map_err(|_| Refusal::Stale)?;
                let page = match &reply.prepared {
                    Prepared::AuthorCopy(request) => Contents::AuthorCopy(
                        access
                            .author_copy_endpoint(verifier, reply.route.holder.remote())
                            .and_then(|endpoint| endpoint.open_answer(request, &reply.wire))
                            .map_err(|_| Refusal::Stale)?,
                    ),
                    Prepared::File(p) => Contents::File(
                        endpoint
                            .open_requested_file(p, &reply.wire)
                            .map_err(|_| Refusal::Stale)?,
                    ),
                    Prepared::Studio(p) => Contents::Studio(
                        endpoint
                            .open_requested_studio(p, &reply.wire)
                            .map_err(|_| Refusal::Stale)?,
                    ),
                };
                if !reply.route.current() || reply.active.is_cancelled() || caller.is_cancelled() {
                    return Err(Refusal::Stale);
                }
                Ok(FounderReceiveOutcome::WorkspacePage(
                    NativeWorkspacePage::Founder(Box::new(FounderWorkspacePage {
                        scope: opened_page_scope(&reply.active, caller),
                        route: reply.route.clone(),
                        page,
                        fee,
                    })),
                ))
            }
        }
    }
}

/// A returned page can be installed after Open finishes. Keep both the
/// request's route and the independent opener live until the page is consumed.
fn opened_page_scope(
    request: &RequestCancellation,
    opener: &RequestCancellation,
) -> RequestCancellation {
    request.clone().require_also(Arc::new(opener.clone()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn a_deferred_founder_page_retires_with_its_independent_opener() {
        let (_request_owner, request) = tokio::sync::watch::channel(false);
        let (opener_owner, opener) = tokio::sync::watch::channel(false);
        let request = RequestCancellation::new(request, None);
        let mut opened = opened_page_scope(&request, &RequestCancellation::new(opener, None));
        assert!(!opened.is_cancelled());
        drop(opener_owner);
        opened.cancelled().await;
        assert!(opened.is_cancelled());
        assert!(!request.is_cancelled());
    }
}
