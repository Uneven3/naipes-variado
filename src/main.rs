mod app_state;
mod presentation;

use bevy::prelude::*;
use naipes_bevy::{ai, model, network};
use uneven_multiplayer_bevy::{
    MultiplayerClientPlugin,
    logging::{LogRole, multiplayer_log_plugin},
};

use app_state::AppState;
use model::Accion;
use network::TrucoView;

fn main() {
    App::new()
        .add_plugins(
            DefaultPlugins
                .set(multiplayer_log_plugin(LogRole::Client))
                .set(WindowPlugin {
                    primary_window: Some(Window {
                        title: "Truco Argentino — Naipes Bevy".into(),
                        resolution: (1280, 800).into(),
                        present_mode: bevy::window::PresentMode::AutoVsync,
                        fit_canvas_to_parent: true,
                        ..default()
                    }),
                    ..default()
                }),
        )
        .insert_resource(ClearColor(Color::srgb(0.025, 0.12, 0.085)))
        .init_state::<AppState>()
        .add_plugins(MultiplayerClientPlugin::<Accion, TrucoView>::default())
        .add_plugins(presentation::PresentationPlugin)
        .run();
}
