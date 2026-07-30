use std::marker::PhantomData;

use aeronet::io::{
    Session,
    connection::{Disconnect, Disconnected},
};
use aeronet_websocket::client::{ClientConfig, WebSocketClient, WebSocketClientPlugin};
use bevy::prelude::*;
use serde::{Serialize, de::DeserializeOwned};
use uneven_multiplayer_protocol::{
    ClientMessage, Hello, PlayerId, PlayerInfo, Revision, SeatId, ServerMessage, decode, encode,
    log_target,
};

pub mod logging {
    use bevy::log::{DEFAULT_FILTER, Level, LogPlugin};
    use uneven_multiplayer_protocol::log_target;

    pub const LOG_ENV: &str = "UNEVEN_MP_LOG";
    pub const WEB_LOG_PARAMETER: &str = "mp_log";

    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub enum LogRole {
        Client,
        Server,
    }

    /// Creates Bevy's single process-wide logger with multiplayer presets.
    ///
    /// Native builds read `UNEVEN_MP_LOG`; WASM reads `?mp_log=...`. Use
    /// [`multiplayer_log_plugin_with`] when a launcher or configuration store
    /// supplies the setting before the `App` is constructed.
    pub fn multiplayer_log_plugin(role: LogRole) -> LogPlugin {
        let spec = platform_log_spec();
        multiplayer_log_plugin_with(role, spec.as_deref().unwrap_or("normal"))
    }

    pub fn multiplayer_log_plugin_with(role: LogRole, spec: &str) -> LogPlugin {
        LogPlugin {
            level: Level::WARN,
            filter: multiplayer_log_filter(role, spec),
            ..Default::default()
        }
    }

    /// Converts a friendly profile/category list into Bevy `EnvFilter`
    /// directives. `RUST_LOG` can still add or override raw directives.
    pub fn multiplayer_log_filter(role: LogRole, spec: &str) -> String {
        let mut filter = format!("{DEFAULT_FILTER},{}=warn", log_target::ROOT);
        let normalized = spec.trim().to_ascii_lowercase();

        match normalized.as_str() {
            "" | "normal" => add_normal_targets(&mut filter, role),
            "off" => push_directive(&mut filter, log_target::ROOT, "off"),
            "debug" => push_directive(&mut filter, log_target::ROOT, "debug"),
            "trace" => push_directive(&mut filter, log_target::ROOT, "trace"),
            custom => {
                for token in custom.split(',').map(str::trim).filter(|s| !s.is_empty()) {
                    if token == "normal" {
                        add_normal_targets(&mut filter, role);
                        continue;
                    }
                    let (category, requested_level) = token.split_once('=').unwrap_or((token, ""));
                    let Some(target) = category_target(category) else {
                        continue;
                    };
                    let level = valid_level(requested_level)
                        .unwrap_or_else(|| if category == "wire" { "trace" } else { "debug" });
                    push_directive(&mut filter, target, level);
                }
            }
        }
        filter
    }

    fn add_normal_targets(filter: &mut String, role: LogRole) {
        match role {
            LogRole::Client => {
                push_directive(filter, log_target::CLIENT, "info");
                push_directive(filter, log_target::SESSION, "info");
            }
            LogRole::Server => {
                push_directive(filter, log_target::SERVER, "info");
                push_directive(filter, log_target::SESSION, "info");
                push_directive(filter, log_target::COMMAND, "info");
                push_directive(filter, log_target::GAME, "info");
            }
        }
    }

