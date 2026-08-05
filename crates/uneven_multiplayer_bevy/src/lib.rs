use std::marker::PhantomData;
use std::time::Duration;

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

/// Reading configuration from the page URL when the client runs in a browser.
///
/// A shared link normally arrives percent-encoded (`?server=wss%3A%2F%2Fhost`),
/// so every reader has to decode; doing it in one place keeps the server URL,
/// the player name and the log profile consistent.
pub mod web {
    /// Decodes `%XX` escapes and `+` as space, leaving anything malformed
    /// untouched rather than dropping it.
    pub fn percent_decode(value: &str) -> String {
        let bytes = value.as_bytes();
        let mut decoded = Vec::with_capacity(bytes.len());
        let mut index = 0;
        while index < bytes.len() {
            match bytes[index] {
                b'+' => {
                    decoded.push(b' ');
                    index += 1;
                }
                b'%' if index + 2 < bytes.len() => {
                    let high = (bytes[index + 1] as char).to_digit(16);
                    let low = (bytes[index + 2] as char).to_digit(16);
                    match (high, low) {
                        (Some(high), Some(low)) => {
                            #[expect(
                                clippy::cast_possible_truncation,
                                reason = "both digits are hexadecimal, so the value fits in a byte"
                            )]
                            decoded.push((high * 16 + low) as u8);
                            index += 3;
                        }
                        _ => {
                            decoded.push(bytes[index]);
                            index += 1;
                        }
                    }
                }
                byte => {
                    decoded.push(byte);
                    index += 1;
                }
            }
        }
        String::from_utf8_lossy(&decoded).into_owned()
    }

    /// Reads and decodes one query parameter of the current page.
    #[cfg(target_family = "wasm")]
    pub fn query_parameter(key: &str) -> Option<String> {
        let query = web_sys::window()?.location().search().ok()?;
        parameter_from_query(&query, key)
    }

    /// Reads one decoded parameter out of a query string, with or without its
    /// leading `?`. Split out from [`query_parameter`] so it is testable on
    /// every platform, not only in a browser.
    pub fn parameter_from_query(query: &str, key: &str) -> Option<String> {
        query
            .trim_start_matches('?')
            .split('&')
            .filter_map(|pair| pair.split_once('='))
            .find_map(|(name, value)| (name == key).then(|| percent_decode(value)))
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn percent_encoded_urls_and_lists_survive_decoding() {
            assert_eq!(
                percent_decode("wss%3A%2F%2Ftruco.example%3A25570"),
                "wss://truco.example:25570"
            );
            assert_eq!(percent_decode("client%2Csession"), "client,session");
            assert_eq!(percent_decode("command%3Dtrace"), "command=trace");
            assert_eq!(percent_decode("Ana+Mar%C3%ADa"), "Ana María");
            assert_eq!(percent_decode("wss://plain.example"), "wss://plain.example");
        }

        #[test]
        fn malformed_escapes_are_kept_verbatim() {
            assert_eq!(percent_decode("100%"), "100%");
            assert_eq!(percent_decode("%zz"), "%zz");
        }

        #[test]
        fn a_parameter_is_found_regardless_of_its_position() {
            let query = "?mp_log=wire&server=wss%3A%2F%2Fhost&name=Bob";
            assert_eq!(
                parameter_from_query(query, "server").as_deref(),
                Some("wss://host")
            );
            assert_eq!(parameter_from_query(query, "name").as_deref(), Some("Bob"));
            assert_eq!(parameter_from_query(query, "missing"), None);
        }
    }
}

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
        crate::web::query_parameter(WEB_LOG_PARAMETER)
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
    Reconnecting,
    Rejected,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PeerConnectionChange {
    pub player_id: PlayerId,
    pub connected: bool,
}

/// A rejection that answered one command, not the session.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommandRejection {
    pub command_id: u64,
    pub code: String,
    pub message: String,
    pub current_revision: Revision,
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
    /// Last rejection that answered a command instead of the session. The
    /// server does not send a snapshot with it, so the game layer has to
    /// notice the counter change to leave whatever "waiting" state it entered
    /// when the command was sent.
    pub last_command_rejection: Option<CommandRejection>,
    pub command_rejection_id: u64,
    settings: Option<ClientSettings>,
    next_command_id: u64,
    outbox: Vec<Vec<u8>>,
    hello_sent: bool,
    disconnect_requested: bool,
    reconnect_attempt: u32,
    reconnect_wait: Option<Timer>,
    ping_interval: Duration,
    pong_timeout: Duration,
    last_ping_sent_at: Duration,
    pending_ping: Option<(u64, Duration)>,
    next_ping_nonce: u64,
    last_pong_at: Option<Duration>,
    last_rtt: Option<Duration>,
}

