#![forbid(unsafe_code)]
//! `etrian-shell` — the Bevy presentation shell of the Etrian
//! clean-room rebuild (SPEC section 4; engine per Owner ruling
//! DP-1).
//!
//! Owned: UI, menus, town, and presentation. The shell drives
//! `etrian-core` from a fixed 60 Hz timestep — the dossier's
//! constants are frame-counted at 60 fps — and renders the
//! resulting state. It never mutates simulation state outside a
//! tick call. Presentation may interpolate; simulation may not
//! (SPEC section 4 determinism law): this crate is the
//! presentation side of that line, so floats live here and only
//! here.
//!
//! State: a title placeholder and the core's traversal model, all
//! code-drawn. No art assets exist in this programme yet — every
//! rebuild asset is original work commissioned at later stages
//! (Owner ruling DP-3) — so everything on screen is primitives.
//! (S3 rung 1 touched this crate only to follow the core's
//! traversal API; the shell's own presentation work is S6.)

use bevy::prelude::*;
use etrian_core::{Direction, Input, Sim};

/// Simulation seed for the placeholder scene.
const PLACEHOLDER_SEED: u64 = 0xE721_0001;
/// Simulation rate: 60 ticks per second. The dossier's movement
/// constants are frame counts at 60 fps (DOSSIER section 3.1), so
/// the shell ticks the core at exactly that rate.
pub const TICKS_PER_SECOND: f64 = 60.0;
/// Placeholder tile size in world units (presentation only).
const TILE_WORLD_UNITS: f32 = 32.0;
/// Fixed-point subdivisions per tile, matching the core's step
/// resolution (one tick of glide = one thirty-second of a tile).
const SUBDIVISIONS_PER_TILE: f32 = 32.0;

/// Drives the core through a fixed patrol script, one input per
/// tick, looping forever. S0's stand-in for player input.
#[derive(Resource)]
struct SimDriver {
    sim: Sim,
    script: Vec<Input>,
    script_pos: usize,
}

impl SimDriver {
    fn new() -> Self {
        Self {
            sim: Sim::new(PLACEHOLDER_SEED),
            script: patrol_script(),
            script_pos: 0,
        }
    }

    /// Issues the next scripted input to the core (one tick).
    fn tick(&mut self) {
        let input = self.script[self.script_pos];
        self.script_pos = (self.script_pos + 1) % self.script.len();
        self.sim.step(input);
    }
}

/// Marks the walker entity so the render sync can find it.
#[derive(Component)]
struct WalkerSprite;

/// The demo patrol: one tile in each cardinal direction, forever.
/// Each leg is a step plus the 32 waits its glide and post-step
/// wait consume (33 ticks per leg at the S3 step budget).
fn patrol_script() -> Vec<Input> {
    let mut script = Vec::new();
    for dir in [
        Direction::East,
        Direction::South,
        Direction::West,
        Direction::North,
    ] {
        script.push(Input::Step(dir));
        for _ in 0..32 {
            script.push(Input::Wait);
        }
    }
    script
}

/// Builds the Bevy app: window, fixed-timestep core driver, and
/// the placeholder scene. Kept separate from [`run`] so the app
/// shape is inspectable without opening a window.
pub fn build_app() -> App {
    let mut app = App::new();
    app.add_plugins(DefaultPlugins.set(WindowPlugin {
        primary_window: Some(Window {
            title: "Etrian — clean-room rebuild (S0 skeleton)".to_string(),
            resolution: (960u32, 720u32).into(),
            ..default()
        }),
        ..default()
    }))
    .insert_resource(ClearColor(Color::srgb_u8(24, 28, 36)))
    .insert_resource(Time::<Fixed>::from_hz(TICKS_PER_SECOND))
    .insert_resource(SimDriver::new())
    .add_systems(Startup, setup)
    .add_systems(FixedUpdate, step_sim)
    .add_systems(Update, sync_walker_sprite);
    app
}

/// Entry point for the Linux binary and the Android shim.
pub fn run() {
    build_app().run();
}

/// Spawns the camera, the title placeholder, and the walker quad.
fn setup(mut commands: Commands) {
    commands.spawn(Camera2d);
    commands.spawn((
        Text2d::new("ETRIAN\nclean-room rebuild — S0 skeleton"),
        TextFont {
            font_size: FontSize::Px(28.0),
            ..default()
        },
        TextColor(Color::srgb_u8(210, 216, 226)),
        Transform::from_xyz(0.0, 200.0, 0.0),
    ));
    commands.spawn((
        Sprite {
            color: Color::srgb_u8(226, 176, 92),
            custom_size: Some(Vec2::splat(TILE_WORLD_UNITS * 0.75)),
            ..default()
        },
        WalkerSprite,
        Transform::from_xyz(0.0, 0.0, 1.0),
    ));
}

/// FixedUpdate: advance the simulation exactly one tick.
fn step_sim(mut driver: ResMut<SimDriver>) {
    driver.tick();
}

/// Update: place the walker quad at the party's fixed-point
/// position. Presentation reads state; it never writes it.
fn sync_walker_sprite(
    driver: Res<SimDriver>,
    mut query: Query<&mut Transform, With<WalkerSprite>>,
) {
    let (thirtyseconds_x, thirtyseconds_y) = driver.sim.traversal().position_thirtyseconds();
    for mut transform in &mut query {
        transform.translation = walker_world_position(thirtyseconds_x, thirtyseconds_y);
    }
}

/// Maps a fixed-point core position (thirty-seconds of a tile) to
/// world space: grid centre at the origin, north up (+y).
fn walker_world_position(thirtyseconds_x: i32, thirtyseconds_y: i32) -> Vec3 {
    let world_per_subdivision = TILE_WORLD_UNITS / SUBDIVISIONS_PER_TILE;
    // The placeholder grid is 8x8 tiles = 256 subdivisions; centre it.
    let centred_x = thirtyseconds_x as f32 - 128.0;
    let centred_y = thirtyseconds_y as f32 - 128.0;
    Vec3::new(
        centred_x * world_per_subdivision,
        -centred_y * world_per_subdivision,
        1.0,
    )
}

#[cfg(test)]
mod tests {
    use super::{patrol_script, walker_world_position};
    use etrian_core::Input;

    /// Validation: the patrol script is four 33-tick step legs.
    #[test]
    fn patrol_script_is_four_glide_legs() {
        let script = patrol_script();
        assert_eq!(script.len(), 132);
        assert_eq!(script.iter().filter(|i| **i != Input::Wait).count(), 4);
    }

    /// Validation: the grid centre maps to the world origin, and
    /// north (decreasing grid y) maps to +y.
    #[test]
    fn world_position_centres_the_grid() {
        let centre = walker_world_position(128, 128);
        assert_eq!(centre.x, 0.0);
        assert_eq!(centre.y, 0.0);
        let north = walker_world_position(128, 96);
        assert!(north.y > 0.0);
    }
}
