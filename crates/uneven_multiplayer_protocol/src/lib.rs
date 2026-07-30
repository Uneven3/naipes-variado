use serde::{Deserialize, Serialize, de::DeserializeOwned};

pub const PROTOCOL_VERSION: u16 = 2;

/// Stable tracing targets shared by every multiplayer layer.
///
/// They are deliberately independent from Rust module paths, so refactors do
/// not break operators' `RUST_LOG` filters or the `UNEVEN_MP_LOG` presets.
pub mod log_target {
    pub const ROOT: &str = "uneven_multiplayer";
    pub const SERVER: &str = "uneven_multiplayer::server";
    pub const CLIENT: &str = "uneven_multiplayer::client";
    pub const SESSION: &str = "uneven_multiplayer::session";
    pub const COMMAND: &str = "uneven_multiplayer::command";
    pub const WIRE: &str = "uneven_multiplayer::wire";
    pub const GAME: &str = "uneven_multiplayer::game";
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct ConnectionId(pub u64);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct PlayerId(pub u8);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct SeatId(pub u8);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub struct Revision(pub u64);

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlayerInfo {
    pub player_id: PlayerId,
    pub seat_id: SeatId,
    pub display_name: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GameDescriptor {
    pub game_id: String,
    pub protocol_version: u16,
    pub min_players: u8,
    pub max_players: u8,
}

impl GameDescriptor {
    pub fn new(game_id: impl Into<String>, min_players: u8, max_players: u8) -> Self {
        Self {
            game_id: game_id.into(),
            protocol_version: PROTOCOL_VERSION,
            min_players,
            max_players,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Hello {
    pub game_id: String,
    pub protocol_version: u16,
    pub build_version: String,
    pub display_name: String,
    pub resume_token: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ClientMessage<C> {
    Hello(Hello),
    Command {
        command_id: u64,
        expected_revision: Revision,
        command: C,
    },
    Ping {
        nonce: u64,
    },
}

impl<C> ClientMessage<C> {
    pub const fn kind(&self) -> &'static str {
        match self {
            Self::Hello(_) => "hello",
            Self::Command { .. } => "command",
            Self::Ping { .. } => "ping",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ServerMessage<V> {
    Welcome {
        player_id: PlayerId,
        seat_id: SeatId,
        resume_token: String,
        descriptor: GameDescriptor,
    },
    Waiting {
        connected_players: u8,
        required_players: u8,
    },
    Roster {
        players: Vec<PlayerInfo>,
    },
    PeerConnection {
        player_id: PlayerId,
        connected: bool,
    },
    Snapshot {
        revision: Revision,
        view: V,
    },
    Rejected {
        command_id: Option<u64>,
        code: String,
        message: String,
        current_revision: Revision,
    },
    Pong {
        nonce: u64,
    },
}

impl<V> ServerMessage<V> {
    pub const fn kind(&self) -> &'static str {
        match self {
            Self::Welcome { .. } => "welcome",
            Self::Waiting { .. } => "waiting",
            Self::Roster { .. } => "roster",
            Self::PeerConnection { .. } => "peer_connection",
            Self::Snapshot { .. } => "snapshot",
            Self::Rejected { .. } => "rejected",
            Self::Pong { .. } => "pong",
        }
    }
}

pub fn encode<T: Serialize>(value: &T) -> Result<Vec<u8>, serde_json::Error> {
    serde_json::to_vec(value)
}

pub fn decode<T: DeserializeOwned>(bytes: &[u8]) -> Result<T, serde_json::Error> {
    serde_json::from_slice(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn command_round_trip_preserves_revision_and_payload() {
        let original = ClientMessage::Command {
            command_id: 7,
            expected_revision: Revision(12),
            command: "play-card".to_owned(),
        };

        let bytes = encode(&original).expect("message should serialize");
        let decoded: ClientMessage<String> = decode(&bytes).expect("message should deserialize");

        assert_eq!(decoded, original);
    }
}