const PING_INTERVAL: Duration = Duration::from_secs(5);
const PONG_TIMEOUT: Duration = Duration::from_secs(15);
const BACKOFF_INITIAL: Duration = Duration::from_secs(1);
const BACKOFF_MAX: Duration = Duration::from_secs(30);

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
            last_command_rejection: None,
            command_rejection_id: 0,
            settings: None,
            next_command_id: 1,
            outbox: Vec::new(),
            hello_sent: false,
            disconnect_requested: false,
            reconnect_attempt: 0,
            reconnect_wait: None,
            ping_interval: PING_INTERVAL,
            pong_timeout: PONG_TIMEOUT,
            last_ping_sent_at: Duration::ZERO,
            pending_ping: None,
            next_ping_nonce: 1,
            last_pong_at: None,
            last_rtt: None,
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
        self.resume_token = None;
        self.player_id = None;
        self.seat_id = None;
        self.revision = Revision::default();
        self.players = Vec::new();
        self.peer_change_id = 0;
        self.last_command_rejection = None;
        self.command_rejection_id = 0;
        self.next_command_id = 1;
        self.reconnect_attempt = 0;
        self.reconnect_wait = None;
        self.pending_ping = None;
        self.last_ping_sent_at = Duration::ZERO;
        self.last_pong_at = None;
        self.last_rtt = None;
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
        if self.status == ConnectionStatus::Reconnecting {
            self.status = ConnectionStatus::Disconnected;
            self.reconnect_wait = None;
        }
        self.resume_token = None;
        self.disconnect_requested = true;
        self.outbox.clear();
    }

    /// Abandons a session deliberately and stops any automatic reconnect.
    pub fn quit(&mut self) {
        self.disconnect();
    }

    /// Retries the reconnect now, resetting the backoff to its initial delay.
    pub fn retry_reconnect(&mut self) {
        if self.status != ConnectionStatus::Reconnecting {
            return;
        }
        self.reconnect_attempt = 0;
        self.reconnect_wait = None;
        self.last_error = None;
        info!(
            target: log_target::SESSION,
            "manual reconnect requested by the player"
        );
    }

    /// Number of reconnect attempts launched since the session was lost.
    pub fn reconnect_attempt(&self) -> u32 {
        self.reconnect_attempt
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
                    heartbeat::<C, V>,
                    exchange_messages::<C, V>,
                    end_connection::<V>,
                )
                    .chain(),
            );
    }
}

fn begin_connection<V>(
    mut commands: Commands,
    time: Res<Time>,
    mut client: ResMut<MultiplayerClient<V>>,
    endpoints: Query<Entity, With<aeronet::io::SessionEndpoint>>,
) where
    V: Send + Sync + 'static,
{
    if client.disconnect_requested {
        return;
    }
    let reconnecting = client.status == ConnectionStatus::Reconnecting;
    if client.status != ConnectionStatus::Connecting && !reconnecting {
        return;
    }
    if !endpoints.is_empty() {
        return;
    }
    if reconnecting {
        let ready = match &mut client.reconnect_wait {
            Some(timer) => {
                timer.tick(time.delta());
                timer.is_finished()
            }
            None => true,
        };
        if !ready {
            return;
        }
        client.reconnect_attempt = client.reconnect_attempt.saturating_add(1);
        info!(
            target: log_target::SESSION,
            attempt = client.reconnect_attempt,
            "reconnect attempt starting"
        );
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
    let config = client_tls_config(&settings.server_url);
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
        reconnecting,
        "transport connection started"
    );
    client.status = ConnectionStatus::Handshaking;
}

/// How a native client negotiates the TLS layer for a given server URL.
///
/// `ws://` URLs connect without encryption (for a loopback server behind a
/// TLS-terminating proxy). Loopback and `wss://` URLs skip certificate
/// validation only in development: loopback hosts always do (they serve
/// self-signed certificates), and `NAIPES_TLS_INSECURE=1` forces it for any
/// host. Everything else validates against the WebPKI roots bundled with
/// `webpki-roots`, which also works on platforms without a usable native
/// store (Android).
#[cfg(not(target_family = "wasm"))]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ClientTlsMode {
    Encryption,
    NoCertValidation,
    WebPkiRoots,
}

