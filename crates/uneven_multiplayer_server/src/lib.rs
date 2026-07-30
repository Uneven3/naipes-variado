use std::collections::HashMap;

use rand::Rng;
use serde::{Serialize, de::DeserializeOwned};
use tracing::{debug, info, trace, warn};
use uneven_multiplayer_protocol::{
    ClientMessage, ConnectionId, GameDescriptor, PlayerId, PlayerInfo, Revision, SeatId,
    ServerMessage, log_target,
};

pub trait AuthoritativeGame: Send + Sync + 'static {
    type Command: Clone + Serialize + DeserializeOwned + Send + Sync + 'static;
    type View: Clone + Serialize + DeserializeOwned + Send + Sync + 'static;

    fn descriptor() -> GameDescriptor;
    fn create(roster: &[PlayerInfo]) -> Self;
    fn apply(&mut self, player: PlayerId, command: Self::Command) -> Result<(), GameRejection>;
    fn view_for(&self, player: PlayerId) -> Self::View;
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GameRejection {
    pub code: String,
    pub message: String,
}

impl GameRejection {
    pub fn new(code: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            code: code.into(),
            message: message.into(),
        }
    }
}

#[derive(Debug, Clone)]
pub struct Delivery<V> {
    pub recipient: ConnectionId,
    pub message: ServerMessage<V>,
}

#[derive(Debug, Clone)]
struct PlayerSlot {
    id: PlayerId,
    seat: SeatId,
    display_name: String,
    resume_token: String,
    connection: Option<ConnectionId>,
    last_command_id: Option<u64>,
}

pub struct SingleMatchServer<G: AuthoritativeGame> {
    descriptor: GameDescriptor,
    connections: HashMap<ConnectionId, PlayerId>,
    players: Vec<PlayerSlot>,
    game: Option<G>,
    revision: Revision,
}

impl<G: AuthoritativeGame> Default for SingleMatchServer<G> {
    fn default() -> Self {
        Self::new()
    }
}

impl<G: AuthoritativeGame> SingleMatchServer<G> {
    pub fn new() -> Self {
        let descriptor = G::descriptor();
        debug_assert!(
            descriptor.min_players > 0 && descriptor.min_players <= descriptor.max_players
        );
        info!(
            target: log_target::SERVER,
            game_id = %descriptor.game_id,
            min_players = descriptor.min_players,
            max_players = descriptor.max_players,
            protocol_version = descriptor.protocol_version,
            "authoritative match initialized"
        );
        Self {
            descriptor,
            connections: HashMap::new(),
            players: Vec::new(),
            game: None,
            revision: Revision::default(),
        }
    }

    pub const fn revision(&self) -> Revision {
        self.revision
    }

    pub fn disconnect(&mut self, connection: ConnectionId) -> Vec<Delivery<G::View>> {
        let Some(player_id) = self.connections.remove(&connection) else {
            debug!(
                target: log_target::SESSION,
                connection_id = connection.0,
                "ignored disconnect for an unknown connection"
            );
            return Vec::new();
        };
        if let Some(slot) = self.players.iter_mut().find(|slot| slot.id == player_id) {
            slot.connection = None;
        }
        info!(
            target: log_target::SESSION,
            connection_id = connection.0,
            player_id = player_id.0,
            revision = self.revision.0,
            "player disconnected"
        );
        self.broadcast(ServerMessage::PeerConnection {
            player_id,
            connected: false,
        })
    }

    pub fn handle(
        &mut self,
        connection: ConnectionId,
        message: ClientMessage<G::Command>,
    ) -> Vec<Delivery<G::View>> {
        trace!(
            target: log_target::WIRE,
            connection_id = connection.0,
            message_kind = message.kind(),
            "client message entered authoritative core"
        );
        match message {
            ClientMessage::Hello(hello) => self.handle_hello(connection, hello),
            ClientMessage::Command {
                command_id,
                expected_revision,
                command,
            } => self.handle_command(connection, command_id, expected_revision, command),
            ClientMessage::Ping { nonce } => vec![Delivery {
                recipient: connection,
                message: ServerMessage::Pong { nonce },
            }],
        }
    }

