use bevy::prelude::*;
use uneven_multiplayer_bevy::{ClientSettings, MultiplayerClient};

use crate::{
    app_state::AppState,
    model::{ModoJuego, ObjetivoPartida},
    network::{TRUCO_GAME_ID, TrucoView},
    presentation::{
        layout::UiLayout,
        table::GameRuntime,
        theme::{self, ButtonPalette, CREAM, FELT_DARK, GOLD},
    },
};

#[derive(Component)]
pub(super) struct MenuRoot;

#[derive(Component, Debug, Clone, Copy)]
pub struct StartGame {
    pub objetivo: ObjetivoPartida,
    pub modo: ModoJuego,
    pub online: bool,
}

type MenuButtonQuery<'w, 's> =
    Query<'w, 's, (&'static Interaction, &'static StartGame), (Changed<Interaction>, With<Button>)>;

pub fn spawn_menu(mut commands: Commands, layout: Res<UiLayout>) {
    spawn_menu_root(&mut commands, &layout);
}

pub fn rebuild_menu(
    mut commands: Commands,
    layout: Res<UiLayout>,
    roots: Query<Entity, With<MenuRoot>>,
) {
    if !layout.is_changed() {
        return;
    }
    for entity in &roots {
        commands.entity(entity).despawn();
    }
    spawn_menu_root(&mut commands, &layout);
}

fn spawn_menu_root(commands: &mut Commands, layout: &UiLayout) {
    let compact = layout.class != super::layout::LayoutClass::WideLandscape;
    commands
        .spawn((
            MenuRoot,
            DespawnOnExit(AppState::Menu),
            Node {
                width: Val::Percent(100.0),
                height: Val::Percent(100.0),
                flex_direction: FlexDirection::Column,
                justify_content: JustifyContent::Center,
                align_items: AlignItems::Center,
                row_gap: Val::Px(layout.px(24.0).max(10.0)),
                padding: UiRect::all(Val::Px(layout.px(20.0).max(10.0))),
                overflow: Overflow::clip(),
                ..default()
            },
            BackgroundColor(FELT_DARK),
        ))
        .with_children(|root| {
            root.spawn((
                theme::text(
                    "TRUCO ARGENTINO",
                    layout.font(if compact { 48.0 } else { 58.0 }),
                    GOLD,
                ),
                TextLayout::justify(Justify::Center),
                Node {
                    max_width: Val::Percent(100.0),
                    ..default()
                },
            ));
            root.spawn((
                theme::text(
                    "Naipes españoles · Partidas locales y online",
                    layout.font(22.0),
                    CREAM,
                ),
                TextLayout::justify(Justify::Center),
                Node {
                    max_width: Val::Percent(100.0),
                    ..default()
                },
            ));
            root.spawn((
                Node {
                    flex_direction: FlexDirection::Column,
                    width: if compact {
                        Val::Percent(94.0)
                    } else {
                        Val::Auto
                    },
                    max_width: Val::Px(layout.px(520.0).max(300.0)),
                    align_items: AlignItems::Center,
                    column_gap: Val::Px(layout.px(18.0)),
                    row_gap: Val::Px(layout.px(12.0).max(7.0)),
                    margin: UiRect::top(Val::Px(layout.px(20.0).max(6.0))),
                    ..default()
                },
                BackgroundColor(Color::NONE),
            ))
            .with_children(|buttons| {
                for (objetivo, puntos) in [
                    (ObjetivoPartida::Quince, 15),
                    (ObjetivoPartida::Treinta, 30),
                ] {
                    theme::spawn_button(
                        buttons,
                        StartGame {
                            objetivo,
                            modo: ModoJuego::Estricto,
                            online: false,
                        },
                        &format!("A {puntos} · Estricto"),
                        ButtonPalette::PRIMARY,
                        layout,
                    );
                    theme::spawn_button(
                        buttons,
                        StartGame {
                            objetivo,
                            modo: ModoJuego::ConMentira,
                            online: false,
                        },
                        &format!("A {puntos} · Con mentira"),
                        ButtonPalette::ACCEPT,
                        layout,
                    );
                }
                theme::spawn_button(
                    buttons,
                    StartGame {
                        objetivo: ObjetivoPartida::Quince,
                        modo: ModoJuego::Estricto,
                        online: true,
                    },
                    "Online 1v1 · A 15",
                    ButtonPalette::PRIMARY,
                    layout,
                );
            });
            root.spawn((
                theme::text(
                    "Elegí una carta o un canto con mouse/touch · Esc vuelve al menú",
                    layout.font(15.0),
                    Color::srgb(0.68, 0.74, 0.69),
                ),
                TextLayout::justify(Justify::Center),
                Node {
                    max_width: Val::Percent(100.0),
                    ..default()
                },
            ));
        });
}

pub fn handle_menu_buttons(
    interactions: MenuButtonQuery,
    mut commands: Commands,
    mut multiplayer: ResMut<MultiplayerClient<TrucoView>>,
    mut next_state: ResMut<NextState<AppState>>,
) {
    for (interaction, choice) in &interactions {
        if *interaction == Interaction::Pressed {
            if choice.online {
                multiplayer.connect(ClientSettings {
                    server_url: multiplayer_server_url(),
                    game_id: TRUCO_GAME_ID.to_owned(),
                    build_version: env!("CARGO_PKG_VERSION").to_owned(),
                    display_name: multiplayer_display_name(),
                });
                commands.insert_resource(GameRuntime::new_online());
            } else {
                commands.insert_resource(GameRuntime::new(choice.objetivo, choice.modo));
            }
            next_state.set(AppState::Jugando);
        }
    }
}

fn multiplayer_server_url() -> String {
    #[cfg(not(target_family = "wasm"))]
    {
        std::env::var("NAIPES_SERVER_URL")
            .ok()
            .or_else(|| option_env!("NAIPES_SERVER_URL").map(str::to_owned))
            .unwrap_or_else(|| "wss://127.0.0.1:25570".to_owned())
    }
    #[cfg(target_family = "wasm")]
    {
        uneven_multiplayer_bevy::web::query_parameter("server")
            .or_else(web_same_origin_server)
            .unwrap_or_else(|| "wss://localhost:25570".to_owned())
    }
}

#[cfg(target_family = "wasm")]
fn web_same_origin_server() -> Option<String> {
    let location = web_sys::window()?.location();
    let protocol = location.protocol().ok()?;
    let host = location.host().ok()?;
    (protocol == "https:").then(|| format!("wss://{host}"))
}

fn multiplayer_display_name() -> String {
    #[cfg(not(target_family = "wasm"))]
    {
        std::env::var("NAIPES_PLAYER_NAME").unwrap_or_else(|_| "Jugador".to_owned())
    }
    #[cfg(target_family = "wasm")]
    {
        // Without this, two people playing from a browser are indistinguishable
        // in the roster, the scoreboard and the presence notices.
        uneven_multiplayer_bevy::web::query_parameter("name")
            .map(|name| name.trim().to_owned())
            .filter(|name| !name.is_empty())
            .unwrap_or_else(|| "Jugador web".to_owned())
    }
}