    fn category_target(category: &str) -> Option<&'static str> {
        match category {
            "all" => Some(log_target::ROOT),
            "server" => Some(log_target::SERVER),
            "client" => Some(log_target::CLIENT),
            "session" => Some(log_target::SESSION),
            "command" => Some(log_target::COMMAND),
            "wire" => Some(log_target::WIRE),
            "game" => Some(log_target::GAME),
            _ => None,
        }
    }

    fn valid_level(level: &str) -> Option<&str> {
        matches!(level, "off" | "error" | "warn" | "info" | "debug" | "trace").then_some(level)
    }

    fn push_directive(filter: &mut String, target: &str, level: &str) {
        filter.push(',');
        filter.push_str(target);
        filter.push('=');
        filter.push_str(level);
    }

    #[cfg(not(target_family = "wasm"))]
    fn platform_log_spec() -> Option<String> {
        std::env::var(LOG_ENV).ok()
    }

    #[cfg(target_family = "wasm")]
    fn platform_log_spec() -> Option<String> {
        let query = web_sys::window()?.location().search().ok()?;
        query
            .trim_start_matches('?')
            .split('&')
            .filter_map(|pair| pair.split_once('='))
            .find_map(|(key, value)| {
                (key == WEB_LOG_PARAMETER).then(|| {
                    value
                        .replace("%2C", ",")
                        .replace("%2c", ",")
                        .replace("%3D", "=")
                        .replace("%3d", "=")
                })
            })
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn normal_profile_is_role_specific_and_keeps_wire_quiet() {
            let client = multiplayer_log_filter(LogRole::Client, "normal");
            assert!(client.contains("uneven_multiplayer::client=info"));
            assert!(!client.contains("uneven_multiplayer::wire=trace"));

            let server = multiplayer_log_filter(LogRole::Server, "normal");
            assert!(server.contains("uneven_multiplayer::command=info"));
            assert!(server.contains("uneven_multiplayer::game=info"));
        }

        #[test]
        fn category_list_enables_wire_at_trace_and_explicit_levels() {
            let filter =
                multiplayer_log_filter(LogRole::Server, "normal,wire,command=trace,game=off");
            assert!(filter.contains("uneven_multiplayer::wire=trace"));
            assert!(filter.contains("uneven_multiplayer::command=trace"));
            assert!(filter.contains("uneven_multiplayer::game=off"));
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ConnectionStatus {
    Disconnected,
    Connecting,
    Handshaking,
    Waiting,
    Connected,
    Rejected,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PeerConnectionChange {
    pub player_id: PlayerId,
    pub connected: bool,
}

#[derive(Resource)]
pub struct MultiplayerClient<V: Send + Sync + 'static> {
    pub status: ConnectionStatus,
    pub player_id: Option<PlayerId>,
    pub seat_id: Option<SeatId>,
    pub resume_token: Option<String>,
    pub revision: Revision,
    pub view: Option<V>,
    pub last_error: Option<String>,
    pub players: Vec<PlayerInfo>,
    pub last_peer_change: Option<PeerConnectionChange>,
    pub peer_change_id: u64,
    settings: Option<ClientSettings>,
    next_command_id: u64,
    outbox: Vec<Vec<u8>>,
    hello_sent: bool,
    disconnect_requested: bool,
}

impl<V: Send + Sync + 'static> Default for MultiplayerClient<V> {
    fn default() -> Self {
        Self {
            status: ConnectionStatus::Disconnected,
            player_id: None,
            seat_id: None,
            resume_token: None,
            revision: Revision::default(),
            view: None,
            last_error: None,
            players: Vec::new(),
            last_peer_change: None,
            peer_change_id: 0,
            settings: None,
            next_command_id: 1,
            outbox: Vec::new(),
            hello_sent: false,
            disconnect_requested: false,
        }
    }
}

impl<V: Send + Sync + 'static> MultiplayerClient<V> {
    pub fn connect(&mut self, settings: ClientSettings) {
        info!(
            target: log_target::CLIENT,
            server_url = %settings.server_url,
            game_id = %settings.game_id,
            build_version = %settings.build_version,
            has_resume_token = self.resume_token.is_some(),
            "connection requested"
        );
        self.settings = Some(settings);
        self.status = ConnectionStatus::Connecting;
        self.last_error = None;
        self.view = None;
        self.last_peer_change = None;
        self.hello_sent = false;
        self.disconnect_requested = false;
        self.outbox.clear();
    }

    pub fn disconnect(&mut self) {
        if self.status == ConnectionStatus::Disconnected {
            return;
        }
        info!(
            target: log_target::SESSION,
            player_id = self.player_id.map(|id| id.0),
            revision = self.revision.0,
            "client requested to leave multiplayer session"
        );
        self.disconnect_requested = true;
        self.outbox.clear();
    }

    pub fn player(&self, player_id: PlayerId) -> Option<&PlayerInfo> {
        self.players
            .iter()
            .find(|player| player.player_id == player_id)
    }

    pub fn send_command<C: Serialize>(&mut self, command: C) -> Result<(), String> {
        if self.status != ConnectionStatus::Connected {
            return Err("The multiplayer session is not ready".to_owned());
        }
        let command_id = self.next_command_id;
        self.next_command_id = self.next_command_id.saturating_add(1);
        let message = ClientMessage::Command {
            command_id,
            expected_revision: self.revision,
            command,
        };
        let bytes = encode(&message).map_err(|error| {
            error!(
                target: log_target::CLIENT,
                command_id,
                revision = self.revision.0,
                reason = %error,
                "failed to encode command"
            );
            error.to_string()
        })?;
        debug!(
            target: log_target::COMMAND,
            player_id = self.player_id.map(|id| id.0),
            command_id,
            expected_revision = self.revision.0,
            bytes = bytes.len(),
            "command queued by client"
        );
        self.outbox.push(bytes);
        Ok(())
    }
}

