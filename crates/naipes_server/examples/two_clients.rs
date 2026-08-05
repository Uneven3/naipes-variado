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

#[derive(Component, Debug, Clone, Copy)]
struct SmokeClient(usize);

#[derive(Resource)]
struct SmokeState {
    sent_play: bool,
    revision_two_seen: [bool; 2],
    roster_seen: [bool; 2],
    second_client_closed: bool,
    peer_disconnect_seen: bool,
    timeout: Timer,
}

impl Default for SmokeState {
    fn default() -> Self {
        Self {
            sent_play: false,
            revision_two_seen: [false; 2],
            roster_seen: [false; 2],
            second_client_closed: false,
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
            .spawn(SmokeClient(index))
            .queue(WebSocketClient::connect(config, target.clone()));
    }
}

fn send_hello(mut clients: Query<(&SmokeClient, &mut Session), Added<Session>>) {
    for (client, mut session) in &mut clients {
        let message = ClientMessage::<Accion>::Hello(Hello {
            game_id: TRUCO_GAME_ID.to_owned(),
            protocol_version: PROTOCOL_VERSION,
            build_version: "smoke-test".to_owned(),
            display_name: format!("Smoke {}", client.0 + 1),
            resume_token: None,
        });
        let bytes = encode(&message).expect("smoke Hello should encode");
        session.send.push(bytes.into());
    }
}

fn exchange(
    mut commands: Commands,
    mut clients: Query<(Entity, &SmokeClient, &mut Session)>,
    mut state: ResMut<SmokeState>,
    mut exit: MessageWriter<AppExit>,
) {
    let mut second_client_entity = None;
    for (entity, client, mut session) in &mut clients {
        let incoming: Vec<_> = session.recv.drain(..).collect();
        for packet in incoming {
            let message: ServerMessage<TrucoView> =
                decode(&packet.payload).expect("server message should decode");
            match message {
                ServerMessage::Roster { players } => {
                    let names: Vec<_> = players
                        .iter()
                        .map(|player| player.display_name.as_str())
                        .collect();
                    if names == ["Smoke 1", "Smoke 2"] {
                        state.roster_seen[client.0] = true;
                    }
                }
                ServerMessage::Snapshot {
                    revision: Revision(1),
                    view,
                } if client.0 == 0 && !state.sent_play => {
                    let command = view
                        .legal_actions
                        .first()
                        .copied()
                        .expect("first player should have a legal action");
                    let command = ClientMessage::Command {
                        command_id: 1,
                        expected_revision: Revision(1),
                        command,
                    };
                    let bytes = encode(&command).expect("smoke command should encode");
                    session.send.push(bytes.into());
                    state.sent_play = true;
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
                    state.revision_two_seen[client.0] = true;
                }
                ServerMessage::PeerConnection {
                    player_id: PlayerId(1),
                    connected: false,
                } if client.0 == 0 => {
                    state.peer_disconnect_seen = true;
                }
                ServerMessage::Rejected { code, message, .. } => {
                    panic!("server rejected smoke client: {code}: {message}");
                }
                _ => {}
            }
        }
        if client.0 == 1 {
            second_client_entity = Some(entity);
        }
    }
    if state.revision_two_seen.into_iter().all(|seen| seen) && !state.second_client_closed {
        let entity = second_client_entity.expect("second smoke client should still exist");
        commands.entity(entity).despawn();
        state.second_client_closed = true;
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
