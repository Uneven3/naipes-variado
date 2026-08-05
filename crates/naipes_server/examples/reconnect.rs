//! Exercises session recovery end to end: roster, a first action, a forced
//! transport drop, a resume with the same player/seat/revision and a rotated
//! token, continued play, plus rejection of the stale (pre-rotation) token
//! with `resume_token_invalid` and of an expired token with
//! `resume_token_expired`.
//!
//! The example is tolerant of connection ordering and of whichever player is
//! the hand: the game is driven by whose turn it is, not by role.
//!
//! Run the dev server first with a short resume window:
//! ```text
//! NAIPES_RESUME_TIMEOUT_SECS=3 NAIPES_MESSAGE_TIMEOUT_SECS=60 cargo run -p naipes_server
//! cargo run -p naipes_server --example reconnect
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

const TIMEOUT_SECONDS: f32 = 30.0;
const DROP_AFTER_REVISION: u64 = 4;
const PROGRESS_AFTER_RESUME: u64 = 7;
const EXPIRY_WAIT_SECONDS: f64 = 3.5;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Role {
    Alice,
    Bob,
    StaleToken,
    ExpiredToken,
}

#[derive(Component)]
struct SmokeClient {
    role: Role,
    resume_token: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Phase {
    Joining,
    Playing,
    StaleTokenCheck,
    Done,
}

#[derive(Resource)]
struct SmokeState {
    phase: Phase,
    roster_seen: [bool; 2],
    revision_seen: [u64; 2],
    last_view: [Option<(u64, TrucoView)>; 2],
    command_id: [u64; 2],
    last_acted_revision: [Option<u64>; 2],
    peer_down: bool,
    bob_tokens: [Option<String>; 2],
    bob_player_id: Option<PlayerId>,
    bob_welcomes: u8,
    bob_entity: Option<Entity>,
    drop_planned: bool,
    drop_revision: u64,
    drop_timer: Timer,
    resume_spawned: bool,
    resume_revision_checked: bool,
    stale_spawned: bool,
    stale_token_rejected: bool,
    second_drop_done: bool,
    second_drop_started_at: Option<f64>,
    expired_spawned: bool,
    expired_token_rejected: bool,
    timeout: Timer,
}

impl Default for SmokeState {
    fn default() -> Self {
        Self {
            phase: Phase::Joining,
            roster_seen: [false; 2],
            revision_seen: [0; 2],
            last_view: [None, None],
            command_id: [1, 1],
            last_acted_revision: [None, None],
            peer_down: false,
            bob_tokens: [None, None],
            bob_player_id: None,
            bob_welcomes: 0,
            bob_entity: None,
            drop_planned: false,
            drop_revision: 0,
            drop_timer: Timer::from_seconds(1.0, TimerMode::Once),
            resume_spawned: false,
            resume_revision_checked: false,
            stale_spawned: false,
            stale_token_rejected: false,
            second_drop_done: false,
            second_drop_started_at: None,
            expired_spawned: false,
            expired_token_rejected: false,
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
        .init_resource::<SmokeState>()
        .add_systems(Startup, connect_players)
        .add_systems(Update, (send_hello, tick, enforce_timeout).chain())
        .run()
}

fn target_url() -> String {
    std::env::var("NAIPES_SERVER_URL").unwrap_or_else(|_| "wss://127.0.0.1:25570".to_owned())
}

fn connect_players(mut commands: Commands) {
    let target = target_url();
    let config = client_tls_config(&target);
    for role in [Role::Alice, Role::Bob] {
        commands
            .spawn(SmokeClient {
                role,
                resume_token: None,
            })
            .queue(WebSocketClient::connect(config.clone(), target.clone()));
    }
}

fn spawn_client(commands: &mut Commands, role: Role, resume_token: Option<String>) {
    let target = target_url();
    let config = client_tls_config(&target);
    commands
        .spawn(SmokeClient { role, resume_token })
        .queue(WebSocketClient::connect(config, target));
}

fn send_hello(mut clients: Query<(&SmokeClient, &mut Session), Added<Session>>) {
    for (client, mut session) in &mut clients {
        let message = ClientMessage::<Accion>::Hello(Hello {
            game_id: TRUCO_GAME_ID.to_owned(),
            protocol_version: PROTOCOL_VERSION,
            build_version: "smoke-reconnect".to_owned(),
            display_name: match client.role {
                Role::Alice => "Smoke 1".to_owned(),
                Role::Bob => "Smoke 2".to_owned(),
                Role::StaleToken | Role::ExpiredToken => "Smoke 3".to_owned(),
            },
            resume_token: client.resume_token.clone(),
        });
        let bytes = encode(&message).expect("smoke Hello should encode");
        session.send.push(bytes.into());
    }
}

/// Deterministic policy that always progresses: accept pending cantos, declare
/// a forced flor, otherwise play the lowest card.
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

fn maybe_send_pending(session: &mut Session, state: &mut SmokeState, index: usize, rev: u64) {
    let Some((_, view)) = &state.last_view[index] else {
        return;
    };
    if state.peer_down || state.last_acted_revision[index] == Some(rev) {
        return;
    }
    if view.legal_actions.is_empty() || view.partida.ganador.is_some() {
        return;
    }
    let Some(action) = bot_action(view) else {
        return;
    };
    state.last_acted_revision[index] = Some(rev);
    let command = ClientMessage::Command {
        command_id: state.command_id[index],
        expected_revision: Revision(rev),
        command: action,
    };
    state.command_id[index] = state.command_id[index].saturating_add(1);
    let bytes = encode(&command).expect("smoke command should encode");
    session.send.push(bytes.into());
}

fn tick(
    mut commands: Commands,
    time: Res<Time>,
    mut clients: Query<(Entity, &SmokeClient, &mut Session)>,
    mut state: ResMut<SmokeState>,
    mut exit: MessageWriter<AppExit>,
) {
    for (entity, client, mut session) in &mut clients {
        let role_index = match client.role {
            Role::Alice => Some(0),
            Role::Bob => Some(1),
            Role::StaleToken | Role::ExpiredToken => None,
        };
        if client.role == Role::Bob {
            state.bob_entity = Some(entity);
        }
        let incoming: Vec<_> = session.recv.drain(..).collect();
        for packet in incoming {
            let message: ServerMessage<TrucoView> =
                decode(&packet.payload).expect("server message should decode");
            match message {
                ServerMessage::Welcome {
                    player_id,
                    resume_token,
                    ..
                } if client.role == Role::Bob => {
                    let slot = usize::from(state.bob_welcomes.min(1));
                    state.bob_tokens[slot] = Some(resume_token);
                    match state.bob_player_id {
                        None => state.bob_player_id = Some(player_id),
                        Some(previous) => {
                            assert_eq!(previous, player_id, "resume must keep the same player id")
                        }
                    }
                    state.bob_welcomes += 1;
                }
                ServerMessage::Roster { players } if role_index.is_some() => {
                    let mut names: Vec<_> = players
                        .iter()
                        .map(|player| player.display_name.as_str())
                        .collect();
                    names.sort_unstable();
                    if names == ["Smoke 1", "Smoke 2"] {
                        state.roster_seen[role_index.unwrap()] = true;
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
                    if let Some(index) = role_index {
                        state.revision_seen[index] = rev;
                        state.last_view[index] = Some((rev, view.clone()));
                        if client.role == Role::Bob
                            && state.resume_spawned
                            && !state.resume_revision_checked
                        {
                            assert!(
                                rev >= state.drop_revision,
                                "resume must not go backward (dropped at {}, resumed at {rev})",
                                state.drop_revision
                            );
                            state.resume_revision_checked = true;
                        }
                        maybe_send_pending(&mut session, &mut state, index, rev);
                    }
                }
                ServerMessage::PeerConnection { connected, .. } => {
                    if connected {
                        state.peer_down = false;
                        if let Some(index) = role_index
                            && let Some((rev, _)) = state.last_view[index]
                        {
                            maybe_send_pending(&mut session, &mut state, index, rev);
                        }
                    } else {
                        state.peer_down = true;
                    }
                }
                ServerMessage::Rejected { code, .. }
                    if matches!(code.as_str(), "peer_disconnected" | "stale_revision") =>
                {
                    if let Some(index) = role_index {
                        state.last_acted_revision[index] = None;
                    }
                }
                ServerMessage::Rejected { code, message, .. }
                    if client.role == Role::StaleToken =>
                {
                    assert_eq!(
                        code, "resume_token_invalid",
                        "unexpected: {code}: {message}"
                    );
                    state.stale_token_rejected = true;
                }
                ServerMessage::Rejected { code, message, .. }
                    if client.role == Role::ExpiredToken =>
                {
                    assert_eq!(
                        code, "resume_token_expired",
                        "unexpected: {code}: {message}"
                    );
                    state.expired_token_rejected = true;
                }
                ServerMessage::Rejected { code, message, .. } => {
                    panic!("unexpected rejection for smoke player: {code}: {message}");
                }
                _ => {}
            }
        }
    }

    match state.phase {
        Phase::Joining if state.roster_seen.into_iter().all(|seen| seen) => {
            state.phase = Phase::Playing;
        }
        Phase::Playing => {
            if !state.drop_planned
                && state.revision_seen[0] >= DROP_AFTER_REVISION
                && state.revision_seen[1] >= DROP_AFTER_REVISION
            {
                if let Some(entity) = state.bob_entity {
                    commands.entity(entity).despawn();
                }
                state.drop_planned = true;
                state.drop_revision = state.revision_seen[1];
                state.drop_timer.reset();
                info!(
                    target: log_target::CLIENT,
                    revision = state.drop_revision,
                    "forcing a transport drop mid-match"
                );
            }
            state.drop_timer.tick(time.delta());
            if state.drop_planned && !state.resume_spawned && state.drop_timer.is_finished() {
                let token = state.bob_tokens[0]
                    .clone()
                    .expect("Bob should hold a token before reconnecting");
                state.last_acted_revision[1] = None;
                state.last_view[1] = None;
                spawn_client(&mut commands, Role::Bob, Some(token));
                state.resume_spawned = true;
                info!(
                    target: log_target::CLIENT,
                    "resuming Bob with its session token"
                );
            }
            if state.resume_spawned
                && state.revision_seen[0] >= PROGRESS_AFTER_RESUME
                && state.revision_seen[1] >= PROGRESS_AFTER_RESUME
            {
                state.phase = Phase::StaleTokenCheck;
            }
        }
        Phase::StaleTokenCheck => {
            if !state.stale_spawned
                && let Some(token) = &state.bob_tokens[0]
            {
                spawn_client(&mut commands, Role::StaleToken, Some(token.clone()));
                state.stale_spawned = true;
            }
            if state.stale_token_rejected && !state.second_drop_done {
                if let Some(entity) = state.bob_entity {
                    commands.entity(entity).despawn();
                }
                state.second_drop_done = true;
                state.second_drop_started_at = Some(time.elapsed().as_secs_f64());
            }
            if state
                .second_drop_started_at
                .is_some_and(|started| time.elapsed().as_secs_f64() - started > EXPIRY_WAIT_SECONDS)
                && !state.expired_spawned
                && let Some(token) = &state.bob_tokens[1]
            {
                spawn_client(&mut commands, Role::ExpiredToken, Some(token.clone()));
                state.expired_spawned = true;
            }
            if state.expired_token_rejected {
                info!(
                    target: log_target::CLIENT,
                    "reconnect smoke test completed"
                );
                state.phase = Phase::Done;
                exit.write(AppExit::Success);
            }
        }
        _ => {}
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
            timeout_seconds = TIMEOUT_SECONDS,
            phase = ?state.phase,
            "reconnect smoke test timed out"
        );
        exit.write(AppExit::error());
    }
}