#[derive(Debug, Clone)]
pub struct ClientSettings {
    pub server_url: String,
    pub game_id: String,
    pub build_version: String,
    pub display_name: String,
}

pub struct MultiplayerClientPlugin<C, V>(PhantomData<fn() -> (C, V)>);

impl<C, V> Default for MultiplayerClientPlugin<C, V> {
    fn default() -> Self {
        Self(PhantomData)
    }
}

impl<C, V> Plugin for MultiplayerClientPlugin<C, V>
where
    C: Clone + Serialize + DeserializeOwned + Send + Sync + 'static,
    V: Clone + Serialize + DeserializeOwned + Send + Sync + 'static,
{
    fn build(&self, app: &mut App) {
        app.add_plugins(WebSocketClientPlugin)
            .init_resource::<MultiplayerClient<V>>()
            .add_observer(on_disconnected::<V>)
            .add_systems(
                Update,
                (
                    begin_connection::<V>,
                    exchange_messages::<C, V>,
                    end_connection::<V>,
                )
                    .chain(),
            );
    }
}

fn begin_connection<V: Send + Sync + 'static>(
    mut commands: Commands,
    mut client: ResMut<MultiplayerClient<V>>,
    endpoints: Query<Entity, With<aeronet::io::SessionEndpoint>>,
) {
    if client.status != ConnectionStatus::Connecting || !endpoints.is_empty() {
        return;
    }
    let Some(settings) = &client.settings else {
        client.status = ConnectionStatus::Rejected;
        client.last_error = Some("Missing client settings".to_owned());
        error!(
            target: log_target::CLIENT,
            "cannot connect without client settings"
        );
        return;
    };

    #[cfg(not(target_family = "wasm"))]
    let config = ClientConfig::builder().with_no_cert_validation();
    #[cfg(target_family = "wasm")]
    let config = ClientConfig;

    commands.spawn_empty().queue(WebSocketClient::connect(
        config,
        settings.server_url.clone(),
    ));
    info!(
        target: log_target::SESSION,
        server_url = %settings.server_url,
        game_id = %settings.game_id,
        "transport connection started"
    );
    client.status = ConnectionStatus::Handshaking;
}

