//! A group shares one slot, lifetime and stop signal across its two direct edges.
//! Only the group state machine can turn matching edges into media consent.
use super::*;
pub(super) enum Session {
    Pair(Handshake),
    Group(Box<group::Group>),
}
impl Session {
    pub(super) fn live(&self, at: u64) -> bool {
        self.remaining(at) > 0
    }
    pub(super) fn remaining(&self, at: u64) -> u64 {
        match self {
            Self::Pair(h) => h.remaining(at),
            Self::Group(g) => g.remaining(at),
        }
    }
    pub(super) fn accepts(&self, i: usize, at: u64, wire: &[u8]) -> bool {
        match self {
            Self::Pair(h) => h.accepts(at, wire),
            Self::Group(g) => g.accepts(i, at, wire),
        }
    }
    pub(super) fn request(&mut self, i: usize, at: u64) -> Option<Vec<u8>> {
        match self {
            Self::Pair(h) => h.request(at),
            Self::Group(g) => g.request(i, at),
        }
    }
    pub(super) fn respond(&mut self, i: usize, at: u64, wire: &[u8]) -> Option<Vec<u8>> {
        match self {
            Self::Pair(h) => h.respond(at, wire),
            Self::Group(g) => g.respond(i, at, wire),
        }
    }
    pub(super) fn accept(&mut self, i: usize, at: u64, wire: &[u8]) -> bool {
        match self {
            Self::Pair(h) => h.accept(at, wire),
            Self::Group(g) => g.accept(i, at, wire),
        }
    }
    pub(super) fn ui(
        &mut self,
        i: usize,
        at: u64,
        action: Action,
    ) -> Result<serde_json::Value, &'static str> {
        match self {
            Self::Pair(h) => h.ui(at, action),
            Self::Group(g) => g.ui(i, at, action),
        }
    }
}
