use bevy::prelude::*;
use uneven_multiplayer_bevy::{ConnectionStatus, MultiplayerClient};

use crate::{
    ai,
    app_state::AppState,
    model::{
        Accion, EstadoEnvido, EstadoFlor, Jugador, ModoJuego, NivelTruco, ObjetivoPartida, Partida,
        partida::{Lance, Premio},
        ronda::valor_querido_envido,
    },
    network::TrucoView,
    presentation::theme::{self, ButtonPalette, CREAM, FELT, FELT_DARK, GOLD},
};

const CARD_WIDTH: f32 = 76.0;
const CARD_HEIGHT: f32 = 118.0;

#[derive(Debug, Clone, Copy)]
enum CardFace {
    Visible(crate::model::Carta),
    Dorso,
}

#[derive(Resource, Default)]
pub struct UiDirty(pub bool);

#[derive(Debug)]
enum Flow {
    Humano,
    Ia(Timer),
    FinRonda(Timer),
    FinPartida,
    Red,
}

#[derive(Resource, Debug)]
pub struct GameRuntime {
    partida: Partida,
    mensaje: String,
    flow: Flow,
    online: bool,
    has_snapshot: bool,
    viewer: Jugador,
    legal_actions: Vec<Accion>,
    opponent_card_count: u8,
    network_revision: u64,
}

impl GameRuntime {
    pub fn new(objetivo: ObjetivoPartida, modo: ModoJuego) -> Self {
        let partida = Partida::new(objetivo, modo);
        let flow = if partida.ronda.turno == Jugador::Ia {
            Flow::Ia(delay(0.85))
        } else {
            Flow::Humano
        };
        Self {
            partida,
            mensaje: "Sos mano. Elegí una carta o cantá.".into(),
            flow,
            online: false,
            has_snapshot: true,
            viewer: Jugador::Humano,
            legal_actions: Vec::new(),
            opponent_card_count: 3,
            network_revision: 0,
        }
    }

    pub fn new_online() -> Self {
        let mut partida = Partida::new(ObjetivoPartida::Quince, ModoJuego::Estricto);
        partida.ronda.manos.iter_mut().for_each(Vec::clear);
        partida
            .ronda
            .manos_iniciales
            .iter_mut()
            .for_each(Vec::clear);
        Self {
            partida,
            mensaje: "Conectando con el servidor…".to_owned(),
            flow: Flow::Red,
            online: true,
            has_snapshot: false,
            viewer: Jugador::Humano,
            legal_actions: Vec::new(),
            opponent_card_count: 0,
            network_revision: 0,
        }
    }

    fn acciones_legales(&self) -> Vec<Accion> {
        if self.online {
            self.legal_actions.clone()
        } else {
            self.partida.ronda.acciones_legales(self.viewer)
        }
    }

    fn cantidad_cartas_rival(&self) -> usize {
        if self.online {
            usize::from(self.opponent_card_count)
        } else {
            self.partida.ronda.manos[self.viewer.otro().indice()].len()
        }
    }

    fn aplicar(&mut self, jugador: Jugador, accion: Accion) {
        let descripcion = describir_accion(&self.partida.ronda, jugador, accion);
        match self.partida.aplicar(jugador, accion) {
            Ok(premios) => {
                self.mensaje = if premios.is_empty() {
                    descripcion
                } else {
                    describir_premios(&self.partida, &premios).unwrap_or(descripcion)
                };
                self.recalcular_flow();
            }
            Err(error) => {
                self.mensaje = format!("Acción inválida: {error}");
                self.recalcular_flow();
            }
        }
    }

    fn recalcular_flow(&mut self) {
        if self.online {
            return;
        }
        if self.partida.ganador.is_some() {
            self.flow = Flow::FinPartida;
        } else if self.partida.ronda.terminada {
            self.flow = Flow::FinRonda(delay(1.25));
        } else if espera_a_la_ia(&self.partida) {
            self.flow = Flow::Ia(delay(0.8));
        } else {
            self.flow = Flow::Humano;
        }
    }
}

