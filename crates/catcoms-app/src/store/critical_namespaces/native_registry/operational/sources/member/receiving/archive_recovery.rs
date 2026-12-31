//! Dispatch automatic archive reads through the same selected founder receive
//! session used for gossip. A second receive ledger cannot select history.
use super::*;
use crate::store::persistence::v2_member_transport::founder_history::recovery::FounderArchiveOperation;
use crate::store::{
    NativeTextFounderArchiveContinuation, NativeTextFounderArchiveInventory,
    NativeTextFounderArchiveInventoryReply, NativeTextFounderArchivePage,
    NativeTextFounderArchivePeer, NativeTextFounderDependencyExchange,
    NativeTextFounderOwnOutboxPosition,
};

impl<R: CryptoRngCore> NativeTextMemberPreparation<catcoms_net::MeshService, R> {
    /// Capture a bounded archive page from the original attached holder.
    pub fn prepare_founder_archive_inventory(
        self,
        receiver: &NativeTextFounderMemberReceiver<R>,
        holder: &NativeTextFounderArchivePeer,
    ) -> Result<NativeTextFounderArchiveInventory, V2MemberSaveRefusal> {
        match self
            .run_archive_recovery(receiver, FounderArchiveOperation::StartInventory(holder))?
        {
            FounderReceiveOutcome::ArchiveInventoryRequest(request) => Ok(request),
            _ => Err(V2MemberSaveRefusal::Failed),
        }
    }

    /// Capture a bounded page of the same holder's own outbox. Its own posts
    /// are not in its received archive. The holder applies the same contact
    /// approval to both lists.
    pub fn prepare_founder_own_outbox_inventory(
        self,
        receiver: &NativeTextFounderMemberReceiver<R>,
        holder: &NativeTextFounderArchivePeer,
        resume: Option<NativeTextFounderOwnOutboxPosition>,
    ) -> Result<NativeTextFounderArchiveInventory, V2MemberSaveRefusal> {
        match self.run_archive_recovery(
            receiver,
            FounderArchiveOperation::StartOwnOutbox(holder, resume),
        )? {
            FounderReceiveOutcome::ArchiveInventoryRequest(request) => Ok(request),
            _ => Err(V2MemberSaveRefusal::Failed),
        }
    }

    /// Keep a continuation on its original page, holder and connection.
    pub fn continue_founder_archive_inventory(
        self,
        receiver: &NativeTextFounderMemberReceiver<R>,
        continuation: &NativeTextFounderArchiveContinuation,
    ) -> Result<NativeTextFounderArchiveInventory, V2MemberSaveRefusal> {
        match self.run_archive_recovery(
            receiver,
            FounderArchiveOperation::ContinueInventory(continuation),
        )? {
            FounderReceiveOutcome::ArchiveInventoryRequest(request) => Ok(request),
            _ => Err(V2MemberSaveRefusal::Failed),
        }
    }

    /// Check the exact reply in the original selected founder session.
    pub fn open_founder_archive_inventory(
        self,
        receiver: &NativeTextFounderMemberReceiver<R>,
        reply: &NativeTextFounderArchiveInventoryReply,
    ) -> Result<NativeTextFounderArchivePage, V2MemberSaveRefusal> {
        match self.run_archive_recovery(receiver, FounderArchiveOperation::OpenInventory(reply))? {
            FounderReceiveOutcome::ArchiveInventoryPage(page) => Ok(page),
            _ => Err(V2MemberSaveRefusal::Failed),
        }
    }

    /// Ask for exactly one offered action, or return None for a current
    /// selected local copy. Replies follow the founder receive path.
    pub fn prepare_founder_archive_original(
        self,
        receiver: &NativeTextFounderMemberReceiver<R>,
        page: &NativeTextFounderArchivePage,
        action: ActionId,
    ) -> Result<Option<NativeTextFounderDependencyExchange>, V2MemberSaveRefusal> {
        match self.run_archive_recovery(
            receiver,
            FounderArchiveOperation::PrepareOriginal(page, action, false),
        )? {
            FounderReceiveOutcome::ArchiveOriginalRequest(request, _) => Ok(request),
            _ => Err(V2MemberSaveRefusal::Failed),
        }
    }

    /// Ask about one original already offered by this authorized holder, even
    /// if the requesting device has its own selected copy.
    pub fn request_founder_archive_copy(
        self,
        receiver: &NativeTextFounderMemberReceiver<R>,
        page: &NativeTextFounderArchivePage,
        action: ActionId,
    ) -> Result<(Option<NativeTextFounderDependencyExchange>, bool), V2MemberSaveRefusal> {
        match self.run_archive_recovery(
            receiver,
            FounderArchiveOperation::PrepareOriginal(page, action, true),
        )? {
            FounderReceiveOutcome::ArchiveOriginalRequest(request, covered) => {
                Ok((request, covered))
            }
            _ => Err(V2MemberSaveRefusal::Failed),
        }
    }

    /// Open the original response without projecting the author's own message
    /// into its received archive or manufacturing a second local mutation.
    pub fn check_founder_archive_copy(
        self,
        receiver: &NativeTextFounderMemberReceiver<R>,
        reply: &crate::store::NativeTextFounderDependencyResponse,
    ) -> Result<Option<crate::store::NativeTextArchiveCopy>, V2MemberSaveRefusal> {
        match self.run_archive_recovery(receiver, FounderArchiveOperation::CheckCopy(reply))? {
            FounderReceiveOutcome::ArchiveCopy(copy) => Ok(copy),
            _ => Err(V2MemberSaveRefusal::Failed),
        }
    }

    fn run_archive_recovery(
        self,
        receiver: &NativeTextFounderMemberReceiver<R>,
        operation: FounderArchiveOperation<'_>,
    ) -> Result<FounderReceiveOutcome, V2MemberSaveRefusal> {
        use V2MemberSaveRefusal as Refusal;
        if !self.row.same_original(&receiver.row) {
            return Err(Refusal::Stale);
        }
        let lane = self
            .row
            .original
            .dependency_lane
            .clone()
            .ok_or(Refusal::Unavailable)?;
        self.finish()?.run_founder_member_receive(
            receiver.channel,
            FounderReceiveOperation::ArchiveRecovery(operation, &receiver.session, &lane),
            &receiver.session.signal,
        )
    }
}