    fn handle_hello(
        &mut self,
        connection: ConnectionId,
        hello: uneven_multiplayer_protocol::Hello,
    ) -> Vec<Delivery<G::View>> {
        debug!(
            target: log_target::SESSION,
            connection_id = connection.0,
            game_id = %hello.game_id,
            protocol_version = hello.protocol_version,
            build_version = %hello.build_version,
            has_resume_token = hello.resume_token.is_some(),
            "handshake received"
        );
        if hello.game_id != self.descriptor.game_id
            || hello.protocol_version != self.descriptor.protocol_version
        {
            return self.reject(
                connection,
                None,
                "incompatible_client",
                format!(
                    "Expected {} protocol {}, got {} protocol {}",
                    self.descriptor.game_id,
                    self.descriptor.protocol_version,
                    hello.game_id,
                    hello.protocol_version
                ),
            );
        }
        if self.connections.contains_key(&connection) {
            return self.reject(
                connection,
                None,
                "already_connected",
                "This connection already completed its handshake",
            );
        }

        if let Some(token) = hello.resume_token
            && let Some(index) = self
                .players
                .iter()
                .position(|slot| slot.resume_token == token)
        {
            let player_id = self.players[index].id;
            if let Some(old_connection) = self.players[index].connection.replace(connection) {
                self.connections.remove(&old_connection);
            }
            self.connections.insert(connection, player_id);
            info!(
                target: log_target::SESSION,
                connection_id = connection.0,
                player_id = player_id.0,
                seat_id = self.players[index].seat.0,
                revision = self.revision.0,
                "player session resumed"
            );
            let mut deliveries = vec![self.welcome(connection, index)];
            deliveries.extend(self.broadcast_roster());
            if let Some(game) = &self.game {
                deliveries.push(Delivery {
                    recipient: connection,
                    message: ServerMessage::Snapshot {
                        revision: self.revision,
                        view: game.view_for(player_id),
                    },
                });
            }
            deliveries.extend(self.broadcast(ServerMessage::PeerConnection {
                player_id,
                connected: true,
            }));
            return deliveries;
        }

        if self.players.len() >= usize::from(self.descriptor.max_players) || self.game.is_some() {
            return self.reject(
                connection,
                None,
                "match_full",
                "The single match on this server is already full",
            );
        }

        let index = self.players.len();
        let Ok(player_number) = u8::try_from(index) else {
            return self.reject(connection, None, "match_full", "No player slots remain");
        };
        let player_id = PlayerId(player_number);
        self.players.push(PlayerSlot {
            id: player_id,
            seat: SeatId(player_number),
            display_name: sanitize_display_name(&hello.display_name, index),
            resume_token: new_resume_token(),
            connection: Some(connection),
            last_command_id: None,
        });
        self.connections.insert(connection, player_id);
        info!(
            target: log_target::SESSION,
            connection_id = connection.0,
            player_id = player_id.0,
            seat_id = player_number,
            connected_players = self.connected_player_count(),
            required_players = self.descriptor.min_players,
            "player joined match"
        );

        let mut deliveries = vec![self.welcome(connection, index)];
        deliveries.extend(self.broadcast_roster());
        if self.players.len() < usize::from(self.descriptor.min_players) {
            info!(
                target: log_target::SESSION,
                connected_players = self.connected_player_count(),
                required_players = self.descriptor.min_players,
                "match waiting for players"
            );
            deliveries.extend(self.broadcast(ServerMessage::Waiting {
                connected_players: self.connected_player_count(),
                required_players: self.descriptor.min_players,
            }));
            return deliveries;
        }

        let roster = self.roster();
        self.game = Some(G::create(&roster));
        self.revision = Revision(1);
        info!(
            target: log_target::SERVER,
            players = roster.len(),
            revision = self.revision.0,
            "authoritative match started"
        );
        deliveries.extend(self.snapshots());
        deliveries
    }

