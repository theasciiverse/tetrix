//! Wire messages between a Tetrix host and its joiners.
//!
//! Modelled on TetriNET's own protocol: every machine simulates only the
//! players it owns (the host owns itself and any bots, each joiner owns
//! itself) and reports field state; specials and classic lines travel as
//! messages and are applied by whoever owns the target. The host relays
//! every gameplay message from one joiner to all the others, exactly the
//! role the TetriNET server played.
//!
//! Encoding is postcard (serde) inside u32-length-prefixed frames.

use crate::engine::settings::{Mode, Settings};
use serde::{Deserialize, Serialize};

/// Bumped on any incompatible change; the host rejects mismatched joiners.
pub const VERSION: u32 = 4;

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct PieceWire {
    pub kind: u8,
    pub rot: u8,
    pub x: i8,
    pub y: i8,
}

/// A falling pair in Bugfix or Gloop: its two colours, turn and place.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct PairWire {
    pub a: u8,
    pub b: u8,
    pub rot: u8,
    pub x: i8,
    pub y: i8,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct StateWire {
    pub slot: u8,
    /// HEIGHT * WIDTH cells, row-major, TetriNET cell encoding.
    pub field: Vec<u8>,
    pub piece: Option<PieceWire>,
    pub pair: Option<PairWire>,
    pub level: u16,
    pub lines: u16,
    pub alive: bool,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct LobbyEntry {
    pub name: String,
    pub bot: bool,
    /// 0 plays alone; 1 to 4 are teams A to D.
    pub team: u8,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub enum Msg {
    /// Joiner's first message.
    Hello { name: String, version: u32 },
    Reject { reason: String },
    /// Who is in the room (host first), resent whenever it changes.
    Lobby { players: Vec<LobbyEntry>, in_game: bool, mode: Mode },
    /// A round begins. Everyone builds the same match from the same seed,
    /// so every field gets the same piece sequence.
    Start { round: u32, seed: u64, settings: Settings, players: Vec<LobbyEntry>, you: u8 },
    /// To someone who joined mid-round: watch the round being played. Every
    /// player's State follows straight away, then the usual traffic.
    Watch { round: u32, settings: Settings, players: Vec<LobbyEntry> },
    State(StateWire),
    Special { from: u8, to: u8, special: u8 },
    Lines { from: u8, n: u8 },
    Lost { slot: u8 },
    /// Bugfix: this player fixed every bug and wins the round.
    Cleared { slot: u8 },
    /// `team` is the winning team, 0 when a lone player won.
    Over { winner: Option<u8>, team: u8, eliminated: Vec<u8> },
    /// Joiner: the team they want to be on (0 for none).
    PickTeam { team: u8 },
    /// The host left the round-over screen for the lobby; follow it.
    ToLobby,
    /// Partyline: a line of chat. A joiner sends it to the host, which
    /// fills in `from` with the name it knows them by and passes it on.
    /// An empty `from` is a notice from the host (someone joined or left).
    Chat { from: String, text: String },
    /// Keeps idle lobby connections from timing out.
    Ping,
}

pub fn encode(m: &Msg) -> Vec<u8> {
    postcard::to_allocvec(m).expect("postcard encoding of an owned message cannot fail")
}

pub fn decode(b: &[u8]) -> Option<Msg> {
    postcard::from_bytes(b).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip() {
        let msgs = vec![
            Msg::Hello { name: "dåvid".into(), version: VERSION },
            Msg::Start {
                round: 3,
                seed: u64::MAX,
                settings: Settings::default(),
                players: vec![LobbyEntry { name: "a".into(), bot: true, team: 2 }],
                you: 1,
            },
            Msg::State(StateWire {
                slot: 2,
                field: vec![7; 264],
                piece: Some(PieceWire { kind: 6, rot: 3, x: -1, y: -2 }),
                pair: Some(PairWire { a: 1, b: 4, rot: 2, x: 3, y: -1 }),
                level: 100,
                lines: 9,
                alive: true,
            }),
            Msg::Over { winner: None, team: 0, eliminated: vec![1, 0] },
            Msg::Chat { from: "a".into(), text: "gg".into() },
        ];
        for m in msgs {
            assert_eq!(decode(&encode(&m)), Some(m));
        }
        assert_eq!(decode(&[0xff, 0xff]), None);
    }
}
