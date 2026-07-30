mod menu;
mod table;
mod theme;

use bevy::prelude::*;

use crate::app_state::AppState;

pub struct PresentationPlugin;

impl Plugin for PresentationPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<table::UiDirty>()
            .add_systems(Startup, setup_camera)
            .add_systems(OnEnter(AppState::Menu), menu::spawn_menu)
            .add_systems(
                Update,
                (menu::handle_menu_buttons, theme::update_button_colors)
                    .run_if(in_state(AppState::Menu)),
            )
            .add_systems(OnEnter(AppState::Jugando), table::spawn_game)
            .add_systems(
                Update,
                (
                    table::sync_multiplayer,
                    table::handle_game_buttons,
                    table::advance_flow,
                    table::rebuild_game_ui,
                    theme::update_button_colors,
                    return_to_menu,
                )
                    .chain()
                    .run_if(in_state(AppState::Jugando)),
            );
    }
}

fn setup_camera(mut commands: Commands) {
    commands.spawn(Camera2d);
}

fn return_to_menu(keys: Res<ButtonInput<KeyCode>>, mut next_state: ResMut<NextState<AppState>>) {
    if keys.just_pressed(KeyCode::Escape) {
        next_state.set(AppState::Menu);
    }
}