    fn handle_command(
        &mut self,
        connection: ConnectionId,
        command_id: u64,
        expected_revision: Revision,
        command: G::Command,
    ) -> Vec<Delivery<G::View>> {
        debug!(
            target: log_target::COMMAND,
            connection_id = connection.0,
            command_id,
            expected_revision = expected_revision.0,
            current_revision = self.revision.0,
            "command received"
        );
        let Some(player_id) = self.connections.get(&connection).copied() else {
            return self.reject(
                connection,
                Some(command_id),
                "handshake_required",
                "Send Hello before game commands",
            );
        };
        let Some(slot_index) = self.players.iter().position(|slot| slot.id == player_id) else {
            return self.reject(
                connection,
                Some(command_id),
                "unknown_player",
                "The player slot no longer exists",
            );
        };
        if self.players[slot_index]
            .last_command_id
            .is_some_and(|last| command_id <= last)
        {
            debug!(
                target: log_target::COMMAND,
                connection_id = connection.0,
                player_id = player_id.0,
                command_id,
                revision = self.revision.0,
                "duplicate command answered with current snapshot"
            );
            return self.snapshot_for(connection, player_id);
        }
        if expected_revision != self.revision {
            return self.reject(
                connection,
                Some(command_id),
                "stale_revision",
                format!(
                    "Expected revision {}, server is at {}",
                    expected_revision.0, self.revision.0
                ),
            );
        }
        if self.players.iter().any(|slot| slot.connection.is_none()) {
            return self.reject(
                connection,
                Some(command_id),
                "peer_disconnected",
                "Wait for every player to reconnect",
            );
        }
        let Some(game) = &mut self.game else {
            return self.reject(
                connection,
                Some(command_id),
                "match_not_started",
                "Waiting for the remaining players",
            );
        };

        match game.apply(player_id, command) {
            Ok(()) => {
                self.players[slot_index].last_command_id = Some(command_id);
                let previous_revision = self.revision;
                self.revision.0 = self.revision.0.saturating_add(1);
                info!(
                    target: log_target::COMMAND,
                    connection_id = connection.0,
                    player_id = player_id.0,
                    command_id,
                    previous_revision = previous_revision.0,
                    revision = self.revision.0,
                    "command applied"
                );
                self.snapshots()
            }
            Err(error) => self.reject(connection, Some(command_id), error.code, error.message),
        }
    }

    fn welcome(&self, connection: ConnectionId, slot_index: usize) -> Delivery<G::View> {
        let slot = &self.players[slot_index];
        Delivery {
            recipient: connection,
            message: ServerMessage::Welcome {
                player_id: slot.id,
                seat_id: slot.seat,
                resume_token: slot.resume_token.clone(),
                descriptor: self.descriptor.clone(),
            },
        }
    }

    fn snapshot_for(
        &self,
        connection: ConnectionId,
        player_id: PlayerId,
    ) -> Vec<Delivery<G::View>> {
        self.game
            .as_ref()
            .map(|game| {
                vec![Delivery {
                    recipient: connection,
                    message: ServerMessage::Snapshot {
                        revision: self.revision,
                        view: game.view_for(player_id),
                    },
                }]
            })
            .unwrap_or_default()
    }

    fn snapshots(&self) -> Vec<Delivery<G::View>> {
        let Some(game) = &self.game else {
            return Vec::new();
        };
        self.players
            .iter()
            .filter_map(|slot| {
                slot.connection.map(|recipient| Delivery {
                    recipient,
                    message: ServerMessage::Snapshot {
                        revision: self.revision,
                        view: game.view_for(slot.id),
                    },
                })
            })
            .collect()
    }

    fn broadcast(&self, message: ServerMessage<G::View>) -> Vec<Delivery<G::View>> {
        self.players
            .iter()
            .filter_map(|slot| {
                slot.connection.map(|recipient| Delivery {
                    recipient,
                    message: message.clone(),
                })
            })
            .collect()
    }

    fn broadcast_roster(&self) -> Vec<Delivery<G::View>> {
        self.broadcast(ServerMessage::Roster {
            players: self.roster(),
        })
    }

    fn roster(&self) -> Vec<PlayerInfo> {
        self.players
            .iter()
            .map(|slot| PlayerInfo {
                player_id: slot.id,
                seat_id: slot.seat,
                display_name: slot.display_name.clone(),
            })
            .collect()
    }

    fn reject(
        &self,
        recipient: ConnectionId,
        command_id: Option<u64>,
        code: impl Into<String>,
        message: impl Into<String>,
    ) -> Vec<Delivery<G::View>> {
        let code = code.into();
        let message = message.into();
        if command_id.is_some() {
            debug!(
                target: log_target::COMMAND,
                connection_id = recipient.0,
                ?command_id,
                rejection_code = %code,
                revision = self.revision.0,
                reason = %message,
                "command rejected"
            );
        } else {
            warn!(
                target: log_target::SESSION,
                connection_id = recipient.0,
                rejection_code = %code,
                revision = self.revision.0,
                reason = %message,
                "session request rejected"
            );
        }
        vec![Delivery {
            recipient,
            message: ServerMessage::Rejected {
                command_id,
                code,
                message,
                current_revision: self.revision,
            },
        }]
    }

    fn connected_player_count(&self) -> u8 {
        self.players
            .iter()
            .filter(|slot| slot.connection.is_some())
            .count()
            .try_into()
            .unwrap_or(u8::MAX)
    }

