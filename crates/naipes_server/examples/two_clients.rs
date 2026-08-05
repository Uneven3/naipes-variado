//! Opens two real WebSocket sessions, plays one authoritative action and
//! checks that closing a client pauses the match for the other one.
//!
//! Run the dev server first:
//! ```text
//! cargo run -p naipes_server
//! cargo run -p naipes_server --example two_clients
//! ```

use aeronet::io::Session;
use aeronet_websocket::client::{WebSocketClient, WebSocketClientPlugin};
use bevy::prelude::*;
use naipes_bevy::{
    model::Accion,
    network::{TRUCO_GAME_ID, TrucoView},
};
use uneven_multiplayer_bevy::client_tls_config;
use uneven_multiplayer_bevy::logging::{LogRole, multiplayer_log_plugin};
use uneven_multiplayer_protocol::{
    ClientMessage, Hello, PROTOCOL_VERSION, PlayerId, Revision, ServerMessage, decode, encode,
    log_target,
};

/// Local index of a smoke client. It says nothing about the seat: the server
/// assigns seats in handshake arrival order, which is a race between two
/// connections opened at the same time, so every assertion below keys off the
/// `player_id` the server sent in `Welcome`.
#[derive(Component, Debug, Clone, Copy)]
struct SmokeClient {
    index: usize,
    player_id: Option<PlayerId>,
}

#[derive(Resource)]
struct SmokeState {
    sent_play: bool,
    revision_two_seen: [bool; 2],
    roster_seen: [bool; 2],
    closed_player: Option<PlayerId>,
    peer_disconnect_seen: bool,
    timeout: Timer,
}

impl Default for SmokeState {
    fn default() -> Self {
        Self {
            sent_play: false,
            revision_two_seen: [false; 2],
            roster_seen: [false; 2],
            closed_player: None,
            peer_disconnect_seen: false,
            timeout: Timer::from_seconds(10.0, TimerMode::Once),
        }
    }
}

fn main() -> AppExit {
    App::new()
        .add_plugins((
            MinimalPlugins,
            multiplayer_log_plugin(LogRole::Client),
            WebSocketClientPlugin,
        ))
        .init_resource::<SmokeState>()
        .add_systems(Startup, connect_clients)
        .add_systems(Update, (send_hello, exchange, enforce_timeout).chain())
        .run()
}

fn connect_clients(mut commands: Commands) {
    let target =
        std::env::var("NAIPES_SERVER_URL").unwrap_or_else(|_| "wss://127.0.0.1:25570".to_owned());
    for index in 0..2 {
        let config = client_tls_config(&target);
        commands
            .spawn(SmokeClient {
                index,
                player_id: None,
            })
            .queue(WebSocketClient::connect(config, target.clone()));
    }
}

fn send_hello(mut clients: Query<(&SmokeClient, &mut Session), Added<Session>>) {
    for (client, mut session) in &mut clients {
        let message = ClientMessage::<Accion>::Hello(Hello {
            game_id: TRUCO_GAME_ID.to_owned(),
            protocol_version: PROTOCOL_VERSION,
            build_version: "smoke-test".to_owned(),
            display_name: format!("Smoke {}", client.index + 1),
            resume_token: None,
        });
        let bytes = encode(&message).expect("smoke Hello should encode");
        session.send.push(bytes.into());
    }
}

fn exchange(
    mut commands: Commands,
    mut clients: Query<(Entity, &mut SmokeClient, &mut Session)>,
    mut state: ResMut<SmokeState>,
    mut exit: MessageWriter<AppExit>,
) {
    let mut second_client = None;
    for (entity, mut client, mut session) in &mut clients {
        let incoming: Vec<_> = session.recv.drain(..).collect();
        for packet in incoming {
            let message: ServerMessage<TrucoView> =
                decode(&packet.payload).expect("server message should decode");
            match message {
                ServerMessage::Welcome { player_id, .. } => {
                    client.player_id = Some(player_id);
                }
                ServerMessage::Roster { players } => {
                    let mut names: Vec<_> = players
                        .iter()
                        .map(|player| player.display_name.as_str())
                        .collect();
                    names.sort_unstable();
                    if names == ["Smoke 1", "Smoke 2"] {
                        state.roster_seen[client.index] = true;
                    }
                }
                // Only the dealing player has legal actions on revision 1, and
                // which local client that is depends on the seating race.
                ServerMessage::Snapshot {
                    revision: Revision(1),
                    view,
                } if !state.sent_play => {
                    if let Some(command) = view.legal_actions.first().copied() {
                        let command = ClientMessage::Command {
                            command_id: 1,
                            expected_revision: Revision(1),
                            command,
                        };
                        let bytes = encode(&command).expect("smoke command should encode");
                        session.send.push(bytes.into());
                        state.sent_play = true;
                    }
                }
                ServerMessage::Snapshot {
                    revision: Revision(2),
                    view,
                } => {
                    let opponent = view.viewer.otro();
                    assert!(
                        view.partida.ronda.manos[opponent.indice()].is_empty(),
                        "wire snapshot leaked the opponent hand"
                    );
                    state.revision_two_seen[client.index] = true;
                }
                ServerMessage::PeerConnection {
                    player_id,
                    connected: false,
                } if state.closed_player == Some(player_id) => {
                    state.peer_disconnect_seen = true;
                }
                ServerMessage::Rejected { code, message, .. } => {
                    panic!("server rejected smoke client: {code}: {message}");
                }
                _ => {}
            }
        }
        if client.index == 1 {
            second_client = Some((entity, client.player_id));
        }
    }
    if state.revision_two_seen.into_iter().all(|seen| seen) && state.closed_player.is_none() {
        let (entity, player_id) = second_client.expect("second smoke client should still exist");
        let player_id = player_id.expect("second smoke client should know its player id");
        commands.entity(entity).despawn();
        state.closed_player = Some(player_id);
    }
    if state.roster_seen.into_iter().all(|seen| seen) && state.peer_disconnect_seen {
        info!(
            target: log_target::CLIENT,
            revision = 2,
            clients = 2,
            "smoke test completed with roster and peer disconnect"
        );
        exit.write(AppExit::Success);
    }
}

fn enforce_timeout(
    time: Res<Time>,
    mut state: ResMut<SmokeState>,
    mut exit: MessageWriter<AppExit>,
) {
    if state.timeout.tick(time.delta()).just_finished() {
        error!(
            target: log_target::CLIENT,
            timeout_seconds = 10,
            "smoke test timed out"
        );
        exit.write(AppExit::error());
    }
}
