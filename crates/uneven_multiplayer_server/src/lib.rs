use std::collections::HashMap;
use std::time::{Duration, Instant};

use rand::Rng;
use serde::{Serialize, de::DeserializeOwned};
use tracing::{debug, info, trace, warn};
use uneven_multiplayer_protocol::{
    ClientMessage, ConnectionId, GameDescriptor, PlayerId, PlayerInfo, Revision, SeatId,
    ServerMessage, log_target,
};

/// Timeouts that drive connection liveness and the resume window.
///
/// `message_timeout` drops a connection that has not sent any message (Hello,
/// command or heartbeat Ping) for this long. `handshake_timeout` is the much
/// shorter budget a connection has to send its `Hello`: a transport that opens
/// a socket and never speaks would otherwise hold resources forever.
/// `resume_timeout` is how long a disconnected seat keeps its reserved slot and
/// `resume_token` before the session is considered abandoned.
#[derive(Debug, Clone, Copy)]
pub struct MatchPolicy {
    pub message_timeout: Duration,
    pub handshake_timeout: Duration,
    pub resume_timeout: Duration,
}

impl Default for MatchPolicy {
    fn default() -> Self {
        Self {
            message_timeout: Duration::from_secs(20),
            handshake_timeout: Duration::from_secs(10),
            resume_timeout: Duration::from_secs(60),
        }
    }
}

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
    disconnected_at: Option<Instant>,
    resume_expired: bool,
}

/// Result of advancing the match clock. `deliveries` go to still-connected
/// peers; `dropped` lists the connections that were closed by the policy so
/// the transport layer can release their resources.
#[derive(Debug, Clone)]
pub struct TickOutcome<V> {
    pub deliveries: Vec<Delivery<V>>,
    pub dropped: Vec<ConnectionId>,
}