#[cfg(not(target_family = "wasm"))]
fn client_tls_mode_with(server_url: &str, insecure_override: bool) -> ClientTlsMode {
    if server_url.starts_with("ws://") {
        ClientTlsMode::Encryption
    } else if insecure_override || is_loopback_url(server_url) {
        ClientTlsMode::NoCertValidation
    } else {
        ClientTlsMode::WebPkiRoots
    }
}

#[cfg(not(target_family = "wasm"))]
fn client_tls_mode(server_url: &str) -> ClientTlsMode {
    let insecure = std::env::var("NAIPES_TLS_INSECURE")
        .ok()
        .is_some_and(|value| matches!(value.as_str(), "1" | "true" | "yes"));
    client_tls_mode_with(server_url, insecure)
}

#[cfg(not(target_family = "wasm"))]
pub fn client_tls_config(server_url: &str) -> ClientConfig {
    match client_tls_mode(server_url) {
        ClientTlsMode::Encryption => ClientConfig::builder().with_no_encryption(),
        ClientTlsMode::NoCertValidation => ClientConfig::builder().with_no_cert_validation(),
        ClientTlsMode::WebPkiRoots => {
            let mut roots = aeronet_websocket::rustls::RootCertStore::empty();
            roots.extend(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());
            let rustls_config = aeronet_websocket::rustls::ClientConfig::builder()
                .with_root_certificates(roots)
                .with_no_client_auth();
            ClientConfig::builder().with_tls_config(rustls_config)
        }
    }
}

#[cfg(not(target_family = "wasm"))]
fn is_loopback_url(server_url: &str) -> bool {
    let without_scheme = server_url
        .strip_prefix("wss://")
        .or_else(|| server_url.strip_prefix("ws://"))
        .unwrap_or(server_url);
    let host = if let Some(rest) = without_scheme.strip_prefix('[') {
        rest.split_once(']')
            .map_or(without_scheme, |(inside, _)| inside)
    } else {
        without_scheme
            .split(['/', ':'])
            .next()
            .unwrap_or(without_scheme)
    };
    matches!(host, "localhost" | "127.0.0.1" | "::1")
}

fn heartbeat<C, V>(
    mut commands: Commands,
    time: Res<Time>,
    mut client: ResMut<MultiplayerClient<V>>,
    sessions: Query<(Entity, &Session), With<aeronet::io::SessionEndpoint>>,
) where
    C: Serialize + Send + Sync + 'static,
    V: Send + Sync + 'static,
{
    if !matches!(
        client.status,
        ConnectionStatus::Handshaking | ConnectionStatus::Waiting | ConnectionStatus::Connected
    ) {
        return;
    }
    let Ok((entity, _)) = sessions.single() else {
        return;
    };
    let now = time.elapsed();
    if let Some((nonce, sent_at)) = client.pending_ping
        && now.saturating_sub(sent_at) > client.pong_timeout
    {
        warn!(
            target: log_target::SESSION,
            nonce,
            timeout_ms = client.pong_timeout.as_millis(),
            "pong timeout; forcing transport reset"
        );
        commands.trigger(Disconnect::new(entity, "pong timeout"));
        client.pending_ping = None;
        return;
    }
    if client.pending_ping.is_none()
        && now.saturating_sub(client.last_ping_sent_at) >= client.ping_interval
    {
        let nonce = client.next_ping_nonce;
        client.next_ping_nonce = client.next_ping_nonce.saturating_add(1);
        if let Ok(bytes) = encode(&ClientMessage::<C>::Ping { nonce }) {
            client.outbox.push(bytes);
        }
        client.pending_ping = Some((nonce, now));
        client.last_ping_sent_at = now;
        trace!(
            target: log_target::SESSION,
            nonce,
            "heartbeat ping queued"
        );
    }
}