fn delay(seconds: f32) -> Timer {
    Timer::from_seconds(seconds, TimerMode::Once)
}

#[derive(Component)]
pub(super) struct GameRoot;

#[derive(Component, Debug, Clone, Copy)]
pub(super) struct GameAction(pub Accion);

#[derive(Component, Debug, Clone, Copy)]
pub(super) enum NavAction {
    Menu,
    Reiniciar,
}

type GameButtonQuery<'w, 's> = Query<
    'w,
    's,
    (
        &'static Interaction,
        Option<&'static GameAction>,
        Option<&'static NavAction>,
    ),
    (Changed<Interaction>, With<Button>),
>;

pub fn spawn_game(
    mut commands: Commands,
    asset_server: Res<AssetServer>,
    runtime: Res<GameRuntime>,
) {
    spawn_table(&mut commands, &asset_server, &runtime);
}

pub fn handle_game_buttons(
    interactions: GameButtonQuery,
    mut runtime: ResMut<GameRuntime>,
    mut multiplayer: ResMut<MultiplayerClient<TrucoView>>,
    mut dirty: ResMut<UiDirty>,
    mut next_state: ResMut<NextState<AppState>>,
) {
    for (interaction, action, nav) in &interactions {
        if *interaction != Interaction::Pressed {
            continue;
        }
        if let Some(action) = action {
            if runtime.online {
                if runtime.legal_actions.contains(&action.0) {
                    match multiplayer.send_command(action.0) {
                        Ok(()) => {
                            runtime.flow = Flow::Red;
                            runtime.mensaje = "Esperando confirmación del servidor…".to_owned();
                        }
                        Err(error) => runtime.mensaje = error,
                    }
                    dirty.0 = true;
                }
                continue;
            }
            let puede_interrumpir_a_la_ia = matches!(runtime.flow, Flow::Ia(_))
                && matches!(action.0, Accion::CantarEnvido(_))
                && runtime
                    .partida
                    .ronda
                    .acciones_legales(Jugador::Humano)
                    .contains(&action.0);
            if matches!(runtime.flow, Flow::Humano) || puede_interrumpir_a_la_ia {
                runtime.aplicar(Jugador::Humano, action.0);
                dirty.0 = true;
            }
        }
        if let Some(nav) = nav {
            match nav {
                NavAction::Menu => next_state.set(AppState::Menu),
                NavAction::Reiniciar => {
                    if !runtime.online {
                        *runtime =
                            GameRuntime::new(runtime.partida.objetivo, runtime.partida.reglas.modo);
                    }
                    dirty.0 = true;
                }
            }
        }
    }
}

pub fn sync_multiplayer(
    multiplayer: Res<MultiplayerClient<TrucoView>>,
    mut runtime: ResMut<GameRuntime>,
    mut dirty: ResMut<UiDirty>,
) {
    if !runtime.online {
        return;
    }

    if multiplayer.revision.0 != runtime.network_revision
        && let Some(view) = &multiplayer.view
    {
        runtime.partida = view.partida.clone();
        runtime.viewer = view.viewer;
        runtime.legal_actions = view.legal_actions.clone();
        runtime.opponent_card_count = view.opponent_card_count;
        runtime.mensaje = view.message.clone();
        runtime.network_revision = multiplayer.revision.0;
        runtime.has_snapshot = true;
        runtime.flow = if runtime.partida.ganador.is_some() {
            Flow::FinPartida
        } else if runtime.legal_actions.is_empty() {
            Flow::Red
        } else {
            Flow::Humano
        };
        dirty.0 = true;
        return;
    }

    if !runtime.has_snapshot {
        let status = match multiplayer.status {
            ConnectionStatus::Disconnected => "Servidor desconectado",
            ConnectionStatus::Connecting => "Conectando con el servidor…",
            ConnectionStatus::Handshaking => "Negociando protocolo…",
            ConnectionStatus::Waiting => "Esperando al segundo jugador…",
            ConnectionStatus::Connected => "Preparando la partida…",
            ConnectionStatus::Rejected => "Conexión rechazada",
        };
        let message = multiplayer
            .last_error
            .as_ref()
            .map_or_else(|| status.to_owned(), |error| format!("{status}: {error}"));
        if runtime.mensaje != message {
            runtime.mensaje = message;
            dirty.0 = true;
        }
    } else if let Some(error) = &multiplayer.last_error
        && runtime.mensaje != *error
    {
        runtime.mensaje = error.clone();
        dirty.0 = true;
    }
}

