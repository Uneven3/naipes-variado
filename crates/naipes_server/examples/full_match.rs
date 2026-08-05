//! Plays an entire Truco match to 15 through two real WebSocket clients,
//! forcing a transport drop and a session resume in the middle.
//!
//! Run the dev server first:
//! ```text
//! NAIPES_RESUME_TIMEOUT_SECS=3 NAIPES_MESSAGE_TIMEOUT_SECS=60 cargo run -p naipes_server
//! cargo run -p naipes_server --example full_match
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
    ClientMessage, Hello, PROTOCOL_VERSION, Revision, ServerMessage, decode, encode, log_target,
};

const TIMEOUT_SECONDS: f32 = 180.0;
const DROP_AFTER_REVISION: u64 = 5;

#[derive(Component, Debug)]
struct FullClient {
    role: usize,
    resume_token: Option<String>,
}

#[derive(Resource)]
struct FullState {
    revision_seen: [u64; 2],
    last_view: [Option<(u64, TrucoView)>; 2],
    winner_seen: [bool; 2],
    roster_seen: [bool; 2],
    resume_tokens: [Option<String>; 2],
    command_id: [u64; 2],
    last_acted_revision: [Option<u64>; 2],
    peer_down: bool,
    drop_planned: bool,
    respawn_done: bool,
    drop_timer: Timer,
    timeout: Timer,
}