    pub fn display_name(&self, player: PlayerId) -> Option<&str> {
        self.players
            .iter()
            .find(|slot| slot.id == player)
            .map(|slot| slot.display_name.as_str())
    }
}

fn sanitize_display_name(name: &str, index: usize) -> String {
    let trimmed = name.trim();
    if trimmed.is_empty() {
        format!("Player {}", index + 1)
    } else {
        trimmed.chars().take(32).collect()
    }
}

fn new_resume_token() -> String {
    format!("{:032x}", rand::rng().random::<u128>())
}

#[cfg(test)]
mod tests {
    use serde::{Deserialize, Serialize};
    use uneven_multiplayer_protocol::{ClientMessage, Hello, PROTOCOL_VERSION};

    use super::*;

    #[derive(Debug)]
    struct CounterGame {
        value: i32,
    }

    #[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
    struct CounterView(i32);

    impl AuthoritativeGame for CounterGame {
        type Command = i32;
        type View = CounterView;

        fn descriptor() -> GameDescriptor {
            GameDescriptor::new("counter", 2, 4)
        }

        fn create(_roster: &[PlayerInfo]) -> Self {
            Self { value: 0 }
        }

        fn apply(
            &mut self,
            _player: PlayerId,
            command: Self::Command,
        ) -> Result<(), GameRejection> {
            self.value += command;
            Ok(())
        }

        fn view_for(&self, _player: PlayerId) -> Self::View {
            CounterView(self.value)
        }
    }

    fn hello(name: &str) -> ClientMessage<i32> {
        ClientMessage::Hello(Hello {
            game_id: "counter".to_owned(),
            protocol_version: PROTOCOL_VERSION,
            build_version: "test".to_owned(),
            display_name: name.to_owned(),
            resume_token: None,
        })
    }

    #[test]
    fn starts_at_minimum_players_and_broadcasts_private_views() {
        let mut server = SingleMatchServer::<CounterGame>::new();
        let first = server.handle(ConnectionId(10), hello("one"));
        assert!(
            first
                .iter()
                .any(|delivery| matches!(delivery.message, ServerMessage::Waiting { .. }))
        );

        let second = server.handle(ConnectionId(11), hello("two"));
        let snapshots = second
            .iter()
            .filter(|delivery| matches!(delivery.message, ServerMessage::Snapshot { .. }))
            .count();
        assert_eq!(snapshots, 2);
        assert_eq!(server.revision(), Revision(1));
        assert!(second.iter().any(|delivery| matches!(
            &delivery.message,
            ServerMessage::Roster { players }
                if players.iter().map(|player| player.display_name.as_str()).collect::<Vec<_>>()
                    == ["one", "two"]
        )));
    }

    #[test]
    fn disconnect_notifies_the_remaining_player() {
        let mut server = SingleMatchServer::<CounterGame>::new();
        server.handle(ConnectionId(10), hello("Alice"));
        server.handle(ConnectionId(11), hello("Bob"));

        let deliveries = server.disconnect(ConnectionId(11));

        assert_eq!(deliveries.len(), 1);
        assert_eq!(deliveries[0].recipient, ConnectionId(10));
        assert!(matches!(
            deliveries[0].message,
            ServerMessage::PeerConnection {
                player_id: PlayerId(1),
                connected: false
            }
        ));
    }

    #[test]
    fn stale_and_duplicate_commands_do_not_mutate_twice() {
        let mut server = SingleMatchServer::<CounterGame>::new();
        server.handle(ConnectionId(10), hello("one"));
        server.handle(ConnectionId(11), hello("two"));

        let command = ClientMessage::Command {
            command_id: 1,
            expected_revision: Revision(1),
            command: 3,
        };
        server.handle(ConnectionId(10), command.clone());
        assert_eq!(server.revision(), Revision(2));

        let duplicate = server.handle(ConnectionId(10), command);
        assert_eq!(server.revision(), Revision(2));
        assert!(duplicate.iter().any(|delivery| matches!(
            delivery.message,
            ServerMessage::Snapshot {
                view: CounterView(3),
                ..
            }
        )));

        let stale = server.handle(
            ConnectionId(11),
            ClientMessage::Command {
                command_id: 1,
                expected_revision: Revision(1),
                command: 9,
            },
        );
        assert!(stale.iter().any(|delivery| matches!(
            &delivery.message,
            ServerMessage::Rejected { code, .. } if code == "stale_revision"
        )));
        assert_eq!(server.revision(), Revision(2));
    }
}