pub struct SingleMatchServer<G: AuthoritativeGame> {
    descriptor: GameDescriptor,
    policy: MatchPolicy,
    now: Instant,
    connections: HashMap<ConnectionId, PlayerId>,
    last_seen: HashMap<ConnectionId, Instant>,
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
        Self::with_policy(MatchPolicy::default())
    }

    pub fn with_policy(policy: MatchPolicy) -> Self {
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
            message_timeout_ms = policy.message_timeout.as_millis(),
            handshake_timeout_ms = policy.handshake_timeout.as_millis(),
            resume_timeout_ms = policy.resume_timeout.as_millis(),
            "authoritative match initialized"
        );
        Self {
            descriptor,
            policy,
            now: Instant::now(),
            connections: HashMap::new(),
            last_seen: HashMap::new(),
            players: Vec::new(),
            game: None,
            revision: Revision::default(),
        }
    }

    pub const fn revision(&self) -> Revision {
        self.revision
    }

    /// Registers a transport connection that has not spoken yet, so the
    /// handshake budget starts counting from the moment it was accepted.
    pub fn accept(&mut self, connection: ConnectionId) {
        self.last_seen.insert(connection, self.now);
        debug!(
            target: log_target::SESSION,
            connection_id = connection.0,
            handshake_timeout_ms = self.policy.handshake_timeout.as_millis(),
            "transport connection registered; waiting for the handshake"
        );
    }

    pub fn disconnect(&mut self, connection: ConnectionId) -> Vec<Delivery<G::View>> {
        self.last_seen.remove(&connection);
        let Some(player_id) = self.connections.remove(&connection) else {
            debug!(
                target: log_target::SESSION,
                connection_id = connection.0,
                "closed a connection that never completed its handshake"
            );
            return Vec::new();
        };
        if let Some(slot) = self.players.iter_mut().find(|slot| slot.id == player_id) {
            slot.connection = None;
            slot.disconnected_at = Some(self.now);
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

    /// Advances the match clock. Closes connections that stopped sending
    /// heartbeats or never completed their handshake, and logs the seats whose
    /// resume window elapsed, so later resume attempts are rejected with a
    /// clear code.
    pub fn tick(&mut self, now: Instant) -> TickOutcome<G::View> {
        self.now = now;
        let mut stale: Vec<(ConnectionId, bool)> = self
            .last_seen
            .iter()
            .filter_map(|(connection, last)| {
                let handshaked = self.connections.contains_key(connection);
                let budget = if handshaked {
                    self.policy.message_timeout
                } else {
                    self.policy.handshake_timeout
                };
                (now.duration_since(*last) > budget).then_some((*connection, handshaked))
            })
            .collect();
        // `last_seen` is a hash map: sort so drops, logs and deliveries keep a
        // stable order between runs.
        stale.sort_unstable_by_key(|(connection, _)| connection.0);
        let mut deliveries = Vec::new();
        for (connection, handshaked) in &stale {
            if *handshaked {
                warn!(
                    target: log_target::SESSION,
                    connection_id = connection.0,
                    message_timeout_ms = self.policy.message_timeout.as_millis(),
                    "connection dropped for heartbeat timeout"
                );
            } else {
                warn!(
                    target: log_target::SESSION,
                    connection_id = connection.0,
                    handshake_timeout_ms = self.policy.handshake_timeout.as_millis(),
                    "connection dropped without completing the handshake"
                );
            }
            deliveries.extend(self.disconnect(*connection));
        }
        let stale: Vec<ConnectionId> = stale
            .into_iter()
            .map(|(connection, _)| connection)
            .collect();
        for slot in &mut self.players {
            if slot.resume_expired {
                continue;
            }
            if slot
                .disconnected_at
                .is_some_and(|at| now.duration_since(at) > self.policy.resume_timeout)
            {
                slot.resume_expired = true;
                warn!(
                    target: log_target::SESSION,
                    player_id = slot.id.0,
                    seat_id = slot.seat.0,
                    resume_timeout_ms = self.policy.resume_timeout.as_millis(),
                    "resume window elapsed; the seat is abandoned"
                );
            }
        }
        TickOutcome {
            deliveries,
            dropped: stale,
        }
    }

    pub fn handle(
        &mut self,
        connection: ConnectionId,
        message: ClientMessage<G::Command>,
    ) -> Vec<Delivery<G::View>> {
        self.last_seen.insert(connection, self.now);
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
            ClientMessage::Ping { nonce } => {
                if self.connections.contains_key(&connection) {
                    vec![Delivery {
                        recipient: connection,
                        message: ServerMessage::Pong { nonce },
                    }]
                } else {
                    self.reject(
                        connection,
                        None,
                        "session_dropped",
                        "This session is no longer active; reconnect to resume",
                    )
                }
            }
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

        if let Some(token) = hello.resume_token {
            let Some(index) = self
                .players
                .iter()
                .position(|slot| slot.resume_token == token)
            else {
                return self.reject(
                    connection,
                    None,
                    "resume_token_invalid",
                    "This session token is not valid; start a new match",
                );
            };
            let player_id = self.players[index].id;
            if self.players[index].resume_expired
                || self.players[index]
                    .disconnected_at
                    .is_some_and(|at| self.now.duration_since(at) > self.policy.resume_timeout)
            {
                self.players[index].resume_expired = true;
                return self.reject(
                    connection,
                    None,
                    "resume_token_expired",
                    "The resume window elapsed; this seat is no longer reserved",
                );
            }
            {
                let slot = &mut self.players[index];
                if let Some(old_connection) = slot.connection.replace(connection) {
                    self.connections.remove(&old_connection);
                    self.last_seen.remove(&old_connection);
                }
                slot.disconnected_at = None;
                slot.resume_expired = false;
                slot.resume_token = new_resume_token();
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
            disconnected_at: None,
            resume_expired: false,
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

    fn hello_with_token(name: &str, token: &str) -> ClientMessage<i32> {
        ClientMessage::Hello(Hello {
            game_id: "counter".to_owned(),
            protocol_version: PROTOCOL_VERSION,
            build_version: "test".to_owned(),
            display_name: name.to_owned(),
            resume_token: Some(token.to_owned()),
        })
    }

    fn welcome_token(deliveries: &[Delivery<CounterView>]) -> Option<String> {
        deliveries
            .iter()
            .find_map(|delivery| match &delivery.message {
                ServerMessage::Welcome { resume_token, .. } => Some(resume_token.clone()),
                _ => None,
            })
    }

    #[test]
    fn resume_within_window_rotates_token_and_rejects_the_previous_one() {
        let mut server = SingleMatchServer::<CounterGame>::new();
        let start = Instant::now();
        server.tick(start);
        server.handle(ConnectionId(10), hello("Alice"));
        let started = server.handle(ConnectionId(11), hello("Bob"));
        let first_token = welcome_token(&started).expect("Bob should receive a resume token");

        server.tick(start + Duration::from_secs(1));
        let resumed = server.handle(ConnectionId(12), hello_with_token("Bob", &first_token));
        let rotated = welcome_token(&resumed).expect("resume should rotate the token");
        assert_ne!(rotated, first_token);
        assert!(resumed.iter().any(|delivery| matches!(
            delivery.message,
            ServerMessage::Snapshot {
                revision: Revision(1),
                ..
            }
        )));

        let stale = server.handle(ConnectionId(13), hello_with_token("Bob", &first_token));
        assert!(stale.iter().any(|delivery| matches!(
            &delivery.message,
            ServerMessage::Rejected { code, .. } if code == "resume_token_invalid"
        )));
    }

    #[test]
    fn resume_after_the_window_elapses_is_rejected() {
        let mut server = SingleMatchServer::<CounterGame>::new();
        let start = Instant::now();
        server.tick(start);
        server.handle(ConnectionId(10), hello("Alice"));
        let started = server.handle(ConnectionId(11), hello("Bob"));
        let token = welcome_token(&started).expect("Bob should receive a resume token");

        server.tick(start + Duration::from_secs(1));
        server.disconnect(ConnectionId(11));
        server.tick(start + Duration::from_secs(90));

        let late = server.handle(ConnectionId(12), hello_with_token("Bob", &token));
        assert!(late.iter().any(|delivery| matches!(
            &delivery.message,
            ServerMessage::Rejected { code, .. } if code == "resume_token_expired"
        )));
    }

    #[test]
    fn unknown_resume_token_is_rejected_instead_of_joining_as_new_player() {
        let mut server = SingleMatchServer::<CounterGame>::new();
        server.handle(ConnectionId(10), hello("Alice"));

        let deliveries = server.handle(ConnectionId(11), hello_with_token("Eve", "deadbeef"));

        assert!(deliveries.iter().any(|delivery| matches!(
            &delivery.message,
            ServerMessage::Rejected { code, .. } if code == "resume_token_invalid"
        )));
        assert!(
            !deliveries
                .iter()
                .any(|delivery| matches!(delivery.message, ServerMessage::Welcome { .. }))
        );
    }

    #[test]
    fn a_connection_that_never_says_hello_is_dropped_on_its_own_budget() {
        let policy = MatchPolicy {
            message_timeout: Duration::from_secs(60),
            handshake_timeout: Duration::from_secs(5),
            resume_timeout: Duration::from_secs(60),
        };
        let mut server = SingleMatchServer::<CounterGame>::with_policy(policy);
        let start = Instant::now();
        server.tick(start);
        server.accept(ConnectionId(10));
        server.accept(ConnectionId(11));
        server.handle(ConnectionId(11), hello("Alice"));

        // The silent connection is past the handshake budget; the one that did
        // speak still has the much longer message budget.
        let outcome = server.tick(start + Duration::from_secs(7));

        assert_eq!(outcome.dropped, vec![ConnectionId(10)]);
        assert!(outcome.deliveries.is_empty());

        let late = server.handle(ConnectionId(10), hello("Late"));
        assert!(
            late.iter()
                .any(|delivery| matches!(delivery.message, ServerMessage::Welcome { .. })),
            "a dropped pre-handshake connection may still join as a fresh player"
        );
    }

    #[test]
    fn heartbeat_timeout_drops_stale_connection_and_pings_keep_others_alive() {
        let policy = MatchPolicy {
            message_timeout: Duration::from_secs(10),
            handshake_timeout: Duration::from_secs(10),
            resume_timeout: Duration::from_secs(60),
        };
        let mut server = SingleMatchServer::<CounterGame>::with_policy(policy);
        let start = Instant::now();
        server.tick(start);
        server.handle(ConnectionId(10), hello("Alice"));
        server.handle(ConnectionId(11), hello("Bob"));

        server.tick(start + Duration::from_secs(5));
        server.handle(ConnectionId(11), ClientMessage::<i32>::Ping { nonce: 1 });
        let outcome = server.tick(start + Duration::from_secs(14));

        assert_eq!(outcome.dropped, vec![ConnectionId(10)]);
        assert!(outcome.deliveries.iter().any(|delivery| matches!(
            &delivery.message,
            ServerMessage::PeerConnection {
                player_id: PlayerId(0),
                connected: false
            } if delivery.recipient == ConnectionId(11)
        )));

        let pong = server.handle(ConnectionId(11), ClientMessage::<i32>::Ping { nonce: 2 });
        assert!(
            pong.iter()
                .any(|delivery| matches!(delivery.message, ServerMessage::Pong { nonce: 2 }))
        );
        let zombie = server.handle(ConnectionId(10), ClientMessage::<i32>::Ping { nonce: 3 });
        assert!(zombie.iter().any(|delivery| matches!(
            &delivery.message,
            ServerMessage::Rejected { code, .. } if code == "session_dropped"
        )));
    }
}
