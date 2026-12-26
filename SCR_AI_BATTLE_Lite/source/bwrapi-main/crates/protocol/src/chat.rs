//! The chat lines the in-game DLL keeps for the ABI.

pub mod chat_kind {
    /// The local player typed the line; it was not sent.
    pub const SENT: u32 = 1;
    pub const RECEIVED: u32 = 2;
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ChatLine {
    pub kind: u32,
    /// Meaningless for a sent line.
    pub player: u32,
    pub text: Vec<u8>,
}