pub fn advance_flow(time: Res<Time>, mut runtime: ResMut<GameRuntime>, mut dirty: ResMut<UiDirty>) {
    if runtime.online {
        return;
    }
    let ai_ready = match &mut runtime.flow {
        Flow::Ia(timer) => timer.tick(time.delta()).just_finished(),
        _ => false,
    };
    if ai_ready {
        if let Some(accion) = ai::decidir(&runtime.partida.ronda) {
            runtime.aplicar(Jugador::Ia, accion);
            dirty.0 = true;
        } else {
            runtime.recalcular_flow();
        }
        return;
    }

    let round_ready = match &mut runtime.flow {
        Flow::FinRonda(timer) => timer.tick(time.delta()).just_finished(),
        _ => false,
    };
    if round_ready {
        let ganador = runtime.partida.ronda.ganador;
        match runtime.partida.finalizar_ronda() {
            Ok(premio) => {
                runtime.mensaje = format!(
                    "{} gana la ronda y suma {} {}.",
                    ganador.unwrap_or(premio.ganador).nombre(),
                    premio.puntos,
                    if premio.puntos == 1 {
                        "punto"
                    } else {
                        "puntos"
                    }
                );
                runtime.recalcular_flow();
            }
            Err(error) => {
                runtime.mensaje = error.to_string();
                runtime.flow = Flow::Humano;
            }
        }
        dirty.0 = true;
    }
}

pub fn rebuild_game_ui(
    mut commands: Commands,
    asset_server: Res<AssetServer>,
    runtime: Res<GameRuntime>,
    mut dirty: ResMut<UiDirty>,
    roots: Query<Entity, With<GameRoot>>,
) {
    if !dirty.0 {
        return;
    }
    dirty.0 = false;
    for entity in &roots {
        commands.entity(entity).despawn();
    }
    spawn_table(&mut commands, &asset_server, &runtime);
}

fn spawn_table(commands: &mut Commands, asset_server: &AssetServer, runtime: &GameRuntime) {
    commands
        .spawn((
            GameRoot,
            DespawnOnExit(AppState::Jugando),
            Node {
                width: Val::Percent(100.0),
                height: Val::Percent(100.0),
                flex_direction: FlexDirection::Column,
                align_items: AlignItems::Stretch,
                ..default()
            },
            BackgroundColor(FELT),
        ))
        .with_children(|root| {
            spawn_header(root, runtime);
            spawn_opponent_hand(root, asset_server, runtime);
            root.spawn((
                Node {
                    height: Val::Px(40.0),
                    justify_content: JustifyContent::Center,
                    align_items: AlignItems::Center,
                    padding: UiRect::horizontal(Val::Px(14.0)),
                    ..default()
                },
                BackgroundColor(Color::srgba(0.01, 0.04, 0.025, 0.48)),
            ))
            .with_children(|message| {
                message.spawn((
                    theme::text(&runtime.mensaje, 18.0, CREAM),
                    TextLayout::justify(Justify::Center),
                ));
            });
            spawn_played_cards(root, asset_server, runtime);
            spawn_human_hand(root, asset_server, runtime);
            spawn_actions(root, runtime);
        });
}