fn exchange_messages<C, V>(
    mut client: ResMut<MultiplayerClient<V>>,
    mut sessions: Query<&mut Session>,
) where
    C: Clone + Serialize + DeserializeOwned + Send + Sync + 'static,
    V: Clone + Serialize + DeserializeOwned + Send + Sync + 'static,
{
    let Ok(mut session) = sessions.single_mut() else {
        return;
    };
    if !client.hello_sent {
        let Some(settings) = &client.settings else {
            return;
        };
        let hello = ClientMessage::<C>::Hello(Hello {
            game_id: settings.game_id.clone(),
            protocol_version: uneven_multiplayer_protocol::PROTOCOL_VERSION,
            build_version: settings.build_version.clone(),
            display_name: settings.display_name.clone(),
            resume_token: client.resume_token.clone(),
        });
        match encode(&hello) {
            Ok(bytes) => {
                debug!(
                    target: log_target::SESSION,
                    game_id = %settings.game_id,
                    protocol_version = uneven_multiplayer_protocol::PROTOCOL_VERSION,
                    has_resume_token = client.resume_token.is_some(),
                    bytes = bytes.len(),
                    "handshake queued"
                );
                client.outbox.push(bytes);
            }
            Err(error) => {
                client.status = ConnectionStatus::Rejected;
                client.last_error = Some(error.to_string());
                error!(
                    target: log_target::CLIENT,
                    reason = %error,
                    "failed to encode handshake"
                );
                return;
            }
        }
        client.hello_sent = true;
    }

    let outbox = std::mem::take(&mut client.outbox);
    for bytes in outbox {
        trace!(
            target: log_target::WIRE,
            direction = "client_to_server",
            bytes = bytes.len(),
            "sending frame"
        );
        session.send.push(bytes.into());
    }

    let incoming: Vec<_> = session
        .recv
        .drain(..)
        .map(|packet| packet.payload)
        .collect();
    for payload in incoming {
        trace!(
            target: log_target::WIRE,
            direction = "server_to_client",
            bytes = payload.len(),
            "received frame"
        );
        match decode::<ServerMessage<V>>(&payload) {
            Ok(message) => {
                trace!(
                    target: log_target::WIRE,
                    direction = "server_to_client",
                    message_kind = message.kind(),
                    bytes = payload.len(),
                    "decoded frame"
                );
                apply_server_message(&mut client, message);
            }
            Err(error) => {
                client.last_error = Some(format!("Invalid server message: {error}"));
                warn!(
                    target: log_target::WIRE,
                    direction = "server_to_client",
                    bytes = payload.len(),
                    reason = %error,
                    "invalid server frame"
                );
            }
        }
    }
}

fn end_connection<V: Send + Sync + 'static>(
    mut commands: Commands,
    client: Res<MultiplayerClient<V>>,
    endpoints: Query<Entity, With<aeronet::io::SessionEndpoint>>,
) {
    if !client.disconnect_requested {
        return;
    }
    for entity in &endpoints {
        commands.trigger(Disconnect::new(entity, "player left match"));
    }
}

fn apply_server_message<V: Send + Sync + 'static>(
    client: &mut MultiplayerClient<V>,
    message: ServerMessage<V>,
) {
    match message {
        ServerMessage::Welcome {
            player_id,
            seat_id,
            resume_token,
            ..
        } => {
            client.player_id = Some(player_id);
            client.seat_id = Some(seat_id);
            client.resume_token = Some(resume_token);
            client.status = ConnectionStatus::Waiting;
            info!(
                target: log_target::SESSION,
                player_id = player_id.0,
                seat_id = seat_id.0,
                "handshake accepted"
            );
        }
        ServerMessage::Waiting {
            connected_players,
            required_players,
        } => {
            client.status = ConnectionStatus::Waiting;
            info!(
                target: log_target::SESSION,
                connected_players,
                required_players,
                "waiting for players"
            );
        }
        ServerMessage::Roster { players } => {
            debug!(
                target: log_target::SESSION,
                players = players.len(),
                "player roster updated"
            );
            client.players = players;
        }
        ServerMessage::PeerConnection {
            player_id,
            connected,
        } => {
            client.status = if connected {
                ConnectionStatus::Connected
            } else {
                ConnectionStatus::Waiting
            };
            client.peer_change_id = client.peer_change_id.saturating_add(1);
            client.last_peer_change = Some(PeerConnectionChange {
                player_id,
                connected,
            });
            info!(
                target: log_target::SESSION,
                player_id = player_id.0,
                connected,
                "peer connection changed"
            );
        }
        ServerMessage::Snapshot { revision, view } => {
            let previous_revision = client.revision;
            client.revision = revision;
            client.view = Some(view);
            client.status = ConnectionStatus::Connected;
            client.last_error = None;
            debug!(
                target: log_target::CLIENT,
                player_id = client.player_id.map(|id| id.0),
                previous_revision = previous_revision.0,
                revision = revision.0,
                "authoritative snapshot applied"
            );
        }
        ServerMessage::Rejected {
            command_id,
            code,
            message,
            current_revision,
        } => {
            warn!(
                target: log_target::COMMAND,
                player_id = client.player_id.map(|id| id.0),
                ?command_id,
                rejection_code = %code,
                revision = current_revision.0,
                reason = %message,
                "server rejected request"
            );
            client.last_error = Some(message);
        }
        ServerMessage::Pong { nonce } => {
            trace!(target: log_target::SESSION, nonce, "pong received");
        }
    }
}