fn exchange_messages<C, V>(
    mut client: ResMut<MultiplayerClient<V>>,
    time: Res<Time>,
    mut sessions: Query<&mut Session>,
) where
    C: Clone + Serialize + DeserializeOwned + Send + Sync + 'static,
    V: Clone + Serialize + DeserializeOwned + Send + Sync + 'static,
{
    let Ok(mut session) = sessions.single_mut() else {
        return;
    };
    let now = time.elapsed();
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
                apply_server_message(&mut client, message, now);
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
    now: Duration,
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
            client.last_error = None;
            client.reconnect_attempt = 0;
            client.reconnect_wait = None;
            client.pending_ping = None;
            client.last_pong_at = Some(now);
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
            client.reconnect_wait = None;
            client.pending_ping = None;
            client.last_pong_at = Some(now);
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
            match command_id {
                None => {
                    client.status = ConnectionStatus::Rejected;
                    client.reconnect_wait = None;
                    info!(
                        target: log_target::SESSION,
                        rejection_code = %code,
                        "session rejected; automatic reconnect stopped"
                    );
                }
                Some(command_id) => {
                    // No snapshot follows a command rejection, so publish it as
                    // an event the game layer can react to.
                    client.command_rejection_id = client.command_rejection_id.saturating_add(1);
                    client.last_command_rejection = Some(CommandRejection {
                        command_id,
                        code,
                        message: message.clone(),
                        current_revision,
                    });
                }
            }
            client.last_error = Some(message);
        }
        ServerMessage::Pong { nonce } => client.handle_pong(nonce, now),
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
        client.status = ConnectionStatus::Disconnected;
        client.reconnect_wait = None;
        client.last_error = None;
    } else {
        warn!(
            target: log_target::SESSION,
            player_id = client.player_id.map(|id| id.0),
            revision = client.revision.0,
            attempt = client.reconnect_attempt,
            "transport disconnected unexpectedly; scheduling reconnect"
        );
        client.status = ConnectionStatus::Reconnecting;
        client.view = None;
        client.last_error = None;
        client.pending_ping = None;
        client.outbox.clear();
        client.reconnect_wait = Some(Timer::from_seconds(
            backoff_delay(client.reconnect_attempt).as_secs_f32(),
            TimerMode::Once,
        ));
    }
    client.disconnect_requested = false;
    client.hello_sent = false;
}

fn backoff_delay(attempt: u32) -> Duration {
    let seconds = BACKOFF_INITIAL.as_secs_f32() * 2f32.powi(attempt as i32);
    Duration::from_secs_f32(seconds.min(BACKOFF_MAX.as_secs_f32()))
}