fn spawn_header(root: &mut ChildSpawnerCommands, runtime: &GameRuntime) {
    let partida = &runtime.partida;
    let viewer = runtime.viewer.indice();
    let rival = runtime.viewer.otro().indice();
    root.spawn((
        Node {
            height: Val::Px(82.0),
            padding: UiRect::axes(Val::Px(24.0), Val::Px(10.0)),
            align_items: AlignItems::Center,
            justify_content: JustifyContent::SpaceBetween,
            ..default()
        },
        BackgroundColor(FELT_DARK),
    ))
    .with_children(|header| {
        header.spawn(theme::text(
            format!(
                "VOS  {:02}  —  {:02}  {}",
                partida.puntos[viewer],
                partida.puntos[rival],
                if runtime.online { "RIVAL" } else { "IA" }
            ),
            30.0,
            GOLD,
        ));
        header.spawn(theme::text(
            format!(
                "Ronda {} · Mano: {} · A {}",
                partida.numero_ronda,
                if partida.mano == runtime.viewer {
                    "Vos"
                } else if runtime.online {
                    "Rival"
                } else {
                    "IA"
                },
                partida.objetivo.puntos()
            ),
            16.0,
            CREAM,
        ));
        header.spawn(theme::text(
            format!(
                "Pozo: {} · {} · {}",
                puntos_en_pozo(partida),
                partida.ronda.nivel_truco.nombre(),
                partida.reglas.modo.nombre()
            ),
            17.0,
            Color::srgb(0.67, 0.87, 0.76),
        ));
    });
}

fn spawn_opponent_hand(
    root: &mut ChildSpawnerCommands,
    asset_server: &AssetServer,
    runtime: &GameRuntime,
) {
    root.spawn((
        Node {
            height: Val::Px(112.0),
            justify_content: JustifyContent::Center,
            align_items: AlignItems::Center,
            column_gap: Val::Px(8.0),
            ..default()
        },
        BackgroundColor(Color::NONE),
    ))
    .with_children(|hand| {
        let opponent = runtime.viewer.otro();
        let mostrar = runtime
            .partida
            .ronda
            .reclamo_flor
            .is_some_and(|reclamo| reclamo.acusado == opponent);
        if mostrar {
            for carta in &runtime.partida.ronda.manos_iniciales[opponent.indice()] {
                spawn_card_image(hand, asset_server, CardFace::Visible(*carta), 56.0, 87.0);
            }
        } else {
            for _ in 0..runtime.cantidad_cartas_rival() {
                spawn_card_image(hand, asset_server, CardFace::Dorso, 56.0, 87.0);
            }
        }
    });
}

fn spawn_played_cards(
    root: &mut ChildSpawnerCommands,
    asset_server: &AssetServer,
    runtime: &GameRuntime,
) {
    root.spawn((
        Node {
            flex_grow: 1.0,
            min_height: Val::Px(210.0),
            justify_content: JustifyContent::Center,
            align_items: AlignItems::Center,
            column_gap: Val::Px(22.0),
            ..default()
        },
        BackgroundColor(Color::srgba(0.02, 0.16, 0.10, 0.40)),
    ))
    .with_children(|table| {
        let viewer = runtime.viewer.indice();
        let opponent = runtime.viewer.otro().indice();
        for baza in &runtime.partida.ronda.bazas {
            spawn_trick_column(
                table,
                asset_server,
                Some(baza.cartas[opponent]),
                Some(baza.cartas[viewer]),
            );
        }
        if let Some(pendiente) = runtime.partida.ronda.carta_pendiente {
            let (rival, propia) = if pendiente.jugador == runtime.viewer.otro() {
                (Some(pendiente.carta), None)
            } else {
                (None, Some(pendiente.carta))
            };
            spawn_trick_column(table, asset_server, rival, propia);
        }
        if runtime.partida.ronda.bazas.is_empty() && runtime.partida.ronda.carta_pendiente.is_none()
        {
            table.spawn(theme::text("MESA", 20.0, Color::srgba(1.0, 1.0, 1.0, 0.25)));
        }
    });
}

fn spawn_trick_column(
    parent: &mut ChildSpawnerCommands,
    asset_server: &AssetServer,
    ia: Option<crate::model::Carta>,
    humano: Option<crate::model::Carta>,
) {
    parent
        .spawn((
            Node {
                flex_direction: FlexDirection::Column,
                row_gap: Val::Px(8.0),
                align_items: AlignItems::Center,
                ..default()
            },
            BackgroundColor(Color::NONE),
        ))
        .with_children(|column| {
            spawn_card_slot(column, asset_server, ia);
            spawn_card_slot(column, asset_server, humano);
        });
}

