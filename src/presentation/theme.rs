use bevy::prelude::*;

use super::layout::UiLayout;

pub const FELT: Color = Color::srgb(0.025, 0.20, 0.13);
pub const FELT_DARK: Color = Color::srgb(0.018, 0.105, 0.075);
pub const GOLD: Color = Color::srgb(0.94, 0.70, 0.22);
pub const CREAM: Color = Color::srgb(0.96, 0.93, 0.82);
pub const BLUE: Color = Color::srgb(0.08, 0.42, 0.67);
pub const RED: Color = Color::srgb(0.70, 0.12, 0.16);
pub const GREEN: Color = Color::srgb(0.08, 0.48, 0.29);
pub const GRAY: Color = Color::srgb(0.22, 0.25, 0.27);

#[derive(Component, Debug, Clone, Copy)]
pub struct ButtonPalette {
    pub idle: Color,
    pub hover: Color,
    pub pressed: Color,
}

impl ButtonPalette {
    pub const PRIMARY: Self = Self {
        idle: BLUE,
        hover: Color::srgb(0.12, 0.56, 0.84),
        pressed: Color::srgb(0.18, 0.68, 0.94),
    };
    pub const ACCEPT: Self = Self {
        idle: GREEN,
        hover: Color::srgb(0.10, 0.62, 0.36),
        pressed: Color::srgb(0.18, 0.76, 0.46),
    };
    pub const DANGER: Self = Self {
        idle: RED,
        hover: Color::srgb(0.84, 0.18, 0.22),
        pressed: Color::srgb(0.94, 0.28, 0.30),
    };
    pub const NEUTRAL: Self = Self {
        idle: GRAY,
        hover: Color::srgb(0.34, 0.37, 0.39),
        pressed: Color::srgb(0.46, 0.48, 0.50),
    };
    pub const CARD: Self = Self {
        idle: Color::srgb(0.16, 0.19, 0.17),
        hover: Color::srgb(0.94, 0.70, 0.22),
        pressed: Color::srgb(1.0, 0.82, 0.36),
    };
}

type ChangedButtonQuery<'w, 's> = Query<
    'w,
    's,
    (
        &'static Interaction,
        &'static ButtonPalette,
        &'static mut BackgroundColor,
    ),
    (Changed<Interaction>, With<Button>),
>;

pub fn update_button_colors(mut buttons: ChangedButtonQuery) {
    for (interaction, palette, mut background) in &mut buttons {
        background.0 = match interaction {
            Interaction::Pressed => palette.pressed,
            Interaction::Hovered => palette.hover,
            Interaction::None => palette.idle,
        };
    }
}

pub fn install_default_font(mut fonts: ResMut<Assets<Font>>) {
    let bytes = include_bytes!("../../assets/fonts/Roboto-Regular.ttf");
    let font = Font::from_bytes(bytes.to_vec());
    let _ = fonts.insert(AssetId::<Font>::default(), font);
}

pub fn text(label: impl Into<String>, size: f32, color: Color) -> impl Bundle {
    (
        Text::new(label),
        TextFont::from_font_size(size),
        TextColor(color),
    )
}

pub fn spawn_button<T: Component>(
    parent: &mut ChildSpawnerCommands,
    marker: T,
    label: &str,
    palette: ButtonPalette,
    layout: &UiLayout,
) {
    let compact = layout.class != super::layout::LayoutClass::WideLandscape;
    parent
        .spawn((
            Button,
            marker,
            palette,
            Node {
                min_width: Val::Px(if compact {
                    layout.px(104.0).max(88.0)
                } else {
                    layout.px(112.0)
                }),
                height: Val::Px(layout.touch_height(42.0)),
                padding: UiRect::horizontal(Val::Px(layout.px(15.0).max(10.0))),
                justify_content: JustifyContent::Center,
                align_items: AlignItems::Center,
                border: UiRect::all(Val::Px(layout.px(1.0).max(1.0))),
                border_radius: BorderRadius::all(Val::Px(layout.px(8.0).max(5.0))),
                ..default()
            },
            BackgroundColor(palette.idle),
            BorderColor::all(Color::srgba(1.0, 1.0, 1.0, 0.18)),
        ))
        .with_children(|button| {
            button.spawn(text(label, layout.font(16.0), Color::WHITE));
        });
}