fn on_disconnected<V: Send + Sync + 'static>(
    _trigger: On<Disconnected>,
    mut client: ResMut<MultiplayerClient<V>>,
) {
    if client.disconnect_requested {
        info!(
            target: log_target::SESSION,
            player_id = client.player_id.map(|id| id.0),
            revision = client.revision.0,
            "client left multiplayer session"
        );
    } else {
        warn!(
            target: log_target::SESSION,
            player_id = client.player_id.map(|id| id.0),
            revision = client.revision.0,
            "transport disconnected unexpectedly"
        );
    }
    client.status = ConnectionStatus::Disconnected;
    client.view = None;
    if client.disconnect_requested {
        client.last_error = None;
    } else {
        client
            .last_error
            .get_or_insert_with(|| "Connection closed".to_owned());
    }
    client.disconnect_requested = false;
    client.hello_sent = false;
}

#[cfg(test)]
mod client_tests {
    use super::*;

    #[test]
    fn roster_and_peer_disconnect_are_exposed_to_the_game_ui() {
        let mut client = MultiplayerClient::<()>::default();
        apply_server_message(
            &mut client,
            ServerMessage::Roster {
                players: vec![
                    PlayerInfo {
                        player_id: PlayerId(0),
                        seat_id: SeatId(0),
                        display_name: "Alice".to_owned(),
                    },
                    PlayerInfo {
                        player_id: PlayerId(1),
                        seat_id: SeatId(1),
                        display_name: "Bob".to_owned(),
                    },
                ],
            },
        );
        apply_server_message(
            &mut client,
            ServerMessage::PeerConnection {
                player_id: PlayerId(1),
                connected: false,
            },
        );

        assert_eq!(
            client
                .player(PlayerId(1))
                .map(|player| player.display_name.as_str()),
            Some("Bob")
        );
        assert_eq!(
            client.last_peer_change,
            Some(PeerConnectionChange {
                player_id: PlayerId(1),
                connected: false,
            })
        );
        assert_eq!(client.peer_change_id, 1);
        assert_eq!(client.status, ConnectionStatus::Waiting);
    }

    #[test]
    fn requested_disconnect_gracefully_despawns_the_session() {
        let mut app = App::new();
        app.add_plugins(aeronet::io::AeronetIoPlugin)
            .init_resource::<MultiplayerClient<()>>()
            .add_observer(on_disconnected::<()>)
            .add_systems(Update, end_connection::<()>);
        let endpoint = app.world_mut().spawn(aeronet::io::SessionEndpoint).id();
        {
            let mut client = app.world_mut().resource_mut::<MultiplayerClient<()>>();
            client.status = ConnectionStatus::Connected;
            client.disconnect();
        }

        app.update();

        let client = app.world().resource::<MultiplayerClient<()>>();
        assert_eq!(client.status, ConnectionStatus::Disconnected);
        assert!(client.last_error.is_none());
        assert!(app.world().get_entity(endpoint).is_err());
    }
}