impl Default for FullState {
    fn default() -> Self {
        Self {
            revision_seen: [0; 2],
            last_view: [None, None],
            winner_seen: [false; 2],
            roster_seen: [false; 2],
            resume_tokens: [None, None],
            command_id: [1, 1],
            last_acted_revision: [None, None],
            peer_down: false,
            drop_planned: false,
            respawn_done: false,
            drop_timer: Timer::from_seconds(1.0, TimerMode::Once),
            timeout: Timer::from_seconds(TIMEOUT_SECONDS, TimerMode::Once),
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
        .init_resource::<FullState>()
        .add_systems(Startup, connect_clients)
        .add_systems(Update, (send_hello, tick_match, enforce_timeout).chain())
        .run()
}

fn target_url() -> String {
    std::env::var("NAIPES_SERVER_URL").unwrap_or_else(|_| "wss://127.0.0.1:25570".to_owned())
}

fn connect_clients(mut commands: Commands) {
    let target = target_url();
    let config = client_tls_config(&target);
    for role in 0..2 {
        commands
            .spawn(FullClient {
                role,
                resume_token: None,
            })
            .queue(WebSocketClient::connect(config.clone(), target.clone()));
    }
}

fn send_hello(mut clients: Query<(&FullClient, &mut Session), Added<Session>>) {
    for (client, mut session) in &mut clients {
        let message = ClientMessage::<Accion>::Hello(Hello {
            game_id: TRUCO_GAME_ID.to_owned(),
            protocol_version: PROTOCOL_VERSION,
            build_version: "smoke-full-match".to_owned(),
            display_name: format!("Full {}", client.role + 1),
            resume_token: client.resume_token.clone(),
        });
        let bytes = encode(&message).expect("full-match Hello should encode");
        session.send.push(bytes.into());
    }
}

/// Deterministic policy that always progresses a strict Truco match:
/// accept pending cantos, declare a forced flor, otherwise play the lowest
/// card. Never initiates optional cantos, so the match always terminates.
fn bot_action(view: &TrucoView) -> Option<Accion> {
    for action in &view.legal_actions {
        if matches!(
            action,
            Accion::QuererTruco
                | Accion::QuererEnvido
                | Accion::QuererFlor
                | Accion::PedirMostrarFlor
        ) {
            return Some(*action);
        }
    }
    for action in &view.legal_actions {
        if matches!(action, Accion::CantarFlor(_)) {
            return Some(*action);
        }
    }
    if view
        .legal_actions
        .iter()
        .any(|action| matches!(action, Accion::Tirar(_)))
    {
        let hand = &view.partida.ronda.manos[view.viewer.indice()];
        let card = *hand
            .iter()
            .min_by_key(|card| card.poder())
            .expect("own hand should not be empty when a card play is legal");
        return Some(Accion::Tirar(card));
    }
    view.legal_actions
        .first()
        .copied()
        .filter(|action| !matches!(action, Accion::IrseAlMazo))
}

fn maybe_send_pending(session: &mut Session, state: &mut FullState, role: usize, rev: u64) {
    let Some((_, view)) = &state.last_view[role] else {
        return;
    };
    if state.peer_down || state.last_acted_revision[role] == Some(rev) {
        return;
    }
    if view.legal_actions.is_empty() || view.partida.ganador.is_some() {
        return;
    }
    let Some(action) = bot_action(view) else {
        return;
    };
    state.last_acted_revision[role] = Some(rev);
    let command = ClientMessage::Command {
        command_id: state.command_id[role],
        expected_revision: Revision(rev),
        command: action,
    };
    state.command_id[role] = state.command_id[role].saturating_add(1);
    let bytes = encode(&command).expect("full-match command should encode");
    session.send.push(bytes.into());
    info!(
        target: log_target::CLIENT,
        role,
        revision = rev,
        action = ?action,
        "full-match action sent"
    );
}

fn tick_match(
    mut commands: Commands,
    time: Res<Time>,
    mut clients: Query<(Entity, &FullClient, &mut Session)>,
    mut state: ResMut<FullState>,
    mut exit: MessageWriter<AppExit>,
) {
    let mut role1_entity = None;

    for (entity, client, mut session) in &mut clients {
        if client.role == 1 {
            role1_entity = Some(entity);
        }
        let role = client.role;
        let incoming: Vec<_> = session.recv.drain(..).collect();
        for packet in incoming {
            let message: ServerMessage<TrucoView> =
                decode(&packet.payload).expect("server message should decode");
            match message {
                ServerMessage::Welcome { resume_token, .. } => {
                    state.resume_tokens[role] = Some(resume_token);
                }
                ServerMessage::Roster { players } => {
                    let names: Vec<_> = players
                        .iter()
                        .map(|player| player.display_name.as_str())
                        .collect();
                    if names == ["Full 1", "Full 2"] {
                        state.roster_seen[role] = true;
                    }
                }
                ServerMessage::Snapshot {
                    revision: Revision(rev),
                    view,
                } => {
                    let opponent = view.viewer.otro();
                    assert!(
                        view.partida.ronda.manos[opponent.indice()].is_empty(),
                        "wire snapshot leaked the opponent hand"
                    );
                    state.revision_seen[role] = rev;
                    state.last_view[role] = Some((rev, view.clone()));
                    if view.partida.ganador.is_some() {
                        state.winner_seen[role] = true;
                    }
                    maybe_send_pending(&mut session, &mut state, role, rev);
                }
                ServerMessage::PeerConnection { connected, .. } => {
                    if connected {
                        state.peer_down = false;
                        if let Some((rev, _)) = state.last_view[role] {
                            maybe_send_pending(&mut session, &mut state, role, rev);
                        }
                    } else {
                        state.peer_down = true;
                    }
                }
                ServerMessage::Rejected { code, .. }
                    if matches!(code.as_str(), "peer_disconnected" | "stale_revision") =>
                {
                    // Both are transient: either the peer is reconnecting or the
                    // match advanced under our pending action. Re-evaluate with
                    // the next snapshot the server broadcasts.
                    state.last_acted_revision[role] = None;
                }
                ServerMessage::Rejected { code, message, .. } => {
                    panic!("unexpected rejection for full-match client: {code}: {message}");
                }
                _ => {}
            }
        }
    }

    if !state.drop_planned
        && state.revision_seen[0] >= DROP_AFTER_REVISION
        && state.revision_seen[1] >= DROP_AFTER_REVISION
        && state.resume_tokens[1].is_some()
    {
        if let Some(entity) = role1_entity {
            commands.entity(entity).despawn();
        }
        state.drop_planned = true;
        state.drop_timer.reset();
        info!(
            target: log_target::CLIENT,
            revision = state.revision_seen[1],
            "full-match forcing a transport drop mid-match"
        );
    }

    state.drop_timer.tick(time.delta());

    if state.drop_planned && !state.respawn_done && state.drop_timer.is_finished() {
        let token = state.resume_tokens[1]
            .clone()
            .expect("role 1 should hold a resume token before reconnecting");
        state.last_acted_revision[1] = None;
        state.last_view[1] = None;
        let target = target_url();
        let config = client_tls_config(&target);
        commands
            .spawn(FullClient {
                role: 1,
                resume_token: Some(token),
            })
            .queue(WebSocketClient::connect(config, target));
        state.respawn_done = true;
        info!(
            target: log_target::CLIENT,
            "full-match role 1 reconnecting with its session token"
        );
    }

    if state.winner_seen[0] && state.winner_seen[1] {
        info!(
            target: log_target::CLIENT,
            "full match completed to 15"
        );
        exit.write(AppExit::Success);
    }
}

fn enforce_timeout(
    time: Res<Time>,
    mut state: ResMut<FullState>,
    mut exit: MessageWriter<AppExit>,
) {
    if state.timeout.tick(time.delta()).just_finished() {
        error!(
            target: log_target::CLIENT,
            timeout_seconds = TIMEOUT_SECONDS,
            "full-match smoke test timed out"
        );
        exit.write(AppExit::error());
    }
}
