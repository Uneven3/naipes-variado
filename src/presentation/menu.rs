use bevy::prelude::*;
use uneven_multiplayer_bevy::{ClientSettings, MultiplayerClient};

use crate::{
    app_state::AppState,
    model::{ModoJuego, ObjetivoPartida},
    network::{TRUCO_GAME_ID, TrucoView},
    presentation::{
        table::GameRuntime,
        theme::{self, ButtonPalette, CREAM, FELT_DARK, GOLD},
    },
};

#[derive(Component)]
struct MenuRoot;

#[derive(Component, Debug, Clone, Copy)]
pub struct StartGame {
    pub objetivo: ObjetivoPartida,
    pub modo: ModoJuego,
    pub online: bool,
}

type MenuButtonQuery<'w, 's> =
    Query<'w, 's, (&'static Interaction, &'static StartGame), (Changed<Interaction>, With<Button>)>;

pub fn spawn_menu(mut commands: Commands) {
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
                row_gap: Val::Px(24.0),
                ..default()
            },
            BackgroundColor(FELT_DARK),
        ))
        .with_children(|root| {
            root.spawn(theme::text("TRUCO ARGENTINO", 58.0, GOLD));
            root.spawn(theme::text(
                "Naipes españoles · Vos contra la máquina",
                22.0,
                CREAM,
            ));
            root.spawn((
                Node {
                    flex_direction: FlexDirection::Column,
                    column_gap: Val::Px(18.0),
                    row_gap: Val::Px(12.0),
                    margin: UiRect::top(Val::Px(20.0)),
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
                );
            });
            root.spawn(theme::text(
                "Elegí una carta o un canto con mouse/touch · Esc vuelve al menú",
                15.0,
                Color::srgb(0.68, 0.74, 0.69),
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
        std::env::var("NAIPES_SERVER_URL").unwrap_or_else(|_| "wss://127.0.0.1:25570".to_owned())
    }
    #[cfg(target_family = "wasm")]
    {
        "wss://localhost:25570".to_owned()
    }
}

fn multiplayer_display_name() -> String {
    #[cfg(not(target_family = "wasm"))]
    {
        std::env::var("NAIPES_PLAYER_NAME").unwrap_or_else(|_| "Jugador".to_owned())
    }
    #[cfg(target_family = "wasm")]
    {
        "Jugador web".to_owned()
    }
}