fn spawn_card_slot(
    parent: &mut ChildSpawnerCommands,
    asset_server: &AssetServer,
    card: Option<crate::model::Carta>,
) {
    if let Some(card) = card {
        spawn_card_image(parent, asset_server, CardFace::Visible(card), 62.0, 96.0);
    } else {
        parent.spawn((
            Node {
                width: Val::Px(62.0),
                height: Val::Px(96.0),
                border: UiRect::all(Val::Px(1.0)),
                border_radius: BorderRadius::all(Val::Px(5.0)),
                ..default()
            },
            BorderColor::all(Color::srgba(1.0, 1.0, 1.0, 0.12)),
            BackgroundColor(Color::srgba(0.0, 0.0, 0.0, 0.06)),
        ));
    }
}

fn spawn_human_hand(
    root: &mut ChildSpawnerCommands,
    asset_server: &AssetServer,
    runtime: &GameRuntime,
) {
    let acciones_legales = runtime.acciones_legales();
    let viewer = runtime.viewer;

    root.spawn((
        Node {
            height: Val::Px(148.0),
            justify_content: JustifyContent::Center,
            align_items: AlignItems::Center,
            column_gap: Val::Px(12.0),
            ..default()
        },
        BackgroundColor(Color::srgba(0.01, 0.07, 0.045, 0.30)),
    ))
    .with_children(|hand| {
        for carta in &runtime.partida.ronda.manos[viewer.indice()] {
            let puede_tirar = matches!(runtime.flow, Flow::Humano)
                && acciones_legales.contains(&Accion::Tirar(*carta));
            if puede_tirar {
                hand.spawn((
                    Button,
                    GameAction(Accion::Tirar(*carta)),
                    ButtonPalette::CARD,
                    Node {
                        width: Val::Px(CARD_WIDTH + 8.0),
                        height: Val::Px(CARD_HEIGHT + 8.0),
                        padding: UiRect::all(Val::Px(4.0)),
                        justify_content: JustifyContent::Center,
                        align_items: AlignItems::Center,
                        border_radius: BorderRadius::all(Val::Px(7.0)),
                        ..default()
                    },
                    BackgroundColor(ButtonPalette::CARD.idle),
                ))
                .with_children(|button| {
                    spawn_card_image(
                        button,
                        asset_server,
                        CardFace::Visible(*carta),
                        CARD_WIDTH,
                        CARD_HEIGHT,
                    );
                });
            } else {
                spawn_card_image(
                    hand,
                    asset_server,
                    CardFace::Visible(*carta),
                    CARD_WIDTH,
                    CARD_HEIGHT,
                );
            }
        }
    });
}

fn spawn_card_image(
    parent: &mut ChildSpawnerCommands,
    asset_server: &AssetServer,
    face: CardFace,
    width: f32,
    height: f32,
) {
    let path = match face {
        CardFace::Visible(card) => card.asset_path(),
        CardFace::Dorso => "cartas/back.png".to_owned(),
    };
    parent.spawn((
        ImageNode::new(asset_server.load(path)),
        Node {
            width: Val::Px(width),
            height: Val::Px(height),
            border_radius: BorderRadius::all(Val::Px(5.0)),
            ..default()
        },
    ));
}