impl<V: Send + Sync + 'static> MultiplayerClient<V> {
    fn handle_pong(&mut self, nonce: u64, now: Duration) {
        if let Some((pending_nonce, sent_at)) = self.pending_ping
            && pending_nonce == nonce
        {
            let rtt = now.saturating_sub(sent_at);
            info!(
                target: log_target::SESSION,
                nonce,
                rtt_ms = rtt.as_millis(),
                "pong received"
            );
            self.last_rtt = Some(rtt);
            self.pending_ping = None;
        }
        self.last_pong_at = Some(now);
    }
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
            Duration::ZERO,
        );
        apply_server_message(
            &mut client,
            ServerMessage::PeerConnection {
                player_id: PlayerId(1),
                connected: false,
            },
            Duration::ZERO,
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

    #[test]
    fn session_rejection_stops_retrying_and_marks_the_status_as_rejected() {
        let mut client = MultiplayerClient::<()> {
            status: ConnectionStatus::Reconnecting,
            reconnect_wait: Some(Timer::from_seconds(2.0, TimerMode::Once)),
            ..Default::default()
        };

        apply_server_message(
            &mut client,
            ServerMessage::Rejected {
                command_id: None,
                code: "resume_token_expired".to_owned(),
                message: "The resume window elapsed".to_owned(),
                current_revision: Revision(3),
            },
            Duration::ZERO,
        );

        assert_eq!(client.status, ConnectionStatus::Rejected);
        assert_eq!(
            client.last_error.as_deref(),
            Some("The resume window elapsed")
        );
        assert!(client.reconnect_wait.is_none());
    }

    #[test]
    fn command_rejection_is_published_without_dropping_the_session() {
        let mut client = MultiplayerClient::<()> {
            status: ConnectionStatus::Connected,
            ..Default::default()
        };

        apply_server_message(
            &mut client,
            ServerMessage::Rejected {
                command_id: Some(4),
                code: "stale_revision".to_owned(),
                message: "Expected revision 7, server is at 8".to_owned(),
                current_revision: Revision(8),
            },
            Duration::ZERO,
        );

        assert_eq!(client.status, ConnectionStatus::Connected);
        assert_eq!(client.command_rejection_id, 1);
        assert_eq!(
            client.last_command_rejection,
            Some(CommandRejection {
                command_id: 4,
                code: "stale_revision".to_owned(),
                message: "Expected revision 7, server is at 8".to_owned(),
                current_revision: Revision(8),
            })
        );
    }

    #[test]
    fn connect_starts_a_clean_session_without_a_resume_token() {
        let mut client = MultiplayerClient::<()> {
            resume_token: Some("abc".to_owned()),
            player_id: Some(PlayerId(0)),
            revision: Revision(9),
            status: ConnectionStatus::Reconnecting,
            reconnect_attempt: 4,
            ..Default::default()
        };

        client.connect(ClientSettings {
            server_url: "wss://example.test".to_owned(),
            game_id: "test".to_owned(),
            build_version: "0.1.0".to_owned(),
            display_name: "Alice".to_owned(),
        });

        assert!(client.resume_token.is_none());
        assert!(client.player_id.is_none());
        assert_eq!(client.revision, Revision::default());
        assert_eq!(client.status, ConnectionStatus::Connecting);
        assert_eq!(client.reconnect_attempt, 0);
    }

    #[test]
    fn pong_matching_the_pending_nonce_reports_rtt_and_clears_it() {
        let mut client = MultiplayerClient::<()> {
            pending_ping: Some((7, Duration::from_secs(2))),
            ..Default::default()
        };

        client.handle_pong(7, Duration::from_secs(2) + Duration::from_millis(50));

        assert!(client.pending_ping.is_none());
        assert_eq!(client.last_rtt, Some(Duration::from_millis(50)));
        assert_eq!(
            client.last_pong_at,
            Some(Duration::from_secs(2) + Duration::from_millis(50))
        );
    }

    #[test]
    fn disconnect_cancels_a_scheduled_reconnect() {
        let mut client = MultiplayerClient::<()> {
            status: ConnectionStatus::Reconnecting,
            reconnect_wait: Some(Timer::from_seconds(4.0, TimerMode::Once)),
            ..Default::default()
        };

        client.disconnect();

        assert_eq!(client.status, ConnectionStatus::Disconnected);
        assert!(client.reconnect_wait.is_none());
        assert!(client.resume_token.is_none());
    }

    #[test]
    fn backoff_grows_with_attempts_and_caps_at_the_maximum() {
        assert_eq!(backoff_delay(0), Duration::from_secs(1));
        assert_eq!(backoff_delay(1), Duration::from_secs(2));
        assert_eq!(backoff_delay(2), Duration::from_secs(4));
        assert_eq!(backoff_delay(5), Duration::from_secs(30));
        assert_eq!(backoff_delay(20), Duration::from_secs(30));
    }
}

#[cfg(all(test, not(target_family = "wasm")))]
mod tls_config_tests {
    use super::*;

    #[test]
    fn loopback_hosts_are_detected_with_and_without_port() {
        for url in [
            "wss://127.0.0.1:25570",
            "wss://127.0.0.1",
            "wss://localhost:25570",
            "ws://localhost",
            "wss://[::1]:25570",
        ] {
            assert!(is_loopback_url(url), "{url} should be loopback");
        }
        for url in ["wss://example.com", "wss://10.0.0.5:25570"] {
            assert!(!is_loopback_url(url), "{url} should not be loopback");
        }
    }

    #[test]
    fn real_urls_validate_by_default_and_plain_urls_disable_encryption() {
        assert_eq!(
            client_tls_mode_with("wss://example.com", false),
            ClientTlsMode::WebPkiRoots
        );
        assert_eq!(
            client_tls_mode_with("wss://10.0.0.5:25570", false),
            ClientTlsMode::WebPkiRoots
        );
        assert_eq!(
            client_tls_mode_with("ws://example.com", false),
            ClientTlsMode::Encryption
        );
    }

    #[test]
    fn loopback_and_insecure_override_skip_certificate_validation() {
        assert_eq!(
            client_tls_mode_with("wss://127.0.0.1:25570", false),
            ClientTlsMode::NoCertValidation
        );
        assert_eq!(
            client_tls_mode_with("wss://localhost:25570", false),
            ClientTlsMode::NoCertValidation
        );
        assert_eq!(
            client_tls_mode_with("wss://example.com", true),
            ClientTlsMode::NoCertValidation
        );
    }

    #[test]
    fn webpki_config_for_a_real_url_builds_without_panicking() {
        let config = client_tls_config("wss://example.com");
        let _ = config;
    }
}
