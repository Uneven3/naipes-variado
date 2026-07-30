//! Responsive presentation geometry shared by menus and the game table.
//!
//! The classification depends on the current logical viewport, not the target
//! platform. This keeps browser resizes, small desktop windows and rotated
//! phones on the same code path.

use bevy::{prelude::*, window::PrimaryWindow};

const WIDE_MIN_WIDTH: f32 = 900.0;
const WIDE_MIN_ASPECT: f32 = 1.25;
const PORTRAIT_MAX_ASPECT: f32 = 1.15;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum LayoutClass {
    #[default]
    CompactPortrait,
    CompactLandscape,
    WideLandscape,
}

#[derive(Resource, Debug, Clone, Copy, PartialEq)]
pub struct UiLayout {
    pub class: LayoutClass,
    pub viewport: Vec2,
    pub scale: f32,
}

impl Default for UiLayout {
    fn default() -> Self {
        compute_ui_layout(Vec2::new(1280.0, 800.0))
    }
}

impl UiLayout {
    pub const fn is_portrait(self) -> bool {
        matches!(self.class, LayoutClass::CompactPortrait)
    }

    pub const fn is_short_landscape(self) -> bool {
        matches!(self.class, LayoutClass::CompactLandscape)
    }

    pub fn px(self, base: f32) -> f32 {
        base * self.scale
    }

    pub fn font(self, base: f32) -> f32 {
        let minimum = if base <= 18.0 { 12.0 } else { 16.0 };
        self.px(base).max(minimum)
    }

    pub fn touch_height(self, base: f32) -> f32 {
        self.px(base).max(40.0)
    }

    pub fn header_height(self) -> f32 {
        match self.class {
            LayoutClass::CompactPortrait => self.px(104.0).max(78.0),
            LayoutClass::CompactLandscape => self.px(82.0).max(48.0),
            LayoutClass::WideLandscape => self.px(82.0),
        }
    }

    pub fn message_height(self) -> f32 {
        match self.class {
            LayoutClass::CompactPortrait => self.px(56.0).max(44.0),
            LayoutClass::CompactLandscape => self.px(56.0).max(36.0),
            LayoutClass::WideLandscape => self.px(40.0),
        }
    }

    pub fn table_min_height(self) -> f32 {
        match self.class {
            LayoutClass::CompactPortrait => self.px(150.0).max(92.0),
            LayoutClass::CompactLandscape => self.px(110.0).max(60.0),
            LayoutClass::WideLandscape => self.px(210.0),
        }
    }
}

pub fn compute_ui_layout(viewport: Vec2) -> UiLayout {
    let viewport = viewport.max(Vec2::ONE);
    let aspect = viewport.x / viewport.y.max(1.0);
    let class = if viewport.x >= WIDE_MIN_WIDTH && aspect >= WIDE_MIN_ASPECT {
        LayoutClass::WideLandscape
    } else if aspect >= PORTRAIT_MAX_ASPECT {
        LayoutClass::CompactLandscape
    } else {
        LayoutClass::CompactPortrait
    };
    let scale = match class {
        LayoutClass::CompactPortrait => (viewport.x / 430.0)
            .min(viewport.y / 760.0)
            .clamp(0.62, 1.0),
        LayoutClass::CompactLandscape => (viewport.y / 650.0).clamp(0.52, 0.92),
        LayoutClass::WideLandscape => (viewport.y / 800.0).clamp(0.75, 1.20),
    };

    UiLayout {
        class,
        viewport,
        scale,
    }
}

pub fn update_ui_layout(
    window: Single<&Window, With<PrimaryWindow>>,
    mut layout: ResMut<UiLayout>,
) {
    let next = compute_ui_layout(Vec2::new(window.width(), window.height()));
    if *layout != next {
        *layout = next;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn viewport_geometry_selects_layout_instead_of_platform_name() {
        assert_eq!(
            compute_ui_layout(Vec2::new(390.0, 844.0)).class,
            LayoutClass::CompactPortrait
        );
        assert_eq!(
            compute_ui_layout(Vec2::new(800.0, 360.0)).class,
            LayoutClass::CompactLandscape
        );
        assert_eq!(
            compute_ui_layout(Vec2::new(1280.0, 800.0)).class,
            LayoutClass::WideLandscape
        );
        assert_eq!(
            compute_ui_layout(Vec2::new(720.0, 720.0)).class,
            LayoutClass::CompactPortrait
        );
    }

    #[test]
    fn small_screens_keep_text_and_touch_targets_usable() {
        for size in [Vec2::new(320.0, 480.0), Vec2::new(640.0, 360.0)] {
            let layout = compute_ui_layout(size);
            assert!(layout.font(16.0) >= 12.0);
            assert!(layout.touch_height(42.0) >= 40.0);
            assert!(layout.table_min_height() < size.y * 0.4);
        }
    }
}