fn spawn_actions(root: &mut ChildSpawnerCommands, runtime: &GameRuntime) {
    root.spawn((
        Node {
            min_height: Val::Px(64.0),
            padding: UiRect::axes(Val::Px(12.0), Val::Px(9.0)),
            justify_content: JustifyContent::Center,
            align_items: AlignItems::Center,
            flex_wrap: FlexWrap::Wrap,
            column_gap: Val::Px(9.0),
            row_gap: Val::Px(7.0),
            ..default()
        },
        BackgroundColor(FELT_DARK),
    ))
    .with_children(|bar| {
        if let Some(ganador) = runtime.partida.ganador {
            bar.spawn(theme::text(
                format!(
                    "¡{} gana la partida!",
                    if ganador == runtime.viewer {
                        "Vos"
                    } else if runtime.online {
                        "Rival"
                    } else {
                        "IA"
                    }
                ),
                24.0,
                GOLD,
            ));
            if !runtime.online {
                theme::spawn_button(bar, NavAction::Reiniciar, "Revancha", ButtonPalette::ACCEPT);
            }
            theme::spawn_button(bar, NavAction::Menu, "Menú", ButtonPalette::NEUTRAL);
            return;
        }

        let ronda = &runtime.partida.ronda;
        if !matches!(runtime.flow, Flow::Humano) {
            if matches!(runtime.flow, Flow::Ia(_)) {
                let interrupciones: Vec<_> = ronda
                    .acciones_legales(Jugador::Humano)
                    .into_iter()
                    .filter(|accion| matches!(accion, Accion::CantarEnvido(_)))
                    .collect();
                if !interrupciones.is_empty() {
                    for accion in interrupciones {
                        action_button(
                            bar,
                            accion,
                            etiqueta_accion(ronda, accion),
                            paleta_accion(accion),
                        );
                    }
                    return;
                }
            }
            let label = match runtime.flow {
                Flow::Ia(_) => "La IA está pensando…",
                Flow::FinRonda(_) => "Resolviendo la ronda…",
                Flow::FinPartida => "Partida terminada",
                Flow::Humano => "",
                Flow::Red => {
                    if runtime.has_snapshot {
                        "Esperando al rival…"
                    } else {
                        "Conectando…"
                    }
                }
            };
            bar.spawn(theme::text(label, 17.0, CREAM));
            return;
        }

        let acciones = runtime.acciones_legales();
        if acciones.is_empty() {
            bar.spawn(theme::text(
                if runtime.online {
                    "Esperando al rival…"
                } else {
                    "Turno de la IA…"
                },
                17.0,
                CREAM,
            ));
            return;
        }

        for accion in acciones {
            if matches!(accion, Accion::Tirar(_)) {
                continue;
            }
            action_button(
                bar,
                accion,
                etiqueta_accion(ronda, accion),
                paleta_accion(accion),
            );
        }
    });
}

fn etiqueta_accion(ronda: &crate::model::Ronda, accion: Accion) -> &'static str {
    match accion {
        Accion::Tirar(_) => "Tirar",
        Accion::CantarTruco => ronda
            .truco_pendiente
            .and_then(|pendiente| pendiente.nivel.siguiente())
            .or_else(|| ronda.nivel_truco.siguiente())
            .map_or("Truco", NivelTruco::nombre),
        Accion::QuererTruco | Accion::QuererEnvido | Accion::QuererFlor => "Quiero",
        Accion::NoQuererTruco | Accion::NoQuererEnvido | Accion::NoQuererFlor => "No quiero",
        Accion::IrseAlMazo => "Al mazo",
        Accion::CantarEnvido(canto) => canto.nombre(),
        Accion::CantarFlor(canto) => canto.nombre(),
        Accion::PedirMostrarFlor => "Pedí mostrar flor",
    }
}

fn paleta_accion(accion: Accion) -> ButtonPalette {
    match accion {
        Accion::QuererTruco | Accion::QuererEnvido | Accion::QuererFlor => ButtonPalette::ACCEPT,
        Accion::NoQuererTruco | Accion::NoQuererEnvido | Accion::NoQuererFlor => {
            ButtonPalette::DANGER
        }
        Accion::CantarTruco => ButtonPalette::DANGER,
        Accion::IrseAlMazo | Accion::PedirMostrarFlor => ButtonPalette::NEUTRAL,
        Accion::Tirar(_) => ButtonPalette::CARD,
        Accion::CantarEnvido(_) | Accion::CantarFlor(_) => ButtonPalette::PRIMARY,
    }
}

