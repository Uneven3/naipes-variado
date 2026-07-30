mod layout;
mod menu;
mod table;
mod theme;

use bevy::prelude::*;

use crate::app_state::AppState;

pub struct PresentationPlugin;

impl Plugin for PresentationPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<layout::UiLayout>()
            .init_resource::<table::UiDirty>()
            .add_systems(Startup, (theme::install_default_font, setup_camera))
            .add_systems(PreUpdate, layout::update_ui_layout)
            .add_systems(OnEnter(AppState::Menu), menu::spawn_menu)
            .add_systems(
                Update,
                (
                    menu::rebuild_menu,
                    menu::handle_menu_buttons,
                    theme::update_button_colors,
                )
                    .chain()
                    .run_if(in_state(AppState::Menu)),
            )
            .add_systems(OnEnter(AppState::Jugando), table::spawn_game)
            .add_systems(OnExit(AppState::Jugando), table::leave_multiplayer)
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