fn action_button(
    parent: &mut ChildSpawnerCommands,
    action: Accion,
    label: &str,
    palette: ButtonPalette,
) {
    theme::spawn_button(parent, GameAction(action), label, palette);
}

fn espera_a_la_ia(partida: &Partida) -> bool {
    let ronda = &partida.ronda;
    ronda
        .flor
        .pendiente()
        .is_some_and(|(jugador, _)| jugador == Jugador::Humano)
        || ronda
            .envido
            .pendiente()
            .is_some_and(|(jugador, _)| jugador == Jugador::Humano)
        || ronda
            .truco_pendiente
            .is_some_and(|pendiente| pendiente.cantado_por == Jugador::Humano)
        || ronda.flor.pendiente().is_none()
            && ronda.envido.pendiente().is_none()
            && ronda.truco_pendiente.is_none()
            && ronda.turno == Jugador::Ia
}

fn puntos_en_pozo(partida: &Partida) -> u8 {
    let ronda = &partida.ronda;
    let truco = ronda
        .truco_pendiente
        .map(|pendiente| pendiente.nivel.puntos())
        .unwrap_or_else(|| ronda.nivel_truco.puntos());
    let envido = match &ronda.envido {
        EstadoEnvido::Cantado { historial, .. } => {
            valor_querido_envido(historial, partida.puntos_para_resto())
        }
        _ => 0,
    };
    let flor = match &ronda.flor {
        EstadoFlor::Cantada { historial, .. } => {
            crate::model::ronda::valor_querido_flor(historial, partida.puntos_para_resto())
        }
        _ => 0,
    };
    truco.saturating_add(envido).saturating_add(flor)
}

fn describir_accion(ronda: &crate::model::Ronda, jugador: Jugador, accion: Accion) -> String {
    let sujeto = jugador.nombre();
    match accion {
        Accion::Tirar(carta) => format!("{sujeto} juega {carta}."),
        Accion::CantarTruco => format!("¡{}!", etiqueta_accion(ronda, accion)),
        Accion::QuererTruco | Accion::QuererEnvido | Accion::QuererFlor => {
            format!("{sujeto}: ¡Quiero!")
        }
        Accion::NoQuererTruco | Accion::NoQuererEnvido | Accion::NoQuererFlor => {
            format!("{sujeto}: No quiero.")
        }
        Accion::IrseAlMazo => format!("{sujeto} se va al mazo."),
        Accion::CantarEnvido(canto) => format!("¡{}!", canto.nombre()),
        Accion::CantarFlor(canto) => format!("¡{}!", canto.nombre()),
        Accion::PedirMostrarFlor => format!("{sujeto} pide que se muestre la flor."),
    }
}

fn describir_premios(partida: &Partida, premios: &[Premio]) -> Option<String> {
    let premio = premios.last()?;
    let lance = match premio.lance {
        Lance::Envido => "Envido",
        Lance::Flor => "Flor",
        Lance::ReclamoFlor => "Reclamo de flor",
        Lance::Truco => "Truco",
    };
    let detalle = match premio.lance {
        Lance::Envido => match &partida.ronda.envido {
            EstadoEnvido::Aceptado { tantos, .. } => {
                format!(" ({} a {})", tantos[0], tantos[1])
            }
            _ => String::new(),
        },
        Lance::Flor => match &partida.ronda.flor {
            EstadoFlor::Aceptada { tantos, .. } => {
                format!(" ({} a {})", tantos[0], tantos[1])
            }
            _ => String::new(),
        },
        Lance::ReclamoFlor => partida
            .ronda
            .reclamo_flor
            .map(|reclamo| {
                if reclamo.tenia_flor {
                    " (había una flor oculta)".to_owned()
                } else {
                    " (la acusación era falsa)".to_owned()
                }
            })
            .unwrap_or_default(),
        Lance::Truco => String::new(),
    };
    Some(format!(
        "{lance}{detalle}: {} suma {} {}.",
        premio.ganador.nombre(),
        premio.puntos,
        if premio.puntos == 1 {
            "punto"
        } else {
            "puntos"
        }
    ))
}
