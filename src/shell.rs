//! The Bevy shell: window, input translation, save IO, the gate
//! thread, and a Bevy-UI rendering of the shared game's state.
//!
//! Deliberate split (carried from the D-803 spike): every rule
//! lives in `game`/`state`; this module only translates. Pointer
//! and touch route through the shared `game::hit_test`, keyboard
//! through the abstract `game::Key`, and the editor through the
//! game's own text model — so input semantics are shell-independent
//! and the playthrough can be scripted end to end.
//!
//! Presentation binds design §6.7: no flashing sequences at all
//! (scene changes are rebuilds, not inversions), reduced motion is
//! a first-class setting, state is always carried by shape and
//! text as well as colour, and body text never goes below the
//! legibility floor.

use std::sync::mpsc::{Receiver, Sender};
use std::time::Instant;

use bevy::audio::{AudioPlayer, PlaybackSettings};
use bevy::input::ButtonState;
use bevy::input::keyboard::KeyboardInput;
use bevy::input::touch::{TouchInput, TouchPhase};
use bevy::prelude::*;
use bevy::window::PrimaryWindow;

use crate::anim::{
    AnimState, DoorLeafNode, GlowPulse, HoardNode, MoteNode, SwayNode, TransitionVeil,
};
use crate::core::SaveError;
use crate::game::{DESIGN_H, DESIGN_W, Game, IoRequest, Key as GameKey, Overlay, Screen};
use crate::gate::GateReport;
use crate::platform;
use crate::scene::Boundary;
use crate::sprites;
use crate::state::Expedition;

/// The whole game state as a Bevy resource.
#[derive(Resource)]
struct GameRes(Game);

/// Run measurements (cold start, floor load), printed once each.
#[derive(Resource)]
struct Metrics {
    started: Instant,
    frames: u32,
    cold_done: bool,
    floor_at: Option<Instant>,
    floor_done: bool,
}

/// The bundled faces.
#[derive(Resource)]
pub(crate) struct Fonts {
    regular: Handle<Font>,
    bold: Handle<Font>,
    mono: Handle<Font>,
    /// The serif faces (shell UI rung, 2026-11-18): the pop-up
    /// menu's rows are serif, per the D-1677 standard.
    pub(crate) serif: Handle<Font>,
    pub(crate) serif_bold: Handle<Font>,
}

/// The art + audio assets (Tier 1 reattach): the adopted canon
/// plates, the delver sprite, and the seven cues. The table Tier 2
/// grows; loaded once in `setup()` beside the fonts.
#[derive(Resource)]
pub(crate) struct ArtAssets {
    pub(crate) vista: Handle<Image>,
    pub(crate) portrait: Handle<Image>,
    /// The delver's sprite sheet: the NS1 pack's real art
    /// since scene R3-S2 (the R2 placeholder's file, replaced
    /// as the contract always said — the swap was the file
    /// changing, never the code).
    pub(crate) delver: Handle<Image>,
    /// The sheet's atlas layout, from `sprites`' grid data.
    pub(crate) delver_atlas: Handle<TextureAtlasLayout>,
    /// The Oathwarden's sprite sheet (scene R3-S2, NS1 pack):
    /// two idle frames in the same 48x64 cell.
    pub(crate) oathwarden: Handle<Image>,
    /// The Oathwarden sheet's atlas layout.
    pub(crate) oathwarden_atlas: Handle<TextureAtlasLayout>,
    /// The delver's lantern overlay (scene R3-S2): the estate
    /// token's lantern pixels lifted into a transparent cell,
    /// drawn registered to the delver's sheet cell and swung
    /// about the hand pivot by the sheet system.
    pub(crate) lantern: Handle<Image>,
    /// The Floor 1 hub's projected vault (scene R3-S6): the
    /// room's set, rasterised once at setup from the hub's
    /// projection and the core's door geometry — code-drawn,
    /// deterministic, no image generator.
    pub(crate) hub_backdrop: Handle<Image>,
    pub(crate) cue_click: Handle<AudioSource>,
    pub(crate) cue_step: Handle<AudioSource>,
    pub(crate) cue_proof: Handle<AudioSource>,
    pub(crate) cue_refusal: Handle<AudioSource>,
    pub(crate) cue_boss_fall: Handle<AudioSource>,
    pub(crate) cue_delve: Handle<AudioSource>,
    pub(crate) cue_extract: Handle<AudioSource>,
}

/// The fixed 1280x800 stage node.
#[derive(Resource)]
struct Stage(pub Entity);

/// Nodes rebuilt from game state.
#[derive(Component)]
struct DynNode;

/// The persistent delver token node.
#[derive(Component)]
struct TokenNode;

/// The last built visible-state fingerprint.
#[derive(Resource, Default)]
struct LastFingerprint(Option<u64>);

/// The seven cues (Tier 1). The slice returned a `Cue` from game
/// logic; here the shell derives the same seven from transitions
/// it already observes — the status line's kind, expedition state
/// diffs, screen changes, token cell changes — so `game.rs` and
/// its driven-playthrough surface stay shut.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Cue {
    Click,
    Step,
    Proof,
    Refusal,
    BossFall,
    Delve,
    Extract,
}

/// The shell-observable slice of game state the cue derivation
/// diffs frame over frame.
#[derive(Clone)]
struct CueSnapshot {
    revision: u64,
    status_kind: StatusKind,
    status: String,
    screen: Screen,
    cell: (i32, i32),
    repaired: usize,
    foes_fallen: usize,
    floors_complete: usize,
}

/// Cue derivation state: the input flag plus the last snapshot.
#[derive(Resource, Default)]
struct CueState {
    /// An activation was dispatched from shell input this frame
    /// (pointer release, touch end, keyboard confirm).
    activated: bool,
    /// The last observed snapshot; `None` until the first frame.
    seen: Option<CueSnapshot>,
}

/// The in-flight gate run's result channel, if any. Behind a
/// mutex because an mpsc Receiver is Send but not Sync.
#[derive(Resource, Default)]
struct GateChannel(std::sync::Mutex<Option<Receiver<GateReport>>>);

/// The lantern runs' answer slot, twin to the gate channel.
#[derive(Resource, Default)]
struct LanternChannel(std::sync::Mutex<Option<Receiver<crate::gate::LanternReport>>>);

/// The in-flight snippet run's result channel (chamber
/// battle programme v2): the verdict and, for a write-in,
/// the value read at the contract's power.
#[derive(Resource, Default)]
struct SnippetChannel(std::sync::Mutex<Option<Receiver<crate::gate::SnippetVerdict>>>);

/// Whether a touch contact is currently down (mouse/touch arbiter).
#[derive(Resource, Default)]
struct TouchActive(bool);

/// Entry point for both the desktop binary and `#[bevy_main]`.
pub fn run_app() {
    let started = Instant::now();
    let mut game = Game::new();
    game.save_present = platform::save_path().exists();
    game.today = platform::today_string();
    App::new()
        .add_plugins(
            DefaultPlugins
                .set(WindowPlugin {
                    primary_window: Some(Window {
                        title: "Niflheim — Floor 1 · The Lending Vaults".to_string(),
                        resolution: (1280u32, 800u32).into(),
                        // Borderless (boundaries rung, Owner
                        // 2026-11-18): no window-manager title bar
                        // is drawn over the game — the blue bar in
                        // every capture was the capture display's
                        // WM decoration, and the shipped game must
                        // not grow one either. The title metadata
                        // stays, so the window is still named for
                        // taskbars and the harness's focus search.
                        decorations: false,
                        ..default()
                    }),
                    ..default()
                })
                .set(bevy::log::LogPlugin {
                    level: bevy::log::Level::INFO,
                    filter: "wgpu=error,bevy_render=warn,bevy_winit=warn,niflheim=info".to_string(),
                    ..default()
                }),
        )
        .insert_resource(ClearColor(Color::srgb_u8(32, 36, 44)))
        .insert_resource(GameRes(game))
        .insert_resource(Metrics {
            started,
            frames: 0,
            cold_done: false,
            floor_at: None,
            floor_done: false,
        })
        .insert_resource(LastFingerprint::default())
        .insert_resource(AnimState::default())
        .insert_resource(CueState::default())
        .insert_resource(TouchActive::default())
        .insert_resource(GateChannel::default())
        .insert_resource(LanternChannel::default())
        .insert_resource(SnippetChannel::default())
        .add_systems(Startup, setup)
        .add_systems(
            Update,
            (
                update_scale,
                keyboard_input,
                editor_input,
                touch_input,
                pointer_input,
                game_tick,
                io_system,
                cue_system,
                rebuild_ui,
                anim_tick_system,
                anim_motes_system,
                anim_glows_system,
                anim_sways_system,
                anim_doors_system,
                anim_hoard_system,
                anim_veil_system,
                token_system,
                (
                    stage_track_system,
                    stage_camera_system,
                    stage_figures_system,
                    stage_sheet_figures_system,
                )
                    .chain(),
                metrics_system,
            )
                .chain(),
        )
        .run();
}

/// Spawn the camera, load the fonts, build the stage + token.
fn setup(
    mut commands: Commands,
    asset_server: Res<AssetServer>,
    mut layouts: ResMut<Assets<TextureAtlasLayout>>,
    mut images: ResMut<Assets<Image>>,
) {
    commands.spawn(Camera2d);
    let regular: Handle<Font> = asset_server.load("fonts/LiberationSans-Regular.ttf");
    let bold: Handle<Font> = asset_server.load("fonts/LiberationSans-Bold.ttf");
    let mono: Handle<Font> = asset_server.load("fonts/LiberationMono-Regular.ttf");
    let serif: Handle<Font> = asset_server.load("fonts/LiberationSerif-Regular.ttf");
    let serif_bold: Handle<Font> = asset_server.load("fonts/LiberationSerif-Bold.ttf");
    commands.insert_resource(Fonts {
        regular,
        bold,
        mono,
        serif,
        serif_bold,
    });
    // Sheet atlas layouts (scene R3-S3): the grid cells keep
    // their indices, and each cell's in-figure band rects
    // follow cell-major — the same order stage::band_index
    // computes, so a band node is just an atlas index.
    let sheet_layout = |kind: crate::stage::FigureKind, cols: u32, rows: u32| {
        let mut layout = TextureAtlasLayout::from_grid(
            UVec2::new(sprites::CELL_W, sprites::CELL_H),
            cols,
            rows,
            None,
            None,
        );
        let defs = crate::stage::band_defs(kind);
        for cell in 0..(cols * rows) as usize {
            let (cx, cy) = (
                (cell as u32 % cols) * sprites::CELL_W,
                (cell as u32 / cols) * sprites::CELL_H,
            );
            for (ix, _) in defs.iter().enumerate() {
                let (x0, x1, y0, y1) = crate::stage::band_rect(kind, ix);
                layout.add_texture(URect::new(cx + x0, cy + y0, cx + x1, cy + y1));
            }
        }
        layout
    };
    let art = ArtAssets {
        vista: asset_server.load("art/vista.png"),
        portrait: asset_server.load("art/portrait.png"),
        delver: asset_server.load("art/delver-sheet.png"),
        delver_atlas: layouts.add(sheet_layout(
            crate::stage::FigureKind::Delver,
            sprites::COLS,
            sprites::ROWS,
        )),
        oathwarden: asset_server.load("art/oathwarden-sheet.png"),
        oathwarden_atlas: layouts.add(sheet_layout(
            crate::stage::FigureKind::Keeper,
            sprites::OATH_COLS,
            sprites::OATH_ROWS,
        )),
        lantern: asset_server.load("art/delver-lantern.png"),
        hub_backdrop: images.add(crate::scene::hub_backdrop_image()),
        cue_click: asset_server.load("audio/click.wav"),
        cue_step: asset_server.load("audio/step.wav"),
        cue_proof: asset_server.load("audio/proof.wav"),
        cue_refusal: asset_server.load("audio/refusal.wav"),
        cue_boss_fall: asset_server.load("audio/boss_fall.wav"),
        cue_delve: asset_server.load("audio/delve.wav"),
        cue_extract: asset_server.load("audio/extract.wav"),
    };
    let mut token_image = ImageNode::new(art.delver.clone());
    token_image.texture_atlas = Some(TextureAtlas {
        layout: art.delver_atlas.clone(),
        index: 0,
    });
    commands.insert_resource(art);
    let stage = commands
        .spawn(Node {
            width: Val::Percent(100.0),
            height: Val::Percent(100.0),
            justify_content: JustifyContent::Center,
            align_items: AlignItems::Center,
            ..default()
        })
        .with_children(|root| {
            root.spawn(Node {
                width: Val::Px(DESIGN_W),
                height: Val::Px(DESIGN_H),
                position_type: PositionType::Relative,
                ..default()
            })
            .with_children(|stage| {
                // The delver token: one image node wearing the
                // sprite sheet (scene R2; drawn 32x48, as the slice
                // drew it at cell size), moved and re-framed per
                // frame by the token system, above the room and
                // below the overlays.
                stage.spawn((
                    Node {
                        position_type: PositionType::Absolute,
                        left: Val::Px(0.0),
                        top: Val::Px(0.0),
                        width: Val::Px(32.0),
                        height: Val::Px(48.0),
                        ..default()
                    },
                    TokenNode,
                    ZIndex(5),
                    Visibility::Hidden,
                    token_image,
                ));
                // The room-transition veil (scene R2): a
                // persistent full-stage layer the animation
                // system fades through on screen changes —
                // never a DynNode, so rebuilds never tear it.
                stage.spawn((
                    Node {
                        position_type: PositionType::Absolute,
                        left: Val::Px(0.0),
                        top: Val::Px(0.0),
                        width: Val::Px(DESIGN_W),
                        height: Val::Px(DESIGN_H),
                        ..default()
                    },
                    TransitionVeil,
                    ZIndex(40),
                    Visibility::Hidden,
                    BackgroundColor(Color::srgba(0.0, 0.0, 0.0, 0.0)),
                ));
            });
        })
        .id();
    commands.insert_resource(Stage(stage));
}

/// The stage box entity (child of the centred root).
fn stage_box(world_children: &Query<&Children>, stage: &Stage) -> Option<Entity> {
    world_children.get(stage.0).ok()?.first().copied()
}

/// Keep `UiScale` matched to the window so design units are pixels
/// at 1280x800, and the clear colour matched to the palette.
fn update_scale(
    windows: Query<&Window, With<PrimaryWindow>>,
    mut ui_scale: ResMut<UiScale>,
    mut clear: ResMut<ClearColor>,
    game: Res<GameRes>,
) {
    if let Ok(window) = windows.single() {
        let scale = (window.width() / DESIGN_W)
            .min(window.height() / DESIGN_H)
            .max(0.05);
        if (ui_scale.0 - scale).abs() > 0.001 {
            ui_scale.0 = scale;
        }
    }
    let pal = palette(game.0.expedition.settings.high_contrast);
    if clear.0 != pal.bg {
        clear.0 = pal.bg;
    }
}

/// Convert window logical pixels to design coordinates.
fn to_design(window: &Window, scale: f32, x: f32, y: f32) -> (f32, f32) {
    let off_x = (window.width() / scale - DESIGN_W) / 2.0;
    let off_y = (window.height() / scale - DESIGN_H) / 2.0;
    (x / scale - off_x, y / scale - off_y)
}

/// Keyboard: Bevy key codes to the shared game's abstract keys.
/// Silent while the editor stands open — the editor has its own
/// channel, and text keys must never leak into verbs.
fn keyboard_input(
    keys: Res<ButtonInput<KeyCode>>,
    mut game: ResMut<GameRes>,
    mut cues: ResMut<CueState>,
) {
    let game = &mut game.0;
    if game.overlay == Overlay::Editor {
        return;
    }
    let pressed = |codes: &[KeyCode]| codes.iter().any(|code| keys.just_pressed(*code));
    if pressed(&[KeyCode::ArrowUp, KeyCode::KeyW]) {
        game.key(GameKey::Up);
    }
    if pressed(&[KeyCode::ArrowDown, KeyCode::KeyS]) {
        game.key(GameKey::Down);
    }
    if pressed(&[KeyCode::ArrowLeft, KeyCode::KeyA]) {
        game.key(GameKey::Left);
    }
    if pressed(&[KeyCode::ArrowRight, KeyCode::KeyD]) {
        game.key(GameKey::Right);
    }
    if keys.just_pressed(KeyCode::KeyE) {
        game.key(GameKey::Examine);
    }
    if keys.just_pressed(KeyCode::KeyR) {
        game.key(GameKey::Read);
    }
    if keys.just_pressed(KeyCode::KeyN) {
        game.key(GameKey::Enumerate);
    }
    if keys.just_pressed(KeyCode::KeyX) {
        game.key(GameKey::Exhibit);
    }
    if keys.just_pressed(KeyCode::KeyH) {
        game.key(GameKey::Hint);
    }
    if keys.just_pressed(KeyCode::KeyM) {
        game.key(GameKey::Map);
    }
    if keys.just_pressed(KeyCode::KeyL) {
        game.key(GameKey::Log);
    }
    if keys.just_pressed(KeyCode::KeyC) {
        game.key(GameKey::Codex);
    }
    if keys.just_pressed(KeyCode::KeyG) {
        game.key(GameKey::Menu);
    }
    if keys.just_pressed(KeyCode::Tab) {
        game.key(GameKey::Tab);
    }
    if keys.just_pressed(KeyCode::Enter) || keys.just_pressed(KeyCode::NumpadEnter) {
        game.key(GameKey::Confirm);
        cues.activated = true;
    }
    if keys.just_pressed(KeyCode::Escape) {
        game.key(GameKey::Cancel);
    }
}

/// The editor's keyboard channel: real text input, fed from the
/// `KeyboardInput` event stream (the reliable shape, per the
/// spike's touch lesson). Only live while the editor is open.
fn editor_input(
    mut events: MessageReader<KeyboardInput>,
    mut mods: Local<(bool, bool)>,
    mut game: ResMut<GameRes>,
) {
    if game.0.overlay != Overlay::Editor {
        *mods = (false, false);
        return;
    }
    let game = &mut game.0;
    for event in events.read() {
        // Modifiers are tracked from the event stream itself, in
        // order: a polled ButtonInput state can miss a fast
        // ctrl+key chord entirely (press and release inside one
        // frame), while the stream cannot.
        match event.key_code {
            KeyCode::ControlLeft | KeyCode::ControlRight => {
                mods.0 = event.state == ButtonState::Pressed;
                continue;
            }
            KeyCode::ShiftLeft | KeyCode::ShiftRight => {
                mods.1 = event.state == ButtonState::Pressed;
                continue;
            }
            _ => {}
        }
        if event.state != ButtonState::Pressed {
            continue;
        }
        let (ctrl, shift) = *mods;
        // Editing keys are matched on the physical key code first:
        // the logical key degrades to a control-character text
        // payload under keymap-poor displays (the Xvfb harness
        // proved it), while the code is layout-independent.
        match event.key_code {
            KeyCode::Escape => game.key(GameKey::Cancel),
            KeyCode::Backspace => game.editor_backspace(),
            KeyCode::Delete => game.editor_delete(),
            KeyCode::ArrowLeft => game.editor_move(GameKey::Left, shift),
            KeyCode::ArrowRight => game.editor_move(GameKey::Right, shift),
            KeyCode::ArrowUp => game.editor_move(GameKey::Up, shift),
            KeyCode::ArrowDown => game.editor_move(GameKey::Down, shift),
            KeyCode::Home => game.editor_line_edge(false),
            KeyCode::End => game.editor_line_edge(true),
            KeyCode::Enter | KeyCode::NumpadEnter => game.editor_insert("\n"),
            KeyCode::Tab => game.editor_insert("    "),
            KeyCode::KeyA if ctrl => game.editor_select_all(),
            _ => {
                if let Some(text) = &event.text {
                    match text.as_str() {
                        // The same keys, arrived as text.
                        "\r" | "\n" | "\r\n" => game.editor_insert("\n"),
                        "\u{7f}" | "\u{8}" => game.editor_backspace(),
                        "\t" => game.editor_insert("    "),
                        _ if !ctrl && !text.chars().any(char::is_control) => {
                            let text = text.to_string();
                            game.editor_insert(&text);
                        }
                        _ => {}
                    }
                }
            }
        }
    }
}

/// Mouse: press/release through the shared pointer handlers.
#[allow(clippy::too_many_arguments)]
fn pointer_input(
    buttons: Res<ButtonInput<MouseButton>>,
    windows: Query<&Window, With<PrimaryWindow>>,
    ui_scale: Res<UiScale>,
    touch_active: Res<TouchActive>,
    anim: Res<AnimState>,
    mut game: ResMut<GameRes>,
    mut cues: ResMut<CueState>,
    mut last: Local<Option<Vec2>>,
) {
    if touch_active.0 {
        return;
    }
    let Ok(window) = windows.single() else {
        return;
    };
    let game = &mut game.0;
    let Some(cursor) = window.cursor_position() else {
        return;
    };
    let (x, y) = to_design(window, ui_scale.0, cursor.x, cursor.y);
    let (x, y) = stage_translate(game, &anim, x, y);
    if buttons.just_pressed(MouseButton::Left) {
        game.pointer_down(x, y);
    } else if buttons.just_released(MouseButton::Left) {
        game.pointer_up(x, y);
        cues.activated = true;
    } else if game.pointer_down && *last != Some(cursor) {
        game.pointer_move(x, y);
    }
    *last = Some(cursor);
}

/// Touch: the same shared handlers, fed from the `TouchInput`
/// event stream (per the spike's finding, the polled `Touches`
/// resource drops completed drags; the event stream does not).
fn touch_input(
    mut events: MessageReader<TouchInput>,
    windows: Query<&Window, With<PrimaryWindow>>,
    ui_scale: Res<UiScale>,
    anim: Res<AnimState>,
    mut touch_active: ResMut<TouchActive>,
    mut game: ResMut<GameRes>,
    mut cues: ResMut<CueState>,
) {
    let Ok(window) = windows.single() else {
        return;
    };
    let game = &mut game.0;
    for event in events.read() {
        let (x, y) = to_design(window, ui_scale.0, event.position.x, event.position.y);
        let (x, y) = stage_translate(game, &anim, x, y);
        match event.phase {
            TouchPhase::Started => {
                touch_active.0 = true;
                game.pointer_down(x, y);
            }
            TouchPhase::Moved => game.pointer_move(x, y),
            TouchPhase::Ended => {
                touch_active.0 = false;
                game.pointer_up(x, y);
                cues.activated = true;
            }
            TouchPhase::Canceled => {
                touch_active.0 = false;
                game.pointer_up(x, y);
            }
        }
    }
}

/// Advance the game clock, the inscription date, and note the
/// first floor entry for the load metric.
fn game_tick(time: Res<Time>, mut game: ResMut<GameRes>, mut metrics: ResMut<Metrics>) {
    game.0.today = platform::today_string();
    let was_title = game.0.screen == Screen::Title;
    game.0.update(time.delta_secs().min(0.05));
    if was_title && game.0.screen != Screen::Title && metrics.floor_at.is_none() {
        metrics.floor_at = Some(Instant::now());
    }
}

/// Perform the game's file and gate requests. Gate runs happen on
/// a worker thread (owned by the channel); the verdict is polled
/// back here so the game never blocks on cargo.
fn io_system(
    mut game: ResMut<GameRes>,
    gate_channel: ResMut<GateChannel>,
    lantern_channel: ResMut<LanternChannel>,
    snippet_channel: ResMut<SnippetChannel>,
) {
    let game = &mut game.0;
    while let Some(request) = game.io.take() {
        match request {
            IoRequest::WriteSave { announce } => match game.expedition.save_json() {
                Ok(json) => {
                    let path = platform::save_path();
                    match platform::write_atomic(&path, json.as_bytes()) {
                        Ok(()) => {
                            game.save_present = true;
                            platform::log_line(format!("save_written bytes={}", json.len()));
                            if announce {
                                game.on_save_written(json.len());
                            }
                        }
                        Err(error) => {
                            let reason = error.to_string();
                            platform::log_line(format!("save_write_failed reason={reason}"));
                            if announce {
                                game.on_save_failed(reason);
                            }
                        }
                    }
                }
                Err(error) => {
                    if announce {
                        game.on_save_failed(error.message());
                    }
                }
            },
            IoRequest::ReadSave => {
                let path = platform::save_path();
                let result = std::fs::read_to_string(&path)
                    .map_err(|_| SaveError::NotASave)
                    .and_then(|text| Expedition::load_json(&text));
                match &result {
                    Ok(expedition) => {
                        platform::log_line(format!(
                            "save_loaded chambers_repaired={} foe={}",
                            expedition.chambers_repaired(),
                            match expedition.foe.state {
                                crate::state::FoeState::Standing => "standing",
                                crate::state::FoeState::Exposed => "exposed",
                                crate::state::FoeState::Fallen => "fallen",
                            }
                        ));
                    }
                    Err(error) => {
                        platform::log_line(format!("save_load_failed reason={}", error.message()));
                    }
                }
                game.on_load_result(result);
            }
            IoRequest::RunGate {
                code,
                floor2,
                floor3,
            } => {
                let (sender, receiver): (Sender<GateReport>, Receiver<GateReport>) =
                    std::sync::mpsc::channel();
                *gate_channel
                    .0
                    .lock()
                    .unwrap_or_else(|poison| poison.into_inner()) = Some(receiver);
                let root = platform::gate_scratch_root();
                platform::log_line("gate_run_started".to_string());
                std::thread::spawn(move || {
                    let report = if floor3 {
                        crate::gate::run_gate3(&root, &code, &crate::gate::GateLimits::default())
                    } else if floor2 {
                        crate::gate::run_gate2(&root, &code, &crate::gate::GateLimits::default())
                    } else {
                        crate::gate::run_gate(&root, &code, &crate::gate::GateLimits::default())
                    };
                    let _ = sender.send(report);
                });
            }
            IoRequest::RunSnippet { code, spec } => {
                let (sender, receiver): (
                    Sender<crate::gate::SnippetVerdict>,
                    Receiver<crate::gate::SnippetVerdict>,
                ) = std::sync::mpsc::channel();
                *snippet_channel
                    .0
                    .lock()
                    .unwrap_or_else(|poison| poison.into_inner()) = Some(receiver);
                let root = platform::gate_scratch_root();
                platform::log_line("snippet_run_started".to_string());
                std::thread::spawn(move || {
                    let outcome = crate::gate::run_snippet_by_id(
                        &root,
                        &code,
                        &crate::gate::GateLimits::default(),
                        spec,
                    );
                    let _ = sender.send(outcome);
                });
            }
            IoRequest::RunLantern { kind, code } => {
                let (sender, receiver): (
                    Sender<crate::gate::LanternReport>,
                    Receiver<crate::gate::LanternReport>,
                ) = std::sync::mpsc::channel();
                *lantern_channel
                    .0
                    .lock()
                    .unwrap_or_else(|poison| poison.into_inner()) = Some(receiver);
                let root = platform::gate_scratch_root();
                platform::log_line("lantern_run_started".to_string());
                std::thread::spawn(move || {
                    let report = if kind == 0 {
                        crate::gate::run_fmt(&root, &code, &crate::gate::GateLimits::default())
                    } else {
                        crate::gate::run_lint(&root, &code, &crate::gate::GateLimits::default())
                    };
                    let _ = sender.send(report);
                });
            }
        }
    }
    let lantern_finished = {
        let mut slot = lantern_channel
            .0
            .lock()
            .unwrap_or_else(|poison| poison.into_inner());
        match slot.as_ref().map(|receiver| receiver.try_recv()) {
            Some(Ok(report)) => {
                *slot = None;
                Some(report)
            }
            _ => None,
        }
    };
    if let Some(report) = lantern_finished {
        platform::log_line(format!(
            "lantern_run_finished kind={} passed={}",
            report.kind, report.passed
        ));
        game.on_lantern_result(report);
    }

    let finished = {
        let mut slot = gate_channel
            .0
            .lock()
            .unwrap_or_else(|poison| poison.into_inner());
        match slot.as_ref().map(|receiver| receiver.try_recv()) {
            Some(Ok(report)) => {
                *slot = None;
                Some(report)
            }
            _ => None,
        }
    };
    if let Some(report) = finished {
        platform::log_line(format!("gate_run_finished passed={}", report.passed()));
        game.on_gate_result(report);
    }

    let snippet_finished = {
        let mut slot = snippet_channel
            .0
            .lock()
            .unwrap_or_else(|poison| poison.into_inner());
        match slot.as_ref().map(|receiver| receiver.try_recv()) {
            Some(Ok(outcome)) => {
                *slot = None;
                Some(outcome)
            }
            _ => None,
        }
    };
    if let Some((report, value)) = snippet_finished {
        platform::log_line(format!("snippet_run_finished passed={}", report.passed()));
        game.on_snippet_result(report, value);
    }
}

/// Print the cold-start line once the third frame has run.
fn metrics_system(mut metrics: ResMut<Metrics>) {
    metrics.frames += 1;
    if !metrics.cold_done && metrics.frames >= 3 {
        metrics.cold_done = true;
        platform::log_line(format!(
            "cold_start_ms={}",
            metrics.started.elapsed().as_millis()
        ));
    }
}

/// The delver token follows the game's player position every
/// frame, wearing the sprite sheet's current frame (scene
/// R2): the walk cycle while the core's glide moves it —
/// phased by the distance glided, facing quantized from the
/// glide delta — and the idle breath while it stands. All
/// shell-side presentation; the core's position is only read.
fn token_system(
    game: Res<GameRes>,
    mut anim: ResMut<AnimState>,
    mut tokens: Query<(&mut Node, &mut Visibility, &mut ImageNode), With<TokenNode>>,
) {
    for (mut node, mut visibility, mut image) in &mut tokens {
        let (px, py) = game.0.player_px();
        node.left = Val::Px(px - 16.0);
        node.top = Val::Px(py - 24.0);
        let mut moving = false;
        if let Some((lx, ly)) = anim.last_px {
            let (dx, dy) = (px - lx, py - ly);
            let dist = (dx * dx + dy * dy).sqrt();
            if dist > 0.01 {
                moving = true;
                anim.stride_units += dist;
                if let Some(facing) = sprites::facing_from_delta(dx, dy) {
                    anim.facing = facing;
                }
            }
        }
        anim.last_px = Some((px, py));
        let index = if moving {
            sprites::walk_index(
                anim.facing,
                (anim.stride_units / sprites::STRIDE_UNITS) as u64,
            )
        } else {
            sprites::idle_index(anim.facing, anim.etick())
        };
        if let Some(atlas) = &mut image.texture_atlas {
            atlas.index = index;
        }
        let want = if game.0.token_visible() && !crate::stage::is_stage_screen(game.0.screen) {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        };
        if *visibility != want {
            *visibility = want;
        }
    }
}

/// Translate a rendered pointer position back through the
/// stage projection (Scene R3-S): on a stage screen with no
/// overlay standing, a click inside the room means the core
/// point its stage position represents — a doorway's core
/// point, or the floor cell under the lane mapping. Anything
/// else passes through untouched.
fn stage_translate(game: &Game, anim: &AnimState, x: f32, y: f32) -> (f32, f32) {
    if !crate::stage::is_stage_screen(game.screen) || game.overlay != Overlay::None {
        return (x, y);
    }
    let cam = anim.stage.camera.at(anim.tick, anim.reduced_motion);
    let room = crate::stage::stage_room(game.screen);
    crate::stage::stage_to_core(&anim.stage.hits, cam, room, (x, y)).unwrap_or((x, y))
}

/// Scene R3-S tracking: the stage's discrete edges, stamped
/// with the folded tick — screen and overlay changes (a room
/// change and a dialogue opening are beats for the keeper),
/// movement start/stop for the gait's anticipation and settle,
/// and the hit map for the current screen.
fn stage_track_system(game: Res<GameRes>, mut anim: ResMut<AnimState>) {
    let game = &game.0;
    let tick = anim.tick;
    let st = &mut anim.stage;
    if st.last_screen != Some(game.screen) {
        st.last_screen = Some(game.screen);
        st.screen_since = tick;
        st.beat = Some(tick);
        // Scene R3-S3: a new room is a new visit — the foe
        // entry look re-arms, and entering the hub the keeper
        // acknowledges the delver from wherever he stands.
        st.foe_looked = false;
        if game.screen == Screen::Hub {
            let room = crate::stage::stage_room(game.screen);
            let keeper_ground = crate::stage::keeper_ground(room);
            let (delver_stage, _) = crate::stage::delver_ground(game.player_px(), room);
            let dx = delver_stage.0 - keeper_ground.0;
            st.ack_side = if dx < 0.0 { -1.0 } else { 1.0 };
            st.ack = Some((tick, st.ack_side));
        }
        st.hits = if crate::stage::is_stage_screen(game.screen) {
            crate::stage::hit_map(game)
        } else {
            Vec::new()
        };
    }
    if st.last_overlay != Some(game.overlay) {
        st.last_overlay = Some(game.overlay);
        st.overlay_since = tick;
        if game.overlay == Overlay::Reading(ReadingKind::FloorIntro) {
            st.beat = Some(tick);
        }
    }
    let px = game.player_px();
    let moving = (px.0 - st.last_px.0).abs() > 0.01 || (px.1 - st.last_px.1).abs() > 0.01;
    if moving && !st.moving {
        st.move_start = Some(tick);
    }
    if !moving && st.moving {
        st.move_stop = Some(tick);
    }
    st.moving = moving;
    st.last_px = px;
    track_glide(game, &mut anim, px, tick);
    // Scene R3-S3: the keeper acknowledges a crossing too —
    // when the delver's stage ground passes her ground point
    // (past a small deadband, so standing on her doorstep
    // does not retrigger), she turns to his new side.
    if game.screen == Screen::Hub {
        let st = &mut anim.stage;
        let room = crate::stage::stage_room(game.screen);
        let keeper_ground = crate::stage::keeper_ground(room);
        let (delver_stage, _) = crate::stage::delver_ground(st.glide.at(tick), room);
        let dx = delver_stage.0 - keeper_ground.0;
        if dx.abs() > 4.0 {
            let side = if dx < 0.0 { -1.0 } else { 1.0 };
            if side != st.ack_side {
                st.ack_side = side;
                st.ack = Some((tick, side));
            }
        }
    }
}

/// Scene R3-S2 glide tracking: the delver's presentation
/// position, chained cell to cell at the step rhythm. The
/// core's cell is quantized from its position; when it
/// changes, a linear segment starts from wherever the glide
/// currently stands toward the new cell's centre, lasting
/// STEP_TICKS per tile of Chebyshev distance — so sustained
/// travel flows at the rhythm and never teleports, and the
/// figure arrives a beat after the core, with a settle. All
/// stamps are folded ticks; the glide is a pure function of
/// this discrete history. Under reduced motion the core
/// itself steps cell to cell, and the glide snaps with it.
fn track_glide(game: &Game, anim: &mut AnimState, px: (f32, f32), tick: u64) {
    use crate::sprites::Facing;
    let st = &mut anim.stage;
    if !crate::stage::is_stage_screen(game.screen) {
        st.glide_cell = None;
        st.look = None;
        return;
    }
    let cell = (
        ((px.0 - crate::game::GRID_X) / crate::game::CELL).floor() as i32,
        ((px.1 - crate::game::GRID_Y) / crate::game::CELL).floor() as i32,
    );
    if st.glide_cell.is_none() || st.screen_since == tick {
        st.glide = crate::stage::Glide {
            from: px,
            to: px,
            start: tick,
            dur: 0,
            active: false,
        };
        st.glide_cell = Some(cell);
        st.rest_since = Some(tick);
        st.walk_began = None;
    } else if st.glide_cell != Some(cell) {
        let now = st.glide.at(tick);
        let centre = (
            crate::game::GRID_X + (cell.0 as f32 + 0.5) * crate::game::CELL,
            crate::game::GRID_Y + (cell.1 as f32 + 0.5) * crate::game::CELL,
        );
        let prev = st.glide_cell.unwrap_or(cell);
        let tiles = (cell.0 - prev.0).abs().max((cell.1 - prev.1).abs()).max(1) as u64;
        if let Some(face) = crate::sprites::facing_from_delta(centre.0 - now.0, centre.1 - now.1) {
            if face != st.face {
                let dir = match face {
                    Facing::Right => 1.0,
                    Facing::Left => -1.0,
                    _ => {
                        if centre.0 >= now.0 {
                            1.0
                        } else {
                            -1.0
                        }
                    }
                };
                st.turn = Some((tick, dir));
            }
            st.face = face;
        }
        if st.walk_began.is_none() {
            st.walk_began = Some(tick);
        }
        st.glide = crate::stage::Glide {
            from: if anim.reduced_motion { centre } else { now },
            to: centre,
            start: tick,
            dur: crate::stage::STEP_TICKS * tiles,
            active: !anim.reduced_motion,
        };
        st.glide_cell = Some(cell);
    }
    if st.glide.active && st.glide.done(tick) {
        st.glide.active = false;
        st.rest_since = Some(tick);
        st.walk_began = None;
        // The stop rings the lean and the lantern; its sign
        // follows the travel's east-west sense.
        let dir = match st.face {
            Facing::Left => -1.0,
            _ => 1.0,
        };
        st.turn = Some((tick, dir));
    }
    // The FOE glance: at rest in the foe room, on a slow
    // deterministic beat, the delver looks toward the Hoard —
    // a look target, held ~1.4 s every ~8.4 s. Scene R3-S3
    // generalises it: the FIRST rest in the room each visit
    // is a pause-and-look — he takes the room in (rested
    // 12..47 ticks) before the periodic glance takes over.
    st.look = None;
    if game.screen == Screen::Foe && !st.glide.active {
        let rested = st.rest_since.map_or(0, |r| tick.saturating_sub(r));
        let entry_look = !st.foe_looked && (12..47).contains(&rested);
        if rested >= 47 {
            st.foe_looked = true;
        }
        if entry_look || (rested > 40 && (60..95).contains(&(tick % 211))) {
            let hoard_x = crate::stage::mechanism_ground(crate::game::rects::ROOM).0;
            let delver_x = crate::stage::delver_ground(st.glide.to, crate::game::rects::ROOM)
                .0
                .0;
            st.look = Some(if hoard_x >= delver_x {
                Facing::Right
            } else {
                Facing::Left
            });
        }
    }
}

/// Scene R3-S camera: ease the world node's transform toward
/// the framing the game state asks for. A target that drifts
/// past a threshold restarts the ease from wherever the camera
/// currently stands, so a walking delver is followed with a
/// lag and an idle room settles still.
fn stage_camera_system(
    game: Res<GameRes>,
    mut anim: ResMut<AnimState>,
    mut worlds: Query<&mut UiTransform, With<crate::stage::WorldNode>>,
    mut vistas: Query<&mut Node, With<crate::stage::VistaNode>>,
    mut camera_room: Local<Option<Rect>>,
) {
    let room = crate::stage::stage_room(game.0.screen);
    let target = crate::stage::desired_camera(&game.0, room);
    let (tick, reduced) = (anim.tick, anim.reduced_motion);
    let st = &mut anim.stage;
    // R3-S6: crossing between the hub's full-width room and the
    // core's room is a cut under the room veil, not a move — the
    // rig snaps to the new room's framing instead of easing a
    // focus across two coordinate frames.
    if *camera_room != Some(room) {
        *camera_room = Some(room);
        st.camera.from = target;
        st.camera.to = target;
        st.camera.since = tick;
    }
    let drifted = (target.focus.0 - st.camera.to.focus.0).abs() > 16.0
        || (target.focus.1 - st.camera.to.focus.1).abs() > 16.0
        || (target.scale - st.camera.to.scale).abs() > 0.02;
    if drifted {
        st.camera.from = st.camera.at(tick, reduced);
        st.camera.to = target;
        st.camera.since = tick;
    }
    let cam = st.camera.at(tick, reduced);
    let (tx, ty) = crate::stage::camera_translation(cam, room);
    for mut transform in &mut worlds {
        transform.translation = Val2::px(tx, ty);
        transform.scale = Vec2::splat(cam.scale);
    }
    // Parallax (R3-S2): the vista drifts against the camera's
    // focus travel at a fraction of its rate, so the far wall
    // sits deeper than the floor. The factors keep the drift
    // inside the vista's overscan at every legal focus.
    for mut node in &mut vistas {
        node.left = Val::Px(-10.0 - (cam.focus.0 - room.w / 2.0) * 0.10);
        node.top = Val::Px(-4.0 - (cam.focus.1 - room.h / 2.0) * 0.05);
    }
}

/// One figure's evaluated pose for this frame, from the game
/// and the stage's tracked edges.
fn evaluate_root(
    game: &Game,
    anim: &AnimState,
    root: &crate::stage::FigureRoot,
) -> crate::stage::FigurePose {
    use crate::stage::{FigureSlot, HoardState, Perform};
    let etick = anim.etick();
    match root.slot {
        FigureSlot::Keeper => crate::stage::evaluate_keeper_hub(&Perform {
            beat: anim.stage.beat,
            ..Perform::idle(etick)
        }),
        FigureSlot::ChamberKeeper => {
            let index = match game.screen {
                Screen::Chamber(i) => i,
                _ => 0,
            };
            crate::stage::evaluate_keeper_chamber(&Perform {
                diagnosed: game.expedition.chambers[index].state
                    == crate::state::ChamberState::Diagnosed,
                beat: anim.stage.beat,
                ..Perform::idle(etick)
            })
        }
        FigureSlot::Delver => {
            let st = &anim.stage;
            crate::stage::evaluate_delver(&Perform {
                tick: etick,
                gait_permille: ((anim.stride_units % crate::stage::GAIT_UNITS)
                    / crate::stage::GAIT_UNITS
                    * 1000.0) as u32,
                moving: st.moving && !anim.reduced_motion,
                since_move_start: st.move_start.map(|s| anim.tick.saturating_sub(s)),
                since_move_stop: st.move_stop.map(|s| anim.tick.saturating_sub(s)),
                facing: anim.facing,
                beat: st.beat,
                diagnosed: false,
                turn: None,
                ack: None,
            })
        }
        FigureSlot::Hoard => {
            let state = match game.expedition.foe.state {
                crate::state::FoeState::Standing => HoardState::Standing,
                crate::state::FoeState::Exposed => HoardState::Exposed,
                crate::state::FoeState::Fallen => HoardState::Fallen,
            };
            crate::stage::evaluate_hoard(state, etick)
        }
    }
}

/// Scene R3-S performance: every figure root is performed
/// from the folded tick — its root placed at its ground point
/// (the delver's follows the core's player position through
/// the lane mapping), its parts posed by the evaluator. A
/// part's node is placed so its rendered centre lands where
/// the pivot affine puts it: anchor plus the rotated, scaled
/// offset of the rect centre from the pivot.
#[allow(clippy::type_complexity)]
fn stage_figures_system(
    game: Res<GameRes>,
    anim: Res<AnimState>,
    mut roots: Query<
        (
            &crate::stage::FigureRoot,
            &Children,
            &mut Node,
            &mut UiTransform,
        ),
        (
            Without<crate::stage::PartNode>,
            Without<crate::stage::SheetFigure>,
        ),
    >,
    mut parts: Query<
        (
            &crate::stage::PartNode,
            &mut Node,
            &mut UiTransform,
            &mut BackgroundColor,
        ),
        Without<crate::stage::FigureRoot>,
    >,
) {
    let game = &game.0;
    for (root, children, mut node, mut transform) in &mut roots {
        let pose = evaluate_root(game, &anim, root);
        let (ground, depth) = if root.slot == crate::stage::FigureSlot::Delver {
            crate::stage::delver_ground(game.player_px(), crate::stage::stage_room(game.screen))
        } else {
            (root.ground, 1.0)
        };
        node.left = Val::Px(ground.0 + pose.root_dx);
        node.top = Val::Px(ground.1 + pose.root_dy);
        transform.scale = Vec2::new(depth * pose.root_sx, depth * pose.root_sy);
        let defs = crate::stage::part_defs(root.kind);
        for child in children.iter() {
            let Ok((part, mut pnode, mut ptransform, mut bg)) = parts.get_mut(child) else {
                continue;
            };
            let (Some(p), Some(def)) = (pose.parts.get(part.index), defs.get(part.index)) else {
                continue;
            };
            let (ox, oy) = (
                def.rect.0 + def.rect.2 / 2.0 - def.pivot.0,
                def.rect.1 + def.rect.3 / 2.0 - def.pivot.1,
            );
            let rad = p.rot_deg.to_radians();
            let (s, c) = (rad.sin(), rad.cos());
            let centre = (
                p.anchor.0 + c * (p.sx * ox) - s * (p.sy * oy),
                p.anchor.1 + s * (p.sx * ox) + c * (p.sy * oy),
            );
            pnode.left = Val::Px(centre.0 - def.rect.2 / 2.0);
            pnode.top = Val::Px(centre.1 - def.rect.3 / 2.0);
            ptransform.rotation = Rot2::from_sin_cos(s, c);
            ptransform.scale = Vec2::new(p.sx, p.sy);
            bg.0 = part.base.with_alpha(p.opacity);
        }
    }
}

/// Scene R3-S2 performance: every sheet figure is performed
/// from the folded tick and the glide's discrete history —
/// its root placed at its ground point (the delver's follows
/// the glide through the lane mapping), its body cell chosen
/// by the sheet evaluator, its lantern swung about the hand
/// pivot with the same pivot-affine placement the part system
/// uses: the node's centre is put where the rotation about
/// the pivot puts the cell's centre, and the node rotates
/// about its own centre to match.
#[allow(clippy::type_complexity)]
fn stage_sheet_figures_system(
    game: Res<GameRes>,
    anim: Res<AnimState>,
    mut roots: Query<
        (
            &crate::stage::FigureRoot,
            &Children,
            &mut Node,
            &mut UiTransform,
        ),
        (
            With<crate::stage::SheetFigure>,
            Without<crate::stage::PartNode>,
        ),
    >,
    mut layers: Query<
        (
            &crate::stage::SheetNode,
            &mut Node,
            &mut UiTransform,
            &mut ImageNode,
        ),
        Without<crate::stage::FigureRoot>,
    >,
) {
    use crate::stage::{FigureSlot, Perform, SheetRole};
    let game = &game.0;
    let etick = anim.etick();
    let st = &anim.stage;
    for (root, children, mut node, mut transform) in &mut roots {
        let (pose, ground, depth) = match root.slot {
            FigureSlot::Delver => {
                let glide_px = st.glide.at(anim.tick);
                let (ground, depth) =
                    crate::stage::delver_ground(glide_px, crate::stage::stage_room(game.screen));
                let input = Perform {
                    tick: etick,
                    gait_permille: (st.glide.progress(anim.tick) * 1000.0) as u32,
                    moving: st.glide.active && !anim.reduced_motion,
                    since_move_start: st.walk_began.map(|s| anim.tick.saturating_sub(s)),
                    since_move_stop: st.rest_since.map(|s| anim.tick.saturating_sub(s)),
                    facing: st.look.unwrap_or(st.face),
                    beat: st.beat,
                    diagnosed: false,
                    turn: st.turn.and_then(|(t, d)| {
                        let age = anim.tick.saturating_sub(t);
                        if age < 28 { Some((age, d)) } else { None }
                    }),
                    ack: None,
                };
                (crate::stage::evaluate_delver_sheet(&input), ground, depth)
            }
            FigureSlot::Keeper => (
                crate::stage::evaluate_keeper_sheet_hub(&Perform {
                    beat: st.beat,
                    ack: st.ack.and_then(|(t, d)| {
                        let age = anim.tick.saturating_sub(t);
                        if age < 40 { Some((age, d)) } else { None }
                    }),
                    ..Perform::idle(etick)
                }),
                root.ground,
                // R3-S6: the keeper obeys the room's one scale
                // law (1.0 in flat rooms, as before).
                crate::stage::depth_scale(crate::stage::stage_room(game.screen), root.ground.1),
            ),
            FigureSlot::ChamberKeeper => {
                let index = match game.screen {
                    Screen::Chamber(i) => i,
                    _ => 0,
                };
                (
                    crate::stage::evaluate_keeper_sheet_chamber(&Perform {
                        diagnosed: game.expedition.chambers[index].state
                            == crate::state::ChamberState::Diagnosed,
                        beat: st.beat,
                        ..Perform::idle(etick)
                    }),
                    root.ground,
                    1.0,
                )
            }
            FigureSlot::Hoard => continue,
        };
        node.left = Val::Px(ground.0 + pose.root_dx);
        node.top = Val::Px(ground.1 + pose.root_dy);
        transform.scale = Vec2::new(depth * pose.root_sx, depth * pose.root_sy);
        let rad = pose.root_rot_deg.to_radians();
        transform.rotation = Rot2::from_sin_cos(rad.sin(), rad.cos());
        let (cw, ch) = crate::stage::sheet_cell_size(root.kind);
        for child in children.iter() {
            let Ok((layer, mut lnode, mut ltransform, mut image)) = layers.get_mut(child) else {
                continue;
            };
            match layer.role {
                SheetRole::Band(ix) => {
                    // Scene R3-S3: a slice of the figure,
                    // offset inside it. The band's base
                    // position is its rect's place in the
                    // cell; the pose adds whole sheet pixels,
                    // scaled by the cell's on-stage size. The
                    // head also carries its own rotation.
                    let defs = crate::stage::band_defs(root.kind);
                    let Some(def) = defs.get(ix) else {
                        continue;
                    };
                    if let Some(atlas) = &mut image.texture_atlas {
                        atlas.index = crate::stage::band_index(root.kind, pose.cell, ix);
                    }
                    let upx = cw / sprites::CELL_W as f32;
                    let upy = ch / sprites::CELL_H as f32;
                    let (bdx, bdy, brot) = crate::stage::band_offset(&pose.bands, def.band);
                    lnode.left = Val::Px(-cw / 2.0 + def.x0 as f32 * upx + bdx * upx);
                    lnode.top = Val::Px(-ch + def.y0 as f32 * upy + bdy * upy);
                    let brad = brot.to_radians();
                    ltransform.rotation = Rot2::from_sin_cos(brad.sin(), brad.cos());
                }
                SheetRole::Lantern => {
                    let Some(lantern) = pose.lantern else {
                        continue;
                    };
                    let centre0 = (0.0, -ch / 2.0);
                    let lrad = lantern.rot_deg.to_radians();
                    let (s, c) = (lrad.sin(), lrad.cos());
                    let rel = (centre0.0 - lantern.pivot.0, centre0.1 - lantern.pivot.1);
                    let centre = (
                        lantern.pivot.0 + c * rel.0 - s * rel.1,
                        lantern.pivot.1 + s * rel.0 + c * rel.1,
                    );
                    lnode.left = Val::Px(centre.0 - cw / 2.0);
                    lnode.top = Val::Px(centre.1 - ch / 2.0);
                    ltransform.rotation = Rot2::from_sin_cos(s, c);
                    ltransform.scale = Vec2::new(if lantern.flip { -1.0 } else { 1.0 }, 1.0);
                }
            }
        }
    }
}

/// The animation systems (scene R2): the first folds
/// presented time into the fixed tick; the rest bring every
/// marked node to life from the pure fields in `anim` —
/// motes, glows, keeper sway, door leaves, the Hoard's
/// breath, and the transition veil. They write only
/// presentation properties of nodes the builders marked;
/// game state is read, never written.
fn anim_tick_system(time: Res<Time>, game: Res<GameRes>, mut anim: ResMut<AnimState>) {
    anim.reduced_motion = game.0.expedition.settings.reduced_motion;
    anim.fold(time.delta_secs());
}

/// Dust motes drift in the mural light (hub rooms).
fn anim_motes_system(
    game: Res<GameRes>,
    anim: Res<AnimState>,
    mut motes_q: Query<(&MoteNode, &mut Node, &mut BackgroundColor)>,
) {
    // R3-S6: the hub's room is the full stage width; its dust
    // fills it.
    let field_rect = if game.0.screen == Screen::Hub {
        crate::stage::HUB_MOTE_FIELD
    } else {
        crate::anim::MOTE_FIELD
    };
    let field = crate::anim::motes(anim.etick(), field_rect, crate::anim::MOTE_COUNT);
    for (mote, mut node, mut bg) in &mut motes_q {
        if let Some(m) = field.get(mote.0) {
            node.left = Val::Px(m.x);
            node.top = Val::Px(m.y);
            bg.0 = Color::srgba_u8(255, 240, 200, (m.alpha * 255.0) as u8);
        }
    }
}

/// Pulsing glows: the camp stone's halo, state plates. The
/// pulse now carries a gentle flicker variance (R3-S2) — the
/// vault's light is not metronomic — inside the OE-1b band.
fn anim_glows_system(anim: Res<AnimState>, mut glows: Query<(&GlowPulse, &mut BackgroundColor)>) {
    for (glow, mut bg) in &mut glows {
        let tick = anim.etick();
        bg.0 = glow.color.with_alpha(
            crate::anim::glow_alpha(tick, glow.phase)
                * crate::anim::flicker(tick, glow.phase * 13 + 5),
        );
    }
}

/// The keeper's whole-figure sway (hub camp).
fn anim_sways_system(anim: Res<AnimState>, mut sways: Query<(&SwayNode, &mut Node)>) {
    for (sway, mut node) in &mut sways {
        let (dx, dy) = crate::anim::sway_offset(anim.etick() + sway.phase);
        node.left = Val::Px(sway.base_left + dx);
        node.top = Val::Px(sway.base_top + dy);
    }
}

/// Door leaves run their open/close course from the core's
/// door truth (mirrored by `scene::door_open`).
fn anim_doors_system(
    game: Res<GameRes>,
    mut anim: ResMut<AnimState>,
    mut leaves: Query<(&DoorLeafNode, &mut Node)>,
) {
    for (leaf, mut node) in &mut leaves {
        let open = crate::scene::door_open(&game.0, leaf.key);
        let openness = anim.door_openness(leaf.key, open);
        node.height = Val::Px(leaf.base.h * (1000 - openness) as f32 / 1000.0);
    }
}

/// The Borrowed Hoard's idle breath, only while it stands.
fn anim_hoard_system(
    game: Res<GameRes>,
    anim: Res<AnimState>,
    mut hoards: Query<(&HoardNode, &mut Node)>,
) {
    use crate::state::FoeState;
    if game.0.expedition.foe.state != FoeState::Standing {
        return;
    }
    let p = crate::anim::breath_permille(anim.etick()) as f32 / 1000.0;
    for (hoard, mut node) in &mut hoards {
        let new_h = hoard.base.h * p;
        let new_w = hoard.base.w * (1.0 + (p - 1.0) * 0.5);
        node.height = Val::Px(new_h);
        node.width = Val::Px(new_w);
        node.top = Val::Px(hoard.base.y - (new_h - hoard.base.h));
        node.left = Val::Px(hoard.base.x - (new_w - hoard.base.w) / 2.0);
    }
}

/// The room-transition veil: a slow, flicker-free dissolve
/// over the raw tick (it runs under reduced motion too —
/// a steady veil is the reduced-motion transition).
fn anim_veil_system(
    game: Res<GameRes>,
    mut anim: ResMut<AnimState>,
    mut veils: Query<(&mut Node, &mut BackgroundColor, &mut Visibility), With<TransitionVeil>>,
) {
    let Some(start) = anim.veil_start else {
        return;
    };
    let elapsed = anim.tick.saturating_sub(start);
    match crate::anim::veil_alpha(elapsed) {
        Some(alpha) => {
            let pal = palette(game.0.expedition.settings.high_contrast);
            for (mut node, mut bg, mut visibility) in &mut veils {
                *visibility = Visibility::Inherited;
                bg.0 = pal.bg.with_alpha(alpha);
                node.top = Val::Px(if anim.veil_drift { -30.0 * alpha } else { 0.0 });
            }
        }
        None => {
            anim.veil_start = None;
            for (_, _, mut visibility) in &mut veils {
                *visibility = Visibility::Hidden;
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Cues (Tier 1): shell-side derivation, one cue per frame at most.
// ---------------------------------------------------------------------------

/// Snapshot the shell-observable state the cue derivation diffs.
fn cue_snapshot(game: &Game) -> CueSnapshot {
    let e = &game.expedition;
    let (px, py) = game.player_px();
    let cell = (
        ((px - GRID_X) / CELL).floor() as i32,
        ((py - GRID_Y) / CELL).floor() as i32,
    );
    let repaired = e.chambers_repaired()
        + e.floor2_chambers_repaired()
        + e.floor3_chambers_repaired()
        + e.floor4_chambers_repaired()
        + e.floor5_chambers_repaired()
        + e.floor6_chambers_repaired()
        + e.floor7_chambers_repaired()
        + e.floor8_chambers_repaired()
        + e.floor9_chambers_repaired()
        + e.floor10_chambers_repaired()
        + e.floor11_chambers_repaired()
        + e.floor12_chambers_repaired();
    let foes_fallen = [
        e.foe.state,
        e.floor2.foe.state,
        e.floor3.foe.state,
        e.floor4.foe.state,
        e.floor5.foe.state,
        e.floor6.foe.state,
        e.floor7.foe.state,
        e.floor8.foe.state,
        e.floor9.foe.state,
        e.floor10.foe.state,
        e.floor11.foe.state,
        e.floor12.foe.state,
    ]
    .iter()
    .filter(|state| **state == crate::state::FoeState::Fallen)
    .count();
    let floors_complete = [
        e.floor_complete(),
        e.floor2_complete(),
        e.floor3_complete(),
        e.floor4_complete(),
        e.floor5_complete(),
        e.floor6_complete(),
        e.floor7_complete(),
        e.floor8_complete(),
        e.floor9_complete(),
        e.floor10_complete(),
        e.floor11_complete(),
        e.floor12_complete(),
    ]
    .iter()
    .filter(|done| **done)
    .count();
    CueSnapshot {
        revision: game.revision(),
        status_kind: game.status_kind,
        status: game.status.clone(),
        screen: game.screen,
        cell,
        repaired,
        foes_fallen,
        floors_complete,
    }
}

/// The floor a hub screen belongs to, if it is a hub.
fn hub_floor(screen: Screen) -> Option<i32> {
    match screen {
        Screen::Hub => Some(1),
        Screen::Floor2Hub => Some(2),
        Screen::Floor3Hub => Some(3),
        Screen::Floor4Hub => Some(4),
        Screen::Floor5Hub => Some(5),
        Screen::Floor6Hub => Some(6),
        Screen::Floor7Hub => Some(7),
        Screen::Floor8Hub => Some(8),
        Screen::Floor9Hub => Some(9),
        Screen::Floor10Hub => Some(10),
        Screen::Floor11Hub => Some(11),
        Screen::Floor12Hub => Some(12),
        _ => None,
    }
}

/// The floor any screen belongs to (0 for the title).
fn screen_floor(screen: Screen) -> i32 {
    match screen {
        Screen::Title => 0,
        Screen::Hub | Screen::Chamber(_) | Screen::Foe => 1,
        Screen::Floor2Hub | Screen::Floor2Chamber(_) | Screen::Floor2Foe => 2,
        Screen::Floor3Hub | Screen::Floor3Chamber(_) | Screen::Floor3Foe => 3,
        Screen::Floor4Hub | Screen::Floor4Chamber(_) | Screen::Floor4Foe => 4,
        Screen::Floor5Hub | Screen::Floor5Chamber(_) | Screen::Floor5Foe => 5,
        Screen::Floor6Hub | Screen::Floor6Chamber(_) | Screen::Floor6Foe => 6,
        Screen::Floor7Hub | Screen::Floor7Chamber(_) | Screen::Floor7Foe => 7,
        Screen::Floor8Hub | Screen::Floor8Chamber(_) | Screen::Floor8Foe => 8,
        Screen::Floor9Hub | Screen::Floor9Chamber(_) | Screen::Floor9Foe => 9,
        Screen::Floor10Hub | Screen::Floor10Chamber(_) | Screen::Floor10Foe => 10,
        Screen::Floor11Hub | Screen::Floor11Chamber(_) | Screen::Floor11Foe => 11,
        Screen::Floor12Hub | Screen::Floor12Chamber(_) | Screen::Floor12Foe => 12,
    }
}

/// Derive at most one cue from this frame's transitions, in the
/// scope's priority: a floor's completion, a FOE's fall, a proof,
/// a refusal, a descent, a step, a click. Mirrors the slice's one
/// cue per act.
fn derive_cue(
    prev: &CueSnapshot,
    now: &CueSnapshot,
    activated: bool,
    token_visible: bool,
) -> Option<Cue> {
    let status_changed = prev.status_kind != now.status_kind || prev.status != now.status;
    if now.floors_complete > prev.floors_complete {
        return Some(Cue::Extract);
    }
    if now.foes_fallen > prev.foes_fallen {
        return Some(Cue::BossFall);
    }
    if now.repaired > prev.repaired || (status_changed && now.status_kind == StatusKind::Good) {
        return Some(Cue::Proof);
    }
    if status_changed && now.status_kind == StatusKind::Refusal {
        return Some(Cue::Refusal);
    }
    if let Some(floor) = hub_floor(now.screen)
        && floor >= 2
        && prev.screen != now.screen
        && screen_floor(prev.screen) < floor
    {
        return Some(Cue::Delve);
    }
    if token_visible && prev.screen == now.screen && prev.cell != now.cell {
        return Some(Cue::Step);
    }
    if activated && now.revision != prev.revision {
        return Some(Cue::Click);
    }
    None
}

/// Play a cue once, if the frame derived one.
fn play_cue(commands: &mut Commands, art: &ArtAssets, cue: Cue) {
    let handle = match cue {
        Cue::Click => &art.cue_click,
        Cue::Step => &art.cue_step,
        Cue::Proof => &art.cue_proof,
        Cue::Refusal => &art.cue_refusal,
        Cue::BossFall => &art.cue_boss_fall,
        Cue::Delve => &art.cue_delve,
        Cue::Extract => &art.cue_extract,
    };
    commands.spawn((AudioPlayer(handle.clone()), PlaybackSettings::ONCE));
}

/// Diff the visible state and play the frame's cue, if any. Runs
/// after the IO system so gate verdicts land in the same frame's
/// derivation.
fn cue_system(
    mut commands: Commands,
    game: Res<GameRes>,
    art: Option<Res<ArtAssets>>,
    mut state: ResMut<CueState>,
) {
    let Some(art) = art else { return };
    let now = cue_snapshot(&game.0);
    let activated = std::mem::take(&mut state.activated);
    let Some(prev) = state.seen.take() else {
        state.seen = Some(now);
        return;
    };
    if let Some(cue) = derive_cue(&prev, &now, activated, game.0.token_visible()) {
        play_cue(&mut commands, &art, cue);
    }
    state.seen = Some(now);
}

// ---------------------------------------------------------------------------
// Palette (the spike's values, unchanged).
// ---------------------------------------------------------------------------

/// The shell palette as Bevy colours.
pub(crate) struct Pal {
    pub(crate) bg: Color,
    pub(crate) panel: Color,
    pub(crate) edge: Color,
    pub(crate) floor_a: Color,
    pub(crate) floor_b: Color,
    pub(crate) ink: Color,
    pub(crate) ink_dim: Color,
    pub(crate) accent: Color,
    pub(crate) card: Color,
    pub(crate) good: Color,
    pub(crate) bad: Color,
    pub(crate) wax: Color,
    pub(crate) dim: Color,
    /// The pop-up menu's dark plate tone (shell UI rung): the
    /// trigger chip's fill and the guide chart's empty squares
    /// — dark, where the cream panel stood.
    pub(crate) plate: Color,
    /// The menu's thin edge tone.
    pub(crate) plate_edge: Color,
    /// The pop-up menu's dim: heavier than the overlays'
    /// `dim`, so the menu's light rows stay legible even over
    /// a chamber's bright working panel (the first capture
    /// showed the shared 55% dim drowning them there).
    pub(crate) menu_dim: Color,
    /// Light inks for text that stands on the dark ground or
    /// the dimmed room: the status line and the menu's rows.
    pub(crate) paper_ink: Color,
    pub(crate) paper_dim: Color,
    pub(crate) paper_accent: Color,
    pub(crate) paper_good: Color,
    pub(crate) paper_bad: Color,
}

/// The palette for the current settings.
fn palette(high_contrast: bool) -> Pal {
    if high_contrast {
        Pal {
            bg: Color::srgb_u8(0, 0, 0),
            panel: Color::srgb_u8(10, 10, 10),
            edge: Color::srgb_u8(255, 255, 255),
            floor_a: Color::srgb_u8(24, 24, 24),
            floor_b: Color::srgb_u8(38, 38, 38),
            ink: Color::srgb_u8(255, 255, 255),
            ink_dim: Color::srgb_u8(200, 200, 200),
            accent: Color::srgb_u8(255, 215, 0),
            card: Color::srgb_u8(20, 20, 20),
            good: Color::srgb_u8(125, 255, 138),
            bad: Color::srgb_u8(255, 154, 138),
            wax: Color::srgb_u8(255, 120, 90),
            dim: Color::srgba_u8(0, 0, 0, 184),
            plate: Color::srgb_u8(8, 8, 8),
            plate_edge: Color::srgb_u8(255, 255, 255),
            menu_dim: Color::srgba_u8(0, 0, 0, 225),
            paper_ink: Color::srgb_u8(255, 255, 255),
            paper_dim: Color::srgb_u8(200, 200, 200),
            paper_accent: Color::srgb_u8(255, 215, 0),
            paper_good: Color::srgb_u8(125, 255, 138),
            paper_bad: Color::srgb_u8(255, 154, 138),
        }
    } else {
        Pal {
            bg: Color::srgb_u8(32, 36, 44),
            panel: Color::srgb_u8(242, 232, 208),
            edge: Color::srgb_u8(138, 109, 63),
            floor_a: Color::srgb_u8(232, 220, 192),
            floor_b: Color::srgb_u8(223, 208, 172),
            ink: Color::srgb_u8(43, 33, 24),
            ink_dim: Color::srgb_u8(109, 92, 68),
            accent: Color::srgb_u8(176, 125, 42),
            card: Color::srgb_u8(255, 248, 230),
            good: Color::srgb_u8(61, 107, 53),
            bad: Color::srgb_u8(156, 43, 30),
            wax: Color::srgb_u8(138, 51, 36),
            dim: Color::srgba_u8(10, 8, 4, 140),
            plate: Color::srgb_u8(30, 26, 20),
            plate_edge: Color::srgb_u8(150, 128, 92),
            menu_dim: Color::srgba_u8(10, 8, 4, 205),
            paper_ink: Color::srgb_u8(232, 226, 208),
            paper_dim: Color::srgb_u8(168, 156, 132),
            paper_accent: Color::srgb_u8(232, 184, 96),
            paper_good: Color::srgb_u8(140, 210, 150),
            paper_bad: Color::srgb_u8(232, 130, 118),
        }
    }
}

// ---------------------------------------------------------------------------
// Node-building helpers (all design-space, absolute positioned).
// ---------------------------------------------------------------------------

use crate::game::Rect;

/// An absolutely positioned box in design coordinates.
fn box_node(rect: Rect) -> Node {
    Node {
        position_type: PositionType::Absolute,
        left: Val::Px(rect.x),
        top: Val::Px(rect.y),
        width: Val::Px(rect.w),
        height: Val::Px(rect.h),
        ..default()
    }
}

/// Spawn a filled (optionally bordered, optionally rounded) box.
pub(crate) fn spawn_box(
    commands: &mut Commands,
    parent: Entity,
    rect: Rect,
    fill: Option<Color>,
    border: Option<(f32, Color)>,
    radius: f32,
) -> Entity {
    let mut node = box_node(rect);
    if let Some((width, _)) = border {
        node.border = UiRect::all(Val::Px(width));
    }
    if radius > 0.0 {
        node.border_radius = BorderRadius::all(Val::Px(radius));
    }
    let mut entity = commands.spawn((node, DynNode, ChildOf(parent)));
    if let Some(fill) = fill {
        entity.insert(BackgroundColor(fill));
    }
    if let Some((_, color)) = border {
        entity.insert(BorderColor::all(color));
    }
    entity.id()
}

/// Spawn an image plate in design coordinates. In high-contrast
/// mode the plate is dimmed toward the background, so bright art
/// cannot undercut the contrast the setting promises.
pub(crate) fn spawn_image(
    commands: &mut Commands,
    parent: Entity,
    rect: Rect,
    image: Handle<Image>,
    pal: &Pal,
) -> Entity {
    let mut node = ImageNode::new(image);
    if pal.bg == Color::srgb_u8(0, 0, 0) {
        node.color = Color::srgba(1.0, 1.0, 1.0, 0.55);
    }
    commands
        .spawn((box_node(rect), DynNode, ChildOf(parent), node))
        .id()
}

/// Spawn a sheet figure's image layer (scene R3-S2): an image
/// node in design coordinates, wearing a texture atlas when
/// the layer is a sheet cell (the lantern overlay wears
/// none). High-contrast dimming matches `spawn_image`.
pub(crate) fn spawn_sheet_image(
    commands: &mut Commands,
    parent: Entity,
    rect: Rect,
    image: Handle<Image>,
    layout: Option<Handle<TextureAtlasLayout>>,
    pal: &Pal,
) -> Entity {
    let mut node = ImageNode::new(image);
    if let Some(layout) = layout {
        node.texture_atlas = Some(TextureAtlas { layout, index: 0 });
    }
    if pal.bg == Color::srgb_u8(0, 0, 0) {
        node.color = Color::srgba(1.0, 1.0, 1.0, 0.55);
    }
    commands
        .spawn((box_node(rect), DynNode, ChildOf(parent), node))
        .id()
}

/// Spawn a framed image plate: an edge-bordered backing box with
/// the image inset on it — the shell's plate idiom (bible S5.2:
/// art carries a declared frame).
pub(crate) fn spawn_plate(
    commands: &mut Commands,
    parent: Entity,
    rect: Rect,
    image: Handle<Image>,
    pal: &Pal,
) -> Entity {
    spawn_box(
        commands,
        parent,
        Rect::new(rect.x - 5.0, rect.y - 5.0, rect.w + 10.0, rect.h + 10.0),
        Some(pal.panel),
        Some((2.0, pal.edge)),
        0.0,
    );
    spawn_image(commands, parent, rect, image, pal)
}

/// Spawn a text run in one of the bundled faces.
#[allow(clippy::too_many_arguments)]
fn spawn_text_face(
    commands: &mut Commands,
    parent: Entity,
    x: f32,
    y: f32,
    width: Option<f32>,
    text: &str,
    size: f32,
    face: &Handle<Font>,
    color: Color,
    justify: Justify,
) -> Entity {
    let mut node = Node {
        position_type: PositionType::Absolute,
        left: Val::Px(x),
        top: Val::Px(y),
        ..default()
    };
    if let Some(width) = width {
        node.width = Val::Px(width);
    }
    commands
        .spawn((
            node,
            DynNode,
            ChildOf(parent),
            Text::new(text),
            TextFont {
                font: face.clone().into(),
                font_size: FontSize::Px(size),
                ..default()
            },
            TextColor(color),
            TextLayout {
                justify,
                linebreak: LineBreak::WordBoundary,
            },
        ))
        .id()
}

/// Spawn a text run (regular or bold).
#[allow(clippy::too_many_arguments)]
pub(crate) fn spawn_text(
    commands: &mut Commands,
    parent: Entity,
    x: f32,
    y: f32,
    width: Option<f32>,
    text: &str,
    size: f32,
    bold: bool,
    color: Color,
    justify: Justify,
    fonts: &Fonts,
) -> Entity {
    let face = if bold {
        fonts.bold.clone()
    } else {
        fonts.regular.clone()
    };
    spawn_text_face(
        commands, parent, x, y, width, text, size, &face, color, justify,
    )
}

/// Spawn a monospaced text run.
#[allow(clippy::too_many_arguments)]
fn spawn_text_mono(
    commands: &mut Commands,
    parent: Entity,
    x: f32,
    y: f32,
    width: Option<f32>,
    text: &str,
    size: f32,
    color: Color,
    fonts: &Fonts,
) -> Entity {
    let face = fonts.mono.clone();
    spawn_text_face(
        commands,
        parent,
        x,
        y,
        width,
        text,
        size,
        &face,
        color,
        Justify::Left,
    )
}

/// Centred text over a rect's horizontal centre at a top offset.
#[allow(clippy::too_many_arguments)]
pub(crate) fn spawn_text_centered(
    commands: &mut Commands,
    parent: Entity,
    cx: f32,
    y: f32,
    width: f32,
    text: &str,
    size: f32,
    bold: bool,
    color: Color,
    fonts: &Fonts,
) -> Entity {
    spawn_text(
        commands,
        parent,
        cx - width / 2.0,
        y,
        Some(width),
        text,
        size,
        bold,
        color,
        Justify::Center,
        fonts,
    )
}

/// Spawn a serif text run (regular or bold) — the pop-up
/// menu's face (shell UI rung; D-1677's serif rows).
#[allow(clippy::too_many_arguments)]
pub(crate) fn spawn_text_serif(
    commands: &mut Commands,
    parent: Entity,
    x: f32,
    y: f32,
    width: Option<f32>,
    text: &str,
    size: f32,
    bold: bool,
    color: Color,
    justify: Justify,
    fonts: &Fonts,
) -> Entity {
    let face = if bold {
        fonts.serif_bold.clone()
    } else {
        fonts.serif.clone()
    };
    spawn_text_face(
        commands, parent, x, y, width, text, size, &face, color, justify,
    )
}

/// Centred serif text over a rect's horizontal centre at a
/// top offset.
#[allow(clippy::too_many_arguments)]
pub(crate) fn spawn_text_serif_centered(
    commands: &mut Commands,
    parent: Entity,
    cx: f32,
    y: f32,
    width: f32,
    text: &str,
    size: f32,
    bold: bool,
    color: Color,
    fonts: &Fonts,
) -> Entity {
    spawn_text_serif(
        commands,
        parent,
        cx - width / 2.0,
        y,
        Some(width),
        text,
        size,
        bold,
        color,
        Justify::Center,
        fonts,
    )
}

/// Right-aligned serif text ending at `right`.
#[allow(clippy::too_many_arguments)]
pub(crate) fn spawn_text_serif_right(
    commands: &mut Commands,
    parent: Entity,
    right: f32,
    y: f32,
    width: f32,
    text: &str,
    size: f32,
    bold: bool,
    color: Color,
    fonts: &Fonts,
) -> Entity {
    spawn_text_serif(
        commands,
        parent,
        right - width,
        y,
        Some(width),
        text,
        size,
        bold,
        color,
        Justify::Right,
        fonts,
    )
}

/// One bracketed row of the pop-up menu at `rect`: "[ Label ]"
/// in serif at the row's left, and the key hint, dim, at its
/// right when the row is wide enough to carry both. The row
/// is text over the dimmed room — no plate, no fill
/// (D-1677's bracketed minimal menu).
pub(crate) fn spawn_menu_row(
    commands: &mut Commands,
    parent: Entity,
    rect: Rect,
    label: &str,
    key_hint: Option<&str>,
    pal: &Pal,
    fonts: &Fonts,
) {
    spawn_text_serif(
        commands,
        parent,
        rect.x + 12.0,
        rect.y + 9.0,
        None,
        &format!("[ {label} ]"),
        18.0,
        false,
        pal.paper_ink,
        Justify::Left,
        fonts,
    );
    if let Some(hint) = key_hint.filter(|_| rect.w >= 200.0) {
        spawn_text_serif(
            commands,
            parent,
            rect.x + rect.w - 76.0,
            rect.y + 11.0,
            Some(64.0),
            hint,
            14.0,
            false,
            pal.paper_dim,
            Justify::Right,
            fonts,
        );
    }
}

/// Right-aligned text ending at `right`.
#[allow(clippy::too_many_arguments)]
pub(crate) fn spawn_text_right(
    commands: &mut Commands,
    parent: Entity,
    right: f32,
    y: f32,
    width: f32,
    text: &str,
    size: f32,
    bold: bool,
    color: Color,
    fonts: &Fonts,
) -> Entity {
    spawn_text(
        commands,
        parent,
        right - width,
        y,
        Some(width),
        text,
        size,
        bold,
        color,
        Justify::Right,
        fonts,
    )
}

/// A button: face, edge, centred bold label.
pub(crate) fn spawn_button(
    commands: &mut Commands,
    parent: Entity,
    rect: Rect,
    label: &str,
    pal: &Pal,
    active: bool,
    fonts: &Fonts,
) {
    let face = if active { pal.accent } else { pal.card };
    spawn_box(
        commands,
        parent,
        rect,
        Some(face),
        Some((2.0, pal.edge)),
        0.0,
    );
    let dark_bg = pal.bg == Color::srgb_u8(0, 0, 0);
    let ink = if active && !dark_bg {
        Color::srgb_u8(255, 250, 238)
    } else {
        pal.ink
    };
    spawn_text_centered(
        commands,
        parent,
        rect.cx(),
        rect.y + 9.0,
        rect.w,
        label,
        15.0,
        true,
        ink,
        fonts,
    );
}

/// How a room-standing button presents: whether its face
/// marks the standing choice, and its label's size.
pub(crate) struct CaseBtn {
    pub active: bool,
    pub size: f32,
}

/// A button that stands in the room (chamber battle
/// programme): a dark plate face and paper inks, where the
/// panel's buttons wear the cream card. The accent face marks
/// the standing choice, as on the panel.
pub(crate) fn spawn_case_button(
    commands: &mut Commands,
    parent: Entity,
    rect: Rect,
    label: &str,
    pal: &Pal,
    face: CaseBtn,
    fonts: &Fonts,
) {
    let fill = if face.active { pal.accent } else { pal.plate };
    spawn_box(
        commands,
        parent,
        rect,
        Some(fill),
        Some((2.0, pal.plate_edge)),
        0.0,
    );
    let ink = if face.active {
        Color::srgb_u8(24, 18, 8)
    } else {
        pal.paper_ink
    };
    spawn_text_centered(
        commands,
        parent,
        rect.cx(),
        rect.y + 9.0,
        rect.w,
        label,
        face.size,
        true,
        ink,
        fonts,
    );
}

/// A filled circle given by centre and radius.
fn spawn_circle(
    commands: &mut Commands,
    parent: Entity,
    cx: f32,
    cy: f32,
    radius: f32,
    fill: Color,
) {
    spawn_box(
        commands,
        parent,
        Rect::new(cx - radius, cy - radius, radius * 2.0, radius * 2.0),
        Some(fill),
        None,
        radius,
    );
}

// ---------------------------------------------------------------------------
// The rebuild: dynamic UI mirrors game state whenever the
// fingerprint moves.
// ---------------------------------------------------------------------------

use crate::content::{self, CHAMBERS};
use crate::game::{
    CELL, GRID_X, GRID_Y, ROOM_COLS, ROOM_ROWS, ReadingKind, StatusKind, cell_rect, geom, layout,
    rects,
};
use crate::puzzles;
use crate::state::{ChamberState, FoeState};

/// A cheap hash of everything that changes what is on screen.
fn fingerprint(game: &Game) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    game.revision().hash(&mut hasher);
    game.gate_running.hash(&mut hasher);
    game.editor_cursor.hash(&mut hasher);
    game.editor_scroll.hash(&mut hasher);
    game.editor_anchor.is_some().hash(&mut hasher);
    game.hint_showing.hash(&mut hasher);
    if let Some(focused) = game.focused_element() {
        std::mem::discriminant(&focused).hash(&mut hasher);
    }
    hasher.finish()
}

/// Whether a screen is a floor hub — the screens a stairs
/// transition joins (the veil drifts between these).
fn is_hub_screen(screen: Screen) -> bool {
    matches!(
        screen,
        Screen::Hub
            | Screen::Floor2Hub
            | Screen::Floor3Hub
            | Screen::Floor4Hub
            | Screen::Floor5Hub
            | Screen::Floor6Hub
            | Screen::Floor7Hub
            | Screen::Floor8Hub
            | Screen::Floor9Hub
            | Screen::Floor10Hub
            | Screen::Floor11Hub
            | Screen::Floor12Hub
    )
}

/// Rebuild the dynamic UI when the visible state changed.
#[allow(clippy::too_many_arguments)]
fn rebuild_ui(
    mut commands: Commands,
    game: Res<GameRes>,
    fonts: Option<Res<Fonts>>,
    art: Option<Res<ArtAssets>>,
    stage: Option<Res<Stage>>,
    children: Query<&Children>,
    dynamic: Query<Entity, With<DynNode>>,
    mut last: ResMut<LastFingerprint>,
    mut metrics: ResMut<Metrics>,
    mut anim: ResMut<AnimState>,
) {
    let Some(fonts) = fonts else { return };
    let Some(art) = art else { return };
    let Some(stage) = stage else { return };
    let Some(stage_box) = stage_box(&children, &stage) else {
        return;
    };
    let fp = fingerprint(&game.0);
    if last.0 == Some(fp) {
        return;
    }
    last.0 = Some(fp);
    // A screen change is a room change: start the transition
    // veil (scene R2) so the new room dissolves in through
    // the fore layer instead of cutting. The first build is
    // not a transition.
    let screen = game.0.screen;
    if let Some(prev) = anim.last_screen
        && prev != screen
    {
        anim.veil_start = Some(anim.tick);
        anim.veil_drift = !game.0.expedition.settings.reduced_motion
            && is_hub_screen(prev)
            && is_hub_screen(screen);
    }
    anim.last_screen = Some(screen);
    rebuild_now(&mut commands, &game.0, &fonts, &art, stage_box, &dynamic);
    if !metrics.floor_done
        && let Some(at) = metrics.floor_at
        && game.0.screen != Screen::Title
    {
        metrics.floor_done = true;
        platform::log_line(format!("floor_load_ms={}", at.elapsed().as_millis()));
    }
}

/// The actual rebuild.
fn rebuild_now(
    commands: &mut Commands,
    game: &Game,
    fonts: &Fonts,
    art: &ArtAssets,
    stage: Entity,
    dynamic: &Query<Entity, With<DynNode>>,
) {
    for entity in dynamic.iter() {
        commands.entity(entity).despawn();
    }
    let pal = palette(game.expedition.settings.high_contrast);
    spawn_box(
        commands,
        stage,
        Rect::new(0.0, 0.0, DESIGN_W, DESIGN_H),
        Some(pal.bg),
        None,
        0.0,
    );
    match game.screen {
        Screen::Title => build_title(commands, game, &pal, fonts, art, stage),
        Screen::Hub => crate::scene::build_scene_hub(commands, game, &pal, fonts, art, stage),
        Screen::Floor2Hub => build_floor2_hub(commands, game, &pal, fonts, stage),
        Screen::Floor3Hub => build_floor3_hub(commands, game, &pal, fonts, stage),
        Screen::Floor4Hub => build_floor4_hub(commands, game, &pal, fonts, stage),
        Screen::Floor5Hub => build_floor5_hub(commands, game, &pal, fonts, stage),
        Screen::Floor6Hub => build_floor6_hub(commands, game, &pal, fonts, stage),
        Screen::Floor7Hub => build_floor7_hub(commands, game, &pal, fonts, stage),
        Screen::Floor8Hub => build_floor8_hub(commands, game, &pal, fonts, stage),
        Screen::Floor9Foe => build_floor9_foe(commands, game, &pal, fonts, stage),
        Screen::Floor10Foe => build_floor10_foe(commands, game, &pal, fonts, stage),
        Screen::Floor11Foe => build_floor11_foe(commands, game, &pal, fonts, stage),
        Screen::Floor12Foe => build_floor12_foe(commands, game, &pal, fonts, stage),
        Screen::Floor9Hub => build_floor9_hub(commands, game, &pal, fonts, stage),
        Screen::Floor10Hub => build_floor10_hub(commands, game, &pal, fonts, stage),
        Screen::Floor11Hub => build_floor11_hub(commands, game, &pal, fonts, stage),
        Screen::Floor12Hub => build_floor12_hub(commands, game, &pal, fonts, stage),
        Screen::Floor11Chamber(index) => {
            build_floor11_chamber(commands, game, &pal, fonts, stage, index)
        }
        Screen::Floor12Chamber(index) => {
            build_floor12_chamber(commands, game, &pal, fonts, stage, index)
        }
        Screen::Floor9Chamber(index) => {
            build_floor9_chamber(commands, game, &pal, fonts, stage, index)
        }
        Screen::Floor10Chamber(index) => {
            build_floor10_chamber(commands, game, &pal, fonts, stage, index)
        }
        Screen::Floor2Chamber(index) => {
            build_floor2_chamber(commands, game, &pal, fonts, stage, index)
        }
        Screen::Floor3Chamber(index) => {
            build_floor3_chamber(commands, game, &pal, fonts, stage, index)
        }
        Screen::Floor4Chamber(index) => {
            build_floor4_chamber(commands, game, &pal, fonts, stage, index)
        }
        Screen::Floor5Chamber(index) => {
            build_floor5_chamber(commands, game, &pal, fonts, stage, index)
        }
        Screen::Floor6Chamber(index) => {
            build_floor6_chamber(commands, game, &pal, fonts, stage, index)
        }
        Screen::Floor7Chamber(index) => {
            build_floor7_chamber(commands, game, &pal, fonts, stage, index)
        }
        Screen::Floor8Chamber(index) => {
            build_floor8_chamber(commands, game, &pal, fonts, stage, index)
        }
        Screen::Floor3Foe => build_floor3_foe(commands, game, &pal, fonts, stage),
        Screen::Floor4Foe => build_floor4_foe(commands, game, &pal, fonts, stage),
        Screen::Floor5Foe => build_floor5_foe(commands, game, &pal, fonts, stage),
        Screen::Floor6Foe => build_floor6_foe(commands, game, &pal, fonts, stage),
        Screen::Floor8Foe => build_floor8_foe(commands, game, &pal, fonts, stage),
        Screen::Floor7Foe => build_floor7_foe(commands, game, &pal, fonts, stage),
        Screen::Chamber(index) => build_chamber(commands, game, &pal, fonts, art, stage, index),
        Screen::Foe => build_foe(commands, game, &pal, fonts, art, stage),
        Screen::Floor2Foe => build_foe2(commands, game, &pal, fonts, stage),
    }
    match game.overlay {
        Overlay::None => {}
        Overlay::Reading(kind) => {
            if game.screen == Screen::Hub && crate::scene::is_dialogue(kind) {
                crate::scene::build_dialogue(commands, game, &pal, fonts, art, stage, kind)
            } else {
                build_reading(commands, game, &pal, fonts, stage, kind)
            }
        }
        Overlay::Map => build_map(commands, game, &pal, fonts, stage),
        Overlay::Log => build_log(commands, game, &pal, fonts, stage),
        Overlay::Pause => build_pause(commands, game, &pal, fonts, stage),
        Overlay::Codex => build_codex(commands, game, &pal, fonts, stage),
        Overlay::Editor => build_editor(commands, game, &pal, fonts, stage),
        Overlay::GateRecord => build_gate_record(commands, game, &pal, fonts, stage),
        Overlay::Menu => crate::scene::build_menu(commands, game, &pal, fonts, stage),
    }
    let stage_ring_drawn = crate::stage::is_stage_screen(game.screen)
        && game.overlay == Overlay::None
        && game
            .focused_element()
            .is_some_and(|el| crate::stage::hit_map(game).iter().any(|h| h.el == el));
    if !stage_ring_drawn {
        build_focus(commands, game, &pal, stage);
    }
}

/// The keyboard focus outline around the focused element.
fn build_focus(commands: &mut Commands, game: &Game, pal: &Pal, stage: Entity) {
    if let Some(focused) = game.focused_element() {
        let rects = layout(game);
        if let Some((_, rect)) = rects.iter().find(|(el, _)| *el == focused) {
            spawn_box(
                commands,
                stage,
                Rect::new(rect.x - 3.0, rect.y - 3.0, rect.w + 6.0, rect.h + 6.0),
                None,
                Some((3.0, pal.accent)),
                0.0,
            );
        }
    }
}

/// Title screen: the descent, the begin/continue, and the settings
/// strip the design asks for at first launch.
fn build_title(
    commands: &mut Commands,
    game: &Game,
    pal: &Pal,
    fonts: &Fonts,
    art: &ArtAssets,
    stage: Entity,
) {
    use rects::*;
    spawn_box(
        commands,
        stage,
        TITLE_PANEL,
        Some(pal.panel),
        Some((3.0, pal.edge)),
        0.0,
    );
    // The adopted Stratum I vista (canon N2b, D-841) as a framed
    // plate right of the title panel (Tier 1; coordinates derived
    // for the 800-high design space, the image at its native 5:4).
    spawn_plate(
        commands,
        stage,
        Rect::new(956.0, 168.0, 308.0, 246.0),
        art.vista.clone(),
        pal,
    );
    spawn_text_centered(
        commands, stage, 640.0, 150.0, 600.0, "NIFLHEIM", 44.0, true, pal.ink, fonts,
    );
    spawn_text_centered(
        commands,
        stage,
        640.0,
        220.0,
        600.0,
        "A descent in seventeen floors",
        17.0,
        false,
        pal.ink_dim,
        fonts,
    );
    spawn_text_centered(
        commands,
        stage,
        640.0,
        262.0,
        500.0,
        "Floor 1 — The Lending Vaults. One thing, one holder: audit the plan that \
         promises the same chart twice, prove it, write the Hoard that replaces \
         it, and strike.",
        15.0,
        false,
        pal.ink,
        fonts,
    );
    spawn_button(
        commands,
        stage,
        BEGIN,
        "Begin the descent",
        pal,
        false,
        fonts,
    );
    if game.save_present {
        spawn_button(
            commands,
            stage,
            CONTINUE,
            "Continue the expedition",
            pal,
            false,
            fonts,
        );
    }
    let settings = &game.expedition.settings;
    let labels = [
        format!("Text: {}", settings.text_scale.label()),
        format!(
            "Contrast: {}",
            if settings.high_contrast {
                "High"
            } else {
                "Standard"
            }
        ),
        format!(
            "Motion: {}",
            if settings.reduced_motion {
                "Reduced"
            } else {
                "Full"
            }
        ),
    ];
    for (index, label) in labels.iter().enumerate() {
        spawn_button(
            commands,
            stage,
            title_setting(index),
            label,
            pal,
            false,
            fonts,
        );
    }
    spawn_text_centered(
        commands,
        stage,
        640.0,
        630.0,
        600.0,
        "Production build — Floor 1 complete; the deeper floors stand charted, unbuilt.",
        12.0,
        false,
        pal.ink_dim,
        fonts,
    );
}

/// The screen's place title — the header band's text, carried
/// now by the pop-up menu (shell UI rung, 2026-11-18).
pub(crate) fn place_title(game: &Game) -> String {
    match game.screen {
        Screen::Hub => "Niflheim — Floor 1 · The Lending Vaults".to_string(),
        Screen::Chamber(index) => {
            format!("Floor 1 · Chamber {} — {}", index + 1, CHAMBERS[index].name)
        }
        Screen::Foe => "Floor 1 · The Borrowed Hoard".to_string(),
        Screen::Floor2Foe => "Floor 2 · The Menagerie".to_string(),
        Screen::Floor2Hub => "Niflheim — Floor 2 · The Menagerie Grounds".to_string(),
        Screen::Floor3Hub => "Niflheim — Floor 3 · The Gatehouse".to_string(),
        Screen::Floor4Hub => "Niflheim — Floor 4 · The Foundation Galleries".to_string(),
        Screen::Floor5Hub => "Niflheim — Floor 5 · The Veilworks".to_string(),
        Screen::Floor6Hub => "Niflheim — Floor 6 · The Lockheart".to_string(),
        Screen::Floor7Hub => "Niflheim — Floor 7 · The Loom of Many Hands".to_string(),
        Screen::Floor8Hub => "Niflheim — Floor 8 · The Suspended Hour".to_string(),
        Screen::Floor9Foe => "Niflheim — The Hoard Beneath · The Hoardstone".into(),
        Screen::Floor9Hub => "Niflheim — Floor 9 · The Hoard Beneath".into(),
        Screen::Floor9Chamber(index) => format!(
            "Floor 9 · Chamber {} — {}",
            index + 1,
            content::HOARD_CHAMBERS[index].name
        ),
        Screen::Floor10Foe => "Niflheim — The Treaty of Two Tongues · The Treatystone".into(),
        Screen::Floor11Foe => "Niflheim — The Second Tongue · The Runestone".into(),
        Screen::Floor12Foe => "Niflheim — The Cell Without Windows · The Cellstone".into(),
        Screen::Floor10Hub => "Niflheim — Floor 10 · The Treaty of Two Tongues".into(),
        Screen::Floor11Hub => "Niflheim — Floor 11 · The Second Tongue".into(),
        Screen::Floor12Hub => "Niflheim — Floor 12 · The Cell Without Windows".into(),
        Screen::Floor11Chamber(index) => format!(
            "Floor 11 · Chamber {} — {}",
            index + 1,
            content::RUNE_CHAMBERS[index].name
        ),
        Screen::Floor12Chamber(index) => format!(
            "Floor 12 · Chamber {} — {}",
            index + 1,
            content::CELL_CHAMBERS[index].name
        ),
        Screen::Floor10Chamber(index) => format!(
            "Floor 10 · Chamber {} — {}",
            index + 1,
            content::TREATY_CHAMBERS[index].name
        ),
        Screen::Floor2Chamber(index) => format!(
            "Floor 2 · Chamber {} — {}",
            index + 1,
            content::MENAGERIE_CHAMBERS[index].name
        ),
        Screen::Floor3Chamber(index) => format!(
            "Floor 3 · Chamber {} — {}",
            index + 1,
            content::GATEHOUSE_CHAMBERS[index].name
        ),
        Screen::Floor4Chamber(index) => format!(
            "Floor 4 · Chamber {} — {}",
            index + 1,
            content::FOUNDATION_CHAMBERS[index].name
        ),
        Screen::Floor5Chamber(index) => format!(
            "Floor 5 · Chamber {} — {}",
            index + 1,
            content::VEIL_CHAMBERS[index].name
        ),
        Screen::Floor6Chamber(index) => format!(
            "Floor 6 · Chamber {} — {}",
            index + 1,
            content::LOCK_CHAMBERS[index].name
        ),
        Screen::Floor7Chamber(index) => format!(
            "Floor 7 · Chamber {} — {}",
            index + 1,
            content::LOOM_CHAMBERS[index].name
        ),

        Screen::Floor8Chamber(index) => format!(
            "Floor 8 · Chamber {} — {}",
            index + 1,
            content::HOUR_CHAMBERS[index].name
        ),

        Screen::Floor3Foe => "Floor 3 · The Gatehouse Release".to_string(),
        Screen::Floor4Foe => "Floor 4 · The Crooked Foundation".to_string(),
        Screen::Floor5Foe => "Floor 5 · The Thing Behind the Veil".to_string(),
        Screen::Floor6Foe => "Floor 6 · The Heart Locked Twice".to_string(),
        Screen::Floor8Foe => "Floor 8 · The Suspended Hour".into(),
        Screen::Floor7Foe => "Floor 7 · The Standing Seamstress".to_string(),

        Screen::Title => "Niflheim".to_string(),
    }
}

/// The menu trigger: a small dark chip at the frame's
/// top-left — the one standing trace of the header band
/// (shell UI rung, 2026-11-18). The pop-up it opens carries
/// the band's title, its tabs and the status.
pub(crate) fn build_menu_trigger(
    commands: &mut Commands,
    _game: &Game,
    pal: &Pal,
    fonts: &Fonts,
    stage: Entity,
) {
    spawn_box(
        commands,
        stage,
        rects::MENU_TRIGGER,
        Some(pal.plate),
        Some((1.0, pal.plate_edge)),
        4.0,
    );
    spawn_text_serif_centered(
        commands,
        stage,
        rects::MENU_TRIGGER.cx(),
        rects::MENU_TRIGGER.y + 10.0,
        rects::MENU_TRIGGER.w,
        "[ Menu ]",
        17.0,
        false,
        pal.paper_ink,
        fonts,
    );
}

/// The room: floor checker and caption. Dressing is per screen.
fn build_room_base(
    commands: &mut Commands,
    pal: &Pal,
    fonts: &Fonts,
    stage: Entity,
    caption: &str,
) {
    use rects::*;
    spawn_box(
        commands,
        stage,
        ROOM,
        Some(pal.panel),
        Some((2.0, pal.edge)),
        0.0,
    );
    for cy in 0..ROOM_ROWS {
        for cx in 0..ROOM_COLS {
            let tone = if (cx + cy) % 2 == 0 {
                pal.floor_a
            } else {
                pal.floor_b
            };
            spawn_box(commands, stage, cell_rect(cx, cy), Some(tone), None, 0.0);
        }
    }
    spawn_text(
        commands,
        stage,
        32.0,
        646.0,
        None,
        caption,
        13.0,
        false,
        pal.ink_dim,
        Justify::Left,
        fonts,
    );
}

/// A labelled block in the room (desk, engine, stone).
#[allow(clippy::too_many_arguments)]
fn build_block(
    commands: &mut Commands,
    pal: &Pal,
    fonts: &Fonts,
    stage: Entity,
    rect: Rect,
    fill: Color,
    label: &str,
    sub: &str,
) {
    spawn_box(commands, stage, rect, Some(fill), Some((3.0, pal.ink)), 0.0);
    spawn_text_centered(
        commands,
        stage,
        rect.cx(),
        rect.y + 8.0,
        rect.w,
        label,
        12.0,
        true,
        pal.ink,
        fonts,
    );
    if !sub.is_empty() {
        spawn_text_centered(
            commands,
            stage,
            rect.cx(),
            rect.y + 26.0,
            rect.w,
            sub,
            10.5,
            false,
            pal.ink,
            fonts,
        );
    }
}

/// The stairs_23 gate as a seal boundary: FOE 4's seal, FOE 5's
/// seal, and the tally seal for the FOE 6/7/8 group (two of
/// three must fall), its ticks filled per fallen group member.
fn stairs23_boundary(exp: &Expedition) -> Boundary {
    use crate::state::FoeState;
    let fallen = [
        exp.floor6.foe.state,
        exp.floor7.foe.state,
        exp.floor8.foe.state,
    ]
    .iter()
    .filter(|s| **s == FoeState::Fallen)
    .count() as u8;
    Boundary::Seals {
        lit: vec![
            exp.floor4.foe.state == FoeState::Fallen,
            exp.floor5.foe.state == FoeState::Fallen,
            fallen >= 2,
        ],
        tally: Some((fallen, 2)),
    }
}

/// A barred floor door's boundary, composed from the same gate
/// data its `floorN_reachable` reads (boundaries rung): the
/// boundary kind is the bar's reason, never invented state.
/// Call only for a door known barred.
fn floor_boundary(exp: &Expedition, floor: usize) -> Vec<Boundary> {
    use crate::state::{ChamberState, FoeState};
    let standing = |state: FoeState| state != FoeState::Fallen;
    match floor {
        2 => vec![Boundary::Ward(1)],
        3 => {
            let n = [exp.foe.state, exp.floor2.foe.state]
                .iter()
                .filter(|s| standing(**s))
                .count() as u8;
            vec![Boundary::Ward(n)]
        }
        4 => vec![Boundary::Seals {
            lit: exp.stairs_clauses().iter().map(|(lit, _)| *lit).collect(),
            tally: None,
        }],
        // The gauze door: gauze hangings over Floor 4's slab.
        5 => vec![Boundary::Gauze, Boundary::Slab(4)],
        // The heart door: the wax heart and Floor 5's first
        // three chambers as ticks.
        6 => vec![Boundary::Heart([
            exp.floor5.chambers[0].state == ChamberState::Repaired,
            exp.floor5.chambers[1].state == ChamberState::Repaired,
            exp.floor5.chambers[2].state == ChamberState::Repaired,
        ])],
        // The loom door: warp threads over Floor 5's slab.
        7 => vec![Boundary::LoomWarp, Boundary::Slab(5)],
        8 => {
            let mut v = Vec::new();
            if standing(exp.floor2.foe.state) {
                v.push(Boundary::Ward(1));
            }
            v.push(Boundary::Slab(6));
            v
        }
        9 => vec![Boundary::Slab(5)],
        10 => vec![stairs23_boundary(exp)],
        11 => {
            let mut v = vec![stairs23_boundary(exp)];
            if standing(exp.floor2.foe.state) {
                v.push(Boundary::Ward(1));
            }
            v
        }
        12 => vec![stairs23_boundary(exp), Boundary::Slab(5)],
        _ => Vec::new(),
    }
}

/// The chain a locked chamber door wears on a panel hub: the
/// same `Boundary::Chain` the scene hub draws.
fn chamber_boundary(index: usize) -> Vec<Boundary> {
    vec![Boundary::Chain(index as u8)]
}

/// Draw a barred way's boundary over a door block (boundaries
/// rung): each kind in its own form, in the block's field below
/// its label. Composite bars wear their marks together — seals
/// and wards ride above a slab when both are worn.
fn draw_boundary(
    commands: &mut Commands,
    stage: Entity,
    rect: Rect,
    pal: &Pal,
    fonts: &Fonts,
    boundary: &[Boundary],
) {
    const IRON: Color = Color::srgb_u8(100, 106, 116);
    const STONE: Color = Color::srgb_u8(140, 140, 148);
    let inner = Rect::new(rect.x + 6.0, rect.y + 36.0, rect.w - 12.0, rect.h - 42.0);
    let has_slab = boundary.iter().any(|b| matches!(b, Boundary::Slab(_)));
    // The marks' field: above the slab when one is worn.
    let marks = if has_slab {
        Rect::new(inner.x, inner.y, inner.w, inner.h - 30.0)
    } else {
        inner
    };
    let medallion = |commands: &mut Commands, cx: f32, cy: f32, size: f32, numeral: u8| {
        spawn_box(
            commands,
            stage,
            Rect::new(cx - size / 2.0, cy - size / 2.0, size, size),
            Some(pal.plate),
            Some((1.0, pal.plate_edge)),
            2.0,
        );
        spawn_text_centered(
            commands,
            stage,
            cx,
            cy - size * 0.32,
            size,
            &numeral.to_string(),
            size * 0.62,
            true,
            pal.paper_ink,
            fonts,
        );
    };
    for b in boundary {
        match b {
            Boundary::Chain(predecessor) => {
                let cy = marks.cy();
                let mut x = marks.x + 2.0;
                let mut tall = true;
                while x + 13.0 <= marks.x + marks.w - 2.0 {
                    let h = if tall { 11.0 } else { 7.0 };
                    spawn_box(
                        commands,
                        stage,
                        Rect::new(x, cy - h / 2.0, 13.0, h),
                        Some(IRON),
                        Some((1.0, pal.ink_dim)),
                        3.0,
                    );
                    x += 15.0;
                    tall = !tall;
                }
                medallion(
                    commands,
                    marks.cx(),
                    cy,
                    (marks.h + 4.0).min(22.0),
                    *predecessor,
                );
            }
            Boundary::Ward(count) => {
                let cy = marks.cy();
                let n = (*count).max(1);
                let r = (marks.w / (2.6 * n as f32)).min(15.0);
                for k in 0..n {
                    let cx = marks.cx() + (k as f32 - (n as f32 - 1.0) / 2.0) * (2.6 * r);
                    spawn_circle(commands, stage, cx, cy, r, pal.wax);
                    spawn_circle(commands, stage, cx, cy, r * 0.55, pal.plate);
                    spawn_circle(commands, stage, cx, cy, r * 0.2, pal.wax);
                }
            }
            Boundary::Seals { lit, tally } => {
                let cy = marks.cy();
                let n = lit.len().max(1) as f32;
                let s = 24.0_f32.min(marks.w / n - 6.0);
                let total = n * s + (n - 1.0) * 6.0;
                let mut x = marks.cx() - total / 2.0;
                for (k, is_lit) in lit.iter().enumerate() {
                    if *is_lit {
                        // Split in two, with a gap.
                        let half = (s - 3.0) / 2.0;
                        for dy in [cy - s / 2.0, cy + 1.5] {
                            spawn_box(
                                commands,
                                stage,
                                Rect::new(x, dy, s, half),
                                Some(STONE),
                                Some((1.0, pal.ink_dim)),
                                0.0,
                            );
                        }
                    } else {
                        spawn_box(
                            commands,
                            stage,
                            Rect::new(x, cy - s / 2.0, s, s),
                            Some(STONE),
                            Some((1.0, pal.ink_dim)),
                            0.0,
                        );
                        spawn_circle(commands, stage, x + s / 2.0, cy, 2.5, pal.wax);
                    }
                    if let Some((fallen, _)) = tally
                        && k == lit.len() - 1
                    {
                        // The tally clause's ticks, under its
                        // seal: one per group member.
                        let ty = cy + s / 2.0 + 5.0;
                        for t in 0..3 {
                            let tx = x + s / 2.0 - 13.0 + t as f32 * 9.0;
                            let filled = (t as u8) < *fallen;
                            spawn_box(
                                commands,
                                stage,
                                Rect::new(tx, ty, 7.0, 4.0),
                                if filled { Some(STONE) } else { None },
                                Some((1.0, pal.ink_dim)),
                                0.0,
                            );
                        }
                    }
                    x += s + 6.0;
                }
            }
            Boundary::Slab(floor) => {
                let band = Rect::new(rect.x + 5.0, rect.y + rect.h - 32.0, rect.w - 10.0, 25.0);
                spawn_box(
                    commands,
                    stage,
                    band,
                    Some(STONE),
                    Some((1.5, pal.ink_dim)),
                    0.0,
                );
                medallion(commands, band.cx(), band.cy(), 19.0, *floor);
            }
            Boundary::Gauze => {
                // Three gauze hangings draped across the field.
                for i in 0..3 {
                    spawn_box(
                        commands,
                        stage,
                        Rect::new(inner.x, inner.y + 2.0 + i as f32 * 10.0, inner.w, 6.5),
                        Some(Color::srgb(0.93, 0.95, 0.97).with_alpha(0.35)),
                        None,
                        0.0,
                    );
                }
                spawn_box(
                    commands,
                    stage,
                    Rect::new(inner.x, inner.y + 32.0, inner.w, 3.0),
                    Some(Color::srgb(0.93, 0.95, 0.97).with_alpha(0.5)),
                    None,
                    0.0,
                );
            }
            Boundary::Heart(ticks) => {
                let cx = marks.cx();
                let cy = marks.cy() - 6.0;
                spawn_circle(commands, stage, cx - 9.5, cy - 5.0, 10.5, pal.wax);
                spawn_circle(commands, stage, cx + 9.5, cy - 5.0, 10.5, pal.wax);
                for (i, w) in [26.0, 17.0, 8.0].iter().enumerate() {
                    spawn_box(
                        commands,
                        stage,
                        Rect::new(cx - w / 2.0, cy + 1.0 + i as f32 * 6.5, *w, 6.5),
                        Some(pal.wax),
                        None,
                        0.0,
                    );
                }
                // The gating chambers as ticks under the heart.
                for (i, repaired) in ticks.iter().enumerate() {
                    let tx = cx - 15.0 + i as f32 * 12.0;
                    spawn_box(
                        commands,
                        stage,
                        Rect::new(tx, cy + 24.0, 9.0, 9.0),
                        if *repaired { Some(pal.good) } else { None },
                        Some((1.0, pal.ink_dim)),
                        0.0,
                    );
                }
            }
            Boundary::LoomWarp => {
                // Warp threads strung across the field, and a
                // shuttle bar through them.
                let mut x = inner.x + 4.0;
                let mut stone = false;
                while x < inner.x + inner.w - 4.0 {
                    spawn_box(
                        commands,
                        stage,
                        Rect::new(x, inner.y + 2.0, 2.0, inner.h - 4.0),
                        Some(if stone { STONE } else { IRON }),
                        None,
                        0.0,
                    );
                    x += 8.0;
                    stone = !stone;
                }
                spawn_box(
                    commands,
                    stage,
                    Rect::new(inner.x + 2.0, marks.cy() - 3.0, inner.w - 4.0, 6.0),
                    Some(Color::srgb_u8(120, 90, 60)),
                    None,
                    0.0,
                );
            }
        }
    }
}

/// The chain across a locked chamber's threshold on the
/// small-block hubs (Floors 8–12): their blocks carry name and
/// state inside a 58-high card, so the chain rides the strip
/// under the block, where the other hubs put their tags.
fn draw_chain_strip(
    commands: &mut Commands,
    stage: Entity,
    rect: Rect,
    pal: &Pal,
    fonts: &Fonts,
    predecessor: u8,
) {
    const IRON: Color = Color::srgb_u8(100, 106, 116);
    let cy = rect.y + rect.h + 9.0;
    let mut x = rect.x + 4.0;
    let mut tall = true;
    while x + 11.0 <= rect.x + rect.w - 4.0 {
        let h = if tall { 9.0 } else { 6.0 };
        spawn_box(
            commands,
            stage,
            Rect::new(x, cy - h / 2.0, 11.0, h),
            Some(IRON),
            Some((1.0, pal.ink_dim)),
            3.0,
        );
        x += 13.0;
        tall = !tall;
    }
    spawn_box(
        commands,
        stage,
        Rect::new(rect.cx() - 8.0, cy - 8.0, 16.0, 16.0),
        Some(pal.plate),
        Some((1.0, pal.plate_edge)),
        2.0,
    );
    spawn_text_centered(
        commands,
        stage,
        rect.cx(),
        cy - 5.0,
        16.0,
        &predecessor.to_string(),
        10.0,
        true,
        pal.paper_ink,
        fonts,
    );
}

/// A floor door's block that wears its boundary when barred:
/// the label keeps the place name, the sub-line keeps OPEN,
/// and a barred door shows its boundary instead of the word.
#[allow(clippy::too_many_arguments)]
fn build_block_bounded(
    commands: &mut Commands,
    pal: &Pal,
    fonts: &Fonts,
    stage: Entity,
    rect: Rect,
    fill: Color,
    label: &str,
    open: bool,
    boundary: &[Boundary],
) {
    build_block(
        commands,
        pal,
        fonts,
        stage,
        rect,
        fill,
        label,
        if open { "OPEN" } else { "" },
    );
    if !open {
        draw_boundary(commands, stage, rect, pal, fonts, boundary);
    }
}

/// The status line's glyph and ink on a dark ground — the
/// standing line below the room and the menu's head line.
/// The status carries a glyph as well as a colour — never
/// colour alone.
pub(crate) fn status_glyph_color(game: &Game, pal: &Pal) -> (&'static str, Color) {
    match game.status_kind {
        StatusKind::Info => ("", pal.paper_ink),
        StatusKind::Refusal => ("× ", pal.paper_bad),
        StatusKind::Good => ("● ", pal.paper_good),
    }
}

/// The status line, standing alone on the dark ground where
/// the bottom bar stood (shell UI rung, 2026-11-18). The bar
/// and its verb chips are gone — the chips live in the
/// pop-up menu now — but the status is the game's narration:
/// it keeps its place below the room and its moment, in
/// serif on the dark ground, no band behind it.
pub(crate) fn build_status_line(
    commands: &mut Commands,
    game: &Game,
    pal: &Pal,
    fonts: &Fonts,
    stage: Entity,
) {
    let (glyph, color) = status_glyph_color(game, pal);
    spawn_text_serif(
        commands,
        stage,
        28.0,
        688.0,
        Some(1224.0),
        &format!("{glyph}{}", game.status),
        13.5,
        false,
        color,
        Justify::Left,
        fonts,
    );
}

/// The strike seal and its caption, for chamber and FOE screens.
fn build_seal(
    commands: &mut Commands,
    game: &Game,
    pal: &Pal,
    fonts: &Fonts,
    stage: Entity,
    active: bool,
    caption: &str,
) {
    use rects::*;
    let armed = game.seal_armed();
    let seal_color = if active || armed {
        pal.wax
    } else {
        pal.ink_dim.with_alpha(0.5)
    };
    spawn_circle(commands, stage, SEAL.cx(), SEAL.cy(), 38.0, seal_color);
    spawn_circle(commands, stage, SEAL.cx(), SEAL.cy(), 31.0, pal.panel);
    spawn_circle(commands, stage, SEAL.cx(), SEAL.cy(), 28.0, seal_color);
    spawn_text_centered(
        commands,
        stage,
        SEAL.cx(),
        SEAL.cy() - 8.0,
        76.0,
        "STRIKE",
        11.0,
        true,
        pal.ink,
        fonts,
    );
    if armed {
        spawn_button(
            commands,
            stage,
            SEAL_CONFIRM,
            "Confirm the strike",
            pal,
            true,
            fonts,
        );
        spawn_button(
            commands,
            stage,
            SEAL_CANCEL,
            "Stand down",
            pal,
            false,
            fonts,
        );
    } else {
        spawn_text_centered(
            commands,
            stage,
            1028.0,
            598.0,
            420.0,
            caption,
            11.5,
            false,
            pal.ink_dim,
            fonts,
        );
    }
}

/// The panel's title block and the reset-proof control.
pub(crate) fn build_panel_header(
    commands: &mut Commands,
    pal: &Pal,
    fonts: &Fonts,
    stage: Entity,
    title: &str,
    subtitle: &str,
) {
    spawn_box(
        commands,
        stage,
        rects::PANEL,
        Some(pal.panel),
        Some((2.0, pal.edge)),
        0.0,
    );
    spawn_text(
        commands,
        stage,
        808.0,
        84.0,
        None,
        title,
        19.0,
        true,
        pal.ink,
        Justify::Left,
        fonts,
    );
    spawn_text(
        commands,
        stage,
        808.0,
        112.0,
        None,
        subtitle,
        12.5,
        false,
        pal.ink_dim,
        Justify::Left,
        fonts,
    );
    spawn_button(
        commands,
        stage,
        rects::RESET_BTN,
        "Reset proof",
        pal,
        false,
        fonts,
    );
}

/// The proof slot for non-C4 chambers.
fn build_slot(
    commands: &mut Commands,
    pal: &Pal,
    fonts: &Fonts,
    stage: Entity,
    state: ChamberState,
    wants: &str,
    facet: bool,
) {
    use rects::*;
    spawn_box(
        commands,
        stage,
        SLOT,
        Some(pal.card),
        Some((2.0, pal.edge)),
        0.0,
    );
    match state {
        ChamberState::Unworked => {
            spawn_text(
                commands,
                stage,
                820.0,
                SLOT.y + 6.0,
                Some(416.0),
                &format!("The slot wants: {wants}."),
                12.0,
                false,
                pal.ink_dim,
                Justify::Left,
                fonts,
            );
        }
        ChamberState::Diagnosed => {
            spawn_text_centered(
                commands,
                stage,
                SLOT.cx(),
                SLOT.y + 18.0,
                SLOT.w,
                "The proof stands filed — the seal wakes.",
                14.0,
                true,
                pal.good,
                fonts,
            );
        }
        ChamberState::Repaired => {
            spawn_text_centered(
                commands,
                stage,
                SLOT.cx(),
                SLOT.y + 18.0,
                SLOT.w,
                if facet {
                    "Repaired at full standard — a facet earned."
                } else {
                    "Repaired."
                },
                14.0,
                true,
                pal.good,
                fonts,
            );
        }
    }
}

// ---------------------------------------------------------------------------
// The floor hub is composed as a scene now: crate::scene (D-1538 R1).
// ---------------------------------------------------------------------------

// ---------------------------------------------------------------------------
// Chambers.
// ---------------------------------------------------------------------------

fn build_floor2_hub(commands: &mut Commands, game: &Game, pal: &Pal, fonts: &Fonts, stage: Entity) {
    build_menu_trigger(commands, game, pal, fonts, stage);
    build_room_base(
        commands,
        pal,
        fonts,
        stage,
        "The Menagerie Grounds — five chambers, the Menagerie, and the roster",
    );

    for (index, meta) in content::MENAGERIE_CHAMBERS.iter().enumerate() {
        let rect = geom::door_chamber(index);
        let state = game.expedition.floor2.chambers[index].state;
        spawn_box(
            commands,
            stage,
            rect,
            Some(pal.card),
            Some((2.0, pal.edge)),
            0.0,
        );
        spawn_text_centered(
            commands,
            stage,
            rect.cx(),
            rect.y + 6.0,
            rect.w,
            &format!("CHAMBER {}", index + 1),
            10.5,
            true,
            pal.ink,
            fonts,
        );
        spawn_text_centered(
            commands,
            stage,
            rect.cx(),
            rect.y + 24.0,
            rect.w - 8.0,
            meta.name,
            10.5,
            false,
            pal.ink,
            fonts,
        );
        let (tag, color) = match state {
            ChamberState::Repaired => ("REPAIRED", pal.good),
            ChamberState::Diagnosed => ("PROOF FILED", pal.accent),
            ChamberState::Unworked => ("", pal.ink_dim),
        };
        if !tag.is_empty() {
            spawn_text_centered(
                commands,
                stage,
                rect.cx(),
                rect.y + 64.0,
                rect.w,
                tag,
                10.5,
                true,
                color,
                fonts,
            );
        }
        // The predecessor chain, drawn across a locked
        // chamber's block (boundaries rung).
        if index > 0 && game.expedition.floor2.chambers[index - 1].state != ChamberState::Repaired {
            draw_boundary(commands, stage, rect, pal, fonts, &chamber_boundary(index));
        }
    }

    let stone = geom::camp_stone();
    spawn_box(
        commands,
        stage,
        stone,
        Some(Color::srgb_u8(140, 140, 148)),
        Some((2.0, pal.ink_dim)),
        0.0,
    );
    spawn_text_centered(
        commands,
        stage,
        stone.cx(),
        stone.y + 12.0,
        stone.w,
        "THE",
        11.0,
        true,
        pal.ink,
        fonts,
    );
    spawn_text_centered(
        commands,
        stage,
        stone.cx(),
        stone.y + 26.0,
        stone.w,
        "FLOOR",
        11.0,
        true,
        pal.ink,
        fonts,
    );

    spawn_box(
        commands,
        stage,
        rects::PANEL,
        Some(pal.panel),
        Some((2.0, pal.edge)),
        0.0,
    );
    spawn_text(
        commands,
        stage,
        808.0,
        84.0,
        None,
        "The Menagerie Grounds",
        19.0,
        true,
        pal.ink,
        Justify::Left,
        fonts,
    );
    spawn_text(
        commands,
        stage,
        808.0,
        112.0,
        None,
        "Keeper: the Sigilwright · Domain 2 — Traits & the type system",
        12.5,
        false,
        pal.ink_dim,
        Justify::Left,
        fonts,
    );

    // The Menagerie's door, room-side bottom centre: the FOE's
    // chamber, its standing written on the stone.
    let foe_door = geom::door_foe2();
    spawn_box(
        commands,
        stage,
        foe_door,
        Some(pal.card),
        Some((2.0, pal.edge)),
        0.0,
    );
    spawn_text_centered(
        commands,
        stage,
        foe_door.cx(),
        foe_door.y + 14.0,
        foe_door.w,
        "THE FOE",
        10.5,
        true,
        pal.ink_dim,
        fonts,
    );
    spawn_text_centered(
        commands,
        stage,
        foe_door.cx(),
        foe_door.y + 34.0,
        foe_door.w - 8.0,
        "The Menagerie",
        12.5,
        true,
        pal.ink,
        fonts,
    );
    let (foe_tag, foe_color) = match game.expedition.floor2.foe.state {
        FoeState::Fallen => ("FALLEN", pal.good),
        FoeState::Exposed => ("EXPOSED", pal.accent),
        FoeState::Standing => ("", pal.ink_dim),
    };
    if !foe_tag.is_empty() {
        spawn_text_centered(
            commands,
            stage,
            foe_door.cx(),
            foe_door.y + 58.0,
            foe_door.w,
            foe_tag,
            10.5,
            true,
            foe_color,
            fonts,
        );
    }

    build_block_bounded(
        commands,
        pal,
        fonts,
        stage,
        geom::door_floor11(),
        pal.card,
        "FLOOR 11 · Second Tongue",
        game.expedition.floor11_reachable(),
        &floor_boundary(&game.expedition, 11),
    );

    // The Gatehouse's door, drawn on the grounds: the way down
    // to the release office, its standing written on the stone.
    let floor3_door = geom::door_floor3();
    spawn_box(
        commands,
        stage,
        floor3_door,
        Some(pal.card),
        Some((2.0, pal.edge)),
        0.0,
    );
    spawn_text_centered(
        commands,
        stage,
        floor3_door.cx(),
        floor3_door.y + 22.0,
        floor3_door.w,
        "FLOOR 3",
        14.0,
        true,
        pal.ink,
        fonts,
    );
    spawn_text_centered(
        commands,
        stage,
        floor3_door.cx(),
        floor3_door.y + 46.0,
        floor3_door.w - 8.0,
        "The Gatehouse",
        11.0,
        false,
        pal.ink,
        fonts,
    );
    if game.expedition.floor3_reachable() {
        spawn_text_centered(
            commands,
            stage,
            floor3_door.cx(),
            floor3_door.y + 76.0,
            floor3_door.w,
            "OPEN",
            11.0,
            true,
            pal.good,
            fonts,
        );
    } else {
        // The ward of the two standing FOEs, pressed across
        // the door in place of the word.
        draw_boundary(
            commands,
            stage,
            Rect::new(floor3_door.x, floor3_door.y + 24.0, floor3_door.w, 100.0),
            pal,
            fonts,
            &floor_boundary(&game.expedition, 3),
        );
    }

    spawn_text(
        commands,
        stage,
        808.0,
        138.0,
        None,
        "THE ROSTER",
        12.0,
        true,
        pal.ink_dim,
        Justify::Left,
        fonts,
    );

    for (group_idx, group_name) in content::ROSTER_GROUPS.iter().enumerate() {
        let rect = geom::roster_group(group_idx);
        spawn_box(
            commands,
            stage,
            rect,
            Some(pal.card),
            Some((2.0, pal.edge)),
            0.0,
        );
        let beast_count = content::BEASTS
            .iter()
            .filter(|b| &b.group == group_name)
            .count();
        let collapsed = game.expedition.floor2.roster_collapsed[group_idx];
        spawn_text(
            commands,
            stage,
            rect.x + 12.0,
            rect.y + 5.0,
            None,
            &format!(
                "{} — {} beasts — {}",
                group_name,
                beast_count,
                if collapsed { "collapsed" } else { "expanded" }
            ),
            12.5,
            true,
            pal.ink,
            Justify::Left,
            fonts,
        );
        if !collapsed {
            let beasts_in_group: Vec<(usize, &content::Beast)> = content::BEASTS
                .iter()
                .enumerate()
                .filter(|(_, b)| &b.group == group_name)
                .collect();
            for (pos_in_group, (beast_index, beast)) in beasts_in_group.iter().enumerate() {
                let y = rect.y + 34.0 + 22.0 * (pos_in_group as f32);
                let admitted = game.expedition.floor2.admissions[*beast_index];
                spawn_text(
                    commands,
                    stage,
                    820.0,
                    y,
                    None,
                    &format!(
                        "{} — {} · sigils: {} · {}",
                        beast.name,
                        beast.kind,
                        beast.sigils.join(", "),
                        if admitted { "admitted" } else { "not admitted" }
                    ),
                    12.0,
                    false,
                    pal.ink,
                    Justify::Left,
                    fonts,
                );
            }
        }
    }

    spawn_text(
        commands,
        stage,
        808.0,
        388.0,
        None,
        "THE CHAMBERS",
        12.0,
        true,
        pal.ink_dim,
        Justify::Left,
        fonts,
    );

    for (index, meta) in content::MENAGERIE_CHAMBERS.iter().enumerate() {
        let y = 412.0 + 26.0 * (index as f32);
        let mark = match game.expedition.floor2.chambers[index].state {
            ChamberState::Repaired => "■",
            ChamberState::Diagnosed => "●",
            ChamberState::Unworked => "○",
        };
        let mark_color = match game.expedition.floor2.chambers[index].state {
            ChamberState::Repaired => pal.good,
            ChamberState::Diagnosed => pal.accent,
            ChamberState::Unworked => pal.ink_dim,
        };
        spawn_text(
            commands,
            stage,
            808.0,
            y,
            None,
            mark,
            14.0,
            true,
            mark_color,
            Justify::Left,
            fonts,
        );
        spawn_text(
            commands,
            stage,
            834.0,
            y,
            None,
            &format!("Chamber {} — {}", index + 1, meta.name),
            13.5,
            false,
            pal.ink,
            Justify::Left,
            fonts,
        );
        if game.expedition.floor2.chambers[index].facet {
            spawn_text_right(
                commands, stage, 1240.0, y, 120.0, "facet", 12.0, true, pal.accent, fonts,
            );
        }
    }

    let foe_y = 546.0;
    let foe_mark = match game.expedition.floor2.foe.state {
        FoeState::Fallen => "■",
        FoeState::Exposed => "●",
        FoeState::Standing => "○",
    };
    let foe_mark_color = match game.expedition.floor2.foe.state {
        FoeState::Fallen => pal.good,
        FoeState::Exposed => pal.accent,
        FoeState::Standing => pal.ink_dim,
    };
    spawn_text(
        commands,
        stage,
        808.0,
        foe_y,
        None,
        foe_mark,
        14.0,
        true,
        foe_mark_color,
        Justify::Left,
        fonts,
    );
    spawn_text(
        commands,
        stage,
        834.0,
        foe_y,
        None,
        &format!(
            "The Menagerie — FOE · {}",
            match game.expedition.floor2.foe.state {
                FoeState::Standing => "standing",
                FoeState::Exposed => "exposed",
                FoeState::Fallen => "fallen",
            }
        ),
        13.5,
        true,
        pal.ink,
        Justify::Left,
        fonts,
    );

    let lit = game.expedition.stairs_clauses()[1].0;
    let color = if lit { pal.good } else { pal.ink_dim };
    spawn_text(
        commands,
        stage,
        808.0,
        578.0,
        Some(432.0),
        &format!(
            "{} Stratum I stairs: FOE 1 fallen, plus FOE 2 or FOE 3.",
            if lit { "[lit]" } else { "[unlit]" }
        ),
        11.5,
        false,
        color,
        Justify::Left,
        fonts,
    );

    spawn_text(
        commands,
        stage,
        30.0,
        440.0,
        None,
        "THE HERALD — SEALED LETTERS AT THE DESK",
        12.0,
        true,
        pal.ink_dim,
        Justify::Left,
        fonts,
    );
    for (letter, sealed) in content::HERALD_LETTERS.iter().enumerate() {
        let rect = geom::f2_herald_act(letter);
        spawn_text(
            commands,
            stage,
            30.0,
            rect.y + 2.0,
            Some(600.0),
            sealed.text,
            12.0,
            false,
            pal.ink,
            Justify::Left,
            fonts,
        );
        let filed = game
            .expedition
            .floor2
            .herald_filed
            .get(letter)
            .copied()
            .unwrap_or(false);
        spawn_button(
            commands,
            stage,
            rect,
            if filed { "Filed" } else { "Act on it" },
            pal,
            filed,
            fonts,
        );
    }
    build_status_line(commands, game, pal, fonts, stage);
}

/// One chamber screen: room, proof panel, seal, bottom bar.
fn build_chamber(
    commands: &mut Commands,
    game: &Game,
    pal: &Pal,
    fonts: &Fonts,
    art: &ArtAssets,
    stage: Entity,
    index: usize,
) {
    if index == 0 {
        // The pilot case (chamber battle programme): this
        // chamber is performed in the room, not on the panel.
        build_case_chamber(commands, game, pal, fonts, art, stage);
        return;
    }
    let meta = &CHAMBERS[index];
    build_menu_trigger(commands, game, pal, fonts, stage);
    // The room as a scene (scene R2): mechanism, keeper,
    // inscription stone — the panels below stand as they were.
    let chamber_spec = crate::scene::compose_chamber(game, index);
    crate::scene::build_stage_chamber_room(commands, game, pal, fonts, art, &chamber_spec, stage);
    build_panel_header(commands, pal, fonts, stage, meta.name, meta.room);
    let progress = &game.expedition.chambers[index];
    if index == 3 {
        build_c4_slots(commands, game, pal, fonts, stage);
    } else {
        build_slot(
            commands,
            pal,
            fonts,
            stage,
            progress.state,
            meta.slot_wants,
            progress.facet,
        );
    }
    match index {
        0 => build_c1(commands, game, pal, fonts, stage),
        1 => build_c2(commands, game, pal, fonts, stage),
        2 => build_c3(commands, game, pal, fonts, stage),
        3 => build_c4(commands, game, pal, fonts, stage),
        _ => build_c5(commands, game, pal, fonts, stage),
    }
    let (active, caption) = match progress.state {
        ChamberState::Diagnosed => (true, "The seal wakes — press it to repair."),
        ChamberState::Repaired => (false, "Repaired. This chamber's square fills."),
        ChamberState::Unworked => (false, "The seal sleeps until the proof is complete."),
    };
    build_seal(commands, game, pal, fonts, stage, active, caption);
    build_status_line(commands, game, pal, fonts, stage);
}

/// Floor 3 C3 — the Audit of Shouts: the charter, the ledger of
/// four shouts, and under each its verdict button and the
/// invariant button for the shouts that stand.
fn build_f3c3(commands: &mut Commands, game: &Game, pal: &Pal, fonts: &Fonts, stage: Entity) {
    let work = &game.expedition.floor3.chambers[2].work;
    spawn_button(
        commands,
        stage,
        geom::f2_watch(),
        if work.watched {
            "Read the charter again"
        } else {
            "Read the booth's charter"
        },
        pal,
        work.watched,
        fonts,
    );
    if !work.watched {
        spawn_text(
            commands,
            stage,
            808.0,
            196.0,
            Some(424.0),
            "The booth's charter hangs by the ledger. Read it before \
             judging the shouts — the audit is judged against it.",
            12.0,
            false,
            pal.ink_dim,
            Justify::Left,
            fonts,
        );
        return;
    }
    spawn_text(
        commands,
        stage,
        808.0,
        196.0,
        Some(424.0),
        content::SHOUT_CHARTER,
        12.0,
        false,
        pal.ink_dim,
        Justify::Left,
        fonts,
    );
    spawn_text(
        commands,
        stage,
        808.0,
        420.0,
        Some(424.0),
        "The invariants on record:",
        12.0,
        true,
        pal.ink_dim,
        Justify::Left,
        fonts,
    );
    for (index, invariant) in content::INVARIANT_CANDIDATES.iter().enumerate() {
        spawn_text(
            commands,
            stage,
            808.0,
            444.0 + index as f32 * 40.0,
            Some(424.0),
            &format!("{}. {invariant}", index + 1),
            11.5,
            false,
            pal.ink,
            Justify::Left,
            fonts,
        );
    }
    for (case, entry) in content::SHOUT_CASES.iter().enumerate() {
        let rect = geom::f3_shout(case);
        spawn_text(
            commands,
            stage,
            380.0,
            rect.y - 22.0,
            Some(360.0),
            entry.text,
            11.5,
            false,
            pal.ink,
            Justify::Left,
            fonts,
        );
        let verdict = match work.shout_choices[case] {
            Some(0) => "A named refusal",
            Some(_) => "The shout stands",
            None => "— unjudged —",
        };
        spawn_button(commands, stage, rect, verdict, pal, false, fonts);
        let invariant_label = match work.invariant_choices[case] {
            Some(index) => format!("Invariant {}", index + 1),
            None => "Invariant —".to_string(),
        };
        spawn_button(
            commands,
            stage,
            geom::f3_invariant(case),
            &invariant_label,
            pal,
            false,
            fonts,
        );
    }
}

/// Floor 3 C4 — the Sealed Request: the charter, and the rail
/// of three slips, each with its stage and its three irons —
/// advance, seal, return.
fn build_f3c4(commands: &mut Commands, game: &Game, pal: &Pal, fonts: &Fonts, stage: Entity) {
    let work = &game.expedition.floor3.chambers[3].work;
    spawn_button(
        commands,
        stage,
        geom::f2_watch(),
        if work.watched {
            "Read the charter again"
        } else {
            "Read the rail's charter"
        },
        pal,
        work.watched,
        fonts,
    );
    if !work.watched {
        spawn_text(
            commands,
            stage,
            808.0,
            196.0,
            Some(424.0),
            "The rail's charter hangs over the press. Read it before \
             working the slips — the rail is judged against it.",
            12.0,
            false,
            pal.ink_dim,
            Justify::Left,
            fonts,
        );
        return;
    }
    spawn_text(
        commands,
        stage,
        808.0,
        196.0,
        Some(424.0),
        content::RAIL_CHARTER,
        12.0,
        false,
        pal.ink_dim,
        Justify::Left,
        fonts,
    );
    for (slip, meta) in content::REQUEST_SLIPS.iter().enumerate() {
        let stage_now = work.slip_stages[slip];
        let first = geom::f3_slip(slip, 0);
        spawn_text(
            commands,
            stage,
            380.0,
            first.y - 24.0,
            Some(360.0),
            &format!(
                "{} — {}{}",
                meta.name,
                content::stage_name(stage_now),
                if meta.body_missing && stage_now < 3 {
                    " · its body page is missing"
                } else {
                    ""
                },
            ),
            12.0,
            false,
            pal.ink,
            Justify::Left,
            fonts,
        );
        for (action, label) in ["Advance", "Seal", "Return"].iter().enumerate() {
            spawn_button(
                commands,
                stage,
                geom::f3_slip(slip, action),
                label,
                pal,
                false,
                fonts,
            );
        }
    }
}

/// A Floor 3 chamber: the desk, the rule stone, the panel, the
/// chamber's own field, and the seal.
/// Floor 4's chamber rooms: the desk, the rule stone, and
/// the per-chamber panels.
fn build_floor4_chamber(
    commands: &mut Commands,
    game: &Game,
    pal: &Pal,
    fonts: &Fonts,
    stage: Entity,
    index: usize,
) {
    let meta = &content::FOUNDATION_CHAMBERS[index];
    build_menu_trigger(commands, game, pal, fonts, stage);
    build_room_base(
        commands,
        pal,
        fonts,
        stage,
        &format!("Chamber {} — {} · {}", index + 1, meta.name, meta.room),
    );
    build_block(
        commands,
        pal,
        fonts,
        stage,
        geom::desk(),
        Color::srgb_u8(120, 130, 140),
        match index {
            0 => "THE BENCH",
            1 => "THE WALL",
            2 => "THE SEAL STONES",
            3 => "THE TREATY WALL",
            _ => "THE HOLLOW STONES",
        },
        "the demonstration",
    );
    let stone = geom::stone();
    spawn_box(
        commands,
        stage,
        stone,
        Some(Color::srgb_u8(140, 140, 148)),
        Some((2.0, pal.ink_dim)),
        0.0,
    );
    spawn_text_centered(
        commands,
        stage,
        stone.cx(),
        stone.y + 12.0,
        stone.w,
        "THE",
        11.0,
        true,
        pal.ink,
        fonts,
    );
    spawn_text_centered(
        commands,
        stage,
        stone.cx(),
        stone.y + 26.0,
        stone.w,
        "RULE",
        11.0,
        true,
        pal.ink,
        fonts,
    );
    build_panel_header(commands, pal, fonts, stage, meta.name, meta.room);
    let progress = &game.expedition.floor4.chambers[index];
    build_slot(
        commands,
        pal,
        fonts,
        stage,
        progress.state,
        meta.slot_wants,
        progress.facet,
    );
    if index == 0 {
        build_f4c1(commands, game, pal, fonts, stage);
    }
    if index == 1 {
        build_f4c2(commands, game, pal, fonts, stage);
    }
    if index == 2 {
        build_f4c3(commands, game, pal, fonts, stage);
    }
    if index == 3 {
        build_f4c4(commands, game, pal, fonts, stage);
    }
    if index == 4 {
        build_f4c5(commands, game, pal, fonts, stage);
    }
}

/// Chamber 1's panel: the six stones with their slate and
/// line states, the selected stone's steppers, the line
/// drop, and the annotation cycle.
fn build_f4c1(commands: &mut Commands, game: &Game, pal: &Pal, fonts: &Fonts, stage: Entity) {
    let work = &game.expedition.floor4.chambers[0].work;
    for (index, name) in content::BENCH_STONES.iter().enumerate() {
        let rect = geom::f4_stone_row(index);
        spawn_button(
            commands,
            stage,
            rect,
            name,
            pal,
            game.f4_stone as usize == index,
            fonts,
        );
        let state = if !work.measured[index] {
            match (work.pred_size[index], work.pred_align[index]) {
                (Some(size), Some(align)) => {
                    format!("slate {size} · {align} — unmeasured")
                }
                _ => "slate — uncommitted".to_string(),
            }
        } else {
            let (true_size, true_align) = content::bench_stone_facts(index);
            if crate::puzzles::bench_missed(index, work.pred_size[index], work.pred_align[index]) {
                match work.annotate[index] {
                    Some(_) => {
                        format!("line {true_size} · {true_align} — surprise, annotated")
                    }
                    None => format!("line {true_size} · {true_align} — SURPRISE"),
                }
            } else {
                format!("line {true_size} · {true_align} — the slate was true")
            }
        };
        spawn_text(
            commands,
            stage,
            rect.x + 4.0,
            rect.y + 34.0,
            Some(400.0),
            &state,
            10.5,
            false,
            pal.ink_dim,
            Justify::Left,
            fonts,
        );
    }
    let selected = game.f4_stone as usize;
    spawn_text(
        commands,
        stage,
        808.0,
        470.0,
        Some(424.0),
        &format!("On the slate: {}", content::BENCH_STONES[selected]),
        12.0,
        true,
        pal.ink,
        Justify::Left,
        fonts,
    );
    let detail = if work.measured[selected] {
        let (true_size, true_align) = content::bench_stone_facts(selected);
        if crate::puzzles::bench_missed(
            selected,
            work.pred_size[selected],
            work.pred_align[selected],
        ) {
            match work.annotate[selected] {
                Some(cause) => format!(
                    "Measured {true_size} · {true_align}. Annotation: {}",
                    content::BENCH_CAUSES[selected][cause]
                ),
                None => format!(
                    "Measured {true_size} · {true_align} — a surprise, \
                     awaiting its annotation."
                ),
            }
        } else {
            format!("Measured {true_size} · {true_align} — the slate was true.")
        }
    } else {
        "Unmeasured: commit the slate, then drop the line.".to_string()
    };
    spawn_text(
        commands,
        stage,
        808.0,
        500.0,
        Some(424.0),
        &detail,
        12.0,
        false,
        pal.ink_dim,
        Justify::Left,
        fonts,
    );
    spawn_text(
        commands,
        stage,
        380.0,
        428.0,
        None,
        "SIZE",
        11.0,
        true,
        pal.ink_dim,
        Justify::Left,
        fonts,
    );
    spawn_text(
        commands,
        stage,
        436.0,
        458.0,
        Some(64.0),
        &work.pred_size[selected].map_or("—".to_string(), |v| v.to_string()),
        13.0,
        true,
        pal.ink,
        Justify::Left,
        fonts,
    );
    spawn_text(
        commands,
        stage,
        596.0,
        428.0,
        None,
        "ALIGN",
        11.0,
        true,
        pal.ink_dim,
        Justify::Left,
        fonts,
    );
    spawn_text(
        commands,
        stage,
        652.0,
        458.0,
        Some(64.0),
        &work.pred_align[selected].map_or("—".to_string(), |v| v.to_string()),
        13.0,
        true,
        pal.ink,
        Justify::Left,
        fonts,
    );
    spawn_button(
        commands,
        stage,
        geom::f4_size_down(),
        "−",
        pal,
        false,
        fonts,
    );
    spawn_button(commands, stage, geom::f4_size_up(), "+", pal, false, fonts);
    spawn_button(
        commands,
        stage,
        geom::f4_align_down(),
        "−",
        pal,
        false,
        fonts,
    );
    spawn_button(commands, stage, geom::f4_align_up(), "+", pal, false, fonts);
    spawn_button(
        commands,
        stage,
        geom::f4_drop_line(),
        "DROP THE LINE",
        pal,
        false,
        fonts,
    );
    spawn_button(
        commands,
        stage,
        geom::f4_annotate(),
        "ANNOTATE",
        pal,
        false,
        fonts,
    );
}

/// Chamber 2's panel: the five stones with their seatings,
/// and the wall's tally against the bench order's.
fn build_f4c2(commands: &mut Commands, game: &Game, pal: &Pal, fonts: &Fonts, stage: Entity) {
    let work = &game.expedition.floor4.chambers[1].work;
    for (index, (name, size, align)) in content::WALL_STONES.iter().enumerate() {
        let rect = geom::f4_seat_row(index);
        spawn_button(
            commands,
            stage,
            rect,
            &format!("{name} — {size} · {align}"),
            pal,
            work.wall_order.contains(&(index as u8)),
            fonts,
        );
        let state = match work.wall_order.iter().position(|s| *s as usize == index) {
            Some(position) => format!("stands {} in the wall", position + 1),
            None => "on the bench".to_string(),
        };
        spawn_text(
            commands,
            stage,
            rect.x + 4.0,
            rect.y + 34.0,
            Some(400.0),
            &state,
            10.5,
            false,
            pal.ink_dim,
            Justify::Left,
            fonts,
        );
    }
    let pairs: Vec<(u32, u32)> = content::WALL_STONES
        .iter()
        .map(|(_, size, align)| (*size, *align))
        .collect();
    let (bench_total, bench_voids) = crate::puzzles::wall_layout(&pairs);
    spawn_text(
        commands,
        stage,
        808.0,
        470.0,
        Some(424.0),
        &format!("Bench order: span {bench_total} · voids {bench_voids}"),
        12.0,
        false,
        pal.ink_dim,
        Justify::Left,
        fonts,
    );
    let yours = if work.wall_order.is_empty() {
        "Your wall: unbuilt".to_string()
    } else {
        let seated: Vec<(u32, u32)> = work
            .wall_order
            .iter()
            .map(|stone| pairs[*stone as usize])
            .collect();
        let (total, voids) = crate::puzzles::wall_layout(&seated);
        if work.wall_order.len() == pairs.len() && total == crate::puzzles::wall_minimum(&pairs) {
            format!("Your wall: span {total} · voids {voids} — the least span")
        } else {
            format!("Your wall: span {total} · voids {voids}")
        }
    };
    spawn_text(
        commands,
        stage,
        808.0,
        500.0,
        Some(424.0),
        &yours,
        12.0,
        true,
        pal.ink,
        Justify::Left,
        fonts,
    );
    spawn_button(
        commands,
        stage,
        geom::f4_wall_reset(),
        "CLEAR THE WALL",
        pal,
        false,
        fonts,
    );
}

/// Chamber 3's panel: the crests, their chosen cuts, and
/// the line's measured prices.
fn build_f4c3(commands: &mut Commands, game: &Game, pal: &Pal, fonts: &Fonts, stage: Entity) {
    let work = &game.expedition.floor4.chambers[2].work;
    for crest in 0..3usize {
        let row = geom::f4_crest_row(crest);
        spawn_button(
            commands,
            stage,
            row,
            content::CRESTS[crest],
            pal,
            false,
            fonts,
        );
        spawn_button(
            commands,
            stage,
            geom::f4_crest_prove(crest),
            if work.crest_proven[crest] {
                "MEASURED"
            } else {
                "MEASURE"
            },
            pal,
            false,
            fonts,
        );
        let state = match (work.crest_choices[crest], work.crest_proven[crest]) {
            (None, _) => "no cut chosen yet".to_string(),
            (Some(cut), false) => format!(
                "cut: {} — unmeasured",
                content::CREST_CANDIDATES[crest][cut]
            ),
            (Some(cut), true) => {
                let (size, align) = content::crest_candidate_facts(crest, cut);
                format!(
                    "cut: {} — the line reads size {size}, alignment {align}",
                    content::CREST_CANDIDATES[crest][cut]
                )
            }
        };
        spawn_text(
            commands,
            stage,
            row.x + 4.0,
            row.y + 34.0,
            Some(440.0),
            &state,
            10.5,
            false,
            pal.ink_dim,
            Justify::Left,
            fonts,
        );
    }
    spawn_text(
        commands,
        stage,
        808.0,
        470.0,
        Some(424.0),
        "Three crests, three cuts each. The line measures the cut you chose; \
         the stone is spent either way.",
        12.0,
        false,
        pal.ink_dim,
        Justify::Left,
        fonts,
    );
}

/// Chamber 4's panel: the treaty tray, the book's promises,
/// the line's readings, and the amendment steppers.
fn build_f4c4(commands: &mut Commands, game: &Game, pal: &Pal, fonts: &Fonts, stage: Entity) {
    let work = &game.expedition.floor4.chambers[3].work;
    for stone in 0..5usize {
        let (name, size, align) = content::TREATY_STONES[stone];
        let row = geom::f4_treaty_row(stone);
        spawn_button(
            commands,
            stage,
            row,
            &format!("{name} — {size} · {align}"),
            pal,
            false,
            fonts,
        );
        let state = if stone == 4 {
            "free-cut: under no treaty, promises nothing".to_string()
        } else if let Some(seat) = work.treaty_order.iter().position(|&s| s == stone as u8) {
            format!(
                "seated at seat {} — the book promises {}",
                seat + 1,
                content::TREATY_PROMISES[seat]
            )
        } else {
            "on the tray".to_string()
        };
        spawn_text(
            commands,
            stage,
            row.x + 4.0,
            row.y + 34.0,
            Some(400.0),
            &state,
            10.5,
            false,
            pal.ink_dim,
            Justify::Left,
            fonts,
        );
    }
    spawn_text(
        commands,
        stage,
        380.0,
        428.0,
        None,
        "THE BOOK'S FINAL PROMISE",
        11.0,
        true,
        pal.ink_dim,
        Justify::Left,
        fonts,
    );
    spawn_text(
        commands,
        stage,
        436.0,
        458.0,
        Some(64.0),
        &work.final_promise.to_string(),
        13.0,
        true,
        pal.ink,
        Justify::Left,
        fonts,
    );
    spawn_button(
        commands,
        stage,
        geom::f4_size_down(),
        "−",
        pal,
        false,
        fonts,
    );
    spawn_button(commands, stage, geom::f4_size_up(), "+", pal, false, fonts);
    spawn_button(
        commands,
        stage,
        geom::f4_treaty_prove(),
        "DROP THE LINE",
        pal,
        false,
        fonts,
    );
    spawn_button(
        commands,
        stage,
        geom::f4_treaty_reset(),
        "TAKE THE WALL DOWN",
        pal,
        false,
        fonts,
    );
    let line = if work.treaty_proven {
        let dims: Vec<(u32, u32)> = work
            .treaty_order
            .iter()
            .map(|&stone| {
                let (_, size, align) = content::TREATY_STONES[stone as usize];
                (size, align)
            })
            .collect();
        let offsets = crate::puzzles::c_offsets(&dims);
        format!(
            "The line has read the wall: seats at {}. The book's last promise \
             stands at {} — the line reads {}.",
            offsets
                .iter()
                .map(u32::to_string)
                .collect::<Vec<_>>()
                .join(", "),
            work.final_promise,
            offsets[3]
        )
    } else {
        "Four seats under treaty; the fifth stone owes nothing and proves \
         nothing. Seat the wall, drop the line, then amend the book where the \
         book was careless."
            .to_string()
    };
    spawn_text(
        commands,
        stage,
        808.0,
        470.0,
        Some(424.0),
        &line,
        12.0,
        false,
        pal.ink_dim,
        Justify::Left,
        fonts,
    );
}

fn build_floor3_chamber(
    commands: &mut Commands,
    game: &Game,
    pal: &Pal,
    fonts: &Fonts,
    stage: Entity,
    index: usize,
) {
    let meta = &content::GATEHOUSE_CHAMBERS[index];
    let room = match index {
        0 => "the Named Failures desk",
        1 => "the Conveyor",
        2 => "the Audit of Shouts",
        3 => "the Sealed Request",
        _ => "the Inspection",
    };
    build_menu_trigger(commands, game, pal, fonts, stage);
    build_room_base(
        commands,
        pal,
        fonts,
        stage,
        &format!("Chamber {} — {} · {}", index + 1, meta.name, room),
    );
    build_block(
        commands,
        pal,
        fonts,
        stage,
        geom::desk(),
        Color::srgb_u8(120, 130, 140),
        match index {
            0 => "THE NAMED DOORS",
            1 => "THE BELT",
            2 => "THE BOOTH",
            3 => "THE PRESS",
            _ => "THE GUIDELINES WALL",
        },
        "the demonstration",
    );
    let stone = geom::stone();
    spawn_box(
        commands,
        stage,
        stone,
        Some(Color::srgb_u8(140, 140, 148)),
        Some((2.0, pal.ink_dim)),
        0.0,
    );
    spawn_text_centered(
        commands,
        stage,
        stone.cx(),
        stone.y + 12.0,
        stone.w,
        "THE",
        11.0,
        true,
        pal.ink,
        fonts,
    );
    spawn_text_centered(
        commands,
        stage,
        stone.cx(),
        stone.y + 26.0,
        stone.w,
        "RULE",
        11.0,
        true,
        pal.ink,
        fonts,
    );
    build_panel_header(commands, pal, fonts, stage, meta.name, room);
    let progress = &game.expedition.floor3.chambers[index];
    build_slot(
        commands,
        pal,
        fonts,
        stage,
        progress.state,
        match index {
            0 => "a failure named, with its remedy",
            1 => "a chain that delivers the slate",
            2 => "a shout sorted by who can cause it",
            3 => "a request sealed in its order",
            _ => "a checklist answered line by line",
        },
        progress.facet,
    );
    if index == 0 {
        build_f3c1(commands, game, pal, fonts, stage);
    }
    if index == 1 {
        build_f3c2(commands, game, pal, fonts, stage);
    }
    if index == 2 {
        build_f3c3(commands, game, pal, fonts, stage);
    }
    if index == 3 {
        build_f3c4(commands, game, pal, fonts, stage);
    }
    if index == 4 {
        build_f3c5(commands, game, pal, fonts, stage);
    }
    let (active, caption) = match progress.state {
        ChamberState::Diagnosed => (true, "The seal wakes — press it to repair."),
        ChamberState::Repaired => (false, "Repaired. This chamber's square fills."),
        ChamberState::Unworked => (false, "The seal sleeps until the proof is complete."),
    };
    build_seal(commands, game, pal, fonts, stage, active, caption);
    build_status_line(commands, game, pal, fonts, stage);
}

/// Floor 3 C1 — the Named Failures desk: the charter, the four
/// reports on the wall, and a pair button under each that cycles
/// the five pairs.
fn build_f3c1(commands: &mut Commands, game: &Game, pal: &Pal, fonts: &Fonts, stage: Entity) {
    let work = &game.expedition.floor3.chambers[0].work;
    spawn_button(
        commands,
        stage,
        geom::f2_watch(),
        if work.watched {
            "Read the charter again"
        } else {
            "Read the desk's charter"
        },
        pal,
        work.watched,
        fonts,
    );
    if !work.watched {
        spawn_text(
            commands,
            stage,
            808.0,
            196.0,
            Some(424.0),
            "The desk's charter hangs over the bins. Read it before \
             sorting — the sort is judged against it.",
            12.0,
            false,
            pal.ink_dim,
            Justify::Left,
            fonts,
        );
        return;
    }
    spawn_text(
        commands,
        stage,
        808.0,
        196.0,
        Some(424.0),
        content::FAILURE_CHARTER,
        12.0,
        false,
        pal.ink_dim,
        Justify::Left,
        fonts,
    );
    for (report, entry) in content::FAILURE_REPORTS.iter().enumerate() {
        let rect = geom::f3_pair(report);
        spawn_text(
            commands,
            stage,
            380.0,
            rect.y - 20.0,
            Some(360.0),
            entry.text,
            12.0,
            false,
            pal.ink,
            Justify::Left,
            fonts,
        );
        let label = match work.pair_choices[report] {
            Some(pair) => {
                let (kind, _) = content::FAILURE_PAIRS[pair];
                format!("File under: {kind}")
            }
            None => "File under: — unsorted —".to_string(),
        };
        spawn_button(commands, stage, rect, &label, pal, false, fonts);
        if let Some(pair) = work.pair_choices[report] {
            let (_, remedy) = content::FAILURE_PAIRS[pair];
            spawn_text(
                commands,
                stage,
                380.0,
                rect.y + 38.0,
                Some(360.0),
                remedy,
                11.5,
                false,
                if pair == 4 { pal.bad } else { pal.ink_dim },
                Justify::Left,
                fonts,
            );
        }
    }
}

/// Floor 3 C2 — the Conveyor: the belt as it lies, the desk's
/// slate, the three station buttons, and what the current
/// setting would deliver.
fn build_f3c2(commands: &mut Commands, game: &Game, pal: &Pal, fonts: &Fonts, stage: Entity) {
    let work = &game.expedition.floor3.chambers[1].work;
    spawn_button(
        commands,
        stage,
        geom::f2_watch(),
        if work.watched {
            "Read the charter again"
        } else {
            "Read the belt's charter"
        },
        pal,
        work.watched,
        fonts,
    );
    if !work.watched {
        spawn_text(
            commands,
            stage,
            808.0,
            196.0,
            Some(424.0),
            "The belt's charter hangs by the gate. Read it before \
             setting the stations — the desk runs your chain itself.",
            12.0,
            false,
            pal.ink_dim,
            Justify::Left,
            fonts,
        );
        return;
    }
    spawn_text(
        commands,
        stage,
        808.0,
        196.0,
        Some(424.0),
        content::CONVEYOR_CHARTER,
        12.0,
        false,
        pal.ink_dim,
        Justify::Left,
        fonts,
    );
    let belt: Vec<&str> = content::CONVEYOR_BELT
        .iter()
        .map(|item| item.name())
        .collect();
    spawn_text(
        commands,
        stage,
        380.0,
        84.0,
        Some(360.0),
        &format!("On the belt: {}", belt.join(" · ")),
        12.5,
        false,
        pal.ink,
        Justify::Left,
        fonts,
    );
    spawn_text(
        commands,
        stage,
        380.0,
        110.0,
        Some(360.0),
        &format!("The slate: {}", content::CONVEYOR_REQUIRED.join(" · ")),
        12.5,
        true,
        pal.ink,
        Justify::Left,
        fonts,
    );
    let stations: [(&str, Option<usize>, &[&str; 3]); 3] = [
        (
            "The portioner",
            work.portion_choice,
            &content::PORTION_OPTIONS,
        ),
        ("The joiner", work.dedup_choice, &content::DEDUP_OPTIONS),
        ("The gate", work.halt_choice, &content::HALT_OPTIONS),
    ];
    for (slot, (name, choice, options)) in stations.iter().enumerate() {
        let rect = geom::f3_station(slot);
        spawn_text(
            commands,
            stage,
            380.0,
            rect.y - 22.0,
            Some(360.0),
            name,
            12.0,
            true,
            pal.ink_dim,
            Justify::Left,
            fonts,
        );
        let label = match choice {
            Some(choice) => options[*choice].to_string(),
            None => "— unset —".to_string(),
        };
        spawn_button(commands, stage, rect, &label, pal, false, fonts);
    }
    if let (Some(portion), Some(dedup), Some(halt)) =
        (work.portion_choice, work.dedup_choice, work.halt_choice)
    {
        let (out, fused) = puzzles::conveyor_run(portion, dedup, halt);
        spawn_text(
            commands,
            stage,
            380.0,
            420.0,
            Some(360.0),
            &format!(
                "This setting delivers: {}{}",
                out.join(" · "),
                if fused {
                    " — and stays silent past its end"
                } else {
                    ""
                }
            ),
            12.5,
            false,
            pal.ink,
            Justify::Left,
            fonts,
        );
    }
}

/// Floor 3 C5 — the Inspection: the Guidelines wall in the
/// panel, the Hoard's five lines with their verdict buttons,
/// the reason and the stamp, and the amendment rite's side
/// desk in the panel.
fn build_f3c5(commands: &mut Commands, game: &Game, pal: &Pal, fonts: &Fonts, stage: Entity) {
    let work = &game.expedition.floor3.chambers[4].work;
    spawn_button(
        commands,
        stage,
        geom::f2_watch(),
        if work.watched {
            "Read the wall again"
        } else {
            "Read the Guidelines wall"
        },
        pal,
        work.watched,
        fonts,
    );
    if !work.watched {
        spawn_text(
            commands,
            stage,
            808.0,
            196.0,
            Some(424.0),
            "The Guidelines wall covers the panel, and the Hoard from \
             the first floor stands open under it. Read the wall \
             before answering its lines.",
            12.0,
            false,
            pal.ink_dim,
            Justify::Left,
            fonts,
        );
        return;
    }
    spawn_text(
        commands,
        stage,
        808.0,
        196.0,
        Some(424.0),
        content::INSPECTION_CHARTER,
        12.0,
        false,
        pal.ink_dim,
        Justify::Left,
        fonts,
    );
    for (item, entry) in content::INSPECTION_ITEMS.iter().enumerate() {
        let rect = geom::f3_check(item);
        spawn_text(
            commands,
            stage,
            380.0,
            rect.y - 20.0,
            Some(360.0),
            entry.line,
            12.0,
            false,
            pal.ink,
            Justify::Left,
            fonts,
        );
        let label = match work.checklist_choices[item] {
            Some(verdict) => content::INSPECTION_VERDICTS[verdict].to_string(),
            None => "— unanswered —".to_string(),
        };
        spawn_button(commands, stage, rect, &label, pal, false, fonts);
    }
    spawn_text(
        commands,
        stage,
        380.0,
        478.0,
        Some(360.0),
        "The set-aside line's reason:",
        12.0,
        true,
        pal.ink_dim,
        Justify::Left,
        fonts,
    );
    let reason_label = match work.na_reason {
        Some(reason) => content::NA_REASONS[reason].to_string(),
        None => "— unnamed —".to_string(),
    };
    spawn_button(
        commands,
        stage,
        geom::f3_na_reason(),
        &reason_label,
        pal,
        false,
        fonts,
    );
    spawn_text(
        commands,
        stage,
        380.0,
        540.0,
        Some(360.0),
        "The release's stamp:",
        12.0,
        true,
        pal.ink_dim,
        Justify::Left,
        fonts,
    );
    let stamp_label = match work.msrv_choice {
        Some(choice) => content::MSRV_CANDIDATES[choice].to_string(),
        None => "— unstamped —".to_string(),
    };
    spawn_button(
        commands,
        stage,
        geom::f3_msrv(),
        &stamp_label,
        pal,
        false,
        fonts,
    );
    // The side desk: the amendment and its rite.
    spawn_text(
        commands,
        stage,
        808.0,
        545.0,
        Some(424.0),
        "THE SIDE DESK — AN AMENDMENT",
        12.0,
        true,
        pal.ink_dim,
        Justify::Left,
        fonts,
    );
    spawn_text(
        commands,
        stage,
        808.0,
        569.0,
        Some(424.0),
        content::AMENDMENT_TEXT,
        12.0,
        false,
        pal.ink,
        Justify::Left,
        fonts,
    );
    let rite_label = if work.rite_stage >= 3 {
        "The rite stands complete".to_string()
    } else {
        format!("Rite: {}", content::RITE_STAGES[work.rite_stage as usize])
    };
    spawn_button(
        commands,
        stage,
        geom::f3_rite_field(),
        &rite_label,
        pal,
        work.rite_stage >= 3,
        fonts,
    );
}

/// Chamber 5's panel: the two hollow stones with their
/// fillings, tags, and current readings, and the blank stone
/// with its cells, its use, and the referee's count.
fn build_f4c5(commands: &mut Commands, game: &Game, pal: &Pal, fonts: &Fonts, stage: Entity) {
    let work = &game.expedition.floor4.chambers[4].work;
    for stone in 0..2usize {
        let (name, number, ratio) = content::HOLLOW_STONES[stone];
        let fill_row = geom::f4_fill_btn(stone);
        spawn_text(
            commands,
            stage,
            380.0,
            fill_row.y - 20.0,
            Some(360.0),
            name,
            11.5,
            true,
            pal.ink,
            Justify::Left,
            fonts,
        );
        let filling_label = match work.fillings[stone] {
            1 => format!("FILLING: the number {number}"),
            2 => format!("FILLING: the ratio {}", crate::game::ratio_text(ratio)),
            _ => "FILLING: empty".to_string(),
        };
        spawn_button(commands, stage, fill_row, &filling_label, pal, false, fonts);
        let tag_label = match work.tags[stone] {
            1 => "TAG (in his head): number",
            2 => "TAG (in his head): ratio",
            _ => "TAG (in his head): —",
        };
        spawn_button(
            commands,
            stage,
            geom::f4_tag_btn(stone),
            tag_label,
            pal,
            false,
            fonts,
        );
        spawn_button(
            commands,
            stage,
            geom::f4_read_btn(stone),
            "READ AS TAGGED",
            pal,
            false,
            fonts,
        );
        let reading = match crate::puzzles::hollow_bits(work.fillings[stone], number, ratio) {
            None => "the cavity is empty".to_string(),
            Some(bits) => match work.tags[stone] {
                1 => format!("as tagged, it answers {bits}"),
                2 => format!(
                    "as tagged, it answers {}",
                    crate::game::ratio_text(crate::puzzles::hollow_as_ratio(bits))
                ),
                _ => "untagged: no reading is claimed".to_string(),
            },
        };
        spawn_text(
            commands,
            stage,
            566.0,
            geom::f4_read_btn(stone).y + 6.0,
            Some(200.0),
            &reading,
            11.0,
            false,
            pal.ink_dim,
            Justify::Left,
            fonts,
        );
    }
    spawn_text(
        commands,
        stage,
        380.0,
        392.0,
        None,
        "THE BLANK STONE",
        11.0,
        true,
        pal.ink_dim,
        Justify::Left,
        fonts,
    );
    for cell in 0..4usize {
        let label = if work.blank_cells[cell] {
            "FILLED"
        } else {
            "empty"
        };
        spawn_button(
            commands,
            stage,
            geom::f4_cell(cell),
            label,
            pal,
            false,
            fonts,
        );
    }
    spawn_button(
        commands,
        stage,
        geom::f4_use_blank(),
        "USE THE BLANK",
        pal,
        false,
        fonts,
    );
    let blank_line = if work.blank_used {
        "The blank stands used, whole.".to_string()
    } else {
        format!(
            "The referee watches: {} catches on the record. A use on a \
             part-filled blank is caught, every time.",
            work.referee_catches
        )
    };
    spawn_text(
        commands,
        stage,
        808.0,
        470.0,
        Some(424.0),
        &blank_line,
        12.0,
        false,
        pal.ink_dim,
        Justify::Left,
        fonts,
    );
}

/// The Crooked Foundation's room: the dimension book and the
/// re-survey, the two re-cuts under the line, and the strike.
fn build_floor4_foe(commands: &mut Commands, game: &Game, pal: &Pal, fonts: &Fonts, stage: Entity) {
    build_menu_trigger(commands, game, pal, fonts, stage);
    build_room_base(
        commands,
        pal,
        fonts,
        stage,
        "The Crooked Foundation — the master foundation",
    );
    build_block(
        commands,
        pal,
        fonts,
        stage,
        geom::desk(),
        Color::srgb_u8(120, 130, 140),
        "THE FOUNDATION",
        "laid from a celebrated survey",
    );
    let stone = geom::stone();
    spawn_box(
        commands,
        stage,
        stone,
        Some(pal.card),
        Some((2.0, pal.edge)),
        0.0,
    );
    spawn_text(
        commands,
        stage,
        stone.x + 10.0,
        stone.y + 8.0,
        Some(stone.w - 20.0),
        "THE RULE",
        12.0,
        true,
        pal.ink,
        Justify::Left,
        fonts,
    );
    spawn_text(
        commands,
        stage,
        stone.x + 10.0,
        stone.y + 30.0,
        Some(stone.w - 20.0),
        "The line outranks the book.",
        11.0,
        false,
        pal.ink_dim,
        Justify::Left,
        fonts,
    );
    let foe = &game.expedition.floor4.foe;
    if !foe.book_taken {
        spawn_button(
            commands,
            stage,
            geom::f4_book_take(),
            "Take down the dimension book",
            pal,
            false,
            fonts,
        );
        spawn_text(
            commands,
            stage,
            380.0,
            180.0,
            Some(360.0),
            "The dimension book hangs in its frame, beautiful and \
             unaudited against the ground. The re-survey begins with \
             the book in hand — no strike, no re-cut, until the line \
             has dropped on every stone it names.",
            12.0,
            false,
            pal.ink,
            Justify::Left,
            fonts,
        );
        return;
    }
    for (entry, (name, figure)) in content::DIMENSION_BOOK.iter().enumerate() {
        let row = geom::f4_measure_btn(entry);
        spawn_text(
            commands,
            stage,
            380.0,
            row.y - 20.0,
            Some(360.0),
            &format!("{name} — the book says {figure}"),
            11.5,
            false,
            pal.ink,
            Justify::Left,
            fonts,
        );
        let measured = foe.measured[entry];
        let measure_label = if measured {
            format!("MEASURED: {}", content::dimension_book_true(entry))
        } else {
            "DROP THE LINE".to_string()
        };
        spawn_button(commands, stage, row, &measure_label, pal, false, fonts);
        if measured && crate::puzzles::book_disagrees(entry) {
            let exhibit_label = if foe.exhibited[entry] {
                "EXHIBITED"
            } else {
                "EXHIBIT"
            };
            spawn_button(
                commands,
                stage,
                geom::f4_exhibit_btn(entry),
                exhibit_label,
                pal,
                false,
                fonts,
            );
        } else if measured {
            spawn_text(
                commands,
                stage,
                566.0,
                row.y + 6.0,
                Some(180.0),
                "the book is honest here",
                10.5,
                false,
                pal.ink_dim,
                Justify::Left,
                fonts,
            );
        }
    }
    spawn_text(
        commands,
        stage,
        56.0,
        74.0,
        None,
        "THE FOREIGN SET",
        11.0,
        true,
        pal.ink_dim,
        Justify::Left,
        fonts,
    );
    for stone_index in 0..content::RECUT_FOREIGN.len() {
        let (name, size, align) = content::RECUT_FOREIGN[stone_index];
        let row = geom::f4_foreign_row(stone_index);
        spawn_button(
            commands,
            stage,
            row,
            &format!("{name} — {size} · {align}"),
            pal,
            false,
            fonts,
        );
        let state = if let Some(seat) = foe
            .foreign_order
            .iter()
            .position(|&seated| seated == stone_index as u8)
        {
            format!("seated at seat {}", seat + 1)
        } else {
            format!(
                "on the tray — its stencil claims {}",
                content::RECUT_FOREIGN_STENCIL[stone_index]
            )
        };
        spawn_text(
            commands,
            stage,
            row.x + 4.0,
            row.y + 34.0,
            Some(360.0),
            &state,
            10.5,
            false,
            pal.ink_dim,
            Justify::Left,
            fonts,
        );
    }
    spawn_button(
        commands,
        stage,
        geom::f4_foreign_prove(),
        "DROP THE LINE",
        pal,
        false,
        fonts,
    );
    spawn_button(
        commands,
        stage,
        geom::f4_foreign_reset(),
        "TAKE DOWN",
        pal,
        false,
        fonts,
    );
    let pairs: Vec<(u32, u32)> = content::RECUT_FREE
        .iter()
        .map(|(_, size, align)| (*size, *align))
        .collect();
    let budget = crate::puzzles::wall_minimum(&pairs);
    spawn_text(
        commands,
        stage,
        380.0,
        394.0,
        None,
        &format!("THE FREE SET — THE BUDGET IS {budget}"),
        11.0,
        true,
        pal.ink_dim,
        Justify::Left,
        fonts,
    );
    for stone_index in 0..content::RECUT_FREE.len() {
        let (name, size, align) = content::RECUT_FREE[stone_index];
        let row = geom::f4_free_row(stone_index);
        spawn_button(
            commands,
            stage,
            row,
            &format!("{name} — {size} · {align}"),
            pal,
            false,
            fonts,
        );
        let state = if let Some(seat) = foe
            .free_order
            .iter()
            .position(|&seated| seated == stone_index as u8)
        {
            format!("seated at seat {}", seat + 1)
        } else {
            "on the tray".to_string()
        };
        spawn_text(
            commands,
            stage,
            row.x + 4.0,
            row.y + 32.0,
            Some(300.0),
            &state,
            10.5,
            false,
            pal.ink_dim,
            Justify::Left,
            fonts,
        );
    }
    spawn_button(
        commands,
        stage,
        geom::f4_free_prove(),
        "DROP THE LINE",
        pal,
        false,
        fonts,
    );
    spawn_button(
        commands,
        stage,
        geom::f4_free_reset(),
        "TAKE DOWN",
        pal,
        false,
        fonts,
    );
    let measured = foe.measured.iter().filter(|done| **done).count();
    let exhibited = (0..content::DIMENSION_BOOK.len())
        .filter(|&entry| crate::puzzles::book_disagrees(entry) && foe.exhibited[entry])
        .count();
    let survey_line = format!(
        "The re-survey: {measured} of 5 measured at the stone; \
         {exhibited} of 3 false entries exhibited."
    );
    spawn_text(
        commands,
        stage,
        56.0,
        420.0,
        Some(300.0),
        &survey_line,
        11.5,
        false,
        pal.ink,
        Justify::Left,
        fonts,
    );
    let gate_line = if foe.gate_passed {
        "The gate stands: the line has verified both sets of the re-cut."
    } else if foe.foreign_proven {
        "The foreign set stands verified; the free set still owes the line its budget."
    } else if foe.free_proven {
        "The free set stands at its budget; the foreign set still owes the line its spec."
    } else {
        "The gate sleeps until the line verifies both sets of the re-cut."
    };
    spawn_text(
        commands,
        stage,
        56.0,
        480.0,
        Some(300.0),
        gate_line,
        11.5,
        false,
        pal.ink_dim,
        Justify::Left,
        fonts,
    );
}
/// The Gatehouse Release's room: the great door, the slate and
/// its verdicts, the stamp, the rite, the three lanterns, and
/// the seal.
fn build_floor3_foe(commands: &mut Commands, game: &Game, pal: &Pal, fonts: &Fonts, stage: Entity) {
    build_menu_trigger(commands, game, pal, fonts, stage);
    build_room_base(
        commands,
        pal,
        fonts,
        stage,
        "The Gatehouse Release — the great door",
    );
    build_block(
        commands,
        pal,
        fonts,
        stage,
        geom::desk(),
        Color::srgb_u8(120, 130, 140),
        "THE RELEASE",
        "a lantern already burning",
    );
    let stone = geom::stone();
    spawn_box(
        commands,
        stage,
        stone,
        Some(Color::srgb_u8(140, 140, 148)),
        Some((2.0, pal.ink_dim)),
        0.0,
    );
    spawn_text_centered(
        commands,
        stage,
        stone.cx(),
        stone.y + 12.0,
        stone.w,
        "THE",
        11.0,
        true,
        pal.ink,
        fonts,
    );
    spawn_text_centered(
        commands,
        stage,
        stone.cx(),
        stone.y + 26.0,
        stone.w,
        "RULE",
        11.0,
        true,
        pal.ink,
        fonts,
    );
    let foe = &game.expedition.floor3.foe;
    if !foe.slate_taken {
        spawn_button(
            commands,
            stage,
            geom::f3_slate_take(),
            "Take up the log-slate",
            pal,
            false,
            fonts,
        );
        spawn_text(
            commands,
            stage,
            380.0,
            180.0,
            Some(360.0),
            "The slate lies on the desk, claiming three passes run. \
             The lantern over the door burns green and steady, and \
             has not waited for you.",
            12.0,
            false,
            pal.ink_dim,
            Justify::Left,
            fonts,
        );
    } else {
        for (entry, log) in content::LOG_SLATE.iter().enumerate() {
            let rect = geom::f3_slate_entry(entry);
            spawn_text(
                commands,
                stage,
                380.0,
                rect.y - 22.0,
                Some(360.0),
                log.text,
                11.5,
                false,
                pal.ink,
                Justify::Left,
                fonts,
            );
            let label = match foe.slate_choices[entry] {
                Some(0) => "It ran",
                Some(_) => "It never ran",
                None => "— unjudged —",
            };
            spawn_button(commands, stage, rect, label, pal, false, fonts);
        }
        if !foe.slate_done {
            spawn_button(
                commands,
                stage,
                geom::f3_reconcile(),
                "Reconcile the slate",
                pal,
                false,
                fonts,
            );
        }
        spawn_text(
            commands,
            stage,
            56.0,
            240.0,
            Some(300.0),
            "The release's stamp:",
            12.0,
            true,
            pal.ink_dim,
            Justify::Left,
            fonts,
        );
        let stamp_label = match foe.stamp_choice {
            Some(choice) => content::MSRV_CANDIDATES[choice].to_string(),
            None => "— unstamped —".to_string(),
        };
        spawn_button(
            commands,
            stage,
            geom::f3_stamp(),
            &stamp_label,
            pal,
            false,
            fonts,
        );
        spawn_text(
            commands,
            stage,
            56.0,
            322.0,
            Some(300.0),
            "The amendment, at the door's side desk:",
            12.0,
            true,
            pal.ink_dim,
            Justify::Left,
            fonts,
        );
        let rite_label = if foe.rite_stage >= 3 {
            "The rite stands complete".to_string()
        } else {
            format!("Rite: {}", content::RITE_STAGES[foe.rite_stage as usize])
        };
        spawn_button(
            commands,
            stage,
            geom::f3_rite_field(),
            &rite_label,
            pal,
            foe.rite_stage >= 3,
            fonts,
        );
        spawn_text(
            commands,
            stage,
            56.0,
            404.0,
            Some(300.0),
            "The lanterns — lit by doing on the draft as it stands; \
             any edit douses all three:",
            12.0,
            true,
            pal.ink_dim,
            Justify::Left,
            fonts,
        );
        spawn_button(
            commands,
            stage,
            geom::f3_lantern(0),
            if foe.lanterns[0] {
                "Format · LIT"
            } else {
                "Format lantern"
            },
            pal,
            foe.lanterns[0],
            fonts,
        );
        spawn_button(
            commands,
            stage,
            geom::f3_lantern(1),
            if foe.lanterns[1] {
                "Lint · LIT"
            } else {
                "Lint lantern"
            },
            pal,
            foe.lanterns[1],
            fonts,
        );
        spawn_text(
            commands,
            stage,
            56.0,
            470.0,
            Some(300.0),
            &format!(
                "Tests lantern: {} — write the Release in the editor \
                 and run its gate.",
                if foe.lanterns[2] { "LIT" } else { "unlit" }
            ),
            12.0,
            false,
            pal.ink,
            Justify::Left,
            fonts,
        );
    }
    // The panel: the proof, line by line.
    spawn_box(
        commands,
        stage,
        rects::PANEL,
        Some(pal.panel),
        Some((2.0, pal.edge)),
        0.0,
    );
    spawn_text(
        commands,
        stage,
        808.0,
        84.0,
        None,
        "The Gatehouse Release",
        19.0,
        true,
        pal.ink,
        Justify::Left,
        fonts,
    );
    spawn_text(
        commands,
        stage,
        808.0,
        112.0,
        Some(424.0),
        "FOE of Floor 3 — failure class #5: the Lantern That Lights Itself",
        12.5,
        false,
        pal.ink_dim,
        Justify::Left,
        fonts,
    );
    let mark = |done: bool| if done { "■" } else { "○" };
    let lines = [
        format!("{} The slate reconciled", mark(foe.slate_done)),
        format!(
            "{} The stamp reads the oldest road",
            mark(puzzles::msrv_ok(foe.stamp_choice))
        ),
        format!("{} The amendment rite entered", mark(foe.rite_stage >= 3)),
        format!(
            "{} Lanterns: format {} · lint {} · tests {}",
            mark(foe.lanterns.iter().all(|lit| *lit)),
            if foe.lanterns[0] { "lit" } else { "dark" },
            if foe.lanterns[1] { "lit" } else { "dark" },
            if foe.lanterns[2] { "lit" } else { "dark" },
        ),
        format!("{} The third gate passed", mark(foe.gate_passed)),
    ];
    let mut y = 176.0;
    for line in lines {
        spawn_text(
            commands,
            stage,
            808.0,
            y,
            Some(424.0),
            &line,
            12.5,
            false,
            pal.ink,
            Justify::Left,
            fonts,
        );
        y += 26.0;
    }
    if foe.state == FoeState::Fallen {
        spawn_text(
            commands,
            stage,
            808.0,
            y + 12.0,
            Some(424.0),
            &format!(
                "FALLEN — {} · The Lantern Stone is in the codex; the \
                 Gatehouse Key, in the pack.",
                foe.fallen_date.clone().unwrap_or_default()
            ),
            12.5,
            true,
            pal.good,
            Justify::Left,
            fonts,
        );
    }
    let (active, caption) = match foe.state {
        FoeState::Fallen => (false, "The Release has left by the great door."),
        _ if game.expedition.floor3_foe_proof_complete() && foe.gate_passed => {
            (true, "The seal wakes — press it to strike.")
        }
        _ => (
            false,
            "The seal sleeps until the proof and the gate both stand.",
        ),
    };
    build_seal(commands, game, pal, fonts, stage, active, caption);
    build_status_line(commands, game, pal, fonts, stage);
}

fn build_floor2_chamber(
    commands: &mut Commands,
    game: &Game,
    pal: &Pal,
    fonts: &Fonts,
    stage: Entity,
    index: usize,
) {
    let meta = &content::MENAGERIE_CHAMBERS[index];
    build_menu_trigger(commands, game, pal, fonts, stage);
    build_room_base(
        commands,
        pal,
        fonts,
        stage,
        &format!("Chamber {} — {} · {}", index + 1, meta.name, meta.room),
    );
    build_block(
        commands,
        pal,
        fonts,
        stage,
        geom::desk(),
        Color::srgb_u8(166, 124, 58),
        match index {
            1 => "THE STABLE",
            2 => "THE KENNELS",
            3 => "THE REGISTRY",
            4 => "FOREIGN MARKS",
            _ => "THE FORGE",
        },
        "the demonstration",
    );
    let stone = geom::stone();
    spawn_box(
        commands,
        stage,
        stone,
        Some(Color::srgb_u8(140, 140, 148)),
        Some((2.0, pal.ink_dim)),
        0.0,
    );
    spawn_text_centered(
        commands,
        stage,
        stone.cx(),
        stone.y + 12.0,
        stone.w,
        "THE",
        11.0,
        true,
        pal.ink,
        fonts,
    );
    spawn_text_centered(
        commands,
        stage,
        stone.cx(),
        stone.y + 26.0,
        stone.w,
        "RULE",
        11.0,
        true,
        pal.ink,
        fonts,
    );
    build_panel_header(commands, pal, fonts, stage, meta.name, meta.room);
    let progress = &game.expedition.floor2.chambers[index];
    build_slot(
        commands,
        pal,
        fonts,
        stage,
        progress.state,
        meta.slot_wants,
        progress.facet,
    );
    if index == 0 {
        build_f2c1(commands, game, pal, fonts, stage);
    }
    if index == 1 {
        build_f2c2(commands, game, pal, fonts, stage);
    }
    if index == 2 {
        build_f2c3(commands, game, pal, fonts, stage);
    }
    if index == 3 {
        build_f2c4(commands, game, pal, fonts, stage);
    }
    if index == 4 {
        build_f2c5(commands, game, pal, fonts, stage);
    }
    let (active, caption) = match progress.state {
        ChamberState::Diagnosed => (true, "The seal wakes — press it to repair."),
        ChamberState::Repaired => (false, "Repaired. This chamber's square fills."),
        ChamberState::Unworked => (false, "The seal sleeps until the proof is complete."),
    };
    build_seal(commands, game, pal, fonts, stage, active, caption);
    build_status_line(commands, game, pal, fonts, stage);
}

/// Floor 2 C1 — the Anvil Call: two performances to study, a blind
/// run to name by behaviour, and the charter candidates to strike.
fn build_f2c1(commands: &mut Commands, game: &Game, pal: &Pal, fonts: &Fonts, stage: Entity) {
    let work = &game.expedition.floor2.chambers[0].work;
    spawn_button(
        commands,
        stage,
        geom::f2_watch(),
        if work.watched {
            "Watch again"
        } else {
            "Watch the performances"
        },
        pal,
        work.watched,
        fonts,
    );
    if !work.watched {
        spawn_text(
            commands,
            stage,
            808.0,
            196.0,
            Some(424.0),
            "Two beasts have learned the Anvil Call at this forge. Watch them \
             perform — then the screen comes down, and the call is sounded \
             once more, unlabelled.",
            12.0,
            false,
            pal.ink_dim,
            Justify::Left,
            fonts,
        );
        return;
    }
    for (row, performer) in content::TRICK_PERFORMERS.iter().enumerate() {
        let beast = &content::BEASTS[performer.beast];
        spawn_text(
            commands,
            stage,
            808.0,
            196.0 + row as f32 * 44.0,
            Some(424.0),
            &format!("{} {}", beast.name, performer.performance),
            12.0,
            false,
            pal.ink,
            Justify::Left,
            fonts,
        );
    }
    spawn_text(
        commands,
        stage,
        808.0,
        284.0,
        Some(424.0),
        "Behind the screen, the call is sounded once more:",
        12.0,
        false,
        pal.ink_dim,
        Justify::Left,
        fonts,
    );
    spawn_text(
        commands,
        stage,
        808.0,
        300.0,
        Some(424.0),
        &format!("A beast {}", content::BLIND_RUN_PERFORMANCE),
        12.0,
        false,
        pal.ink,
        Justify::Left,
        fonts,
    );
    spawn_text(
        commands,
        stage,
        808.0,
        364.0,
        Some(424.0),
        "Strike the sigil that charters the call:",
        12.0,
        false,
        pal.ink_dim,
        Justify::Left,
        fonts,
    );
    for (choice, sigil) in content::CHARTER_CANDIDATES.iter().enumerate() {
        spawn_button(
            commands,
            stage,
            geom::f2_charter(choice),
            sigil,
            pal,
            work.charter_choice == Some(choice),
            fonts,
        );
    }
    spawn_text(
        commands,
        stage,
        808.0,
        428.0,
        Some(424.0),
        "Name the body that ran behind the screen:",
        12.0,
        false,
        pal.ink_dim,
        Justify::Left,
        fonts,
    );
    for (choice, performer) in content::TRICK_PERFORMERS.iter().enumerate() {
        spawn_button(
            commands,
            stage,
            geom::f2_run(choice),
            content::BEASTS[performer.beast].name,
            pal,
            work.run_choice == Some(choice),
            fonts,
        );
    }
}

/// Floor 2 C2 — the Generic Stable: three services, each with its
/// posted work and a row of sigil toggles for its bound. A toggle
/// stands pressed while its sigil is in the bound.
fn build_f2c2(commands: &mut Commands, game: &Game, pal: &Pal, fonts: &Fonts, stage: Entity) {
    let work = &game.expedition.floor2.chambers[1].work;
    for (service, stable) in content::STABLE_SERVICES.iter().enumerate() {
        let y = 196.0 + service as f32 * 84.0;
        spawn_text(
            commands,
            stage,
            808.0,
            y,
            Some(424.0),
            stable.name,
            13.0,
            true,
            pal.ink,
            Justify::Left,
            fonts,
        );
        spawn_text(
            commands,
            stage,
            808.0,
            y + 16.0,
            Some(424.0),
            stable.work,
            12.0,
            false,
            pal.ink_dim,
            Justify::Left,
            fonts,
        );
        let mask = work
            .bound_masks
            .get(service)
            .copied()
            .unwrap_or(content::POSTED_BOUND);
        for (bit, sigil) in content::STABLE_SIGILS.iter().enumerate() {
            spawn_button(
                commands,
                stage,
                geom::f2_bound(service, bit),
                sigil,
                pal,
                mask & (1 << bit) != 0,
                fonts,
            );
        }
    }
    spawn_text(
        commands,
        stage,
        808.0,
        452.0,
        Some(424.0),
        "The stable's posted bound demands every sigil of every beast. \
         Loosen it, service by service — a sigil the work never asks for \
         is refused by the Sigilwright, with the reason shown.",
        12.0,
        false,
        pal.ink_dim,
        Justify::Left,
        fonts,
    );
}

/// Floor 2 C3 — the Two Kennels: the delivery records of both
/// houses, then the finding — the contorted errand, and the kennel
/// from which it runs true.
fn build_f2c3(commands: &mut Commands, game: &Game, pal: &Pal, fonts: &Fonts, stage: Entity) {
    let work = &game.expedition.floor2.chambers[2].work;
    if !work.ran_deliveries {
        spawn_button(
            commands,
            stage,
            geom::f2_run_deliveries(),
            "Run the deliveries",
            pal,
            false,
            fonts,
        );
        spawn_text(
            commands,
            stage,
            808.0,
            196.0,
            Some(424.0),
            "One courier service, two houses. At the Hearth Kennel the \
             kennel chooses the kind; at the Open Kennel the customer \
             does. Run the same three errands from both, and read the \
             records.",
            12.0,
            false,
            pal.ink_dim,
            Justify::Left,
            fonts,
        );
        return;
    }
    for (kennel, house) in content::KENNELS.iter().enumerate() {
        let y = 196.0 + kennel as f32 * 134.0;
        spawn_text(
            commands,
            stage,
            808.0,
            y,
            Some(424.0),
            house.name,
            13.0,
            true,
            pal.ink,
            Justify::Left,
            fonts,
        );
        spawn_text(
            commands,
            stage,
            808.0,
            y + 16.0,
            Some(424.0),
            house.rule,
            12.0,
            false,
            pal.ink_dim,
            Justify::Left,
            fonts,
        );
        for (errand, run) in content::DELIVERIES[kennel].iter().enumerate() {
            spawn_text(
                commands,
                stage,
                808.0,
                y + 38.0 + errand as f32 * 28.0,
                Some(424.0),
                &format!("{} — {}", content::ERRANDS[errand].name, run.text),
                12.0,
                false,
                pal.ink,
                Justify::Left,
                fonts,
            );
        }
    }
    spawn_text(
        commands,
        stage,
        808.0,
        460.0,
        Some(424.0),
        "Name the errand that ran contorted at the Hearth Kennel:",
        12.0,
        false,
        pal.ink_dim,
        Justify::Left,
        fonts,
    );
    for (errand, errand_meta) in content::ERRANDS.iter().enumerate() {
        spawn_button(
            commands,
            stage,
            geom::f2_errand(errand),
            errand_meta.name,
            pal,
            work.errand_choice == Some(errand),
            fonts,
        );
    }
    spawn_text(
        commands,
        stage,
        808.0,
        512.0,
        Some(200.0),
        "It runs true from:",
        12.0,
        false,
        pal.ink_dim,
        Justify::Left,
        fonts,
    );
    for (kennel, house) in content::KENNELS.iter().enumerate() {
        spawn_button(
            commands,
            stage,
            geom::f2_kennel(kennel),
            house.name,
            pal,
            work.kennel_choice == Some(kennel),
            fonts,
        );
    }
}

/// Floor 2 C4 — the registry and the Wide Door. Before the drive,
/// the registry's book stands open: six beasts, their kinds, and
/// the shapes of their charters. After it, the round's outcome —
/// and the three refused beasts, to be named bar by bar.
fn build_f2c4(commands: &mut Commands, game: &Game, pal: &Pal, fonts: &Fonts, stage: Entity) {
    let work = &game.expedition.floor2.chambers[3].work;
    if !work.drove_round {
        spawn_text(
            commands,
            stage,
            808.0,
            196.0,
            Some(424.0),
            content::WIDE_DOOR_SERVICE,
            12.0,
            false,
            pal.ink_dim,
            Justify::Left,
            fonts,
        );
        for (index, entry) in content::REGISTRY_BEASTS.iter().enumerate() {
            spawn_text(
                commands,
                stage,
                808.0,
                262.0 + index as f32 * 48.0,
                Some(424.0),
                &format!("{} — {}: {}", entry.name, entry.kind, entry.charter),
                12.0,
                false,
                pal.ink,
                Justify::Left,
                fonts,
            );
        }
        spawn_button(
            commands,
            stage,
            geom::f2_drive(),
            "Drive the Dawn Round",
            pal,
            false,
            fonts,
        );
        return;
    }
    let passed: Vec<&str> = content::REGISTRY_BEASTS
        .iter()
        .filter(|entry| entry.passes)
        .map(|entry| entry.name)
        .collect();
    spawn_text(
        commands,
        stage,
        808.0,
        196.0,
        Some(424.0),
        &format!(
            "The round is driven. {} answer in their own bodies and pass \
             the Wide Door. The door refuses three — name the bar on \
             each placard:",
            passed.join(", ")
        ),
        12.0,
        false,
        pal.ink_dim,
        Justify::Left,
        fonts,
    );
    for (slot, entry) in content::REGISTRY_BEASTS
        .iter()
        .filter(|entry| !entry.passes)
        .enumerate()
    {
        spawn_text(
            commands,
            stage,
            808.0,
            256.0 + slot as f32 * 84.0,
            Some(424.0),
            &format!("{} — {}", entry.name, entry.charter),
            12.0,
            false,
            pal.ink,
            Justify::Left,
            fonts,
        );
        for (label, label_text) in content::BAR_REASON_LABELS.iter().enumerate() {
            spawn_button(
                commands,
                stage,
                geom::f2_bar(slot, label),
                label_text,
                pal,
                work.bar_choices.get(slot).copied().flatten() == Some(label),
                fonts,
            );
        }
    }
}

/// Floor 2 C5 — Foreign Marks, in two panel views. The joining:
/// the foreign beast, the foreign sigil, and the three routes.
/// The collision: two collars claiming one sigil for one beast,
/// and the three readings of what their collision specifies.
fn build_f2c5(commands: &mut Commands, game: &Game, pal: &Pal, fonts: &Fonts, stage: Entity) {
    let work = &game.expedition.floor2.chambers[4].work;
    spawn_button(
        commands,
        stage,
        geom::panel_tab(0),
        "The joining",
        pal,
        game.f2c5_view() == 0,
        fonts,
    );
    spawn_button(
        commands,
        stage,
        geom::panel_tab(1),
        "The collision",
        pal,
        game.f2c5_view() == 1,
        fonts,
    );
    if game.f2c5_view() == 0 {
        spawn_text(
            commands,
            stage,
            808.0,
            240.0,
            Some(424.0),
            content::FOREIGN_MARK_STORY,
            12.0,
            false,
            pal.ink,
            Justify::Left,
            fonts,
        );
        for (route, collar) in content::COLLAR_ROUTES.iter().enumerate() {
            let rect = geom::f2_route(route);
            spawn_button(
                commands,
                stage,
                rect,
                collar.name,
                pal,
                work.route_choice == Some(route),
                fonts,
            );
            spawn_text(
                commands,
                stage,
                808.0,
                rect.y + 34.0,
                Some(424.0),
                collar.detail,
                12.0,
                false,
                pal.ink_dim,
                Justify::Left,
                fonts,
            );
        }
        return;
    }
    spawn_text(
        commands,
        stage,
        808.0,
        240.0,
        Some(424.0),
        content::COLLISION_TEXT,
        12.0,
        false,
        pal.ink,
        Justify::Left,
        fonts,
    );
    for (reading, collision) in content::COLLISION_READINGS.iter().enumerate() {
        spawn_text(
            commands,
            stage,
            808.0,
            316.0 + reading as f32 * 44.0,
            Some(424.0),
            &format!("{} — {}", reading + 1, collision.text),
            12.0,
            false,
            pal.ink,
            Justify::Left,
            fonts,
        );
    }
    for (reading, label) in content::COLLISION_READING_LABELS.iter().enumerate() {
        spawn_button(
            commands,
            stage,
            geom::f2_reading(reading),
            label,
            pal,
            work.collision_choice == Some(reading),
            fonts,
        );
    }
}
/// C1 — the packing list and the Toll of Tallies (two sub-views).
/// Floor 1 Chamber 1 as a case (chamber battle programme,
/// Owner ruling 2026-11-18): the room as a scene, then the
/// proof performed at stations in the room — the proof band,
/// the packing rows and toll stack, the wax seal on the
/// floor. No panel is drawn, and the mechanism's plate is
/// dark (see `scene::build_stage_mechanism`).
fn build_case_chamber(
    commands: &mut Commands,
    game: &Game,
    pal: &Pal,
    fonts: &Fonts,
    art: &ArtAssets,
    stage: Entity,
) {
    let meta = &CHAMBERS[0];
    build_menu_trigger(commands, game, pal, fonts, stage);
    let chamber_spec = crate::scene::compose_chamber(game, 0);
    crate::scene::build_stage_chamber_room(commands, game, pal, fonts, art, &chamber_spec, stage);
    // The chamber's name stands on the room's north wall,
    // where the panel's title block used to announce it.
    spawn_text(
        commands,
        stage,
        40.0,
        96.0,
        None,
        meta.name,
        19.0,
        true,
        pal.paper_ink,
        Justify::Left,
        fonts,
    );
    spawn_text(
        commands,
        stage,
        40.0,
        124.0,
        None,
        meta.room,
        12.5,
        false,
        pal.paper_dim,
        Justify::Left,
        fonts,
    );
    if game.expedition.battle_standing(1, 0) {
        // The room is held (chamber battle programme v2):
        // the fight stands in the room, and the proof's
        // stations wait behind it.
        build_battle_c1(commands, game, pal, fonts, stage);
        build_status_line(commands, game, pal, fonts, stage);
        return;
    }
    spawn_case_button(
        commands,
        stage,
        geom::case_reset(),
        "Reset proof",
        pal,
        CaseBtn {
            active: false,
            size: 15.0,
        },
        fonts,
    );
    let progress = &game.expedition.chambers[0];
    build_case_slot(
        commands,
        pal,
        fonts,
        stage,
        progress.state,
        meta.slot_wants,
        progress.facet,
    );
    build_case_c1(commands, game, pal, fonts, stage);
    let (active, caption) = match progress.state {
        ChamberState::Diagnosed => (true, "The seal wakes — press it to repair."),
        ChamberState::Repaired => (false, "Repaired. This chamber's square fills."),
        ChamberState::Unworked => (false, "The seal sleeps until the proof is complete."),
    };
    build_case_seal(commands, game, pal, fonts, stage, active, caption);
    build_status_line(commands, game, pal, fonts, stage);
}

/// Floor 1 Chamber 1 held (chamber battle programme v2):
/// the turn-based fight standing in the room — the monster
/// cards on the west floor with their intents, the party's
/// cards below them, the battle band with the round and the
/// fight's story, and the two action rows on the south
/// floor. No panel is drawn; the proof's stations return
/// when the room clears (see `build_case_chamber`).
fn build_battle_c1(commands: &mut Commands, game: &Game, pal: &Pal, fonts: &Fonts, stage: Entity) {
    let def = crate::content::chamber_encounter(1, 0).expect("the pilot row");
    let encounter = game
        .expedition
        .battle_state(1, 0)
        .expect("the pilot encounter");
    let intents = game.expedition.battle_intents(1, 0);
    let judged = game.expedition.settings.combat_mode == crate::core::CombatMode::Judged;
    spawn_case_button(
        commands,
        stage,
        geom::case_reset(),
        "Withdraw",
        pal,
        CaseBtn {
            active: false,
            size: 15.0,
        },
        fonts,
    );
    // The monsters, standing in the room.
    for (index, monster) in def.monsters.iter().enumerate() {
        let rect = geom::battle_monster(index);
        let hp = encounter.monsters[index];
        spawn_box(
            commands,
            stage,
            rect,
            Some(pal.plate),
            Some((2.0, pal.plate_edge)),
            0.0,
        );
        if game.fight_monster() == index && hp > 0 {
            spawn_box(commands, stage, rect, None, Some((3.0, pal.accent)), 0.0);
        }
        spawn_text(
            commands,
            stage,
            rect.x + 12.0,
            rect.y + 8.0,
            Some(rect.w - 24.0),
            monster.name,
            15.0,
            true,
            if hp > 0 { pal.paper_ink } else { pal.paper_dim },
            Justify::Left,
            fonts,
        );
        if hp == 0 {
            spawn_text(
                commands,
                stage,
                rect.x + 12.0,
                rect.y + 34.0,
                Some(rect.w - 24.0),
                "Fallen. The room is that much clearer.",
                11.5,
                false,
                pal.paper_dim,
                Justify::Left,
                fonts,
            );
            continue;
        }
        spawn_text(
            commands,
            stage,
            rect.x + 12.0,
            rect.y + 32.0,
            Some(rect.w - 24.0),
            monster.epithet,
            11.5,
            false,
            pal.paper_dim,
            Justify::Left,
            fonts,
        );
        // The hit-point track: the number stands in text
        // beside it (never colour alone).
        let track = Rect::new(rect.x + 12.0, rect.y + 58.0, rect.w - 110.0, 10.0);
        spawn_box(commands, stage, track, Some(pal.bg), None, 0.0);
        let filled = track.w * f32::from(hp) / f32::from(monster.hp.max(1));
        spawn_box(
            commands,
            stage,
            Rect::new(track.x, track.y, filled, track.h),
            Some(pal.bad),
            None,
            0.0,
        );
        spawn_text(
            commands,
            stage,
            track.x + track.w + 8.0,
            rect.y + 54.0,
            None,
            &format!("HP {hp} / {}", monster.hp),
            11.5,
            true,
            pal.paper_ink,
            Justify::Left,
            fonts,
        );
        let (target, damage) = intents.get(index).copied().unwrap_or((0, 0));
        let intent = if judged {
            format!(
                "Intent: {} on {} — a verdict in Judged.",
                monster.attack_name,
                crate::state::battle_actor_name(1, target)
            )
        } else {
            format!(
                "Intent: {} on {} for {damage}.",
                monster.attack_name,
                crate::state::battle_actor_name(1, target)
            )
        };
        spawn_text(
            commands,
            stage,
            rect.x + 12.0,
            rect.y + 78.0,
            Some(rect.w - 24.0),
            &intent,
            11.5,
            false,
            pal.paper_bad,
            Justify::Left,
            fonts,
        );
    }
    // The party, below the monsters.
    for actor in 0..crate::state::PARTY_SIZE {
        let rect = geom::battle_party(actor);
        spawn_box(
            commands,
            stage,
            rect,
            Some(pal.plate),
            Some((2.0, pal.plate_edge)),
            0.0,
        );
        if game.fight_ally() == actor {
            spawn_box(commands, stage, rect, None, Some((3.0, pal.accent)), 0.0);
        }
        let poise = encounter.poise[actor];
        let standing = if poise == 0 {
            "fallen"
        } else if encounter.acted[actor] {
            "has acted"
        } else {
            "to act"
        };
        spawn_text(
            commands,
            stage,
            rect.x + 12.0,
            rect.y + 7.0,
            Some(rect.w - 24.0),
            &format!("{} — {standing}", crate::state::battle_actor_name(1, actor)),
            13.5,
            true,
            pal.paper_ink,
            Justify::Left,
            fonts,
        );
        let track = Rect::new(rect.x + 12.0, rect.y + 34.0, rect.w - 110.0, 9.0);
        spawn_box(commands, stage, track, Some(pal.bg), None, 0.0);
        let filled = track.w * f32::from(poise) / f32::from(crate::battle::POISE_MAX);
        spawn_box(
            commands,
            stage,
            Rect::new(track.x, track.y, filled, track.h),
            Some(pal.good),
            None,
            0.0,
        );
        spawn_text(
            commands,
            stage,
            track.x + track.w + 8.0,
            rect.y + 30.0,
            None,
            &format!("Poise {poise}"),
            11.5,
            true,
            pal.paper_ink,
            Justify::Left,
            fonts,
        );
    }
    // The battle band: the round, and the fight's story.
    let band = geom::battle_band();
    spawn_box(
        commands,
        stage,
        band,
        Some(pal.plate),
        Some((2.0, pal.plate_edge)),
        0.0,
    );
    spawn_text(
        commands,
        stage,
        band.x + 12.0,
        band.y + 8.0,
        Some(band.w - 24.0),
        &format!("Round {}", encounter.round + 1),
        13.5,
        true,
        pal.paper_ink,
        Justify::Left,
        fonts,
    );
    let tail: Vec<&String> = encounter.log.iter().rev().take(4).collect();
    for (row, line) in tail.iter().rev().enumerate() {
        // One display line per entry: the band is a ticker;
        // the full text lives on the Log tab.
        let shown: String = if line.chars().count() > 58 {
            let mut cut: String = line.chars().take(57).collect();
            cut.push('…');
            cut
        } else {
            (*line).clone()
        };
        spawn_text(
            commands,
            stage,
            band.x + 12.0,
            band.y + 32.0 + row as f32 * 21.0,
            Some(band.w - 24.0),
            &shown,
            11.5,
            false,
            pal.paper_dim,
            Justify::Left,
            fonts,
        );
    }
    // The action rows: one per character, on the south floor.
    let actions = crate::content::chamber_actions(1, 0).expect("the pilot actions");
    for actor in 0..crate::state::PARTY_SIZE {
        let label = geom::battle_action_label(actor);
        let state_word = if encounter.poise[actor] == 0 {
            "fallen"
        } else if encounter.acted[actor] {
            "has acted"
        } else {
            "to act"
        };
        spawn_text(
            commands,
            stage,
            label.x,
            label.y,
            Some(label.w),
            &format!(
                "{} — {state_word}",
                crate::state::battle_actor_name(1, actor)
            ),
            13.0,
            true,
            pal.paper_ink,
            Justify::Left,
            fonts,
        );
        for kind in 0..4usize {
            let name = match kind {
                0 => actions[actor * 2].name,
                1 => actions[actor * 2 + 1].name,
                2 => "Write in",
                _ => "Hold",
            };
            let live = game.expedition.battle_may_act(1, 0, actor)
                && !(kind == 2 && encounter.write_ins[actor]);
            spawn_case_button(
                commands,
                stage,
                geom::battle_action(actor, kind),
                name,
                pal,
                CaseBtn {
                    active: live,
                    size: 13.5,
                },
                fonts,
            );
        }
    }
}
/// The case's proof band: the desk's wants on the room's
/// south wall, in the proof slot's own three states.
fn build_case_slot(
    commands: &mut Commands,
    pal: &Pal,
    fonts: &Fonts,
    stage: Entity,
    state: ChamberState,
    wants: &str,
    facet: bool,
) {
    let band = geom::case_slot();
    spawn_box(
        commands,
        stage,
        band,
        Some(pal.plate),
        Some((2.0, pal.plate_edge)),
        0.0,
    );
    match state {
        ChamberState::Unworked => {
            spawn_text(
                commands,
                stage,
                band.x + 12.0,
                band.y + 9.0,
                Some(band.w - 24.0),
                &format!("The slot wants: {wants}."),
                12.0,
                false,
                pal.paper_dim,
                Justify::Left,
                fonts,
            );
        }
        ChamberState::Diagnosed => {
            spawn_text_centered(
                commands,
                stage,
                band.cx(),
                band.y + 9.0,
                band.w,
                "The proof stands filed — the seal wakes.",
                13.0,
                true,
                pal.paper_good,
                fonts,
            );
        }
        ChamberState::Repaired => {
            spawn_text_centered(
                commands,
                stage,
                band.cx(),
                band.y + 9.0,
                band.w,
                if facet {
                    "Repaired at full standard — a facet earned."
                } else {
                    "Repaired."
                },
                13.0,
                true,
                pal.paper_good,
                fonts,
            );
        }
    }
}

/// C1 as a case: the packing rows and the toll stack at the
/// room's south floor — build_c1's content, stood in the room.
fn build_case_c1(commands: &mut Commands, game: &Game, pal: &Pal, fonts: &Fonts, stage: Entity) {
    let work = &game.expedition.chambers[0].work;
    spawn_case_button(
        commands,
        stage,
        geom::case_tab(0),
        "The packing",
        pal,
        CaseBtn {
            active: game.c1_view() == 0,
            size: 15.0,
        },
        fonts,
    );
    spawn_case_button(
        commands,
        stage,
        geom::case_tab(1),
        "The toll",
        pal,
        CaseBtn {
            active: game.c1_view() == 1,
            size: 15.0,
        },
        fonts,
    );
    if game.c1_view() == 0 {
        spawn_text(
            commands,
            stage,
            40.0,
            428.0,
            None,
            "Porters: A = Anke · B = Boro · C = Cato — toggle who carries each thing.",
            11.0,
            false,
            pal.paper_dim,
            Justify::Left,
            fonts,
        );
        for (index, item) in content::PACK_ITEMS.iter().enumerate() {
            let row = geom::case_row(index);
            let mask = work.assignments.get(index).copied().unwrap_or(0);
            spawn_box(
                commands,
                stage,
                row,
                Some(pal.plate),
                Some((1.5, pal.plate_edge)),
                4.0,
            );
            spawn_text(
                commands,
                stage,
                row.x + 8.0,
                row.y + 11.0,
                None,
                item.name,
                13.5,
                true,
                pal.paper_ink,
                Justify::Left,
                fonts,
            );
            spawn_text_right(
                commands,
                stage,
                row.x + 182.0,
                row.y + 12.0,
                110.0,
                if item.copiable { "copiable" } else { "unique" },
                10.5,
                false,
                pal.paper_dim,
                fonts,
            );
            for porter in 0..3 {
                let held = mask & (1 << porter) != 0;
                let label = if held {
                    format!("[{}]", content::PORTERS[porter])
                } else {
                    content::PORTERS[porter].to_string()
                };
                spawn_case_button(
                    commands,
                    stage,
                    geom::case_holder_btn(index, porter),
                    &label,
                    pal,
                    CaseBtn {
                        active: held,
                        size: 13.0,
                    },
                    fonts,
                );
            }
        }
    } else {
        let overlap = puzzles::toll_overlap();
        let body = format!(
            "Two tally-keepers counted the vault's crates by name, and their counts \
             disagree.\n\nAnsel counted {}: {}.\n\nBrin counted {}: {}.\n\nSix names \
             stand on both lists: {}. A name counted twice is still one crate. \
             Reconcile the toll by name, then file it.",
            content::TOLL_KEEPER_A.len(),
            content::TOLL_KEEPER_A.join(", "),
            content::TOLL_KEEPER_B.len(),
            content::TOLL_KEEPER_B.join(", "),
            overlap.join(", ")
        );
        spawn_text(
            commands,
            stage,
            40.0,
            488.0,
            Some(400.0),
            &body,
            12.5,
            false,
            pal.paper_ink,
            Justify::Left,
            fonts,
        );
        for (index, count) in content::TOLL_CANDIDATES.iter().enumerate() {
            let chosen = work.toll_choice == Some(index);
            spawn_case_button(
                commands,
                stage,
                geom::case_toll_btn(index),
                &format!("{count} crates"),
                pal,
                CaseBtn {
                    active: chosen,
                    size: 15.0,
                },
                fonts,
            );
        }
    }
    spawn_text(
        commands,
        stage,
        40.0,
        650.0,
        None,
        &format!(
            "Packing: {} · Toll: {}",
            if work.packing_ok { "filed" } else { "unfiled" },
            if work.toll_ok { "filed" } else { "unfiled" }
        ),
        11.5,
        false,
        pal.paper_dim,
        Justify::Left,
        fonts,
    );
}

/// The case's strike seal: build_seal's wax, stood on the
/// room's floor east of the desk, its confirmations beside it.
fn build_case_seal(
    commands: &mut Commands,
    game: &Game,
    pal: &Pal,
    fonts: &Fonts,
    stage: Entity,
    active: bool,
    caption: &str,
) {
    let seal = geom::case_seal();
    let armed = game.seal_armed();
    let seal_color = if active || armed {
        pal.wax
    } else {
        pal.ink_dim.with_alpha(0.5)
    };
    spawn_circle(commands, stage, seal.cx(), seal.cy(), 38.0, seal_color);
    spawn_circle(commands, stage, seal.cx(), seal.cy(), 31.0, pal.plate);
    spawn_circle(commands, stage, seal.cx(), seal.cy(), 28.0, seal_color);
    spawn_text_centered(
        commands,
        stage,
        seal.cx(),
        seal.cy() - 8.0,
        76.0,
        "STRIKE",
        11.0,
        true,
        pal.paper_ink,
        fonts,
    );
    if armed {
        spawn_case_button(
            commands,
            stage,
            geom::case_seal_confirm(),
            "Confirm the strike",
            pal,
            CaseBtn {
                active: true,
                size: 15.0,
            },
            fonts,
        );
        spawn_case_button(
            commands,
            stage,
            geom::case_seal_cancel(),
            "Stand down",
            pal,
            CaseBtn {
                active: false,
                size: 15.0,
            },
            fonts,
        );
    } else {
        spawn_text_centered(
            commands,
            stage,
            seal.cx(),
            seal.y + 84.0,
            150.0,
            caption,
            11.5,
            false,
            pal.paper_dim,
            fonts,
        );
    }
}

fn build_c1(commands: &mut Commands, game: &Game, pal: &Pal, fonts: &Fonts, stage: Entity) {
    let work = &game.expedition.chambers[0].work;
    spawn_button(
        commands,
        stage,
        geom::panel_tab(0),
        "The packing",
        pal,
        game.c1_view() == 0,
        fonts,
    );
    spawn_button(
        commands,
        stage,
        geom::panel_tab(1),
        "The toll",
        pal,
        game.c1_view() == 1,
        fonts,
    );
    if game.c1_view() == 0 {
        spawn_text(
            commands,
            stage,
            808.0,
            216.0,
            None,
            "Porters: A = Anke · B = Boro · C = Cato — toggle who carries each thing.",
            11.0,
            false,
            pal.ink_dim,
            Justify::Left,
            fonts,
        );
        for (index, item) in content::PACK_ITEMS.iter().enumerate() {
            let row = geom::c1_row(index);
            let mask = work.assignments.get(index).copied().unwrap_or(0);
            spawn_text(
                commands,
                stage,
                row.x + 4.0,
                row.y + 8.0,
                None,
                item.name,
                13.5,
                true,
                pal.ink,
                Justify::Left,
                fonts,
            );
            spawn_text_right(
                commands,
                stage,
                1090.0,
                row.y + 10.0,
                130.0,
                if item.copiable { "copiable" } else { "unique" },
                10.5,
                false,
                pal.ink_dim,
                fonts,
            );
            for porter in 0..3 {
                let held = mask & (1 << porter) != 0;
                let label = if held {
                    format!("[{}]", content::PORTERS[porter])
                } else {
                    content::PORTERS[porter].to_string()
                };
                spawn_button(
                    commands,
                    stage,
                    geom::holder_btn(index, porter),
                    &label,
                    pal,
                    held,
                    fonts,
                );
            }
        }
    } else {
        let overlap = puzzles::toll_overlap();
        let body = format!(
            "Two tally-keepers counted the vault's crates by name, and their counts \
             disagree.\n\nAnsel counted {}: {}.\n\nBrin counted {}: {}.\n\nSix names \
             stand on both lists: {}. A name counted twice is still one crate. \
             Reconcile the toll by name, then file it.",
            content::TOLL_KEEPER_A.len(),
            content::TOLL_KEEPER_A.join(", "),
            content::TOLL_KEEPER_B.len(),
            content::TOLL_KEEPER_B.join(", "),
            overlap.join(", ")
        );
        spawn_text(
            commands,
            stage,
            808.0,
            234.0,
            Some(432.0),
            &body,
            12.5,
            false,
            pal.ink,
            Justify::Left,
            fonts,
        );
        for (index, count) in content::TOLL_CANDIDATES.iter().enumerate() {
            let chosen = work.toll_choice == Some(index);
            spawn_button(
                commands,
                stage,
                geom::toll_btn(index),
                &format!("{count} crates"),
                pal,
                chosen,
                fonts,
            );
        }
    }
    let progress = &game.expedition.chambers[0];
    spawn_text(
        commands,
        stage,
        808.0,
        508.0,
        None,
        &format!(
            "Packing: {} · Toll: {}",
            if work.packing_ok { "filed" } else { "unfiled" },
            if work.toll_ok { "filed" } else { "unfiled" }
        ),
        11.5,
        false,
        pal.ink_dim,
        Justify::Left,
        fonts,
    );
    let _ = progress;
}

/// C2 — the Reading Room day-plan.
fn build_c2(commands: &mut Commands, game: &Game, pal: &Pal, fonts: &Fonts, stage: Entity) {
    let work = &game.expedition.chambers[1].work;
    spawn_text(
        commands,
        stage,
        808.0,
        204.0,
        None,
        "One chart. The annotator's pen must never share an hour with a reader.",
        11.5,
        false,
        pal.ink_dim,
        Justify::Left,
        fonts,
    );
    for (index, person) in content::READERS.iter().enumerate() {
        let row = geom::c2_row(index);
        let pick = work.picks.get(index).copied().unwrap_or(0).min(1) as usize;
        let (start, end) = person.blocks[pick];
        let (other_start, other_end) = person.blocks[1 - pick];
        spawn_text(
            commands,
            stage,
            row.x + 4.0,
            row.y + 4.0,
            None,
            person.name,
            13.5,
            true,
            pal.ink,
            Justify::Left,
            fonts,
        );
        spawn_text(
            commands,
            stage,
            row.x + 4.0,
            row.y + 24.0,
            None,
            &format!("or {other_start}–{other_end}"),
            10.5,
            false,
            pal.ink_dim,
            Justify::Left,
            fonts,
        );
        if person.annotator {
            spawn_text_right(
                commands,
                stage,
                990.0,
                row.y + 6.0,
                90.0,
                "✎ writes",
                11.0,
                true,
                pal.accent,
                fonts,
            );
        }
        spawn_button(
            commands,
            stage,
            geom::pick_btn(index),
            &format!("{start}–{end}"),
            pal,
            false,
            fonts,
        );
    }
}

/// C3 — the Long Lease: brackets drawn, steppers below.
fn build_c3(commands: &mut Commands, game: &Game, pal: &Pal, fonts: &Fonts, stage: Entity) {
    let work = &game.expedition.chambers[2].work;
    let leases: [(i32, i32); 3] = [
        work.leases.first().map(|p| (p[0], p[1])).unwrap_or((0, 0)),
        work.leases.get(1).map(|p| (p[0], p[1])).unwrap_or((0, 0)),
        work.leases.get(2).map(|p| (p[0], p[1])).unwrap_or((0, 0)),
    ];
    let lines = puzzles::bracket_lines(&leases);
    let mut y = 210.0;
    for line in &lines {
        spawn_text_mono(commands, stage, 808.0, y, None, line, 12.5, pal.ink, fonts);
        y += 24.0;
    }
    spawn_text(
        commands,
        stage,
        936.0,
        332.0,
        None,
        "begins",
        10.5,
        false,
        pal.ink_dim,
        Justify::Left,
        fonts,
    );
    spawn_text(
        commands,
        stage,
        1096.0,
        332.0,
        None,
        "ends",
        10.5,
        false,
        pal.ink_dim,
        Justify::Left,
        fonts,
    );
    for (lease, pair) in leases.iter().enumerate() {
        let row_y = 356.0 + lease as f32 * 44.0;
        spawn_text(
            commands,
            stage,
            808.0,
            row_y + 7.0,
            None,
            &format!("Lease {}", lease + 1),
            13.0,
            true,
            pal.ink,
            Justify::Left,
            fonts,
        );
        for field in 0..2 {
            spawn_button(
                commands,
                stage,
                geom::lease_step(lease, field, -1),
                "−",
                pal,
                false,
                fonts,
            );
            spawn_button(
                commands,
                stage,
                geom::lease_step(lease, field, 1),
                "+",
                pal,
                false,
                fonts,
            );
        }
        spawn_text_centered(
            commands,
            stage,
            1004.0,
            row_y + 7.0,
            30.0,
            &format!("{}", pair.0),
            13.0,
            true,
            pal.ink,
            fonts,
        );
        spawn_text_centered(
            commands,
            stage,
            1162.0,
            row_y + 7.0,
            30.0,
            &format!("{}", pair.1),
            13.0,
            true,
            pal.ink,
            fonts,
        );
    }
    spawn_text(
        commands,
        stage,
        808.0,
        496.0,
        None,
        "Months, in steps of three. Each lease must nest inside the one before it.",
        11.5,
        false,
        pal.ink_dim,
        Justify::Left,
        fonts,
    );
}

/// C4 — the two slots (kept / restored).
fn build_c4_slots(commands: &mut Commands, game: &Game, pal: &Pal, fonts: &Fonts, stage: Entity) {
    use rects::*;
    let work = &game.expedition.chambers[3].work;
    let kind_name = |raw: u8| match raw {
        0 => "the kept record",
        1 => "the kept record (second room)",
        _ => "the restored record",
    };
    spawn_box(
        commands,
        stage,
        SLOT,
        Some(pal.card),
        Some((2.0, pal.edge)),
        0.0,
    );
    spawn_text(
        commands,
        stage,
        820.0,
        SLOT.y + 5.0,
        None,
        "WHAT THE BOOK KEPT",
        10.0,
        true,
        pal.ink_dim,
        Justify::Left,
        fonts,
    );
    spawn_text(
        commands,
        stage,
        820.0,
        SLOT.y + 24.0,
        Some(416.0),
        match work.slot_kept {
            Some(record) => kind_name(work.records.get(record).copied().unwrap_or(0)),
            None => "— empty —",
        },
        12.5,
        false,
        pal.ink,
        Justify::Left,
        fonts,
    );
    spawn_box(
        commands,
        stage,
        SLOT2,
        Some(pal.card),
        Some((2.0, pal.edge)),
        0.0,
    );
    spawn_text(
        commands,
        stage,
        820.0,
        SLOT2.y + 3.0,
        None,
        "WHAT THE ROOM RESTORED",
        10.0,
        true,
        pal.ink_dim,
        Justify::Left,
        fonts,
    );
    spawn_text(
        commands,
        stage,
        1000.0,
        SLOT2.y + 3.0,
        Some(240.0),
        match work.slot_restored {
            Some(record) => kind_name(work.records.get(record).copied().unwrap_or(0)),
            None => "— empty —",
        },
        12.0,
        false,
        pal.ink,
        Justify::Left,
        fonts,
    );
}

/// C4 — the delivery: run it, then exhibit the two records.
fn build_c4(commands: &mut Commands, game: &Game, pal: &Pal, fonts: &Fonts, stage: Entity) {
    let work = &game.expedition.chambers[3].work;
    let body = format!(
        "The delivery carries {} — committed in the book — and {}, arranged for \
         the room only. Run it through two rooms, then exhibit each record where \
         it belongs.",
        content::DELIVERY_COMMITTED,
        content::DELIVERY_TEMPORARY
    );
    spawn_text(
        commands,
        stage,
        808.0,
        240.0,
        Some(432.0),
        &body,
        12.5,
        false,
        pal.ink,
        Justify::Left,
        fonts,
    );
    spawn_button(
        commands,
        stage,
        geom::run_btn(),
        "Run the delivery",
        pal,
        false,
        fonts,
    );
    spawn_button(
        commands,
        stage,
        geom::commit_btn(),
        if work.commit_second {
            "2nd room: committed"
        } else {
            "2nd room: uncommitted"
        },
        pal,
        work.commit_second,
        fonts,
    );
    let records = puzzles::run_delivery(work.commit_second);
    for (index, _) in work.records.iter().enumerate() {
        let rect = geom::record_card(index);
        let record = &records[index];
        let selected = game.selected_record() == Some(index);
        let exhibited = work.slot_kept == Some(index) || work.slot_restored == Some(index);
        let border = if selected {
            (3.0, pal.accent)
        } else if exhibited {
            (2.5, pal.good)
        } else {
            (1.5, pal.edge)
        };
        spawn_box(commands, stage, rect, Some(pal.card), Some(border), 0.0);
        let tag = match record.kind {
            puzzles::RecordKind::Kept => "RECORD — KEPT",
            puzzles::RecordKind::KeptSecond => "RECORD — KEPT (SECOND ROOM)",
            puzzles::RecordKind::Restored => "RECORD — RESTORED",
        };
        spawn_text(
            commands,
            stage,
            rect.x + 10.0,
            rect.y + 4.0,
            None,
            tag,
            10.0,
            true,
            pal.ink_dim,
            Justify::Left,
            fonts,
        );
        spawn_text(
            commands,
            stage,
            rect.x + 10.0,
            rect.y + 18.0,
            Some(420.0),
            record.text,
            11.0,
            false,
            pal.ink,
            Justify::Left,
            fonts,
        );
        if exhibited {
            spawn_text_right(
                commands,
                stage,
                rect.x + rect.w - 10.0,
                rect.y + 4.0,
                110.0,
                "exhibited",
                10.5,
                true,
                pal.good,
                fonts,
            );
        }
    }
    if !work.ran {
        spawn_text(
            commands,
            stage,
            808.0,
            356.0,
            None,
            "No records yet — the delivery has not run.",
            12.0,
            false,
            pal.ink_dim,
            Justify::Left,
            fonts,
        );
    }
}

/// C5 — the Gauntlet Yard: ten placards, judged.
fn build_c5(commands: &mut Commands, game: &Game, pal: &Pal, fonts: &Fonts, stage: Entity) {
    let work = &game.expedition.chambers[4].work;
    let page = game.c5_page() as usize;
    let first = page * 4 + 1;
    let last = (page * 4 + 4).min(content::PLACARDS.len());
    spawn_text(
        commands,
        stage,
        808.0,
        204.0,
        None,
        &format!("Placards {first}–{last} of 10 — judge each by the rule, not its face."),
        11.5,
        false,
        pal.ink_dim,
        Justify::Left,
        fonts,
    );
    spawn_button(
        commands,
        stage,
        geom::page_prev(),
        "< Prev",
        pal,
        false,
        fonts,
    );
    spawn_button(
        commands,
        stage,
        geom::page_next(),
        "Next >",
        pal,
        false,
        fonts,
    );
    for local in 0..4 {
        let global = page * 4 + local;
        if global >= content::PLACARDS.len() {
            break;
        }
        let placard = &content::PLACARDS[global];
        let row = geom::c5_row(local);
        let marked = work.wrong_marks.contains(&global);
        spawn_box(
            commands,
            stage,
            row,
            Some(pal.card),
            Some(if marked {
                (2.5, pal.bad)
            } else {
                (1.5, pal.edge)
            }),
            0.0,
        );
        spawn_text(
            commands,
            stage,
            row.x + 10.0,
            row.y + 4.0,
            None,
            &format!("{}#{}", if marked { "× " } else { "" }, global + 1),
            12.0,
            true,
            if marked { pal.bad } else { pal.ink },
            Justify::Left,
            fonts,
        );
        let judgement = work.judgements.get(global).copied().flatten();
        let label = match judgement {
            None => "— judge —",
            Some(true) => "LEGAL",
            Some(false) => "BARRED",
        };
        spawn_button(
            commands,
            stage,
            geom::judge_btn(local),
            label,
            pal,
            judgement.is_some(),
            fonts,
        );
        spawn_text(
            commands,
            stage,
            row.x + 10.0,
            row.y + 28.0,
            Some(424.0),
            placard.text,
            11.0,
            false,
            pal.ink,
            Justify::Left,
            fonts,
        );
    }
    let judged = work.judgements.iter().filter(|j| j.is_some()).count();
    spawn_text(
        commands,
        stage,
        808.0,
        496.0,
        None,
        &format!("Judged: {judged} of 10. Prove (X) faces the yard's gate."),
        11.5,
        false,
        pal.ink_dim,
        Justify::Left,
        fonts,
    );
}

// ---------------------------------------------------------------------------
// The FOE.
// ---------------------------------------------------------------------------

/// The Borrowed Hoard's chamber: the audit, the census, the gate.
fn build_foe(
    commands: &mut Commands,
    game: &Game,
    pal: &Pal,
    fonts: &Fonts,
    art: &ArtAssets,
    stage: Entity,
) {
    build_menu_trigger(commands, game, pal, fonts, stage);
    // The room as a scene (scene R2): the Hoard standing on
    // its ground, breathing while it stands — the encounter's
    // panels below stand as they were; the battle view is R3.
    let foe_spec = crate::scene::compose_foe_room(game);
    crate::scene::build_stage_foe_room(commands, game, pal, fonts, art, &foe_spec, stage);
    build_panel_header(
        commands,
        pal,
        fonts,
        stage,
        "The Borrowed Hoard",
        "FOE of Floor 1 — audit, expose, replace, strike",
    );
    // The proof slot.
    use rects::*;
    spawn_box(
        commands,
        stage,
        SLOT,
        Some(pal.card),
        Some((2.0, pal.edge)),
        0.0,
    );
    let foe = &game.expedition.foe;
    match foe.state {
        FoeState::Fallen => {
            spawn_text_centered(
                commands,
                stage,
                SLOT.cx(),
                SLOT.y + 18.0,
                SLOT.w,
                "Fallen — the plan re-written, the chart in one column.",
                13.5,
                true,
                pal.good,
                fonts,
            );
        }
        _ if foe.exhibited => {
            spawn_text_centered(
                commands,
                stage,
                SLOT.cx(),
                SLOT.y + 10.0,
                SLOT.w,
                "Exhibited: the Heartstone Chart — both columns shown.",
                13.5,
                true,
                pal.good,
                fonts,
            );
            spawn_text_centered(
                commands,
                stage,
                SLOT.cx(),
                SLOT.y + 32.0,
                SLOT.w,
                if foe.state == FoeState::Exposed {
                    "The Hoard stands EXPOSED."
                } else {
                    "The census is not yet complete."
                },
                12.0,
                false,
                pal.good,
                fonts,
            );
        }
        _ => {
            spawn_text(
                commands,
                stage,
                820.0,
                SLOT.y + 6.0,
                Some(416.0),
                "The slot wants: an uncopiable thing promised twice, exhibited with both columns shown.",
                12.0,
                false,
                pal.ink_dim,
                Justify::Left,
                fonts,
            );
        }
    }
    spawn_button(
        commands,
        stage,
        geom::editor_open(),
        if foe.gate_passed {
            "The Hoard — gate passed"
        } else {
            "Write the Hoard"
        },
        pal,
        foe.gate_passed,
        fonts,
    );
    spawn_text(
        commands,
        stage,
        808.0,
        202.0,
        None,
        if foe.gate_passed {
            "The gate: PASSED — the strike may be armed."
        } else if game.gate_running {
            "The gate: running…"
        } else {
            "The gate: not yet passed."
        },
        11.5,
        false,
        if foe.gate_passed {
            pal.good
        } else {
            pal.ink_dim
        },
        Justify::Left,
        fonts,
    );
    if !foe.enumerated {
        spawn_text(
            commands,
            stage,
            808.0,
            240.0,
            Some(432.0),
            "The great ledger is closed. Enumerate the master plan (N) and the census \
             becomes cards: verify every uncopiable row's holders, and exhibit the \
             row that lies.\n\nThe strike needs both proofs — the completed census, \
             and a Hoard of your own that passes the vault's gate.",
            13.0,
            false,
            pal.ink,
            Justify::Left,
            fonts,
        );
    } else {
        let census = puzzles::foe_census();
        let copiable: Vec<&str> = census
            .rows
            .iter()
            .filter(|row| row.copiable)
            .map(|row| row.item.as_str())
            .collect();
        spawn_text(
            commands,
            stage,
            808.0,
            216.0,
            Some(432.0),
            &format!(
                "Copiable — copies need no verification: {}.",
                copiable.join(" · ")
            ),
            11.0,
            false,
            pal.ink_dim,
            Justify::Left,
            fonts,
        );
        let uncopiable = puzzles::foe_uncopiable_rows();
        for (pos, row_index) in uncopiable.iter().enumerate() {
            let row = &census.rows[*row_index];
            let rect = geom::foe_row(pos);
            let verified = foe.verified.get(*row_index).copied().unwrap_or(false);
            let border = if row.double_promised() {
                (2.5, pal.wax)
            } else {
                (1.5, pal.edge)
            };
            spawn_box(commands, stage, rect, Some(pal.card), Some(border), 0.0);
            spawn_text(
                commands,
                stage,
                rect.x + 10.0,
                rect.y + 6.0,
                None,
                &row.item,
                13.0,
                true,
                pal.ink,
                Justify::Left,
                fonts,
            );
            spawn_text_right(
                commands,
                stage,
                1146.0,
                rect.y + 7.0,
                300.0,
                &format!(
                    "{} holder{}: {}",
                    row.holders.len(),
                    if row.holders.len() == 1 { "" } else { "s" },
                    row.holders.join(" + ")
                ),
                11.0,
                false,
                pal.ink_dim,
                fonts,
            );
            if verified {
                spawn_text_right(
                    commands,
                    stage,
                    rect.x + rect.w - 10.0,
                    rect.y + 6.0,
                    110.0,
                    "verified",
                    11.5,
                    true,
                    pal.good,
                    fonts,
                );
            } else {
                spawn_button(
                    commands,
                    stage,
                    geom::verify_btn(pos),
                    "Verify",
                    pal,
                    false,
                    fonts,
                );
            }
        }
    }
    let (active, caption) = match foe.state {
        FoeState::Fallen => (false, "Fallen — the chart is drawn with its date."),
        FoeState::Exposed => {
            if foe.gate_passed {
                (true, "The seal wakes — press it to strike.")
            } else {
                (false, "Exposed — but the Hoard first: pass the gate.")
            }
        }
        FoeState::Standing => (false, "The seal sleeps until the proof is complete."),
    };
    build_seal(commands, game, pal, fonts, stage, active, caption);
    build_status_line(commands, game, pal, fonts, stage);
}

// ---------------------------------------------------------------------------
// Overlays.
// ---------------------------------------------------------------------------

fn build_floor3_hub(commands: &mut Commands, game: &Game, pal: &Pal, fonts: &Fonts, stage: Entity) {
    build_menu_trigger(commands, game, pal, fonts, stage);
    build_room_base(
        commands,
        pal,
        fonts,
        stage,
        "The Gatehouse — five chambers and the great release",
    );

    for (index, meta) in content::GATEHOUSE_CHAMBERS.iter().enumerate() {
        let rect = geom::door_chamber(index);
        let state = game.expedition.floor3.chambers[index].state;
        spawn_box(
            commands,
            stage,
            rect,
            Some(pal.card),
            Some((2.0, pal.edge)),
            0.0,
        );
        spawn_text_centered(
            commands,
            stage,
            rect.cx(),
            rect.y + 6.0,
            rect.w,
            &format!("CHAMBER {}", index + 1),
            10.5,
            true,
            pal.ink,
            fonts,
        );
        spawn_text_centered(
            commands,
            stage,
            rect.cx(),
            rect.y + 24.0,
            rect.w - 8.0,
            meta.name,
            10.5,
            false,
            pal.ink,
            fonts,
        );
        let (tag, color) = match state {
            ChamberState::Repaired => ("REPAIRED", pal.good),
            ChamberState::Diagnosed => ("PROOF FILED", pal.accent),
            ChamberState::Unworked => ("", pal.ink_dim),
        };
        if !tag.is_empty() {
            spawn_text_centered(
                commands,
                stage,
                rect.cx(),
                rect.y + 64.0,
                rect.w,
                tag,
                10.5,
                true,
                color,
                fonts,
            );
        }
    }

    let stone = geom::camp_stone();
    spawn_box(
        commands,
        stage,
        stone,
        Some(Color::srgb_u8(140, 140, 148)),
        Some((2.0, pal.ink_dim)),
        0.0,
    );
    spawn_text_centered(
        commands,
        stage,
        stone.cx(),
        stone.y + 12.0,
        stone.w,
        "THE",
        11.0,
        true,
        pal.ink,
        fonts,
    );
    spawn_text_centered(
        commands,
        stage,
        stone.cx(),
        stone.y + 26.0,
        stone.w,
        "FLOOR",
        11.0,
        true,
        pal.ink,
        fonts,
    );

    spawn_box(
        commands,
        stage,
        rects::PANEL,
        Some(pal.panel),
        Some((2.0, pal.edge)),
        0.0,
    );
    let foe_door = geom::door_foe3();
    spawn_box(
        commands,
        stage,
        foe_door,
        Some(pal.card),
        Some((2.0, pal.edge)),
        0.0,
    );
    spawn_text_centered(
        commands,
        stage,
        foe_door.cx(),
        foe_door.y + 10.0,
        foe_door.w,
        "THE FOE",
        10.5,
        true,
        pal.ink_dim,
        fonts,
    );
    spawn_text_centered(
        commands,
        stage,
        foe_door.cx(),
        foe_door.y + 28.0,
        foe_door.w - 8.0,
        "The Gatehouse Release",
        11.5,
        true,
        pal.ink,
        fonts,
    );
    let foe3_tag = match game.expedition.floor3.foe.state {
        FoeState::Fallen => "FALLEN",
        FoeState::Exposed => "EXPOSED",
        FoeState::Standing => "",
    };
    if !foe3_tag.is_empty() {
        spawn_text_centered(
            commands,
            stage,
            foe_door.cx(),
            foe_door.y + 88.0,
            foe_door.w,
            foe3_tag,
            10.5,
            true,
            pal.good,
            fonts,
        );
    }

    spawn_text(
        commands,
        stage,
        808.0,
        84.0,
        None,
        "The Gatehouse",
        19.0,
        true,
        pal.ink,
        Justify::Left,
        fonts,
    );
    spawn_text(
        commands,
        stage,
        808.0,
        112.0,
        None,
        "Keeper: the Gatewright · Domain 3 — Idiomatic API design",
        12.5,
        false,
        pal.ink_dim,
        Justify::Left,
        fonts,
    );
    spawn_text(
        commands,
        stage,
        808.0,
        150.0,
        None,
        "THE CHAMBERS",
        12.0,
        true,
        pal.ink_dim,
        Justify::Left,
        fonts,
    );
    let mut y = 176.0;
    for (index, meta) in content::GATEHOUSE_CHAMBERS.iter().enumerate() {
        let state = game.expedition.floor3.chambers[index].state;
        let suffix = match state {
            ChamberState::Repaired => " · REPAIRED",
            ChamberState::Diagnosed => " · PROOF FILED",
            ChamberState::Unworked => "",
        };
        spawn_text(
            commands,
            stage,
            808.0,
            y,
            None,
            &format!("○ Chamber {} — {}{}", index + 1, meta.name, suffix),
            12.5,
            false,
            pal.ink,
            Justify::Left,
            fonts,
        );
        y += 24.0;
    }
    let foe_word = match game.expedition.floor3.foe.state {
        FoeState::Fallen => format!(
            "FALLEN — {}",
            game.expedition
                .floor3
                .foe
                .fallen_date
                .clone()
                .unwrap_or_default()
        ),
        FoeState::Exposed => "EXPOSED".to_string(),
        FoeState::Standing => "standing".to_string(),
    };
    spawn_text(
        commands,
        stage,
        808.0,
        y + 12.0,
        None,
        &format!("■ The Gatehouse Release — FOE · {foe_word}"),
        12.5,
        true,
        pal.ink,
        Justify::Left,
        fonts,
    );
    let clauses = game.expedition.stairs_clauses();
    let stairs_word = if clauses.iter().all(|(lit, _)| *lit) {
        "[lit] The Stratum I stairs stand open."
    } else {
        "[unlit] Stratum I stairs: FOE 1, plus FOE 2 or FOE 3, and every lantern keeper-lit."
    };
    spawn_text(
        commands,
        stage,
        808.0,
        y + 48.0,
        Some(424.0),
        stairs_word,
        12.0,
        false,
        pal.ink_dim,
        Justify::Left,
        fonts,
    );
}

/// Floor 4's hub: the Foundation Galleries — five chamber
/// doors, the camp stone, and the panel. The FOE's door is
/// cut with the FOE step.
fn build_floor5_chamber(
    commands: &mut Commands,
    game: &Game,
    pal: &Pal,
    fonts: &Fonts,
    stage: Entity,
    index: usize,
) {
    let meta = &content::VEIL_CHAMBERS[index];
    build_menu_trigger(commands, game, pal, fonts, stage);
    build_room_base(
        commands,
        pal,
        fonts,
        stage,
        &format!("Chamber {} — {} · {}", index + 1, meta.name, meta.room),
    );
    build_block(
        commands,
        pal,
        fonts,
        stage,
        geom::desk(),
        Color::srgb_u8(120, 130, 140),
        match index {
            0 => "THE WALK",
            1 => "THE TENANCIES",
            2 => "THE CARD BENCH",
            3 => "THE BEAM",
            _ => "THE FAULT MACHINE",
        },
        "the demonstration",
    );
    let stone = geom::stone();
    spawn_box(
        commands,
        stage,
        stone,
        Some(Color::srgb_u8(140, 140, 148)),
        Some((2.0, pal.ink_dim)),
        0.0,
    );
    spawn_text_centered(
        commands,
        stage,
        stone.cx(),
        stone.y + 12.0,
        stone.w,
        "THE",
        11.0,
        true,
        pal.ink,
        fonts,
    );
    spawn_text_centered(
        commands,
        stage,
        stone.cx(),
        stone.y + 26.0,
        stone.w,
        "RULE",
        11.0,
        true,
        pal.ink,
        fonts,
    );
    build_panel_header(commands, pal, fonts, stage, meta.name, meta.room);
    let progress = &game.expedition.floor5.chambers[index];
    build_slot(
        commands,
        pal,
        fonts,
        stage,
        progress.state,
        meta.slot_wants,
        progress.facet,
    );
    if index == 0 {
        build_f5c1(commands, game, pal, fonts, stage);
    }
    if index == 1 {
        build_f5c2(commands, game, pal, fonts, stage);
    }
    if index == 2 {
        build_f5c3(commands, game, pal, fonts, stage);
    }
    if index == 3 {
        build_f5c4(commands, game, pal, fonts, stage);
    }
    if index == 4 {
        build_f5c5(commands, game, pal, fonts, stage);
    }
}

/// Chamber 1's panel: the six steps with their card and
/// yard states, and the walker's standing.
fn build_f5c1(commands: &mut Commands, game: &Game, pal: &Pal, fonts: &Fonts, stage: Entity) {
    let work = &game.expedition.floor5.chambers[0].work;
    for (index, (card, seen, cracked)) in content::STEP_CARDS.iter().enumerate() {
        let rect = geom::f5_card_row(index);
        spawn_button(
            commands,
            stage,
            rect,
            &format!("STEP {}", index + 1),
            pal,
            work.walked == index,
            fonts,
        );
        let state = if index < work.walked {
            if *cracked {
                "refused by name — stepped around".to_string()
            } else {
                "stepped — the yard held".to_string()
            }
        } else if work.cards_read[index] {
            format!("card read — the yard shows: {seen}")
        } else {
            "unread — the yard unexamined".to_string()
        };
        let _ = card;
        spawn_text(
            commands,
            stage,
            rect.x + 4.0,
            rect.y + 34.0,
            Some(400.0),
            &state,
            10.5,
            false,
            pal.ink_dim,
            Justify::Left,
            fonts,
        );
    }
    spawn_text(
        commands,
        stage,
        808.0,
        470.0,
        Some(424.0),
        &format!(
            "The walker stands at step {} of 6{}.",
            work.walked,
            if work.refused {
                "; the cracked stone stands refused"
            } else {
                ""
            }
        ),
        12.0,
        false,
        pal.ink,
        Justify::Left,
        fonts,
    );
}

/// Chamber 2's panel: the eight placards with their calls,
/// and after the referee's stamp, their truth and the
/// annotations under the misses.
fn build_f5c2(commands: &mut Commands, game: &Game, pal: &Pal, fonts: &Fonts, stage: Entity) {
    let work = &game.expedition.floor5.chambers[1].work;
    for (index, (text, _, _)) in content::TENANCIES.iter().enumerate() {
        let rect = geom::f5_placard_row(index);
        let called = work.predictions[index];
        let label = if work.judged {
            let missed = crate::puzzles::tenancy_missed(&work.predictions, index);
            format!(
                "TENANCY {} — {}",
                index + 1,
                if missed { "MISS" } else { "TRUE" }
            )
        } else {
            format!(
                "TENANCY {} — {}",
                index + 1,
                match called {
                    1 => "SOUND",
                    2 => "UNSOUND",
                    _ => "uncalled",
                }
            )
        };
        spawn_button(commands, stage, rect, &label, pal, false, fonts);
        let state = if work.judged && crate::puzzles::tenancy_missed(&work.predictions, index) {
            match work.annotations[index] {
                Some(rule) => format!("{text} · rule: {}", content::TENANCY_RULES[rule]),
                None => format!("{text} · rule: — unannotated"),
            }
        } else {
            text.to_string()
        };
        spawn_text(
            commands,
            stage,
            rect.x + 4.0,
            rect.y + 34.0,
            Some(400.0),
            &state,
            10.5,
            false,
            pal.ink_dim,
            Justify::Left,
            fonts,
        );
    }
    let called_count = work
        .predictions
        .iter()
        .filter(|called| **called != 0)
        .count();
    spawn_text(
        commands,
        stage,
        808.0,
        470.0,
        Some(424.0),
        &if work.judged {
            format!(
                "Stamped: {} of 8 true.",
                crate::puzzles::tenancy_correct(&work.predictions)
            )
        } else {
            format!("Calls made: {called_count} of 8.")
        },
        12.0,
        false,
        pal.ink,
        Justify::Left,
        fonts,
    );
}

/// Chamber 3's panel: the four tools' cards, every line
/// wearing its current phrasing, and the count of lines
/// re-drafted from the rack as found.
fn build_f5c3(commands: &mut Commands, game: &Game, pal: &Pal, fonts: &Fonts, stage: Entity) {
    let work = &game.expedition.floor5.chambers[2].work;
    for (tool, (_, lines, _)) in content::CARD_TOOLS.iter().enumerate() {
        for (line, phrasings) in lines.iter().enumerate() {
            let rect = geom::f5_cardline_row(tool, line);
            spawn_button(
                commands,
                stage,
                rect,
                &format!("{} · LINE {}", content::CARD_TOOL_SHORT[tool], line + 1),
                pal,
                false,
                fonts,
            );
            spawn_text(
                commands,
                stage,
                rect.x + 4.0,
                rect.y + 33.0,
                Some(400.0),
                phrasings[work.card_lines[tool][line] as usize],
                10.0,
                false,
                pal.ink_dim,
                Justify::Left,
                fonts,
            );
        }
    }
    let redrafted = work
        .card_lines
        .iter()
        .flat_map(|lines| lines.iter())
        .filter(|phrasing| **phrasing != 0)
        .count();
    spawn_text(
        commands,
        stage,
        808.0,
        470.0,
        Some(424.0),
        &format!("Lines re-drafted from the rack as found: {redrafted} of 12."),
        12.0,
        false,
        pal.ink,
        Justify::Left,
        fonts,
    );
}

/// Chamber 4's panel: the seam controls, the beam itself
/// with its chalked seam, and the referee's walk as it
/// stands.
fn build_f5c4(commands: &mut Commands, game: &Game, pal: &Pal, fonts: &Fonts, stage: Entity) {
    let work = &game.expedition.floor5.chambers[3].work;
    spawn_button(
        commands,
        stage,
        geom::f5_split_down(),
        "◀ SEAM",
        pal,
        false,
        fonts,
    );
    spawn_button(
        commands,
        stage,
        geom::f5_split_up(),
        "SEAM ▶",
        pal,
        false,
        fonts,
    );
    spawn_button(
        commands,
        stage,
        geom::f5_seam_btn(),
        "SAW THE SEAM",
        pal,
        work.seamed,
        fonts,
    );
    spawn_button(
        commands,
        stage,
        geom::f5_reach_btn(),
        "REACH PAST THE END",
        pal,
        work.access_refused,
        fonts,
    );
    spawn_button(
        commands,
        stage,
        geom::f5_work_btn(),
        "WORK BOTH HALVES",
        pal,
        work.worked == [true, true],
        fonts,
    );
    spawn_button(
        commands,
        stage,
        geom::f5_drop_left_btn(),
        "DROP LEFT HALF",
        pal,
        work.dropped[0],
        fonts,
    );
    spawn_button(
        commands,
        stage,
        geom::f5_drop_right_btn(),
        "DROP RIGHT HALF",
        pal,
        work.dropped[1],
        fonts,
    );
    let (left, right) = crate::puzzles::beam_halves(work.split);
    let show = |half: &[u32]| {
        half.iter()
            .map(|word| word.to_string())
            .collect::<Vec<_>>()
            .join(" · ")
    };
    spawn_text(
        commands,
        stage,
        380.0,
        262.0,
        Some(400.0),
        &format!(
            "The beam: [{}] ┃ [{}] — the seam stands after {} word{}; six \
             words, twenty-four bytes by the Plumb Line.",
            show(left),
            show(right),
            work.split,
            if work.split == 1 { "" } else { "s" }
        ),
        12.0,
        false,
        pal.ink,
        Justify::Left,
        fonts,
    );
    spawn_text(
        commands,
        stage,
        380.0,
        300.0,
        Some(400.0),
        &format!(
            "Seamed: {}. Over-reach refused: {}. Worked: {} · {}. Dropped: \
             {} · {}.",
            if work.seamed { "yes" } else { "not yet" },
            if work.access_refused {
                "yes"
            } else {
                "not yet"
            },
            if work.worked[0] { "left" } else { "—" },
            if work.worked[1] { "right" } else { "—" },
            if work.dropped[0] { "left" } else { "—" },
            if work.dropped[1] { "right" } else { "—" }
        ),
        11.0,
        false,
        pal.ink_dim,
        Justify::Left,
        fonts,
    );
    spawn_text(
        commands,
        stage,
        808.0,
        470.0,
        Some(424.0),
        "The referee's walk, in order: the over-reach refused, both halves \
         worked at once, the halves dropped left first.",
        12.0,
        false,
        pal.ink,
        Justify::Left,
        fonts,
    );
}

/// Chamber 5's panel: the six stations placarded on the
/// room side with their duties (and, for the faulted, the
/// contract their card currently shows); the lens, the
/// verdict, and the card's cycling on the panel side.
fn build_f5c5(commands: &mut Commands, game: &Game, pal: &Pal, fonts: &Fonts, stage: Entity) {
    let work = &game.expedition.floor5.chambers[4].work;
    for (station, meta) in content::STATIONS.iter().enumerate() {
        let top = 100.0 + station as f32 * 84.0;
        spawn_text(
            commands,
            stage,
            380.0,
            top,
            Some(360.0),
            &format!(
                "{}{}",
                meta.name,
                if work.lensed[station] {
                    " · LENSED"
                } else {
                    ""
                }
            ),
            12.5,
            true,
            pal.ink,
            Justify::Left,
            fonts,
        );
        spawn_text(
            commands,
            stage,
            380.0,
            top + 20.0,
            Some(350.0),
            meta.duty,
            11.0,
            false,
            pal.ink,
            Justify::Left,
            fonts,
        );
        if meta.fault.is_some() {
            spawn_text(
                commands,
                stage,
                380.0,
                top + 52.0,
                Some(350.0),
                &format!("Card: {}", meta.contracts[work.cards[station] as usize]),
                10.5,
                false,
                pal.ink_dim,
                Justify::Left,
                fonts,
            );
        }
        let verdict_word = match work.verdicts[station] {
            1 => "SOUND",
            2 => "FAULT",
            _ => "—",
        };
        spawn_button(
            commands,
            stage,
            geom::f5_station_row(station),
            &format!("{} · {}", meta.name, verdict_word),
            pal,
            false,
            fonts,
        );
        spawn_button(
            commands,
            stage,
            geom::f5_lens_btn(station),
            if work.lensed[station] {
                "LENSED"
            } else {
                "LENS"
            },
            pal,
            false,
            fonts,
        );
        if work.verdicts[station] == 2 && meta.fault.is_some() {
            spawn_button(
                commands,
                stage,
                geom::f5_fix_btn(station),
                "CYCLE CARD",
                pal,
                false,
                fonts,
            );
        }
    }
    let lensed = work.lensed.iter().filter(|seen| **seen).count();
    let entered = work
        .verdicts
        .iter()
        .filter(|verdict| **verdict != 0)
        .count();
    let cards_true = content::STATIONS
        .iter()
        .enumerate()
        .filter(|(station, meta)| {
            meta.fault.is_some() && work.cards[*station] == meta.true_contract
        })
        .count();
    spawn_text(
        commands,
        stage,
        808.0,
        560.0,
        Some(440.0),
        &format!(
            "Lensed {lensed} of 6 · verdicts {entered} of 6 · \
             cards true {cards_true} of 3."
        ),
        12.0,
        false,
        pal.ink,
        Justify::Left,
        fonts,
    );
}

/// The Thing Behind the Veil: the trace's three sights and
/// the referee's five cases on the room side; the beam's
/// card, rewritten line by line, on the panel side.
fn build_floor5_foe(commands: &mut Commands, game: &Game, pal: &Pal, fonts: &Fonts, stage: Entity) {
    build_menu_trigger(commands, game, pal, fonts, stage);
    build_room_base(
        commands,
        pal,
        fonts,
        stage,
        "The Thing Behind the Veil — the shared beam",
    );
    build_block(
        commands,
        pal,
        fonts,
        stage,
        geom::desk(),
        Color::srgb_u8(120, 130, 140),
        "THE BEAM",
        "lent at both ends, grown in the middle",
    );
    let stone = geom::stone();
    spawn_box(
        commands,
        stage,
        stone,
        Some(pal.card),
        Some((2.0, pal.edge)),
        0.0,
    );
    spawn_text(
        commands,
        stage,
        stone.x + 10.0,
        stone.y + 8.0,
        Some(stone.w - 20.0),
        "THE RULE",
        12.0,
        true,
        pal.ink,
        Justify::Left,
        fonts,
    );
    spawn_text(
        commands,
        stage,
        stone.x + 10.0,
        stone.y + 30.0,
        Some(stone.w - 20.0),
        "Addresses are the beam's word.",
        11.0,
        false,
        pal.ink_dim,
        Justify::Left,
        fonts,
    );
    let foe = &game.expedition.floor5.foe;
    spawn_text(
        commands,
        stage,
        56.0,
        100.0,
        None,
        "THE TRACE — THREE SIGHTS, IN ORDER",
        11.0,
        true,
        pal.ink_dim,
        Justify::Left,
        fonts,
    );
    for (exhibit, (name, _)) in content::FOE5_EXHIBITS.iter().enumerate() {
        let label = if foe.exhibits[exhibit] {
            format!("EXHIBITED — {name}")
        } else {
            format!("EXHIBIT — {name}")
        };
        spawn_button(
            commands,
            stage,
            geom::f5foe_exhibit_btn(exhibit),
            &label,
            pal,
            false,
            fonts,
        );
    }
    spawn_text(
        commands,
        stage,
        56.0,
        320.0,
        None,
        "THE REFEREE'S FIVE CASES",
        11.0,
        true,
        pal.ink_dim,
        Justify::Left,
        fonts,
    );
    for (case, (name, _)) in content::FOE5_CASES.iter().enumerate() {
        let label = if foe.walked[case] {
            format!("WALKED — {name}")
        } else {
            format!("WALK — {name}")
        };
        spawn_button(
            commands,
            stage,
            geom::f5foe_case_btn(case),
            &label,
            pal,
            false,
            fonts,
        );
    }
    spawn_text(
        commands,
        stage,
        808.0,
        84.0,
        None,
        "The Beam's Card, Rewritten",
        19.0,
        true,
        pal.ink,
        Justify::Left,
        fonts,
    );
    spawn_text(
        commands,
        stage,
        808.0,
        116.0,
        Some(440.0),
        "Three lines, three checkable truths — as the rack in \
         Chamber 3 taught.",
        12.0,
        false,
        pal.ink,
        Justify::Left,
        fonts,
    );
    for (line, phrasings) in content::FOE5_CARD.iter().enumerate() {
        spawn_text(
            commands,
            stage,
            808.0,
            170.0 + line as f32 * 92.0,
            Some(440.0),
            phrasings[foe.card[line] as usize],
            11.0,
            false,
            pal.ink,
            Justify::Left,
            fonts,
        );
        spawn_button(
            commands,
            stage,
            geom::f5foe_card_btn(line),
            &format!("REWRITE LINE {}", line + 1),
            pal,
            false,
            fonts,
        );
    }
    let exhibits = foe.exhibits.iter().filter(|seen| **seen).count();
    let cases = foe.walked.iter().filter(|done| **done).count();
    let truths = foe
        .card
        .iter()
        .zip(content::FOE5_CARD_KEY.iter())
        .filter(|(showing, key)| showing == key)
        .count();
    spawn_text(
        commands,
        stage,
        808.0,
        480.0,
        Some(440.0),
        &format!(
            "Trace exhibited: {exhibits} of 3.\n\
             Cases walked: {cases} of 5{}.\n\
             Card truths: {truths} of 3.",
            if foe.gate_passed {
                " — the gate stands"
            } else {
                ""
            }
        ),
        12.0,
        false,
        pal.ink,
        Justify::Left,
        fonts,
    );
    if foe.state == FoeState::Fallen {
        spawn_text(
            commands,
            stage,
            808.0,
            560.0,
            Some(440.0),
            &format!(
                "FALLEN — {}",
                foe.fallen_date.as_deref().unwrap_or("an unrecorded day")
            ),
            12.0,
            true,
            pal.good,
            Justify::Left,
            fonts,
        );
    }
}

/// Floor 5's hub: the Veilworks — five chamber doors, the camp
/// stone, and the panel with the chambers and the FOE's standing.
fn build_floor6_chamber(
    commands: &mut Commands,
    game: &Game,
    pal: &Pal,
    fonts: &Fonts,
    stage: Entity,
    index: usize,
) {
    let meta = &content::LOCK_CHAMBERS[index];
    build_menu_trigger(commands, game, pal, fonts, stage);
    build_room_base(
        commands,
        pal,
        fonts,
        stage,
        &format!("Chamber {} — {} · {}", index + 1, meta.name, meta.room),
    );
    build_block(
        commands,
        pal,
        fonts,
        stage,
        geom::desk(),
        Color::srgb_u8(120, 130, 140),
        match index {
            0 => "THE CELL HEART",
            1 => "THE BRAZIER",
            2 => "THE SPIN HEART",
            3 => "THE DAY SLATE",
            _ => "THE THREE CELLS",
        },
        "the demonstration",
    );
    let stone = geom::stone();
    spawn_box(
        commands,
        stage,
        stone,
        Some(Color::srgb_u8(140, 140, 148)),
        Some((2.0, pal.ink_dim)),
        0.0,
    );
    spawn_text_centered(
        commands,
        stage,
        stone.cx(),
        stone.y + 12.0,
        stone.w,
        "THE",
        11.0,
        true,
        pal.ink,
        fonts,
    );
    spawn_text_centered(
        commands,
        stage,
        stone.cx(),
        stone.y + 26.0,
        stone.w,
        "RULE",
        11.0,
        true,
        pal.ink,
        fonts,
    );
    build_panel_header(commands, pal, fonts, stage, meta.name, meta.room);
    let progress = &game.expedition.floor6.chambers[index];
    build_slot(
        commands,
        pal,
        fonts,
        stage,
        progress.state,
        meta.slot_wants,
        progress.facet,
    );
    match index {
        0 => build_f6c1(commands, game, pal, fonts, stage),
        1 => build_f6c2(commands, game, pal, fonts, stage),
        2 => build_f6c3(commands, game, pal, fonts, stage),
        3 => build_f6c4(commands, game, pal, fonts, stage),
        4 => build_f6c5(commands, game, pal, fonts, stage),
        _ => {}
    }
}

/// Floor 6's hub: the Lockheart — five chamber doors, the camp
/// stone, and the panel with the chambers and the FOE's standing.
/// Chamber 1's panel: the scripted day's six operations
/// with their outcomes, and the heart's standing.
fn build_f6c1(commands: &mut Commands, game: &Game, pal: &Pal, fonts: &Fonts, stage: Entity) {
    let work = &game.expedition.floor6.chambers[0].work;
    for (index, (porter, action, _)) in content::CELL_DAY.iter().enumerate() {
        let rect = geom::f6_op_row(index);
        spawn_button(
            commands,
            stage,
            rect,
            &format!("OP {} — {}", index + 1, porter.to_uppercase()),
            pal,
            work.day_walked[index],
            fonts,
        );
        let state = if work.day_walked[index] {
            let mut prefix = [false; 6];
            prefix[..=index].copy_from_slice(&work.day_walked[..=index]);
            let (state, refused) = crate::puzzles::cell_day_replay(&prefix);
            if refused == Some(index) {
                "refused — the bell struck; the heart held its rule".to_string()
            } else {
                format!(
                    "walked — the heart stood {}",
                    crate::puzzles::flag_state_name(state)
                )
            }
        } else {
            format!("{porter} {action} — not yet walked")
        };
        spawn_text(
            commands,
            stage,
            rect.x + 4.0,
            rect.y + 34.0,
            Some(400.0),
            &state,
            10.5,
            false,
            pal.ink_dim,
            Justify::Left,
            fonts,
        );
    }
    let (state, _) = crate::puzzles::cell_day_replay(&work.day_walked);
    spawn_text(
        commands,
        stage,
        808.0,
        470.0,
        Some(424.0),
        &format!(
            "The heart stands {}; the bell {}.",
            crate::puzzles::flag_state_name(state),
            if work.bell_struck {
                "has struck"
            } else {
                "has not struck"
            }
        ),
        12.0,
        false,
        pal.ink,
        Justify::Left,
        fonts,
    );
}

/// Chamber 2's panel: the five calls with the light-count
/// after each, and the brazier's standing.
fn build_f6c2(commands: &mut Commands, game: &Game, pal: &Pal, fonts: &Fonts, stage: Entity) {
    let work = &game.expedition.floor6.chambers[1].work;
    for (index, call) in content::BRAZIER_CALLS.iter().enumerate() {
        let rect = geom::f6_op_row(index);
        spawn_button(
            commands,
            stage,
            rect,
            &format!("CALL {}", index + 1),
            pal,
            work.calls[index],
            fonts,
        );
        let state = if work.calls[index] {
            let mut prefix = [false; 5];
            prefix[..=index].copy_from_slice(&work.calls[..=index]);
            let (lit, count) = crate::puzzles::brazier_replay(&prefix);
            if lit {
                format!("called — the flame stands lit; light-count {count}")
            } else {
                "called — the brazier stands dark; light-count 0".to_string()
            }
        } else {
            format!("{call} — not yet called")
        };
        spawn_text(
            commands,
            stage,
            rect.x + 4.0,
            rect.y + 34.0,
            Some(400.0),
            &state,
            10.5,
            false,
            pal.ink_dim,
            Justify::Left,
            fonts,
        );
    }
    let (lit, count) = crate::puzzles::brazier_replay(&work.calls);
    spawn_text(
        commands,
        stage,
        808.0,
        470.0,
        Some(424.0),
        &format!(
            "The brazier stands {}; kindled {count} time in all — \
             five calls, one light.",
            if lit { "lit" } else { "dark" }
        ),
        12.0,
        false,
        pal.ink,
        Justify::Left,
        fonts,
    );
}

/// Chamber 3's panel: the four ordering claims with their
/// recorded annotations, the bound controls, and the run.
fn build_f6c3(commands: &mut Commands, game: &Game, pal: &Pal, fonts: &Fonts, stage: Entity) {
    let work = &game.expedition.floor6.chambers[2].work;
    for (index, (claim, candidates)) in content::SPIN_CLAIMS.iter().enumerate() {
        let rect = geom::f6_op_row(index);
        let choice = work.spin_annotations[index];
        let label = if choice == 0 {
            format!("CLAIM {} — unrecorded", index + 1)
        } else {
            format!(
                "CLAIM {} — {}",
                index + 1,
                content::ORDERING_NAMES[candidates[choice as usize - 1]]
            )
        };
        spawn_button(commands, stage, rect, &label, pal, choice != 0, fonts);
        spawn_text(
            commands,
            stage,
            rect.x + 4.0,
            rect.y + 34.0,
            Some(400.0),
            claim,
            10.5,
            false,
            pal.ink_dim,
            Justify::Left,
            fonts,
        );
    }
    for (index, label) in ["BOUND −", "BOUND +", "RUN THE HEART"].iter().enumerate() {
        let rect = geom::f6_op_row(4 + index);
        spawn_button(commands, stage, rect, label, pal, false, fonts);
    }
    spawn_text(
        commands,
        stage,
        808.0,
        470.0,
        Some(424.0),
        &format!(
            "The bound stands {}; the heart {}.",
            if work.spin_bound == 0 {
                "unset".to_string()
            } else {
                format!("at {}", work.spin_bound)
            },
            if work.gave_up {
                "has given up honestly at it"
            } else {
                "has not run"
            }
        ),
        12.0,
        false,
        pal.ink,
        Justify::Left,
        fonts,
    );
}

/// Chamber 4's panel: the day slate on the right, the
/// three class counters, and the submit.
fn build_f6c4(commands: &mut Commands, game: &Game, pal: &Pal, fonts: &Fonts, stage: Entity) {
    let work = &game.expedition.floor6.chambers[3].work;
    let mut turn = 0u8;
    for (index, (event_turn, text, _)) in content::CENSUS_EVENTS.iter().enumerate() {
        if *event_turn != turn {
            turn = *event_turn;
        }
        spawn_text(
            commands,
            stage,
            808.0,
            108.0 + index as f32 * 26.0,
            Some(424.0),
            &format!("Turn {turn} — {text}."),
            10.5,
            false,
            pal.ink_dim,
            Justify::Left,
            fonts,
        );
    }
    for class in 0..3 {
        let rect = geom::f6_op_row(class);
        spawn_button(
            commands,
            stage,
            rect,
            &format!(
                "{} — {}",
                content::CENSUS_CLASSES[class],
                work.census[class]
            ),
            pal,
            false,
            fonts,
        );
        spawn_text(
            commands,
            stage,
            rect.x + 4.0,
            rect.y + 34.0,
            Some(400.0),
            "press to count one more state of this class",
            10.5,
            false,
            pal.ink_dim,
            Justify::Left,
            fonts,
        );
    }
    let rect = geom::f6_op_row(3);
    spawn_button(
        commands,
        stage,
        rect,
        "SUBMIT THE CENSUS",
        pal,
        work.census_judged,
        fonts,
    );
    spawn_text(
        commands,
        stage,
        808.0,
        470.0,
        Some(424.0),
        if work.census_judged {
            "The census stands judged true."
        } else {
            "The census is unjudged: count the day's reachable \
             states — free, shared, exclusive — and submit."
        },
        12.0,
        false,
        pal.ink,
        Justify::Left,
        fonts,
    );
}

/// Chamber 5's panel: the three data with their housed
/// kinds and door sentences.
fn build_f6c5(commands: &mut Commands, game: &Game, pal: &Pal, fonts: &Fonts, stage: Entity) {
    let work = &game.expedition.floor6.chambers[4].work;
    for (index, datum) in content::CELL_DATA.iter().enumerate() {
        let rect = geom::f6_datum_row(index);
        let housed = work.choices[index];
        let label = if housed == 0 {
            format!("{} — unhoused", datum.name.to_uppercase())
        } else {
            format!(
                "{} — {}",
                datum.name.to_uppercase(),
                content::CELL_KINDS[housed as usize - 1]
            )
        };
        spawn_button(commands, stage, rect, &label, pal, housed != 0, fonts);
        let written = work.invariants[index];
        let state = if written == 0 {
            format!("{} · door unwritten", datum.story)
        } else {
            format!("door: {}", datum.sentences[written as usize - 1])
        };
        spawn_text(
            commands,
            stage,
            rect.x + 4.0,
            rect.y + 34.0,
            Some(400.0),
            &state,
            10.5,
            false,
            pal.ink_dim,
            Justify::Left,
            fonts,
        );
        spawn_button(
            commands,
            stage,
            geom::f6_sentence_btn(index),
            "WRITE THE DOOR",
            pal,
            written != 0,
            fonts,
        );
    }
    spawn_text(
        commands,
        stage,
        808.0,
        470.0,
        Some(424.0),
        "Three data, three cells: house each where its life \
         truly fits, and write the one true sentence on each \
         door.",
        12.0,
        false,
        pal.ink,
        Justify::Left,
        fonts,
    );
}

/// The FOE's chamber: the staff, the three sights, the
/// loom's four cases, the rewritten card, and the standing.
fn build_floor6_foe(commands: &mut Commands, game: &Game, pal: &Pal, fonts: &Fonts, stage: Entity) {
    build_menu_trigger(commands, game, pal, fonts, stage);
    build_room_base(
        commands,
        pal,
        fonts,
        stage,
        "The Heart Locked Twice — the broken staff",
    );
    build_block(
        commands,
        pal,
        fonts,
        stage,
        geom::desk(),
        Color::srgb_u8(120, 130, 140),
        "THE STAFF",
        "its count drifted off its state",
    );
    let stone = geom::stone();
    spawn_box(
        commands,
        stage,
        stone,
        Some(pal.card),
        Some((2.0, pal.edge)),
        0.0,
    );
    spawn_text(
        commands,
        stage,
        stone.x + 10.0,
        stone.y + 8.0,
        Some(stone.w - 20.0),
        "THE RULE",
        12.0,
        true,
        pal.ink,
        Justify::Left,
        fonts,
    );
    spawn_text(
        commands,
        stage,
        stone.x + 10.0,
        stone.y + 30.0,
        Some(stone.w - 20.0),
        "One slot, one occupant — in the type.",
        11.0,
        false,
        pal.ink_dim,
        Justify::Left,
        fonts,
    );
    let foe = &game.expedition.floor6.foe;
    spawn_text(
        commands,
        stage,
        56.0,
        100.0,
        None,
        "THE STAFF — THREE SIGHTS, IN ORDER",
        11.0,
        true,
        pal.ink_dim,
        Justify::Left,
        fonts,
    );
    for (exhibit, name) in content::FOE6_EXHIBIT_NAMES.iter().enumerate() {
        let label = if foe.exhibits[exhibit] {
            format!("EXHIBITED — {name}")
        } else {
            format!("EXHIBIT — {name}")
        };
        spawn_button(
            commands,
            stage,
            geom::f6foe_exhibit_btn(exhibit),
            &label,
            pal,
            false,
            fonts,
        );
    }
    spawn_text(
        commands,
        stage,
        56.0,
        320.0,
        None,
        "THE MODEL-LOOM — FOUR INTERLEAVINGS",
        11.0,
        true,
        pal.ink_dim,
        Justify::Left,
        fonts,
    );
    for (case, (name, _, _)) in content::FOE6_CASES.iter().enumerate() {
        let label = if foe.loom_walked[case] {
            format!("WALKED — {name}")
        } else {
            format!("WALK — {name}")
        };
        spawn_button(
            commands,
            stage,
            geom::f6foe_case_btn(case),
            &label,
            pal,
            false,
            fonts,
        );
    }
    spawn_text(
        commands,
        stage,
        808.0,
        84.0,
        None,
        "The Staff's Card, Rewritten",
        19.0,
        true,
        pal.ink,
        Justify::Left,
        fonts,
    );
    spawn_text(
        commands,
        stage,
        808.0,
        116.0,
        Some(440.0),
        "Three lines, three checkable truths — as the cells \
         in Chamber 5 taught.",
        12.0,
        false,
        pal.ink,
        Justify::Left,
        fonts,
    );
    for (line, phrasings) in content::FOE6_CARD.iter().enumerate() {
        spawn_text(
            commands,
            stage,
            808.0,
            170.0 + line as f32 * 92.0,
            Some(440.0),
            phrasings[foe.card_lines[line] as usize],
            11.0,
            false,
            pal.ink,
            Justify::Left,
            fonts,
        );
        spawn_button(
            commands,
            stage,
            geom::f6foe_card_btn(line),
            &format!("REWRITE LINE {}", line + 1),
            pal,
            false,
            fonts,
        );
    }
    let exhibits = foe.exhibits.iter().filter(|seen| **seen).count();
    let cases = foe.loom_walked.iter().filter(|done| **done).count();
    let truths = foe
        .card_lines
        .iter()
        .zip(content::FOE6_CARD_KEY.iter())
        .filter(|(showing, key)| showing == key)
        .count();
    spawn_text(
        commands,
        stage,
        808.0,
        480.0,
        Some(440.0),
        &format!(
            "Staff exhibited: {exhibits} of 3.\n\
             Cases walked: {cases} of 4{}.\n\
             Card truths: {truths} of 3.",
            if foe.gate_passed {
                " — the gate stands"
            } else {
                ""
            }
        ),
        12.0,
        false,
        pal.ink,
        Justify::Left,
        fonts,
    );
}

fn build_floor6_hub(commands: &mut Commands, game: &Game, pal: &Pal, fonts: &Fonts, stage: Entity) {
    build_menu_trigger(commands, game, pal, fonts, stage);
    build_room_base(
        commands,
        pal,
        fonts,
        stage,
        "The Lockheart — five chambers of strongboxes and hearts",
    );

    for (index, meta) in content::LOCK_CHAMBERS.iter().enumerate() {
        let rect = geom::door_chamber(index);
        let state = game.expedition.floor6.chambers[index].state;
        spawn_box(
            commands,
            stage,
            rect,
            Some(pal.card),
            Some((2.0, pal.edge)),
            0.0,
        );
        spawn_text_centered(
            commands,
            stage,
            rect.cx(),
            rect.y + 6.0,
            rect.w,
            &format!("CHAMBER {}", index + 1),
            10.5,
            true,
            pal.ink,
            fonts,
        );
        spawn_text_centered(
            commands,
            stage,
            rect.cx(),
            rect.y + 24.0,
            rect.w - 8.0,
            meta.name,
            10.5,
            false,
            pal.ink,
            fonts,
        );
        let (tag, color) = match state {
            ChamberState::Repaired => ("REPAIRED", pal.good),
            ChamberState::Diagnosed => ("PROOF FILED", pal.accent),
            ChamberState::Unworked => ("", pal.ink_dim),
        };
        if !tag.is_empty() {
            spawn_text_centered(
                commands,
                stage,
                rect.cx(),
                rect.y + 64.0,
                rect.w,
                tag,
                10.5,
                true,
                color,
                fonts,
            );
        }
    }

    let stone = geom::camp_stone();
    spawn_box(
        commands,
        stage,
        stone,
        Some(Color::srgb_u8(140, 140, 148)),
        Some((2.0, pal.ink_dim)),
        0.0,
    );
    spawn_text_centered(
        commands,
        stage,
        stone.cx(),
        stone.y + 12.0,
        stone.w,
        "THE",
        11.0,
        true,
        pal.ink,
        fonts,
    );
    spawn_text_centered(
        commands,
        stage,
        stone.cx(),
        stone.y + 26.0,
        stone.w,
        "FLOOR",
        11.0,
        true,
        pal.ink,
        fonts,
    );

    let foe_door = geom::door_foe6();
    spawn_box(
        commands,
        stage,
        foe_door,
        Some(pal.card),
        Some((2.0, pal.edge)),
        0.0,
    );
    spawn_text_centered(
        commands,
        stage,
        foe_door.x,
        foe_door.y + 10.0,
        foe_door.w,
        "THE FOE",
        11.0,
        true,
        pal.ink_dim,
        fonts,
    );
    spawn_text_centered(
        commands,
        stage,
        foe_door.x,
        foe_door.y + 28.0,
        foe_door.w - 8.0,
        "The Heart Locked Twice",
        14.0,
        true,
        pal.ink,
        fonts,
    );
    let foe6_tag = match game.expedition.floor6.foe.state {
        FoeState::Fallen => "FALLEN",
        FoeState::Exposed => "EXPOSED",
        FoeState::Standing => "",
    };
    if !foe6_tag.is_empty() {
        spawn_text_centered(
            commands,
            stage,
            foe_door.x,
            foe_door.y + 88.0,
            foe_door.w,
            foe6_tag,
            11.0,
            true,
            pal.good,
            fonts,
        );
    }
    spawn_box(
        commands,
        stage,
        rects::PANEL,
        Some(pal.panel),
        Some((2.0, pal.edge)),
        0.0,
    );
    spawn_text(
        commands,
        stage,
        808.0,
        84.0,
        None,
        "The Lockheart",
        19.0,
        true,
        pal.ink,
        Justify::Left,
        fonts,
    );
    spawn_text(
        commands,
        stage,
        808.0,
        112.0,
        None,
        "Keeper: Lockheart · Domain 6 — Interior Mutability",
        12.5,
        false,
        pal.ink_dim,
        Justify::Left,
        fonts,
    );
    spawn_text(
        commands,
        stage,
        808.0,
        150.0,
        None,
        "THE CHAMBERS",
        12.0,
        true,
        pal.ink_dim,
        Justify::Left,
        fonts,
    );
    let mut y = 176.0;
    for (index, meta) in content::LOCK_CHAMBERS.iter().enumerate() {
        let state = game.expedition.floor6.chambers[index].state;
        let suffix = match state {
            ChamberState::Repaired => " · REPAIRED",
            ChamberState::Diagnosed => " · PROOF FILED",
            ChamberState::Unworked => "",
        };
        spawn_text(
            commands,
            stage,
            808.0,
            y,
            None,
            &format!("○ Chamber {} — {}{}", index + 1, meta.name, suffix),
            12.5,
            false,
            pal.ink,
            Justify::Left,
            fonts,
        );
        y += 24.0;
    }
    let foe_word = match game.expedition.floor6.foe.state {
        FoeState::Fallen => format!(
            "FALLEN — {}",
            game.expedition
                .floor6
                .foe
                .fallen_date
                .clone()
                .unwrap_or_default()
        ),
        FoeState::Exposed => "EXPOSED".to_string(),
        FoeState::Standing => "standing".to_string(),
    };
    spawn_text(
        commands,
        stage,
        808.0,
        y + 12.0,
        None,
        &format!("■ The Heart Locked Twice — FOE · {foe_word}"),
        12.5,
        true,
        pal.ink,
        Justify::Left,
        fonts,
    );
    build_block_bounded(
        commands,
        pal,
        fonts,
        stage,
        geom::door_floor8(),
        pal.card,
        content::FLOOR8_NAME,
        game.expedition.floor8_reachable(),
        &floor_boundary(&game.expedition, 8),
    );
}

fn build_floor8_foe(commands: &mut Commands, game: &Game, pal: &Pal, fonts: &Fonts, stage: Entity) {
    build_menu_trigger(commands, game, pal, fonts, stage);
    build_room_base(
        commands,
        pal,
        fonts,
        stage,
        "The Suspended Hour — a completion believed in the wrong room",
    );
    build_panel_header(
        commands,
        pal,
        fonts,
        stage,
        "The Pinstone",
        "Let the type carry the errand.",
    );
    for (_, rect, label) in crate::game::floor8_foe_controls(game) {
        spawn_button(commands, stage, rect, &label, pal, false, fonts);
    }
    let f = &game.expedition.floor8.foe;
    spawn_text(
        commands,
        stage,
        808.0,
        154.0,
        Some(380.0),
        &format!(
            "{:?} · gate {} · typed repair {}\nLiving signal {:?}\nSelected roster: {}\nDistinct message kinds prevent wrong-meaning handling. Generation tokens prevent stale completions publishing.",
            f.state,
            f.gate_passed,
            game.expedition.floor8_foe_rewrite(),
            crate::puzzles::hour::living_signal(),
            content::HOUR_ROSTERS[usize::from(f.selected).min(3)]
        ),
        13.0,
        false,
        pal.ink,
        Justify::Left,
        fonts,
    );
    build_seal(
        commands,
        game,
        pal,
        fonts,
        stage,
        f.state == FoeState::Exposed && f.gate_passed && game.expedition.floor8_foe_rewrite(),
        "Typed completion signal",
    );
}

fn build_floor8_chamber(
    commands: &mut Commands,
    game: &Game,
    pal: &Pal,
    fonts: &Fonts,
    stage: Entity,
    index: usize,
) {
    let meta = &content::HOUR_CHAMBERS[index];
    build_menu_trigger(commands, game, pal, fonts, stage);
    build_room_base(
        commands,
        pal,
        fonts,
        stage,
        &format!("Chamber {} — {} · {}", index + 1, meta.name, meta.room),
    );
    build_block(
        commands,
        pal,
        fonts,
        stage,
        geom::desk(),
        if index == 2 && game.expedition.floor8.chambers[2].work.trial_walked {
            Color::srgb_u8(55, 65, 75)
        } else {
            Color::srgb_u8(120, 130, 140)
        },
        match index {
            0 => "THE COUNTDOWN BELL",
            1 => "THE PINNED TAPESTRY",
            2 => "THE WAKER",
            3 => "THE EXECUTOR",
            _ => "THE LEDGER",
        },
        "the demonstration",
    );
    let stone = geom::stone();
    spawn_box(
        commands,
        stage,
        stone,
        Some(Color::srgb_u8(140, 140, 148)),
        Some((2.0, pal.ink_dim)),
        0.0,
    );
    spawn_text_centered(
        commands,
        stage,
        stone.cx(),
        stone.y + 12.0,
        stone.w,
        "THE",
        11.0,
        true,
        pal.ink,
        fonts,
    );
    spawn_text_centered(
        commands,
        stage,
        stone.cx(),
        stone.y + 26.0,
        stone.w,
        "RULE",
        11.0,
        true,
        pal.ink,
        fonts,
    );
    build_panel_header(commands, pal, fonts, stage, meta.name, meta.room);
    let progress = &game.expedition.floor8.chambers[index];
    build_slot(
        commands,
        pal,
        fonts,
        stage,
        progress.state,
        meta.slot_wants,
        progress.facet,
    );
    spawn_button(
        commands,
        stage,
        Rect::new(380.0, 100.0, 300.0, 36.0),
        "Watch",
        pal,
        false,
        fonts,
    );
    spawn_button(
        commands,
        stage,
        geom::floor8_return(),
        "Return to the Stillroom",
        pal,
        false,
        fonts,
    );
    for (_, rect, label) in crate::game::floor8_controls(game, index) {
        spawn_button(commands, stage, rect, &label, pal, false, fonts);
    }
    let w = &progress.work;
    let record = match index {
        0 => format!(
            "Poll trace {:?}; rung: {}. Next state: {}",
            w.polls,
            w.rung,
            w.polls
                .iter()
                .position(|&p| p == 0)
                .map(|i| content::F8_BELL_STATES[i])
                .unwrap_or("complete — no further polls")
        ),
        1 => format!(
            "Torn: {} · pinned: {} · handle moved: {}. Referent: A; self-reference: A after rehang. Pin keeps this address invariant.",
            w.torn, w.pinned, w.moved
        ),
        2 => {
            let (sleeps, wakes, polls, spin) = crate::puzzles::hour_sleep_evidence();
            format!(
                "Parts {:?}; trial {}. Computed sleep/wake: {sleeps}/{wakes}, polls {polls}; twin polls {spin}. Sleep dims, never flashes.",
                w.parts, w.trial_walked
            )
        }
        3 => format!(
            "Four errands borrow the Lockheart Pair. Computed events: {}; judged {}. Watch to read the full trace.",
            crate::puzzles::hour_attendant_trace().len(),
            w.judged
        ),
        4 => "Six started errands, six accounting lines. Read each computed final state and cleanup witness; assign every line exactly once.".into(),
        _ => "No such chamber.".into(),
    };
    spawn_text(
        commands,
        stage,
        380.0,
        if index >= 2 { 410.0 } else { 310.0 },
        Some(380.0),
        &record,
        12.0,
        false,
        pal.ink,
        Justify::Left,
        fonts,
    );
}

fn build_floor7_chamber(
    commands: &mut Commands,
    game: &Game,
    pal: &Pal,
    fonts: &Fonts,
    stage: Entity,
    index: usize,
) {
    let meta = &content::LOOM_CHAMBERS[index];
    build_menu_trigger(commands, game, pal, fonts, stage);
    build_room_base(
        commands,
        pal,
        fonts,
        stage,
        &format!("Chamber {} — {} · {}", index + 1, meta.name, meta.room),
    );
    build_block(
        commands,
        pal,
        fonts,
        stage,
        geom::desk(),
        Color::srgb_u8(120, 130, 140),
        match index {
            0 => "THE SCOPED LOOM",
            1 => "THE BORDER DESK",
            2 => "THE CHARTER WALL",
            3 => "THE PATTERN-BOOK",
            _ => "THE SHUTTLE-STACK",
        },
        "the demonstration",
    );
    let stone = geom::stone();
    spawn_box(
        commands,
        stage,
        stone,
        Some(Color::srgb_u8(140, 140, 148)),
        Some((2.0, pal.ink_dim)),
        0.0,
    );
    spawn_text_centered(
        commands,
        stage,
        stone.cx(),
        stone.y + 12.0,
        stone.w,
        "THE",
        11.0,
        true,
        pal.ink,
        fonts,
    );
    spawn_text_centered(
        commands,
        stage,
        stone.cx(),
        stone.y + 26.0,
        stone.w,
        "RULE",
        11.0,
        true,
        pal.ink,
        fonts,
    );
    build_panel_header(commands, pal, fonts, stage, meta.name, meta.room);
    let progress = &game.expedition.floor7.chambers[index];
    build_slot(
        commands,
        pal,
        fonts,
        stage,
        progress.state,
        meta.slot_wants,
        progress.facet,
    );
    match index {
        0 => build_f7c1(commands, game, pal, fonts, stage),
        1 => build_f7c2(commands, game, pal, fonts, stage),
        2 => build_f7c3(commands, game, pal, fonts, stage),
        3 => build_f7c4(commands, game, pal, fonts, stage),
        4 => build_f7c5(commands, game, pal, fonts, stage),
        _ => {}
    }
}

/// Floor 7's hub: the Loom of Many Hands — five chamber
/// doors, the camp stone, and the panel with the chambers
/// and the FOE's standing.
/// Chamber 1's panel: the six threads with their lives
/// and their posted join slots, and the order's standing.
fn build_f7c1(commands: &mut Commands, game: &Game, pal: &Pal, fonts: &Fonts, stage: Entity) {
    let work = &game.expedition.floor7.chambers[0].work;
    for (index, thread) in content::SCOPED_THREADS.iter().enumerate() {
        let rect = geom::f7_op_row(index);
        let slot = work.join_order[index];
        spawn_button(
            commands,
            stage,
            rect,
            &format!("THREAD {} — SLOT {}", index + 1, slot),
            pal,
            slot != 0,
            fonts,
        );
        let life = if thread.expiry >= 6 {
            "lives to the scope's end".to_string()
        } else {
            format!("ENDS EARLY — home by slot {}", thread.expiry)
        };
        spawn_text(
            commands,
            stage,
            rect.x + 4.0,
            rect.y + 34.0,
            Some(400.0),
            &format!("{} — {}; {life}", thread.name, thread.errand),
            10.5,
            false,
            pal.ink_dim,
            Justify::Left,
            fonts,
        );
    }
    let standing = if work.scoped {
        "The order stands judged true: the scope may close over it.".to_string()
    } else {
        match crate::puzzles::scoped_order_fault(&work.join_order) {
            Some(fault) => format!("The order as posted: {fault}."),
            None => "The order as posted is true, and waits on the judge.".to_string(),
        }
    };
    spawn_text(
        commands,
        stage,
        808.0,
        470.0,
        Some(424.0),
        &standing,
        12.0,
        false,
        pal.ink,
        Justify::Left,
        fonts,
    );
}

/// Chamber 2's panel: the six tools with their cards and
/// their seals as posted, and the desk's standing.
fn build_f7c2(commands: &mut Commands, game: &Game, pal: &Pal, fonts: &Fonts, stage: Entity) {
    let work = &game.expedition.floor7.chambers[1].work;
    for (index, tool) in content::SEAL_TOOLS.iter().enumerate() {
        let rect = geom::f7_tool_row(index);
        let seal = work.seals[index];
        spawn_button(
            commands,
            stage,
            rect,
            &format!(
                "TOOL {} — {}",
                index + 1,
                if seal == 0 {
                    "UNSEALED"
                } else {
                    content::SEAL_NAMES[(seal - 1) as usize]
                }
            ),
            pal,
            seal != 0,
            fonts,
        );
        spawn_text(
            commands,
            stage,
            rect.x + 4.0,
            rect.y + 34.0,
            Some(400.0),
            &format!(
                "{}: {} Fine print: {}",
                tool.name, tool.card, tool.fine_print
            ),
            10.0,
            false,
            pal.ink_dim,
            Justify::Left,
            fonts,
        );
    }
    let sealed = work.seals.iter().filter(|seal| **seal != 0).count();
    spawn_text(
        commands,
        stage,
        808.0,
        470.0,
        Some(424.0),
        &format!(
            "Sealed: {sealed} of 6. {}",
            if work.judged {
                "The desk has judged the set true."
            } else {
                "The desk judges only a full set, and judges it whole."
            }
        ),
        12.0,
        false,
        pal.ink,
        Justify::Left,
        fonts,
    );
}

/// Chamber 3's panel: the wall's five candidate edges,
/// its four claims with the weakened mark, the stale tide
/// note, and — on loan, provisional and unjudged here —
/// the spin heart's four annotations from the Lockheart.
fn build_f7c3(commands: &mut Commands, game: &Game, pal: &Pal, fonts: &Fonts, stage: Entity) {
    let work = &game.expedition.floor7.chambers[2].work;
    for (index, (before, after)) in content::WALL_EDGES.iter().enumerate() {
        let rect = geom::f7_op_row(index);
        spawn_button(
            commands,
            stage,
            rect,
            &format!(
                "EDGE {} — {}",
                index + 1,
                if work.edges[index] { "CHALKED" } else { "OPEN" }
            ),
            pal,
            work.edges[index],
            fonts,
        );
        spawn_text(
            commands,
            stage,
            rect.x + 4.0,
            rect.y + 34.0,
            Some(400.0),
            &format!("{before} → {after}"),
            10.5,
            false,
            pal.ink_dim,
            Justify::Left,
            fonts,
        );
    }
    let weak_rect = geom::f7_op_row(5);
    spawn_button(
        commands,
        stage,
        weak_rect,
        &format!(
            "WEAKENED CLAIM — {}",
            if work.weak_marked == 0 {
                "UNMARKED".to_string()
            } else {
                format!("CLAIM {}", work.weak_marked)
            }
        ),
        pal,
        work.weak_marked != 0,
        fonts,
    );
    spawn_text(
        commands,
        stage,
        weak_rect.x + 4.0,
        weak_rect.y + 34.0,
        Some(400.0),
        "One claim on the wall leans on a weakened ordering.",
        10.5,
        false,
        pal.ink_dim,
        Justify::Left,
        fonts,
    );
    spawn_text(
        commands,
        stage,
        808.0,
        150.0,
        None,
        "THE WALL'S CLAIMS",
        12.0,
        true,
        pal.ink_dim,
        Justify::Left,
        fonts,
    );
    for (index, claim) in content::WALL_CLAIMS.iter().enumerate() {
        spawn_text(
            commands,
            stage,
            808.0,
            174.0 + index as f32 * 54.0,
            Some(424.0),
            &format!(
                "{}{}",
                claim,
                if work.weak_marked == (index + 1) as u8 {
                    "  [MARKED WEAK]"
                } else {
                    ""
                }
            ),
            10.5,
            false,
            pal.ink,
            Justify::Left,
            fonts,
        );
    }
    spawn_text(
        commands,
        stage,
        808.0,
        396.0,
        Some(424.0),
        &format!(
            "{} {}",
            content::WALL_TIDE_NOTE,
            if work.stale_found {
                "— FOUND STALE: the token says claimed."
            } else {
                ""
            }
        ),
        10.5,
        false,
        pal.ink_dim,
        Justify::Left,
        fonts,
    );
    spawn_text(
        commands,
        stage,
        808.0,
        470.0,
        None,
        "THE SPIN HEART'S FOUR — PROVISIONAL, UNJUDGED HERE",
        10.5,
        true,
        pal.ink_dim,
        Justify::Left,
        fonts,
    );
    let shorts = ["payload write", "flag store", "flag load", "payload read"];
    let recorded = game.expedition.floor6.chambers[2].work.spin_annotations;
    for index in 0..4 {
        let chosen = recorded[index];
        let ordering = if chosen == 0 {
            "unrecorded".to_string()
        } else {
            let candidate = content::SPIN_CLAIMS[index].1[(chosen - 1) as usize];
            content::ORDERING_NAMES[candidate].to_string()
        };
        spawn_text(
            commands,
            stage,
            808.0,
            492.0 + index as f32 * 22.0,
            Some(424.0),
            &format!("{} — {}", shorts[index], ordering),
            10.0,
            false,
            pal.ink_dim,
            Justify::Left,
            fonts,
        );
    }
}

/// Chamber 4's panel: the book's eight steps with their
/// questions and the player's foretellings, and the
/// referee's standing.
fn build_f7c4(commands: &mut Commands, game: &Game, pal: &Pal, fonts: &Fonts, stage: Entity) {
    let work = &game.expedition.floor7.chambers[3].work;
    for (index, step) in content::ARC_SCRIPT.iter().enumerate() {
        let rect = geom::f7_step_row(index);
        let foretold = work.predictions[index];
        spawn_button(
            commands,
            stage,
            rect,
            &format!(
                "STEP {} — {}",
                index + 1,
                if foretold == 0 {
                    "—".to_string()
                } else {
                    foretold.to_string()
                }
            ),
            pal,
            foretold != 0,
            fonts,
        );
        spawn_text(
            commands,
            stage,
            rect.x + 4.0,
            rect.y + 33.0,
            Some(400.0),
            &format!("{} {}", step.action, step.question),
            10.0,
            false,
            pal.ink_dim,
            Justify::Left,
            fonts,
        );
    }
    spawn_text(
        commands,
        stage,
        808.0,
        470.0,
        Some(424.0),
        &format!(
            "Foretold: {} of 8. {}",
            work.predictions.iter().filter(|p| **p != 0).count(),
            if work.judged {
                "The referee's book has agreed, step for step."
            } else {
                "The referee judges the whole script at once."
            }
        ),
        12.0,
        false,
        pal.ink,
        Justify::Left,
        fonts,
    );
}

/// Chamber 5's panel: the six recorded histories with
/// their operations and the player's verdicts, and the
/// witness pairs for the one that will not order.
fn build_f7c5(commands: &mut Commands, game: &Game, pal: &Pal, fonts: &Fonts, stage: Entity) {
    let work = &game.expedition.floor7.chambers[4].work;
    for (index, history) in content::STACK_HISTORIES.iter().enumerate() {
        let rect = geom::f7_step_row(index);
        let verdict = work.verdicts[index];
        spawn_button(
            commands,
            stage,
            rect,
            &format!(
                "HISTORY {} — {}",
                index + 1,
                match verdict {
                    1 => "LINEARIZABLE",
                    2 => "NOT LINEARIZABLE",
                    _ => "UNENTERED",
                }
            ),
            pal,
            verdict != 0,
            fonts,
        );
        let ops: Vec<String> = history
            .iter()
            .map(|op| {
                let value = match op.value {
                    content::STACK_A => "A",
                    content::STACK_B => "B",
                    _ => "empty",
                };
                if op.push {
                    format!("push {value} [{}–{}]", op.start, op.end)
                } else {
                    format!("pop→{value} [{}–{}]", op.start, op.end)
                }
            })
            .collect();
        spawn_text(
            commands,
            stage,
            rect.x + 4.0,
            rect.y + 33.0,
            Some(420.0),
            &ops.join(" · "),
            10.0,
            false,
            pal.ink_dim,
            Justify::Left,
            fonts,
        );
    }
    let witness_rect = geom::f7_step_row(6);
    spawn_button(
        commands,
        stage,
        witness_rect,
        &format!(
            "WITNESS — {}",
            if work.witness == 0 {
                "UNNAMED".to_string()
            } else {
                let (a, b) = content::WITNESS_PAIRS[(work.witness - 1) as usize];
                format!("{a} / {b}")
            }
        ),
        pal,
        work.witness != 0,
        fonts,
    );
    spawn_text(
        commands,
        stage,
        witness_rect.x + 4.0,
        witness_rect.y + 33.0,
        Some(420.0),
        "Name the pair no order can reconcile — for the one history that will not order.",
        10.0,
        false,
        pal.ink_dim,
        Justify::Left,
        fonts,
    );
    spawn_text(
        commands,
        stage,
        808.0,
        470.0,
        Some(424.0),
        "No judge stamps this chamber: the diagnosis itself \
         recomputes every verdict against the referee's search \
         and the named witness. When it stands true, Prove it.",
        12.0,
        false,
        pal.ink,
        Justify::Left,
        fonts,
    );
}

/// The Standing Seamstress's hall: her three exhibits,
/// the waits-for chart's four edges, the queue's three
/// loads and its pressure exhibit, and the posted order
/// of the four claimables.
fn build_floor7_foe(commands: &mut Commands, game: &Game, pal: &Pal, fonts: &Fonts, stage: Entity) {
    build_menu_trigger(commands, game, pal, fonts, stage);
    build_room_base(
        commands,
        pal,
        fonts,
        stage,
        "The Standing Seamstress — the pattern that stands",
    );
    build_block(
        commands,
        pal,
        fonts,
        stage,
        geom::desk(),
        Color::srgb_u8(150, 120, 90),
        "THE STANDING LOOM",
        "its servants frozen mid-claim",
    );
    let stone = geom::stone();
    spawn_box(
        commands,
        stage,
        stone,
        Some(pal.card),
        Some((2.0, pal.edge)),
        0.0,
    );
    spawn_text(
        commands,
        stage,
        stone.x + 10.0,
        stone.y + 8.0,
        Some(stone.w - 20.0),
        "THE LOOMSTONE",
        12.0,
        true,
        pal.ink,
        Justify::Left,
        fonts,
    );
    spawn_text(
        commands,
        stage,
        stone.x + 10.0,
        stone.y + 30.0,
        Some(stone.w - 20.0),
        content::LOOMSTONE_TEXT,
        11.0,
        false,
        pal.ink_dim,
        Justify::Left,
        fonts,
    );
    let foe = &game.expedition.floor7.foe;
    spawn_text(
        commands,
        stage,
        56.0,
        100.0,
        None,
        "HER DEMONSTRATION — THREE EXHIBITS, IN ORDER",
        11.0,
        true,
        pal.ink_dim,
        Justify::Left,
        fonts,
    );
    for (exhibit, name) in content::FOE7_EXHIBITS.iter().enumerate() {
        let label = if foe.exhibits[exhibit] {
            format!("SHOWN — {name}")
        } else {
            format!("EXHIBIT — {name}")
        };
        spawn_button(
            commands,
            stage,
            geom::f7foe_exhibit_btn(exhibit),
            &label,
            pal,
            false,
            fonts,
        );
    }
    spawn_text(
        commands,
        stage,
        56.0,
        320.0,
        None,
        "AT CAPACITY — THE NEXT SEND WAITS",
        11.0,
        true,
        pal.ink_dim,
        Justify::Left,
        fonts,
    );
    spawn_button(
        commands,
        stage,
        geom::f7foe_pressure_btn(),
        if foe.pressure {
            "SHOWN — THE QUEUE STANDS FULL"
        } else {
            "FILL THE QUEUE"
        },
        pal,
        false,
        fonts,
    );
    spawn_text(
        commands,
        stage,
        380.0,
        72.0,
        None,
        "THE WAITS-FOR CHART — DRAW ITS EDGES",
        11.0,
        true,
        pal.ink_dim,
        Justify::Left,
        fonts,
    );
    for (edge, text) in content::FOE7_EDGES.iter().enumerate() {
        let label = if foe.edges[edge] {
            format!("DRAWN — {text}")
        } else {
            format!("EDGE — {text}")
        };
        spawn_button(
            commands,
            stage,
            geom::f7foe_edge_row(edge),
            &label,
            pal,
            foe.edges[edge],
            fonts,
        );
    }
    spawn_text(
        commands,
        stage,
        380.0,
        276.0,
        None,
        "THE QUEUE — THREE STATED LOADS",
        11.0,
        true,
        pal.ink_dim,
        Justify::Left,
        fonts,
    );
    for (load, (name, producers, per_producer)) in content::FOE7_LOADS.iter().enumerate() {
        let label = if foe.loads[load] {
            format!("WALKED — {} ({} × {})", name, producers, per_producer)
        } else {
            format!("WALK — {} ({} × {})", name, producers, per_producer)
        };
        spawn_button(
            commands,
            stage,
            geom::f7foe_load_row(load),
            &label,
            pal,
            foe.loads[load],
            fonts,
        );
    }
    spawn_text(
        commands,
        stage,
        340.0,
        476.0,
        None,
        "THE POSTED ORDER — RANK EVERY CLAIMABLE",
        11.0,
        true,
        pal.ink_dim,
        Justify::Left,
        fonts,
    );
    for (claimable, name) in content::FOE7_CLAIMABLES.iter().enumerate() {
        let rank = foe.order[claimable];
        spawn_button(
            commands,
            stage,
            geom::f7foe_order_btn(claimable),
            &format!(
                "{} — {}",
                name,
                if rank == 0 {
                    "UNRANKED".to_string()
                } else {
                    format!("RANK {rank}")
                }
            ),
            pal,
            rank != 0,
            fonts,
        );
    }
    spawn_text(
        commands,
        stage,
        808.0,
        84.0,
        None,
        "The Demonstration's Standing",
        14.0,
        true,
        pal.ink,
        Justify::Left,
        fonts,
    );
    spawn_text(
        commands,
        stage,
        808.0,
        116.0,
        Some(424.0),
        &format!(
            "Class #15 — Two Porters, One Stairwell. Ansel claims North \
             then South; Berta, South then North. Exhibits shown: {} of \
             3. The loom's run: {}. Loads reconciled: {} of 3. The posted \
             order: {}. The gate: {}.",
            foe.exhibits.iter().filter(|shown| **shown).count(),
            if foe.loom_run {
                "the deadlock found, on the loom itself"
            } else {
                "not yet run"
            },
            foe.loads.iter().filter(|walked| **walked).count(),
            if game.expedition.floor7_foe_order_holds() {
                "holds — the loom finds no deadlock under it"
            } else {
                "does not yet hold"
            },
            if foe.gate_passed {
                "walked — the seal may be pressed"
            } else {
                "unwalked"
            },
        ),
        12.0,
        false,
        pal.ink,
        Justify::Left,
        fonts,
    );
    spawn_text(
        commands,
        stage,
        808.0,
        470.0,
        Some(424.0),
        if foe.state == FoeState::Fallen {
            "She sits in the first chair by the door, demonstrator \
             still — and the hall breathes like a workshop again."
        } else if game.seal_armed() {
            "The seal is raised — the standing panel at the stair \
             foot holds the confirm."
        } else {
            "When the demonstration stands complete and the queue \
             stands walked, press the seal at the stair foot."
        },
        12.0,
        false,
        pal.ink_dim,
        Justify::Left,
        fonts,
    );
}

fn build_floor7_hub(commands: &mut Commands, game: &Game, pal: &Pal, fonts: &Fonts, stage: Entity) {
    build_menu_trigger(commands, game, pal, fonts, stage);
    build_room_base(
        commands,
        pal,
        fonts,
        stage,
        "The Loom of Many Hands — five halls of looms and charters",
    );

    for (index, meta) in content::LOOM_CHAMBERS.iter().enumerate() {
        let rect = geom::door_chamber(index);
        let state = game.expedition.floor7.chambers[index].state;
        spawn_box(
            commands,
            stage,
            rect,
            Some(pal.card),
            Some((2.0, pal.edge)),
            0.0,
        );
        spawn_text_centered(
            commands,
            stage,
            rect.cx(),
            rect.y + 6.0,
            rect.w,
            &format!("CHAMBER {}", index + 1),
            10.5,
            true,
            pal.ink,
            fonts,
        );
        spawn_text_centered(
            commands,
            stage,
            rect.cx(),
            rect.y + 24.0,
            rect.w - 8.0,
            meta.name,
            10.5,
            false,
            pal.ink,
            fonts,
        );
        let (tag, color) = match state {
            ChamberState::Repaired => ("REPAIRED", pal.good),
            ChamberState::Diagnosed => ("PROOF FILED", pal.accent),
            ChamberState::Unworked => ("", pal.ink_dim),
        };
        if !tag.is_empty() {
            spawn_text_centered(
                commands,
                stage,
                rect.cx(),
                rect.y + 64.0,
                rect.w,
                tag,
                10.5,
                true,
                color,
                fonts,
            );
        }
    }

    let stone = geom::camp_stone();
    spawn_box(
        commands,
        stage,
        stone,
        Some(Color::srgb_u8(140, 140, 148)),
        Some((2.0, pal.ink_dim)),
        0.0,
    );
    spawn_text_centered(
        commands,
        stage,
        stone.cx(),
        stone.y + 12.0,
        stone.w,
        "THE",
        11.0,
        true,
        pal.ink,
        fonts,
    );
    spawn_text_centered(
        commands,
        stage,
        stone.cx(),
        stone.y + 26.0,
        stone.w,
        "FLOOR",
        11.0,
        true,
        pal.ink,
        fonts,
    );

    spawn_box(
        commands,
        stage,
        rects::PANEL,
        Some(pal.panel),
        Some((2.0, pal.edge)),
        0.0,
    );
    spawn_text(
        commands,
        stage,
        808.0,
        84.0,
        None,
        "The Loom of Many Hands",
        19.0,
        true,
        pal.ink,
        Justify::Left,
        fonts,
    );
    spawn_text(
        commands,
        stage,
        808.0,
        112.0,
        None,
        "Keeper: Threadweaver · Domain 7 — Concurrency & Atomics",
        12.5,
        false,
        pal.ink_dim,
        Justify::Left,
        fonts,
    );
    spawn_text(
        commands,
        stage,
        808.0,
        150.0,
        None,
        "THE CHAMBERS",
        12.0,
        true,
        pal.ink_dim,
        Justify::Left,
        fonts,
    );
    let mut y = 176.0;
    for (index, meta) in content::LOOM_CHAMBERS.iter().enumerate() {
        let state = game.expedition.floor7.chambers[index].state;
        let suffix = match state {
            ChamberState::Repaired => " · REPAIRED",
            ChamberState::Diagnosed => " · PROOF FILED",
            ChamberState::Unworked => "",
        };
        spawn_text(
            commands,
            stage,
            808.0,
            y,
            None,
            &format!("○ Chamber {} — {}{}", index + 1, meta.name, suffix),
            12.5,
            false,
            pal.ink,
            Justify::Left,
            fonts,
        );
        y += 24.0;
    }
    let foe_door = geom::door_foe7();
    spawn_box(
        commands,
        stage,
        foe_door,
        Some(pal.card),
        Some((2.0, pal.edge)),
        0.0,
    );
    spawn_text_centered(
        commands,
        stage,
        foe_door.x,
        foe_door.y + 10.0,
        foe_door.w,
        "THE FOE",
        11.0,
        true,
        pal.ink_dim,
        fonts,
    );
    spawn_text_centered(
        commands,
        stage,
        foe_door.x,
        foe_door.y + 28.0,
        foe_door.w - 8.0,
        "The Standing Seamstress",
        14.0,
        true,
        pal.ink,
        fonts,
    );
    let foe7_tag = match game.expedition.floor7.foe.state {
        FoeState::Fallen => "SEATED",
        FoeState::Exposed => "EXPOSED",
        FoeState::Standing => "",
    };
    if !foe7_tag.is_empty() {
        spawn_text_centered(
            commands,
            stage,
            foe_door.x,
            foe_door.y + 56.0,
            foe_door.w,
            foe7_tag,
            11.0,
            true,
            pal.good,
            fonts,
        );
    }
    let foe_word = match game.expedition.floor7.foe.state {
        FoeState::Fallen => format!(
            "FALLEN — {}",
            game.expedition
                .floor7
                .foe
                .fallen_date
                .clone()
                .unwrap_or_default()
        ),
        FoeState::Exposed => "EXPOSED".to_string(),
        FoeState::Standing => "standing".to_string(),
    };
    spawn_text(
        commands,
        stage,
        808.0,
        y + 12.0,
        None,
        &format!("■ The Loom of Many Hands — FOE · {foe_word}"),
        12.5,
        true,
        pal.ink,
        Justify::Left,
        fonts,
    );
}
fn build_floor8_hub(commands: &mut Commands, game: &Game, pal: &Pal, fonts: &Fonts, stage: Entity) {
    build_menu_trigger(commands, game, pal, fonts, stage);
    build_room_base(
        commands,
        pal,
        fonts,
        stage,
        "The Stillroom of Hours — suspended bells and sleeping messengers",
    );
    for (index, meta) in content::HOUR_CHAMBERS.iter().enumerate() {
        let rect = geom::door_chamber(index);
        spawn_box(
            commands,
            stage,
            rect,
            Some(pal.card),
            Some((2.0, pal.edge)),
            0.0,
        );
        spawn_text_centered(
            commands,
            stage,
            rect.cx(),
            rect.y + 4.0,
            rect.w - 8.0,
            meta.name,
            10.0,
            false,
            pal.ink,
            fonts,
        );
        spawn_text_centered(
            commands,
            stage,
            rect.cx(),
            rect.y + 42.0,
            rect.w,
            &format!(
                "{} · {:?}",
                index + 1,
                game.expedition.floor8.chambers[index].state
            ),
            9.0,
            true,
            pal.ink_dim,
            fonts,
        );
        // The predecessor chain, drawn across a locked
        // chamber's block (boundaries rung).
        if index > 0 && game.expedition.floor8.chambers[index - 1].state != ChamberState::Repaired {
            draw_chain_strip(commands, stage, rect, pal, fonts, index as u8);
        }
    }
    build_block(
        commands,
        pal,
        fonts,
        stage,
        geom::door_foe(),
        pal.wax,
        "THE SUSPENDED HOUR",
        &format!("{:?}", game.expedition.floor8.foe.state),
    );
    build_block(
        commands,
        pal,
        fonts,
        stage,
        geom::camp_stone(),
        pal.card,
        "CAMP",
        "rest and save",
    );
}

fn build_floor9_hub(commands: &mut Commands, game: &Game, pal: &Pal, fonts: &Fonts, stage: Entity) {
    build_menu_trigger(commands, game, pal, fonts, stage);
    build_room_base(
        commands,
        pal,
        fonts,
        stage,
        "The Hoard Beneath — vault-mines of collections and allocators",
    );
    for (index, meta) in content::HOARD_CHAMBERS.iter().enumerate() {
        let rect = geom::door_chamber(index);
        spawn_box(
            commands,
            stage,
            rect,
            Some(pal.card),
            Some((2.0, pal.edge)),
            0.0,
        );
        spawn_text_centered(
            commands,
            stage,
            rect.cx(),
            rect.y + 4.0,
            rect.w - 8.0,
            meta.name,
            10.0,
            false,
            pal.ink,
            fonts,
        );
        spawn_text_centered(
            commands,
            stage,
            rect.cx(),
            rect.y + 42.0,
            rect.w,
            &format!(
                "{} · {:?}",
                index + 1,
                game.expedition.floor9.chambers[index].state
            ),
            9.0,
            true,
            pal.ink_dim,
            fonts,
        );
        // The predecessor chain, drawn across a locked
        // chamber's block (boundaries rung).
        if index > 0 && game.expedition.floor9.chambers[index - 1].state != ChamberState::Repaired {
            draw_chain_strip(commands, stage, rect, pal, fonts, index as u8);
        }
    }
    build_block(
        commands,
        pal,
        fonts,
        stage,
        geom::door_foe(),
        pal.wax,
        "THE HOARD BENEATH",
        &format!("{:?}", game.expedition.floor9.foe.state),
    );
    build_block(
        commands,
        pal,
        fonts,
        stage,
        geom::camp_stone(),
        pal.card,
        "CAMP",
        "rest and save",
    );
}

fn build_floor10_hub(
    commands: &mut Commands,
    game: &Game,
    pal: &Pal,
    fonts: &Fonts,
    stage: Entity,
) {
    build_menu_trigger(commands, game, pal, fonts, stage);
    build_room_base(
        commands,
        pal,
        fonts,
        stage,
        "The Treaty of Two Tongues — where two languages describe one type",
    );
    for (index, meta) in content::TREATY_CHAMBERS.iter().enumerate() {
        let rect = geom::door_chamber(index);
        spawn_box(
            commands,
            stage,
            rect,
            Some(pal.card),
            Some((2.0, pal.edge)),
            0.0,
        );
        spawn_text_centered(
            commands,
            stage,
            rect.cx(),
            rect.y + 4.0,
            rect.w - 8.0,
            meta.name,
            10.0,
            false,
            pal.ink,
            fonts,
        );
        spawn_text_centered(
            commands,
            stage,
            rect.cx(),
            rect.y + 42.0,
            rect.w,
            &format!(
                "{} · {:?}",
                index + 1,
                game.expedition.floor10.chambers[index].state
            ),
            9.0,
            true,
            pal.ink_dim,
            fonts,
        );
        // The predecessor chain, drawn across a locked
        // chamber's block (boundaries rung).
        if index > 0 && game.expedition.floor10.chambers[index - 1].state != ChamberState::Repaired
        {
            draw_chain_strip(commands, stage, rect, pal, fonts, index as u8);
        }
    }
    build_block(
        commands,
        pal,
        fonts,
        stage,
        geom::door_foe(),
        pal.wax,
        "THE TREATY OF TWO TONGUES",
        &format!("{:?}", game.expedition.floor10.foe.state),
    );
    build_block(
        commands,
        pal,
        fonts,
        stage,
        geom::camp_stone(),
        pal.card,
        "CAMP",
        "rest and save",
    );
}

fn build_floor10_chamber(
    commands: &mut Commands,
    game: &Game,
    pal: &Pal,
    fonts: &Fonts,
    stage: Entity,
    index: usize,
) {
    let meta = &content::TREATY_CHAMBERS[index];
    build_menu_trigger(commands, game, pal, fonts, stage);
    build_room_base(commands, pal, fonts, stage, meta.name);
    build_panel_header(
        commands,
        pal,
        fonts,
        stage,
        meta.name,
        content::FLOOR10_KEEPER,
    );
    let progress = &game.expedition.floor10.chambers[index];
    build_slot(
        commands,
        pal,
        fonts,
        stage,
        progress.state,
        meta.slot_wants,
        progress.facet,
    );
    build_block(
        commands,
        pal,
        fonts,
        stage,
        geom::desk(),
        pal.card,
        meta.inscription_title,
        "read the inscription",
    );
    spawn_button(
        commands,
        stage,
        geom::floor10_return(),
        "Return to the Treaty",
        pal,
        false,
        fonts,
    );
    for (_, rect, label) in crate::game::floor10_controls(game, index) {
        spawn_button(commands, stage, rect, &label, pal, false, fonts);
    }
    spawn_button(
        commands,
        stage,
        rects::RESET_BTN,
        "Reset chamber",
        pal,
        false,
        fonts,
    );
    build_block(
        commands,
        pal,
        fonts,
        stage,
        geom::stone(),
        pal.card,
        "THE RULE",
        "read the inscription",
    );
}

fn build_floor10_foe(
    commands: &mut Commands,
    game: &Game,
    pal: &Pal,
    fonts: &Fonts,
    stage: Entity,
) {
    build_menu_trigger(commands, game, pal, fonts, stage);
    build_room_base(
        commands,
        pal,
        fonts,
        stage,
        "The Treaty of Two Tongues — the sieve sorts by appearance",
    );
    build_panel_header(
        commands,
        pal,
        fonts,
        stage,
        "The Treatystone",
        "Type is what a thing is; representation is what it looks like.",
    );
    build_block(
        commands,
        pal,
        fonts,
        stage,
        geom::desk(),
        pal.card,
        "TREATY DESK",
        "read the inscription",
    );
    build_block(
        commands,
        pal,
        fonts,
        stage,
        geom::stone(),
        pal.card,
        "THE RULE",
        "read the inscription",
    );
    for (_, r, label) in crate::game::floor10_foe_controls(game) {
        spawn_button(commands, stage, r, &label, pal, false, fonts);
    }
}

fn build_floor11_foe(
    commands: &mut Commands,
    game: &Game,
    pal: &Pal,
    fonts: &Fonts,
    stage: Entity,
) {
    build_menu_trigger(commands, game, pal, fonts, stage);
    build_room_base(
        commands,
        pal,
        fonts,
        stage,
        "The Second Tongue — the press summarizes what the brief did not name",
    );
    build_panel_header(
        commands,
        pal,
        fonts,
        stage,
        "The Runestone",
        "Exhaustiveness is a census.",
    );
    build_block(
        commands,
        pal,
        fonts,
        stage,
        geom::desk(),
        pal.card,
        "PRESS DESK",
        "read the inscription",
    );
    build_block(
        commands,
        pal,
        fonts,
        stage,
        geom::stone(),
        pal.card,
        "THE RULE",
        "read the inscription",
    );
    for (_, r, label) in crate::game::floor11_foe_controls(game) {
        spawn_button(commands, stage, r, &label, pal, false, fonts);
    }
}
fn build_floor12_foe(
    commands: &mut Commands,
    game: &Game,
    pal: &Pal,
    fonts: &Fonts,
    stage: Entity,
) {
    build_menu_trigger(commands, game, pal, fonts, stage);
    build_room_base(
        commands,
        pal,
        fonts,
        stage,
        "The Cell Without Windows — two halves, each signed complete, never built whole",
    );
    build_panel_header(
        commands,
        pal,
        fonts,
        stage,
        "The Cell Without Windows",
        "Wholes that cannot be built in halves.",
    );
    build_block(
        commands,
        pal,
        fonts,
        stage,
        geom::desk(),
        pal.card,
        "CELL DESK",
        "read the inscription",
    );
    build_block(
        commands,
        pal,
        fonts,
        stage,
        geom::stone(),
        pal.card,
        "THE RULE",
        "read the inscription",
    );
    for (_, r, label) in crate::game::floor12_foe_controls(game) {
        spawn_button(commands, stage, r, &label, pal, false, fonts);
    }
}
fn build_floor9_chamber(
    commands: &mut Commands,
    game: &Game,
    pal: &Pal,
    fonts: &Fonts,
    stage: Entity,
    index: usize,
) {
    let meta = &content::HOARD_CHAMBERS[index];
    build_menu_trigger(commands, game, pal, fonts, stage);
    build_room_base(commands, pal, fonts, stage, meta.name);
    build_panel_header(
        commands,
        pal,
        fonts,
        stage,
        meta.name,
        content::FLOOR9_KEEPER,
    );
    let progress = &game.expedition.floor9.chambers[index];
    build_slot(
        commands,
        pal,
        fonts,
        stage,
        progress.state,
        meta.slot_wants,
        progress.facet,
    );
    build_block(
        commands,
        pal,
        fonts,
        stage,
        geom::desk(),
        pal.card,
        meta.inscription_title,
        "read the inscription",
    );
    spawn_button(
        commands,
        stage,
        geom::floor9_return(),
        "Return to the Hoard",
        pal,
        false,
        fonts,
    );
    for (_, rect, label) in crate::game::floor9_controls(game, index) {
        spawn_button(commands, stage, rect, &label, pal, false, fonts);
    }
    spawn_button(
        commands,
        stage,
        rects::RESET_BTN,
        "Reset chamber",
        pal,
        false,
        fonts,
    );
    build_block(
        commands,
        pal,
        fonts,
        stage,
        geom::stone(),
        pal.card,
        "THE RULE",
        "read the inscription",
    );
    if index == 0 {
        let (_, costs) = crate::puzzles::hoard_shelf_trace();
        spawn_text(
            commands,
            stage,
            40.0,
            142.0,
            Some(450.0),
            &format!(
                "Reserve {} · seals {:?}\nCOPY COST per push {:?}; total {}",
                content::F9_RESERVE,
                content::F9_CRATES,
                costs,
                costs.iter().sum::<usize>()
            ),
            12.0,
            false,
            pal.ink,
            Justify::Left,
            fonts,
        );
        spawn_text(
            commands,
            stage,
            380.0,
            360.0,
            Some(376.0),
            &crate::puzzles::hoard_boundary_exhibit(),
            12.0,
            false,
            pal.ink,
            Justify::Left,
            fonts,
        );
    } else if index == 1 {
        // Scattered identity cards: links are explicit identities, never spatial arrows.
        for (node, name) in content::F9_NODES.iter().enumerate() {
            let (x, y) = [
                (40.0, 150.0),
                (240.0, 210.0),
                (40.0, 290.0),
                (250.0, 350.0),
                (40.0, 420.0),
                (250.0, 480.0),
            ][node];
            let next = content::F9_LINKS[node];
            let tail = if next == 255 {
                "none"
            } else {
                content::F9_NODES[usize::from(next)]
            };
            spawn_text(
                commands,
                stage,
                x,
                y,
                Some(120.0),
                &format!("Node {node}: {name}\nnext identity: {tail}"),
                12.0,
                true,
                pal.ink,
                Justify::Left,
                fonts,
            );
        }
        spawn_text(
            commands,
            stage,
            380.0,
            350.0,
            Some(376.0),
            &format!(
                "Heads: Ash, Copper, Dusk. Walk in that order; assign slots on first visit.\n{}",
                content::F9_CHAIN_WALL
            ),
            12.0,
            false,
            pal.ink,
            Justify::Left,
            fonts,
        );
    }
    if index == 2 {
        let (_, flood) = crate::puzzles::hoard_cellar_trace();
        let record = if progress.work.watched {
            format!(
                "{}\nFlood total {}",
                crate::puzzles::hoard_cellar_lantern(),
                if progress.work.judged {
                    flood.to_string()
                } else {
                    "not run / record changed".into()
                }
            )
        } else {
            "Place the keys to light the real probe walks.".into()
        };
        spawn_text(
            commands,
            stage,
            40.0,
            150.0,
            Some(330.0),
            &format!(
                "Capacity {} slots; keys {:?}.\nFlood: {:?} in a separate fresh cellar. Each lands on the same probe line.\n{record}",
                content::F9_CELLAR_CAPACITY,
                content::F9_CELLAR_KEYS,
                content::F9_FLOOD_KEYS
            ),
            14.0,
            false,
            pal.ink,
            Justify::Left,
            fonts,
        );
    } else if index == 4 {
        let complete = progress.work.blocks == crate::puzzles::hoard_intern_transcript(true).0
            && usize::from(progress.work.last_mile) == crate::puzzles::hoard_last_mile();
        let (handles, count) = crate::puzzles::hoard_intern_transcript(complete);
        let pack = content::PACK_ITEMS
            .iter()
            .enumerate()
            .map(|(i, p)| format!("{i}: {}", p.name))
            .collect::<Vec<_>>()
            .join("\n");
        spawn_text(
            commands,
            stage,
            40.0,
            146.0,
            Some(330.0),
            &pack,
            15.0,
            false,
            pal.ink,
            Justify::Left,
            fonts,
        );
        spawn_text(
            commands,
            stage,
            40.0,
            350.0,
            Some(330.0),
            &format!(
                "Current transcript: {handles:?}\nReal blocks_used: {count}\n255 = not interned. Find the absent string, then the arena issues its missing block. All eight assignments must match. Blocks reset as one; duplicates reuse handles."
            ),
            14.0,
            false,
            pal.ink,
            Justify::Left,
            fonts,
        );
    } else if index == 3 {
        let slate = content::STEWARD_WORKLOAD
            .iter()
            .enumerate()
            .map(|(i, (_, name, face))| format!("{}. {name} · face {face}", i + 1))
            .collect::<Vec<_>>()
            .join("\n");
        spawn_text(
            commands,
            stage,
            40.0,
            146.0,
            Some(330.0),
            &slate,
            14.0,
            false,
            pal.ink,
            Justify::Left,
            fonts,
        );
        spawn_text(
            commands,
            stage,
            380.0,
            150.0,
            Some(376.0),
            content::STEWARD_RULE,
            14.0,
            false,
            pal.ink,
            Justify::Left,
            fonts,
        );
        spawn_text(
            commands,
            stage,
            808.0,
            380.0,
            Some(436.0),
            &format!(
                "Run: {} · pending miss: {}\nAccepted attribution: {}",
                progress.work.ran,
                progress.work.steward_missed,
                progress.work.misses_explained[content::STEWARD_TRAP_OP]
            ),
            12.0,
            false,
            pal.ink,
            Justify::Left,
            fonts,
        );
    }
    build_seal(
        commands,
        game,
        pal,
        fonts,
        stage,
        progress.state == ChamberState::Diagnosed,
        "Repair the proven record",
    );
}

fn build_floor5_hub(commands: &mut Commands, game: &Game, pal: &Pal, fonts: &Fonts, stage: Entity) {
    build_menu_trigger(commands, game, pal, fonts, stage);
    build_room_base(
        commands,
        pal,
        fonts,
        stage,
        "The Veilworks — five workshops behind the gauze",
    );

    for (index, meta) in content::VEIL_CHAMBERS.iter().enumerate() {
        let rect = geom::door_chamber(index);
        let state = game.expedition.floor5.chambers[index].state;
        spawn_box(
            commands,
            stage,
            rect,
            Some(pal.card),
            Some((2.0, pal.edge)),
            0.0,
        );
        spawn_text_centered(
            commands,
            stage,
            rect.cx(),
            rect.y + 6.0,
            rect.w,
            &format!("CHAMBER {}", index + 1),
            10.5,
            true,
            pal.ink,
            fonts,
        );
        spawn_text_centered(
            commands,
            stage,
            rect.cx(),
            rect.y + 24.0,
            rect.w - 8.0,
            meta.name,
            10.5,
            false,
            pal.ink,
            fonts,
        );
        let (tag, color) = match state {
            ChamberState::Repaired => ("REPAIRED", pal.good),
            ChamberState::Diagnosed => ("PROOF FILED", pal.accent),
            ChamberState::Unworked => ("", pal.ink_dim),
        };
        if !tag.is_empty() {
            spawn_text_centered(
                commands,
                stage,
                rect.cx(),
                rect.y + 64.0,
                rect.w,
                tag,
                10.5,
                true,
                color,
                fonts,
            );
        }
    }

    let stone = geom::camp_stone();
    spawn_box(
        commands,
        stage,
        stone,
        Some(Color::srgb_u8(140, 140, 148)),
        Some((2.0, pal.ink_dim)),
        0.0,
    );
    spawn_text_centered(
        commands,
        stage,
        stone.cx(),
        stone.y + 12.0,
        stone.w,
        "THE",
        11.0,
        true,
        pal.ink,
        fonts,
    );
    spawn_text_centered(
        commands,
        stage,
        stone.cx(),
        stone.y + 26.0,
        stone.w,
        "FLOOR",
        11.0,
        true,
        pal.ink,
        fonts,
    );

    let foe_door = geom::door_foe5();
    spawn_box(
        commands,
        stage,
        foe_door,
        Some(pal.card),
        Some((2.0, pal.edge)),
        0.0,
    );
    spawn_text_centered(
        commands,
        stage,
        foe_door.x,
        foe_door.y + 10.0,
        foe_door.w,
        "THE FOE",
        11.0,
        true,
        pal.ink_dim,
        fonts,
    );
    spawn_text_centered(
        commands,
        stage,
        foe_door.x,
        foe_door.y + 28.0,
        foe_door.w - 8.0,
        "The Thing Behind the Veil",
        14.0,
        true,
        pal.ink,
        fonts,
    );
    let foe5_tag = match game.expedition.floor5.foe.state {
        FoeState::Fallen => "FALLEN",
        FoeState::Exposed => "EXPOSED",
        FoeState::Standing => "",
    };
    if !foe5_tag.is_empty() {
        spawn_text_centered(
            commands,
            stage,
            foe_door.x,
            foe_door.y + 88.0,
            foe_door.w,
            foe5_tag,
            11.0,
            true,
            pal.good,
            fonts,
        );
    }

    spawn_box(
        commands,
        stage,
        rects::PANEL,
        Some(pal.panel),
        Some((2.0, pal.edge)),
        0.0,
    );
    spawn_text(
        commands,
        stage,
        808.0,
        84.0,
        None,
        "The Veilworks",
        19.0,
        true,
        pal.ink,
        Justify::Left,
        fonts,
    );
    spawn_text(
        commands,
        stage,
        808.0,
        112.0,
        None,
        "Keeper: the Veilwalker · Domain 5 — Unsafe Rust & the aliasing model",
        12.5,
        false,
        pal.ink_dim,
        Justify::Left,
        fonts,
    );
    spawn_text(
        commands,
        stage,
        808.0,
        150.0,
        None,
        "THE CHAMBERS",
        12.0,
        true,
        pal.ink_dim,
        Justify::Left,
        fonts,
    );
    let mut y = 176.0;
    for (index, meta) in content::VEIL_CHAMBERS.iter().enumerate() {
        let state = game.expedition.floor5.chambers[index].state;
        let suffix = match state {
            ChamberState::Repaired => " · REPAIRED",
            ChamberState::Diagnosed => " · PROOF FILED",
            ChamberState::Unworked => "",
        };
        spawn_text(
            commands,
            stage,
            808.0,
            y,
            None,
            &format!("○ Chamber {} — {}{}", index + 1, meta.name, suffix),
            12.5,
            false,
            pal.ink,
            Justify::Left,
            fonts,
        );
        y += 24.0;
    }
    let foe_word = match game.expedition.floor5.foe.state {
        FoeState::Fallen => format!(
            "FALLEN — {}",
            game.expedition
                .floor5
                .foe
                .fallen_date
                .clone()
                .unwrap_or_default()
        ),
        FoeState::Exposed => "EXPOSED".to_string(),
        FoeState::Standing => "standing".to_string(),
    };
    spawn_text(
        commands,
        stage,
        808.0,
        y + 12.0,
        None,
        &format!("■ The Thing Behind the Veil — FOE · {foe_word}"),
        12.5,
        true,
        pal.ink,
        Justify::Left,
        fonts,
    );
    build_block_bounded(
        commands,
        pal,
        fonts,
        stage,
        geom::door_floor9(),
        pal.card,
        content::FLOOR9_NAME,
        game.expedition.floor9_reachable(),
        &floor_boundary(&game.expedition, 9),
    );
    build_block_bounded(
        commands,
        pal,
        fonts,
        stage,
        geom::door_floor10(),
        pal.card,
        content::FLOOR10_NAME,
        game.expedition.floor10_reachable(),
        &floor_boundary(&game.expedition, 10),
    );
    build_block_bounded(
        commands,
        pal,
        fonts,
        stage,
        geom::door_floor12(),
        pal.card,
        "FLOOR 12 · The Cell Without Windows",
        game.expedition.floor12_reachable(),
        &floor_boundary(&game.expedition, 12),
    );
    // The heart and loom doors stand on this hub too — until
    // this rung they had hit targets and handlers but no drawn
    // door at all (found gap, boundaries census). They are
    // drawn now, as blocks like their siblings, wearing their
    // named-material boundaries.
    build_block_bounded(
        commands,
        pal,
        fonts,
        stage,
        geom::door_floor6(),
        pal.card,
        content::FLOOR6_NAME,
        game.expedition.floor6_reachable(),
        &floor_boundary(&game.expedition, 6),
    );
    build_block_bounded(
        commands,
        pal,
        fonts,
        stage,
        geom::door_floor7(),
        pal.card,
        content::FLOOR7_NAME,
        game.expedition.floor7_reachable(),
        &floor_boundary(&game.expedition, 7),
    );
}

fn build_floor4_hub(commands: &mut Commands, game: &Game, pal: &Pal, fonts: &Fonts, stage: Entity) {
    build_menu_trigger(commands, game, pal, fonts, stage);
    build_room_base(
        commands,
        pal,
        fonts,
        stage,
        "The Foundation Galleries — five chambers under the plumb line",
    );

    for (index, meta) in content::FOUNDATION_CHAMBERS.iter().enumerate() {
        let rect = geom::door_chamber(index);
        let state = game.expedition.floor4.chambers[index].state;
        spawn_box(
            commands,
            stage,
            rect,
            Some(pal.card),
            Some((2.0, pal.edge)),
            0.0,
        );
        spawn_text_centered(
            commands,
            stage,
            rect.cx(),
            rect.y + 6.0,
            rect.w,
            &format!("CHAMBER {}", index + 1),
            10.5,
            true,
            pal.ink,
            fonts,
        );
        spawn_text_centered(
            commands,
            stage,
            rect.cx(),
            rect.y + 24.0,
            rect.w - 8.0,
            meta.name,
            10.5,
            false,
            pal.ink,
            fonts,
        );
        let (tag, color) = match state {
            ChamberState::Repaired => ("REPAIRED", pal.good),
            ChamberState::Diagnosed => ("PROOF FILED", pal.accent),
            ChamberState::Unworked => ("", pal.ink_dim),
        };
        if !tag.is_empty() {
            spawn_text_centered(
                commands,
                stage,
                rect.cx(),
                rect.y + 64.0,
                rect.w,
                tag,
                10.5,
                true,
                color,
                fonts,
            );
        }
    }

    let stone = geom::camp_stone();
    spawn_box(
        commands,
        stage,
        stone,
        Some(Color::srgb_u8(140, 140, 148)),
        Some((2.0, pal.ink_dim)),
        0.0,
    );
    spawn_text_centered(
        commands,
        stage,
        stone.cx(),
        stone.y + 12.0,
        stone.w,
        "THE",
        11.0,
        true,
        pal.ink,
        fonts,
    );
    spawn_text_centered(
        commands,
        stage,
        stone.cx(),
        stone.y + 26.0,
        stone.w,
        "FLOOR",
        11.0,
        true,
        pal.ink,
        fonts,
    );

    let foe_door = geom::door_foe4();
    spawn_box(
        commands,
        stage,
        foe_door,
        Some(pal.card),
        Some((2.0, pal.edge)),
        0.0,
    );
    spawn_text_centered(
        commands,
        stage,
        foe_door.x,
        foe_door.y + 10.0,
        foe_door.w,
        "THE FOE",
        11.0,
        true,
        pal.ink_dim,
        fonts,
    );
    spawn_text_centered(
        commands,
        stage,
        foe_door.x,
        foe_door.y + 28.0,
        foe_door.w - 8.0,
        "The Crooked Foundation",
        14.0,
        true,
        pal.ink,
        fonts,
    );
    let foe4_tag = match game.expedition.floor4.foe.state {
        FoeState::Fallen => "FALLEN",
        FoeState::Exposed => "EXPOSED",
        FoeState::Standing => "",
    };
    if !foe4_tag.is_empty() {
        spawn_text_centered(
            commands,
            stage,
            foe_door.x,
            foe_door.y + 88.0,
            foe_door.w,
            foe4_tag,
            11.0,
            true,
            pal.good,
            fonts,
        );
    }
    spawn_box(
        commands,
        stage,
        rects::PANEL,
        Some(pal.panel),
        Some((2.0, pal.edge)),
        0.0,
    );
    spawn_text(
        commands,
        stage,
        808.0,
        84.0,
        None,
        "The Foundation Galleries",
        19.0,
        true,
        pal.ink,
        Justify::Left,
        fonts,
    );
    spawn_text(
        commands,
        stage,
        808.0,
        112.0,
        None,
        "Keeper: the Plumbmason · Domain 4 — Memory layout",
        12.5,
        false,
        pal.ink_dim,
        Justify::Left,
        fonts,
    );
    spawn_text(
        commands,
        stage,
        808.0,
        150.0,
        None,
        "THE CHAMBERS",
        12.0,
        true,
        pal.ink_dim,
        Justify::Left,
        fonts,
    );
    let mut y = 176.0;
    for (index, meta) in content::FOUNDATION_CHAMBERS.iter().enumerate() {
        let state = game.expedition.floor4.chambers[index].state;
        let suffix = match state {
            ChamberState::Repaired => " · REPAIRED",
            ChamberState::Diagnosed => " · PROOF FILED",
            ChamberState::Unworked => "",
        };
        spawn_text(
            commands,
            stage,
            808.0,
            y,
            None,
            &format!("○ Chamber {} — {}{}", index + 1, meta.name, suffix),
            12.5,
            false,
            pal.ink,
            Justify::Left,
            fonts,
        );
        y += 24.0;
    }
    let foe_word = match game.expedition.floor4.foe.state {
        FoeState::Fallen => format!(
            "FALLEN — {}",
            game.expedition
                .floor4
                .foe
                .fallen_date
                .clone()
                .unwrap_or_default()
        ),
        FoeState::Exposed => "EXPOSED".to_string(),
        FoeState::Standing => "standing".to_string(),
    };
    spawn_text(
        commands,
        stage,
        808.0,
        y + 12.0,
        None,
        &format!("■ The Crooked Foundation — FOE · {foe_word}"),
        12.5,
        true,
        pal.ink,
        Justify::Left,
        fonts,
    );
    // The gauze door stands on this hub — until this rung it
    // had a hit target and a handler but no drawn door at all
    // (found gap, boundaries census). Drawn now, wearing its
    // gauze and Floor 4's slab while the Foundation stands
    // incomplete.
    build_block_bounded(
        commands,
        pal,
        fonts,
        stage,
        geom::door_floor5(),
        pal.card,
        content::FLOOR5_NAME,
        game.expedition.floor5_reachable(),
        &floor_boundary(&game.expedition, 5),
    );
}

/// Floor 2's FOE chamber: the admission desk — the audit table,
/// the brazier calibration, and the Desk's gate.
fn build_foe2(commands: &mut Commands, game: &Game, pal: &Pal, fonts: &Fonts, stage: Entity) {
    build_menu_trigger(commands, game, pal, fonts, stage);
    build_room_base(
        commands,
        pal,
        fonts,
        stage,
        "The Menagerie — the admission desk",
    );
    build_block(
        commands,
        pal,
        fonts,
        stage,
        geom::desk(),
        Color::srgb_u8(96, 110, 84),
        "THE DESK",
        "the demonstration",
    );
    let stone = geom::stone();
    spawn_box(
        commands,
        stage,
        stone,
        Some(Color::srgb_u8(140, 140, 148)),
        Some((2.0, pal.ink_dim)),
        0.0,
    );
    spawn_text_centered(
        commands,
        stage,
        stone.cx(),
        stone.y + 12.0,
        stone.w,
        "THE",
        11.0,
        true,
        pal.ink,
        fonts,
    );
    spawn_text_centered(
        commands,
        stage,
        stone.cx(),
        stone.y + 26.0,
        stone.w,
        "RULE",
        11.0,
        true,
        pal.ink,
        fonts,
    );
    build_panel_header(
        commands,
        pal,
        fonts,
        stage,
        "The Menagerie",
        "FOE of Floor 2 — audit, calibrate, re-post, strike",
    );
    // The proof slot.
    use rects::*;
    spawn_box(
        commands,
        stage,
        SLOT,
        Some(pal.card),
        Some((2.0, pal.edge)),
        0.0,
    );
    let foe = &game.expedition.floor2.foe;
    match foe.state {
        FoeState::Fallen => {
            spawn_text_centered(
                commands,
                stage,
                SLOT.cx(),
                SLOT.y + 18.0,
                SLOT.w,
                "Fallen — the bound re-posted, the hound at its true watch.",
                13.5,
                true,
                pal.good,
                fonts,
            );
        }
        _ if game.expedition.floor2_foe_proof_complete() => {
            spawn_text_centered(
                commands,
                stage,
                SLOT.cx(),
                SLOT.y + 10.0,
                SLOT.w,
                "The audit stands complete: the seam named, the Lens calibrated.",
                13.5,
                true,
                pal.good,
                fonts,
            );
            spawn_text_centered(
                commands,
                stage,
                SLOT.cx(),
                SLOT.y + 32.0,
                SLOT.w,
                "The Menagerie stands EXPOSED.",
                12.0,
                false,
                pal.good,
                fonts,
            );
        }
        _ => {
            spawn_text(
                commands,
                stage,
                820.0,
                SLOT.y + 6.0,
                Some(416.0),
                "The proof wants: every admission exhibited against its post's \
                 bound, the one disagreement named, and the Lens calibrated \
                 at the brazier.",
                12.0,
                false,
                pal.ink_dim,
                Justify::Left,
                fonts,
            );
        }
    }
    spawn_button(
        commands,
        stage,
        geom::editor_open(),
        if foe.gate_passed {
            "The Desk — gate passed"
        } else {
            "Write the Desk"
        },
        pal,
        foe.gate_passed,
        fonts,
    );
    spawn_text(
        commands,
        stage,
        808.0,
        202.0,
        None,
        if foe.gate_passed {
            "The gate: PASSED — the strike may be armed."
        } else if game.gate_running && game.gate_floor2 {
            "The gate: running…"
        } else {
            "The gate: not yet passed."
        },
        11.5,
        false,
        if foe.gate_passed {
            pal.good
        } else {
            pal.ink_dim
        },
        Justify::Left,
        fonts,
    );
    if !foe.audit_taken {
        spawn_text(
            commands,
            stage,
            808.0,
            240.0,
            Some(432.0),
            "The desk's ledger is closed. Take the audit (N) and the table \
             becomes cards: exhibit each beast's sigils against the bound of \
             the post its slip claims, name the one admission whose slip and \
             sigils disagree, and run the suspect against the lit brazier.\n\n\
             The strike needs both proofs — the completed audit, and a Desk \
             of your own that passes the vault's gate.",
            13.0,
            false,
            pal.ink,
            Justify::Left,
            fonts,
        );
    } else {
        let progress: Vec<String> = content::ADMISSION_SERVICES
            .iter()
            .enumerate()
            .map(|(index, service)| {
                let short = service.name.split(' ').nth(1).unwrap_or(service.name);
                format!(
                    "{} {}",
                    short,
                    if foe.audited.get(index).copied().unwrap_or(false) {
                        "read"
                    } else {
                        "unread"
                    }
                )
            })
            .collect();
        spawn_text(
            commands,
            stage,
            808.0,
            216.0,
            None,
            &format!("Bounds read by the audit: {}.", progress.join(" · ")),
            11.0,
            false,
            pal.ink_dim,
            Justify::Left,
            fonts,
        );
        for (pos, admission) in content::FOE_ADMISSIONS.iter().enumerate() {
            let rect = geom::f2foe_row(pos);
            let named = foe.disagreement == Some(pos);
            let exhibited = foe.audit_exhibited.get(pos).copied().unwrap_or(false);
            let border = if named {
                (2.5, pal.wax)
            } else {
                (1.5, pal.edge)
            };
            spawn_box(commands, stage, rect, Some(pal.card), Some(border), 0.0);
            let post = content::ADMISSION_SERVICES[admission.service].name;
            let title = if named {
                format!("{} — {} · THE SEAM", admission.name, post)
            } else {
                format!("{} — {}", admission.name, post)
            };
            spawn_text(
                commands,
                stage,
                rect.x + 10.0,
                rect.y + 3.0,
                None,
                &title,
                12.5,
                true,
                pal.ink,
                Justify::Left,
                fonts,
            );
            let line2 = if exhibited {
                format!("sigils: {}", admission.sigils.join(", "))
            } else {
                let mut slip: String = admission.slip.chars().take(56).collect();
                if admission.slip.chars().count() > 56 {
                    slip.push('…');
                }
                format!("slip: {slip}")
            };
            spawn_text(
                commands,
                stage,
                rect.x + 10.0,
                rect.y + 19.0,
                None,
                &line2,
                10.5,
                false,
                pal.ink_dim,
                Justify::Left,
                fonts,
            );
            if exhibited {
                spawn_text_right(
                    commands,
                    stage,
                    rect.x + rect.w - 10.0,
                    rect.y + 6.0,
                    110.0,
                    "exhibited",
                    11.5,
                    true,
                    pal.good,
                    fonts,
                );
            } else {
                spawn_button(
                    commands,
                    stage,
                    geom::f2foe_exhibit_btn(pos),
                    "Exhibit",
                    pal,
                    false,
                    fonts,
                );
            }
        }
        spawn_button(
            commands,
            stage,
            geom::f2foe_calibrate(),
            if foe.calibrated {
                "Calibrated"
            } else {
                "Calibrate"
            },
            pal,
            foe.calibrated,
            fonts,
        );
        spawn_text(
            commands,
            stage,
            808.0,
            524.0,
            Some(432.0),
            if foe.calibrated {
                content::FOE2_CALIBRATION
            } else if foe.disagreement.is_some() {
                "The brazier burns at the door, its flame known and true: run \
                 the named suspect against it, and keep the report."
            } else {
                "Exhibit the table, name the admission whose slip and sigils \
                 disagree — then the brazier can judge the suspect."
            },
            11.0,
            false,
            pal.ink_dim,
            Justify::Left,
            fonts,
        );
    }
    let (active, caption) = match foe.state {
        FoeState::Fallen => (false, "Fallen — the chart is drawn with its date."),
        FoeState::Exposed => {
            if foe.gate_passed {
                (true, "The seal wakes — press it to strike.")
            } else {
                (false, "Exposed — but the Desk first: pass the gate.")
            }
        }
        FoeState::Standing => (false, "The seal sleeps until the proof is complete."),
    };
    build_seal(commands, game, pal, fonts, stage, active, caption);
    build_status_line(commands, game, pal, fonts, stage);
}
/// The reading overlay (inscriptions, demonstrations, hints,
/// the stairs gate, the floor intro, the master plan).
fn build_reading(
    commands: &mut Commands,
    game: &Game,
    pal: &Pal,
    fonts: &Fonts,
    stage: Entity,
    kind: ReadingKind,
) {
    use rects::*;
    spawn_box(
        commands,
        stage,
        Rect::new(0.0, 0.0, DESIGN_W, DESIGN_H),
        Some(pal.dim),
        None,
        0.0,
    );
    spawn_box(
        commands,
        stage,
        READING,
        Some(pal.panel),
        Some((3.0, pal.edge)),
        0.0,
    );
    spawn_text(
        commands,
        stage,
        262.0,
        106.0,
        None,
        &game.reading_title(kind),
        20.0,
        true,
        pal.ink,
        Justify::Left,
        fonts,
    );
    spawn_button(
        commands,
        stage,
        READING_SCALE,
        &format!("Text: {}", game.expedition.settings.text_scale.label()),
        pal,
        false,
        fonts,
    );
    spawn_button(commands, stage, OVERLAY_CLOSE, "Close", pal, false, fonts);
    let factor = game.expedition.settings.text_scale.factor();
    let body = game.reading_text(kind);
    if kind == ReadingKind::MasterPlan {
        spawn_text_mono(
            commands,
            stage,
            262.0,
            168.0,
            Some(756.0),
            &body,
            13.5,
            pal.ink,
            fonts,
        );
        spawn_text(
            commands,
            stage,
            262.0,
            660.0,
            None,
            "Read it, then enumerate it (N) — the census turns these lines into countable cards.",
            12.5,
            false,
            pal.ink_dim,
            Justify::Left,
            fonts,
        );
    } else {
        spawn_text(
            commands,
            stage,
            262.0,
            168.0,
            Some(756.0),
            &body,
            16.0 * factor,
            false,
            pal.ink,
            Justify::Left,
            fonts,
        );
    }
    if kind == ReadingKind::Hint {
        if game.hint_showing < 4 {
            spawn_button(
                commands,
                stage,
                HINT_DEEPER,
                &format!("Climb a rung deeper (rung {})", game.hint_showing + 1),
                pal,
                false,
                fonts,
            );
        }
        spawn_text(
            commands,
            stage,
            262.0,
            620.0,
            Some(700.0),
            "The ladder is free. Rungs 1–3 cost nothing; rung 4 names the seam and forfeits this challenge's facet.",
            12.0,
            false,
            pal.ink_dim,
            Justify::Left,
            fonts,
        );
    }
    if kind == ReadingKind::Inscription {
        spawn_text(
            commands,
            stage,
            262.0,
            660.0,
            None,
            "The desk shows the mechanism working — click it for the demonstration.",
            12.5,
            false,
            pal.ink_dim,
            Justify::Left,
            fonts,
        );
    }
}

/// One map square.
#[allow(clippy::too_many_arguments)]
fn build_square(
    commands: &mut Commands,
    pal: &Pal,
    fonts: &Fonts,
    stage: Entity,
    rect: Rect,
    number: usize,
    domain: &str,
    class: &str,
    status: &str,
    filled: bool,
    boundary: &[Boundary],
) {
    spawn_box(
        commands,
        stage,
        rect,
        Some(if filled { pal.floor_b } else { pal.panel }),
        Some((2.0, pal.edge)),
        0.0,
    );
    if filled {
        spawn_box(
            commands,
            stage,
            Rect::new(rect.x + 5.0, rect.y + 5.0, rect.w - 10.0, rect.h - 10.0),
            None,
            Some((2.0, pal.ink)),
            0.0,
        );
    }
    spawn_text(
        commands,
        stage,
        rect.x + 12.0,
        rect.y + 8.0,
        None,
        &format!("{number}"),
        16.0,
        true,
        pal.ink,
        Justify::Left,
        fonts,
    );
    spawn_text(
        commands,
        stage,
        rect.x + 40.0,
        rect.y + 10.0,
        Some(rect.w - 52.0),
        domain,
        11.5,
        true,
        pal.ink,
        Justify::Left,
        fonts,
    );
    spawn_text(
        commands,
        stage,
        rect.x + 40.0,
        rect.y + 40.0,
        None,
        class,
        10.5,
        false,
        pal.ink_dim,
        Justify::Left,
        fonts,
    );
    spawn_text(
        commands,
        stage,
        rect.x + 12.0,
        rect.y + rect.h - 22.0,
        Some(rect.w - 24.0),
        status,
        11.0,
        true,
        if filled { pal.good } else { pal.ink_dim },
        Justify::Left,
        fonts,
    );
    // A barred floor's square wears its boundary in miniature
    // where the status word stood (boundaries rung). When the
    // square carries other news (its own FOE fallen), that line
    // keeps the strip and the boundary waits on the door.
    if status.is_empty() && !boundary.is_empty() {
        crate::scene::draw_boundary_mini(
            commands,
            stage,
            Rect::new(rect.x + 12.0, rect.y + rect.h - 24.0, rect.w - 24.0, 16.0),
            boundary,
        );
    }
}

/// The map overlay: the Ferronia chart. A cell fills only on a
/// verified gate; everything else stands honestly uncharted.
fn build_map(commands: &mut Commands, game: &Game, pal: &Pal, fonts: &Fonts, stage: Entity) {
    use rects::*;
    spawn_box(
        commands,
        stage,
        Rect::new(0.0, 0.0, DESIGN_W, DESIGN_H),
        Some(pal.dim),
        None,
        0.0,
    );
    spawn_box(
        commands,
        stage,
        MAP_PANEL,
        Some(pal.panel),
        Some((3.0, pal.edge)),
        0.0,
    );
    spawn_text(
        commands,
        stage,
        48.0,
        88.0,
        None,
        "The Ferronia Chart — seventeen floors",
        22.0,
        true,
        pal.ink,
        Justify::Left,
        fonts,
    );
    spawn_text(
        commands,
        stage,
        48.0,
        122.0,
        None,
        "A square fills only on proof seen. Blank parchment is honest: it claims nothing.",
        13.5,
        false,
        pal.ink_dim,
        Justify::Left,
        fonts,
    );
    spawn_button(commands, stage, MAP_CLOSE, "Close", pal, false, fonts);
    let repaired = game.expedition.chambers_repaired();
    let floor1_status = match game.expedition.foe.state {
        FoeState::Fallen => format!(
            "FOE FALLEN — {}",
            game.expedition.foe.fallen_date.clone().unwrap_or_default()
        ),
        _ if repaired > 0
            || game
                .expedition
                .chambers
                .iter()
                .any(|c| c.state == ChamberState::Diagnosed) =>
        {
            format!("CHARTING ({repaired}/5)")
        }
        _ => "UNCHARTED".to_string(),
    };
    let mut y = 156.0;
    for (name, first, count) in content::STRATA {
        spawn_text(
            commands,
            stage,
            48.0,
            y,
            None,
            name,
            13.0,
            true,
            pal.ink,
            Justify::Left,
            fonts,
        );
        y += 24.0;
        for offset in 0..count {
            let index = first + offset;
            let floor = &content::FLOOR_CHART[index];
            let rect = Rect::new(48.0 + offset as f32 * 236.0, y, 224.0, 72.0);
            if index == 0 {
                build_square(
                    commands,
                    pal,
                    fonts,
                    stage,
                    rect,
                    1,
                    floor.domain,
                    floor.class,
                    &floor1_status,
                    game.expedition.foe.state == FoeState::Fallen,
                    &[],
                );
            } else if index == 1 {
                let repaired2 = game.expedition.floor2_chambers_repaired();
                let floor2_status = match game.expedition.floor2.foe.state {
                    FoeState::Fallen => format!(
                        "FOE FALLEN — {}",
                        game.expedition
                            .floor2
                            .foe
                            .fallen_date
                            .clone()
                            .unwrap_or_default()
                    ),
                    _ if !game.expedition.floor2_reachable() => String::new(),
                    _ if repaired2 > 0
                        || game
                            .expedition
                            .floor2
                            .chambers
                            .iter()
                            .any(|c| c.state == ChamberState::Diagnosed) =>
                    {
                        format!("CHARTING ({repaired2}/5)")
                    }
                    _ => "UNCHARTED".to_string(),
                };
                build_square(
                    commands,
                    pal,
                    fonts,
                    stage,
                    rect,
                    2,
                    floor.domain,
                    floor.class,
                    &floor2_status,
                    game.expedition.floor2.foe.state == FoeState::Fallen,
                    &if game.expedition.floor2_reachable() {
                        Vec::new()
                    } else {
                        floor_boundary(&game.expedition, 2)
                    },
                );
            } else if index == 2 {
                let repaired3 = game.expedition.floor3_chambers_repaired();
                let floor3_status = match game.expedition.floor3.foe.state {
                    FoeState::Fallen => format!(
                        "FOE FALLEN — {}",
                        game.expedition
                            .floor3
                            .foe
                            .fallen_date
                            .clone()
                            .unwrap_or_default()
                    ),
                    _ if !game.expedition.floor3_reachable() => String::new(),
                    _ if repaired3 > 0
                        || game
                            .expedition
                            .floor3
                            .chambers
                            .iter()
                            .any(|c| c.state == ChamberState::Diagnosed) =>
                    {
                        format!("CHARTING ({repaired3}/5)")
                    }
                    _ => "UNCHARTED".to_string(),
                };
                build_square(
                    commands,
                    pal,
                    fonts,
                    stage,
                    rect,
                    3,
                    floor.domain,
                    floor.class,
                    &floor3_status,
                    game.expedition.floor3.foe.state == FoeState::Fallen,
                    &if game.expedition.floor3_reachable() {
                        Vec::new()
                    } else {
                        floor_boundary(&game.expedition, 3)
                    },
                );
            } else if index == 3 {
                let repaired4 = game.expedition.floor4_chambers_repaired();
                let floor4_status = match game.expedition.floor4.foe.state {
                    FoeState::Fallen => format!(
                        "FOE FALLEN — {}",
                        game.expedition
                            .floor4
                            .foe
                            .fallen_date
                            .clone()
                            .unwrap_or_default()
                    ),
                    _ if !game.expedition.floor4_reachable() => String::new(),
                    _ if repaired4 > 0
                        || game
                            .expedition
                            .floor4
                            .chambers
                            .iter()
                            .any(|c| c.state == ChamberState::Diagnosed) =>
                    {
                        format!("CHARTING ({repaired4}/5)")
                    }
                    _ => "UNCHARTED".to_string(),
                };
                build_square(
                    commands,
                    pal,
                    fonts,
                    stage,
                    rect,
                    4,
                    floor.domain,
                    floor.class,
                    &floor4_status,
                    game.expedition.floor4.foe.state == FoeState::Fallen,
                    &if game.expedition.floor4_reachable() {
                        Vec::new()
                    } else {
                        floor_boundary(&game.expedition, 4)
                    },
                );
            } else if index == 4 {
                let repaired5 = game.expedition.floor5_chambers_repaired();
                let floor5_status = match game.expedition.floor5.foe.state {
                    FoeState::Fallen => format!(
                        "FOE FALLEN — {}",
                        game.expedition
                            .floor5
                            .foe
                            .fallen_date
                            .clone()
                            .unwrap_or_default()
                    ),
                    _ if !game.expedition.floor5_reachable() => String::new(),
                    _ if repaired5 > 0
                        || game
                            .expedition
                            .floor5
                            .chambers
                            .iter()
                            .any(|c| c.state == ChamberState::Diagnosed) =>
                    {
                        format!("CHARTING ({repaired5}/5)")
                    }
                    _ => "UNCHARTED".to_string(),
                };
                build_square(
                    commands,
                    pal,
                    fonts,
                    stage,
                    rect,
                    5,
                    floor.domain,
                    floor.class,
                    &floor5_status,
                    game.expedition.floor5.foe.state == FoeState::Fallen,
                    &if game.expedition.floor5_reachable() {
                        Vec::new()
                    } else {
                        floor_boundary(&game.expedition, 5)
                    },
                );
            } else if index == 5 {
                let repaired6 = game.expedition.floor6_chambers_repaired();
                let floor6_status = match game.expedition.floor6.foe.state {
                    FoeState::Fallen => format!(
                        "FOE FALLEN — {}",
                        game.expedition
                            .floor6
                            .foe
                            .fallen_date
                            .clone()
                            .unwrap_or_default()
                    ),
                    _ if !game.expedition.floor6_reachable() => String::new(),
                    _ if repaired6 > 0
                        || game
                            .expedition
                            .floor6
                            .chambers
                            .iter()
                            .any(|c| c.state == ChamberState::Diagnosed) =>
                    {
                        format!("CHARTING ({repaired6}/5)")
                    }
                    _ => "UNCHARTED".to_string(),
                };
                build_square(
                    commands,
                    pal,
                    fonts,
                    stage,
                    rect,
                    6,
                    floor.domain,
                    floor.class,
                    &floor6_status,
                    game.expedition.floor6.foe.state == FoeState::Fallen,
                    &if game.expedition.floor6_reachable() {
                        Vec::new()
                    } else {
                        floor_boundary(&game.expedition, 6)
                    },
                );
            } else if index == 6 {
                let repaired7 = game.expedition.floor7_chambers_repaired();
                let floor7_status = match game.expedition.floor7.foe.state {
                    FoeState::Fallen => format!(
                        "FOE FALLEN — {}",
                        game.expedition
                            .floor7
                            .foe
                            .fallen_date
                            .clone()
                            .unwrap_or_default()
                    ),
                    _ if !game.expedition.floor7_reachable() => String::new(),
                    _ if repaired7 > 0
                        || game
                            .expedition
                            .floor7
                            .chambers
                            .iter()
                            .any(|c| c.state == ChamberState::Diagnosed) =>
                    {
                        format!("CHARTING ({repaired7}/5)")
                    }
                    _ => "UNCHARTED".to_string(),
                };
                build_square(
                    commands,
                    pal,
                    fonts,
                    stage,
                    rect,
                    7,
                    floor.domain,
                    floor.class,
                    &floor7_status,
                    game.expedition.floor7.foe.state == FoeState::Fallen,
                    &if game.expedition.floor7_reachable() {
                        Vec::new()
                    } else {
                        floor_boundary(&game.expedition, 7)
                    },
                );
            } else if index == 7 {
                let repaired8 = game.expedition.floor8_chambers_repaired();
                let floor8_status = match game.expedition.floor8.foe.state {
                    FoeState::Fallen => format!(
                        "FOE FALLEN — {}",
                        game.expedition
                            .floor8
                            .foe
                            .fallen_date
                            .clone()
                            .unwrap_or_default()
                    ),
                    _ if !game.expedition.floor8_reachable() => String::new(),
                    _ if repaired8 > 0
                        || game
                            .expedition
                            .floor8
                            .chambers
                            .iter()
                            .any(|c| c.state == ChamberState::Diagnosed) =>
                    {
                        format!("CHARTING ({repaired8}/5)")
                    }
                    _ => "UNCHARTED".to_string(),
                };
                build_square(
                    commands,
                    pal,
                    fonts,
                    stage,
                    rect,
                    8,
                    floor.domain,
                    floor.class,
                    &floor8_status,
                    game.expedition.floor8.foe.state == FoeState::Fallen,
                    &if game.expedition.floor8_reachable() {
                        Vec::new()
                    } else {
                        floor_boundary(&game.expedition, 8)
                    },
                );
            } else if index == 8 {
                let repaired9 = game.expedition.floor9_chambers_repaired();
                let floor9_status = match game.expedition.floor9.foe.state {
                    FoeState::Fallen => format!(
                        "FOE FALLEN — {}",
                        game.expedition
                            .floor9
                            .foe
                            .fallen_date
                            .clone()
                            .unwrap_or_default()
                    ),
                    _ if !game.expedition.floor9_reachable() => String::new(),
                    _ if repaired9 > 0
                        || game
                            .expedition
                            .floor9
                            .chambers
                            .iter()
                            .any(|c| c.state == ChamberState::Diagnosed) =>
                    {
                        format!("CHARTING ({repaired9}/5)")
                    }
                    _ => "UNCHARTED".to_string(),
                };
                build_square(
                    commands,
                    pal,
                    fonts,
                    stage,
                    rect,
                    9,
                    floor.domain,
                    floor.class,
                    &floor9_status,
                    game.expedition.floor9.foe.state == FoeState::Fallen,
                    &if game.expedition.floor9_reachable() {
                        Vec::new()
                    } else {
                        floor_boundary(&game.expedition, 9)
                    },
                );
            } else if index == 9 {
                let repaired10 = game.expedition.floor10_chambers_repaired();
                let floor10_status = match game.expedition.floor10.foe.state {
                    FoeState::Fallen => format!(
                        "FOE FALLEN — {}",
                        game.expedition
                            .floor10
                            .foe
                            .fallen_date
                            .clone()
                            .unwrap_or_default()
                    ),
                    _ if !game.expedition.floor10_reachable() => String::new(),
                    _ if repaired10 > 0
                        || game
                            .expedition
                            .floor10
                            .chambers
                            .iter()
                            .any(|c| c.state == ChamberState::Diagnosed) =>
                    {
                        format!("CHARTING ({repaired10}/5)")
                    }
                    _ => "UNCHARTED".to_string(),
                };
                build_square(
                    commands,
                    pal,
                    fonts,
                    stage,
                    rect,
                    10,
                    floor.domain,
                    floor.class,
                    &floor10_status,
                    game.expedition.floor10.foe.state == FoeState::Fallen,
                    &if game.expedition.floor10_reachable() {
                        Vec::new()
                    } else {
                        floor_boundary(&game.expedition, 10)
                    },
                );
            } else if index == 10 {
                let repaired = game.expedition.floor11_chambers_repaired();
                let status = if !game.expedition.floor11_reachable() {
                    "".into()
                } else if repaired > 0 {
                    format!("CHARTING ({repaired}/5)")
                } else {
                    "UNCHARTED".into()
                };
                build_square(
                    commands,
                    pal,
                    fonts,
                    stage,
                    rect,
                    11,
                    floor.domain,
                    floor.class,
                    &status,
                    game.expedition.floor11_complete(),
                    &if game.expedition.floor11_reachable() {
                        Vec::new()
                    } else {
                        floor_boundary(&game.expedition, 11)
                    },
                );
            } else if index == 11 {
                let repaired = game.expedition.floor12_chambers_repaired();
                let status = if !game.expedition.floor12_reachable() {
                    "".into()
                } else if repaired > 0 {
                    format!("CHARTING ({repaired}/5)")
                } else {
                    "UNCHARTED".into()
                };
                build_square(
                    commands,
                    pal,
                    fonts,
                    stage,
                    rect,
                    12,
                    floor.domain,
                    floor.class,
                    &status,
                    game.expedition.floor12_complete(),
                    &if game.expedition.floor12_reachable() {
                        Vec::new()
                    } else {
                        floor_boundary(&game.expedition, 12)
                    },
                );
            } else {
                build_square(
                    commands,
                    pal,
                    fonts,
                    stage,
                    rect,
                    index + 1,
                    floor.domain,
                    floor.class,
                    "UNCHARTED",
                    false,
                    &[],
                );
            }
        }
        y += 88.0;
    }
    let niflhel = Rect::new(48.0, y + 4.0, 1184.0, 48.0);
    spawn_box(
        commands,
        stage,
        niflhel,
        Some(pal.card),
        Some((2.5, pal.wax)),
        0.0,
    );
    spawn_text_centered(
        commands,
        stage,
        niflhel.cx(),
        niflhel.y + 15.0,
        niflhel.w,
        "NIFLHEL — SEALED · unseals when all four Stratum IV FOEs have fallen",
        13.0,
        true,
        pal.ink,
        fonts,
    );
    spawn_text(
        commands,
        stage,
        48.0,
        y + 62.0,
        Some(1180.0),
        "Stairs to Stratum II: FOE 1 fallen, plus FOE 2 or FOE 3, with every Stratum I boss crate clippy-clean. Floors 1 and 2 stand in this build; a square fills on its floor's verified gate, with the date inscribed.",
        12.5,
        false,
        pal.ink_dim,
        Justify::Left,
        fonts,
    );
}

/// The expedition log overlay.
fn build_log(commands: &mut Commands, game: &Game, pal: &Pal, fonts: &Fonts, stage: Entity) {
    spawn_box(
        commands,
        stage,
        Rect::new(0.0, 0.0, DESIGN_W, DESIGN_H),
        Some(pal.dim),
        None,
        0.0,
    );
    let panel = Rect::new(230.0, 84.0, 820.0, 632.0);
    spawn_box(
        commands,
        stage,
        panel,
        Some(pal.panel),
        Some((3.0, pal.edge)),
        0.0,
    );
    spawn_text(
        commands,
        stage,
        262.0,
        106.0,
        None,
        "The Expedition Log",
        20.0,
        true,
        pal.ink,
        Justify::Left,
        fonts,
    );
    spawn_button(
        commands,
        stage,
        rects::OVERLAY_CLOSE,
        "Close",
        pal,
        false,
        fonts,
    );
    let factor = game.expedition.settings.text_scale.factor();
    let lines: Vec<&String> = game.expedition.log.iter().rev().take(16).collect();
    let mut y = 160.0;
    for line in lines.iter().rev() {
        let shown = if line.chars().count() > 92 {
            let cut: String = line.chars().take(91).collect();
            format!("{cut}…")
        } else {
            (*line).clone()
        };
        spawn_text(
            commands,
            stage,
            262.0,
            y,
            None,
            &shown,
            13.0 * factor,
            false,
            pal.ink,
            Justify::Left,
            fonts,
        );
        y += 24.0 * factor;
    }
    if game.expedition.log.is_empty() {
        spawn_text(
            commands,
            stage,
            262.0,
            y,
            None,
            "Nothing is written yet.",
            14.0,
            false,
            pal.ink_dim,
            Justify::Left,
            fonts,
        );
    }
}

/// The pause & settings overlay.
fn build_pause(commands: &mut Commands, game: &Game, pal: &Pal, fonts: &Fonts, stage: Entity) {
    use rects::*;
    spawn_box(
        commands,
        stage,
        Rect::new(0.0, 0.0, DESIGN_W, DESIGN_H),
        Some(pal.dim),
        None,
        0.0,
    );
    spawn_box(
        commands,
        stage,
        PAUSE_PANEL,
        Some(pal.panel),
        Some((3.0, pal.edge)),
        0.0,
    );
    spawn_text_centered(
        commands,
        stage,
        640.0,
        138.0,
        500.0,
        "Pause & Settings",
        22.0,
        true,
        pal.ink,
        fonts,
    );
    let settings = &game.expedition.settings;
    let labels = [
        format!("Text size: {}", settings.text_scale.label()),
        format!(
            "High contrast: {}",
            if settings.high_contrast { "On" } else { "Off" }
        ),
        format!(
            "Reduced motion: {}",
            if settings.reduced_motion { "On" } else { "Off" }
        ),
        "Export the save file".to_string(),
        "Import a save file".to_string(),
        "Resume".to_string(),
    ];
    for (index, label) in labels.iter().enumerate() {
        spawn_button(
            commands,
            stage,
            rects::setting(index),
            label,
            pal,
            false,
            fonts,
        );
    }
    spawn_text_centered(
        commands,
        stage,
        640.0,
        560.0,
        500.0,
        "Settings travel with the expedition save.",
        12.0,
        false,
        pal.ink_dim,
        fonts,
    );
    spawn_text_centered(
        commands,
        stage,
        640.0,
        584.0,
        500.0,
        "Reduced motion is offered here and at the title — demonstrations step, never flash.",
        11.5,
        false,
        pal.ink_dim,
        fonts,
    );
}

/// The codex overlay: principle stones, facets, and the pack.
fn build_codex(commands: &mut Commands, game: &Game, pal: &Pal, fonts: &Fonts, stage: Entity) {
    spawn_box(
        commands,
        stage,
        Rect::new(0.0, 0.0, DESIGN_W, DESIGN_H),
        Some(pal.dim),
        None,
        0.0,
    );
    spawn_box(
        commands,
        stage,
        rects::READING,
        Some(pal.panel),
        Some((3.0, pal.edge)),
        0.0,
    );
    spawn_text(
        commands,
        stage,
        262.0,
        106.0,
        None,
        "The Principle Codex & the Pack",
        20.0,
        true,
        pal.ink,
        Justify::Left,
        fonts,
    );
    spawn_button(
        commands,
        stage,
        rects::OVERLAY_CLOSE,
        "Close",
        pal,
        false,
        fonts,
    );
    let mut y = 160.0;
    spawn_text(
        commands,
        stage,
        262.0,
        y,
        None,
        "PRINCIPLE STONES",
        13.0,
        true,
        pal.ink_dim,
        Justify::Left,
        fonts,
    );
    y += 28.0;
    if game.expedition.codex.is_empty() {
        spawn_text(
            commands,
            stage,
            262.0,
            y,
            None,
            "No stone yet. A floor's stone is its FOE's to give.",
            14.0,
            false,
            pal.ink,
            Justify::Left,
            fonts,
        );
        y += 26.0;
    } else {
        for stone in &game.expedition.codex {
            spawn_text(
                commands,
                stage,
                262.0,
                y,
                None,
                stone,
                16.0,
                true,
                pal.ink,
                Justify::Left,
                fonts,
            );
            y += 24.0;
            if stone == content::PLANK_STONE {
                spawn_text(
                    commands,
                    stage,
                    262.0,
                    y,
                    None,
                    content::PLANK_STONE_TEXT,
                    14.0,
                    false,
                    pal.good,
                    Justify::Left,
                    fonts,
                );
                y += 28.0;
            }
            if stone == content::LENS_STONE {
                spawn_text(
                    commands,
                    stage,
                    262.0,
                    y,
                    None,
                    content::LENS_STONE_TEXT,
                    14.0,
                    false,
                    pal.good,
                    Justify::Left,
                    fonts,
                );
                y += 28.0;
            }
        }
    }
    y += 12.0;
    spawn_text(
        commands,
        stage,
        262.0,
        y,
        None,
        "FACETS — chambers repaired at full standard",
        13.0,
        true,
        pal.ink_dim,
        Justify::Left,
        fonts,
    );
    y += 28.0;
    let facets: Vec<String> = game
        .expedition
        .chambers
        .iter()
        .enumerate()
        .filter(|(_, chamber)| chamber.facet)
        .map(|(index, _)| CHAMBERS[index].name.to_string())
        .chain(
            game.expedition
                .floor2
                .chambers
                .iter()
                .enumerate()
                .filter(|(_, chamber)| chamber.facet)
                .map(|(index, _)| content::MENAGERIE_CHAMBERS[index].name.to_string()),
        )
        .collect();
    let facets_text: String = if facets.is_empty() {
        "None yet — a facet is a chamber repaired without ever naming the seam (hint rung 4)."
            .to_string()
    } else {
        facets.join(" · ")
    };
    spawn_text(
        commands,
        stage,
        262.0,
        y,
        Some(756.0),
        &facets_text,
        14.0,
        false,
        pal.ink,
        Justify::Left,
        fonts,
    );
    y += 52.0;
    spawn_text(
        commands,
        stage,
        262.0,
        y,
        None,
        "THE PACK — loot, wielded by relevance",
        13.0,
        true,
        pal.ink_dim,
        Justify::Left,
        fonts,
    );
    y += 28.0;
    if game.expedition.pack.is_empty() {
        spawn_text(
            commands,
            stage,
            262.0,
            y,
            None,
            "The pack is empty. Loot is a FOE's other gift.",
            14.0,
            false,
            pal.ink,
            Justify::Left,
            fonts,
        );
    } else {
        for item in &game.expedition.pack {
            spawn_text(
                commands,
                stage,
                262.0,
                y,
                None,
                item,
                16.0,
                true,
                pal.ink,
                Justify::Left,
                fonts,
            );
            y += 24.0;
            if item == content::INTERNERS_HOARD {
                spawn_text(
                    commands,
                    stage,
                    262.0,
                    y,
                    Some(756.0),
                    content::INTERNERS_HOARD_TEXT,
                    13.0,
                    false,
                    pal.ink_dim,
                    Justify::Left,
                    fonts,
                );
                y += 44.0;
            }
        }
    }
}

/// The editor overlay: the Interner's Hoard draft, in mono, with
/// its line gutter, cursor block, and gate controls.
fn build_editor(commands: &mut Commands, game: &Game, pal: &Pal, fonts: &Fonts, stage: Entity) {
    use crate::game::{EDITOR_CHAR_W, EDITOR_LINE_H, EDITOR_PAD_X, EDITOR_VISIBLE_LINES};
    use rects::*;
    spawn_box(
        commands,
        stage,
        Rect::new(0.0, 0.0, DESIGN_W, DESIGN_H),
        Some(pal.dim),
        None,
        0.0,
    );
    spawn_box(
        commands,
        stage,
        EDITOR_PANEL,
        Some(pal.panel),
        Some((3.0, pal.edge)),
        0.0,
    );
    spawn_text(
        commands,
        stage,
        64.0,
        62.0,
        None,
        if game.fight_edit().is_some() {
            "A snippet action — in your own hand"
        } else if game.screen == Screen::Floor2Foe {
            "The Admission Desk — in your own hand"
        } else {
            "The Interner's Hoard — in your own hand"
        },
        20.0,
        true,
        pal.ink,
        Justify::Left,
        fonts,
    );
    let verdict = if game.fight_edit().is_some() {
        if game.snippet_running() {
            "The gate is running: cargo test first, then the clippy lanterns…".to_string()
        } else {
            "No verdict yet. The scaffold stands unfinished — mend it, then file the action."
                .to_string()
        }
    } else if game.gate_running {
        "The gate is running: cargo test first, then the clippy lanterns…".to_string()
    } else if let Some(record) = game.gate_record() {
        record.to_string()
    } else if game.screen == Screen::Floor2Foe {
        "No verdict yet. The scaffold stands unfinished — re-post the bound, \
         then run the gate."
            .to_string()
    } else {
        "No verdict yet. The scaffold stands unfinished — write the Hoard, then run the gate."
            .to_string()
    };
    spawn_text(
        commands,
        stage,
        64.0,
        92.0,
        Some(900.0),
        &verdict,
        12.5,
        false,
        pal.ink_dim,
        Justify::Left,
        fonts,
    );
    let (cursor_line, cursor_col) = game.editor_line_col();
    spawn_text_right(
        commands,
        stage,
        1216.0,
        92.0,
        240.0,
        &format!("line {} of {}", cursor_line + 1, game.editor_line_count()),
        12.0,
        false,
        pal.ink_dim,
        fonts,
    );
    spawn_box(
        commands,
        stage,
        EDITOR_AREA,
        Some(pal.card),
        Some((2.0, pal.edge)),
        0.0,
    );
    let text = game.editor_text();
    let lines: Vec<&str> = text.lines().collect();
    let scroll = game.editor_scroll;
    // Selection range, as (start, end) byte offsets, if any.
    let selection = game.editor_anchor.map(|anchor| {
        if anchor <= game.editor_cursor {
            (anchor, game.editor_cursor)
        } else {
            (game.editor_cursor, anchor)
        }
    });
    // Byte offset of each visible line's start.
    let mut line_starts: Vec<usize> = Vec::with_capacity(lines.len() + 1);
    let mut offset = 0usize;
    for line in &lines {
        line_starts.push(offset);
        offset += line.len() + 1;
    }
    for visible in 0..EDITOR_VISIBLE_LINES {
        let line_index = scroll + visible;
        let Some(line) = lines.get(line_index) else {
            break;
        };
        let y = EDITOR_AREA.y + 4.0 + visible as f32 * EDITOR_LINE_H;
        spawn_text_right(
            commands,
            stage,
            EDITOR_AREA.x + 40.0,
            y + 1.0,
            34.0,
            &format!("{}", line_index + 1),
            11.0,
            false,
            pal.ink_dim,
            fonts,
        );
        let shown: String = line.chars().take(128).collect();
        spawn_text_mono(
            commands,
            stage,
            EDITOR_AREA.x + EDITOR_PAD_X,
            y,
            None,
            &shown,
            14.0,
            pal.ink,
            fonts,
        );
        // Selection wash for this line.
        if let Some((sel_start, sel_end)) = selection {
            let line_start = line_starts[line_index];
            let line_end = line_start + line.len();
            if sel_start < line_end && sel_end > line_start {
                let from = sel_start.max(line_start) - line_start;
                let to = sel_end.min(line_end) - line_start;
                let from_chars = line[..from].chars().count();
                let to_chars = line[..to].chars().count();
                spawn_box(
                    commands,
                    stage,
                    Rect::new(
                        EDITOR_AREA.x + EDITOR_PAD_X + from_chars as f32 * EDITOR_CHAR_W,
                        y,
                        (to_chars - from_chars) as f32 * EDITOR_CHAR_W,
                        EDITOR_LINE_H,
                    ),
                    Some(pal.accent.with_alpha(0.30)),
                    None,
                    0.0,
                );
            }
        }
    }
    // The cursor: a still block outline (never a blink — §6.7).
    if selection.is_none() && cursor_line >= scroll && cursor_line < scroll + EDITOR_VISIBLE_LINES {
        let y = EDITOR_AREA.y + 4.0 + (cursor_line - scroll) as f32 * EDITOR_LINE_H;
        spawn_box(
            commands,
            stage,
            Rect::new(
                EDITOR_AREA.x + EDITOR_PAD_X + cursor_col as f32 * EDITOR_CHAR_W - 1.0,
                y,
                EDITOR_CHAR_W + 2.0,
                EDITOR_LINE_H,
            ),
            None,
            Some((2.0, pal.accent)),
            0.0,
        );
    }
    spawn_button(
        commands,
        stage,
        RUN_GATE,
        if game.fight_edit().is_some() {
            if game.snippet_running() {
                "The gate is running…"
            } else {
                "File the action"
            }
        } else if game.gate_running {
            "The gate is running…"
        } else {
            "Run the gate"
        },
        pal,
        false,
        fonts,
    );
    spawn_button(
        commands,
        stage,
        RESET_PROOF,
        "Reset the proof",
        pal,
        false,
        fonts,
    );
    spawn_button(
        commands,
        stage,
        GATE_RECORD_BTN,
        "The gate record",
        pal,
        false,
        fonts,
    );
    spawn_button(
        commands,
        stage,
        EDITOR_CLOSE,
        "Close — draft kept",
        pal,
        false,
        fonts,
    );
}

/// The gate record overlay: the last verdict, in full.
fn build_gate_record(
    commands: &mut Commands,
    game: &Game,
    pal: &Pal,
    fonts: &Fonts,
    stage: Entity,
) {
    spawn_box(
        commands,
        stage,
        Rect::new(0.0, 0.0, DESIGN_W, DESIGN_H),
        Some(pal.dim),
        None,
        0.0,
    );
    spawn_box(
        commands,
        stage,
        rects::READING,
        Some(pal.panel),
        Some((3.0, pal.edge)),
        0.0,
    );
    spawn_text(
        commands,
        stage,
        262.0,
        106.0,
        None,
        "The Gate Record",
        20.0,
        true,
        pal.ink,
        Justify::Left,
        fonts,
    );
    spawn_button(
        commands,
        stage,
        rects::OVERLAY_CLOSE,
        "Close",
        pal,
        false,
        fonts,
    );
    let summary = game.gate_record().map(str::to_string).unwrap_or_else(|| {
        if game.screen == Screen::Floor2Foe {
            "No gate has judged a Desk yet.".to_string()
        } else {
            "No gate has judged a Hoard yet.".to_string()
        }
    });
    spawn_text(
        commands,
        stage,
        262.0,
        160.0,
        Some(756.0),
        &summary,
        15.0,
        true,
        pal.ink,
        Justify::Left,
        fonts,
    );
    let detail = if game.gate_detail.is_empty() {
        "No gate has run this session, so there is no working to show. Run the gate \
         from the editor and the record will hold the compiler's and the suite's \
         own words."
            .to_string()
    } else {
        game.gate_detail.clone()
    };
    let detail: String = detail.chars().take(2400).collect();
    spawn_text_mono(
        commands,
        stage,
        262.0,
        230.0,
        Some(756.0),
        &detail,
        11.5,
        pal.ink,
        fonts,
    );
}

fn build_floor9_foe(commands: &mut Commands, game: &Game, pal: &Pal, fonts: &Fonts, stage: Entity) {
    build_menu_trigger(commands, game, pal, fonts, stage);
    build_room_base(
        commands,
        pal,
        fonts,
        stage,
        "The Hoard Beneath — three honest tallies, one lying sum",
    );
    build_panel_header(
        commands,
        pal,
        fonts,
        stage,
        "The Hoardstone",
        "Provenance is part of the value.",
    );
    build_block(
        commands,
        pal,
        fonts,
        stage,
        geom::desk(),
        pal.card,
        "CENSUS DESK",
        "read the inscription",
    );
    build_block(
        commands,
        pal,
        fonts,
        stage,
        geom::stone(),
        pal.card,
        "THE RULE",
        "read the inscription",
    );
    for (_, r, label) in crate::game::floor9_foe_controls(game) {
        spawn_button(commands, stage, r, &label, pal, false, fonts);
    }
    let f = &game.expedition.floor9.foe;
    let (classes, counts, census) = crate::puzzles::hoard_census();
    let mut text = format!(
        "{:?} · gate {}\nA shelf {}, B cellar {}, C arena {}\nFrontier quotes bare sum {} ({}/3); overlaps make it misleading.\n",
        f.state,
        f.gate_passed,
        counts[0],
        counts[1],
        counts[2],
        counts.iter().sum::<u32>(),
        f.pressure
    );
    if f.page == 0 {
        for (i, c) in classes.iter().enumerate() {
            text.push_str(&format!(
                "{}: {}\n",
                content::PACK_ITEMS[i].name,
                content::F9_CLASSES[usize::from(*c)]
            ));
        }
        let walked = if f.exhibits[2] { classes.len() } else { 0 };
        text.push_str(&format!(
            "Identity batch {walked}/{}; once-only count {} under scroll {}.\n",
            classes.len(),
            census.value(),
            census.census_id()
        ));
        let r = Rect::new(40.0, 440.0, 300.0, 12.0);
        spawn_box(
            commands,
            stage,
            r,
            Some(pal.card),
            Some((1.0, pal.edge)),
            0.0,
        );
        if walked > 0 {
            spawn_box(commands, stage, r, Some(pal.wax), None, 0.0);
        }
    } else if f.page == 1 {
        for line in content::F9_TRIALS {
            text.push_str(line);
            text.push('\n');
        }
        text.push_str("Trials run in cargo tests, not on a clock. Walk the three records and three real adversarial exhibits.");
    } else {
        text.push_str(content::HOARDSTONE_TEXT);
    }
    spawn_text(
        commands,
        stage,
        40.0,
        146.0,
        Some(330.0),
        &text,
        13.0,
        false,
        pal.ink,
        Justify::Left,
        fonts,
    );
    build_seal(
        commands,
        game,
        pal,
        fonts,
        stage,
        f.state == FoeState::Exposed
            && game.expedition.floor9_foe_gate()
            && game.expedition.floor9_foe_rewrite(),
        "Re-issue counts fused to their scrolls",
    );
}

fn build_floor11_hub(
    commands: &mut Commands,
    game: &Game,
    pal: &Pal,
    fonts: &Fonts,
    stage: Entity,
) {
    build_menu_trigger(commands, game, pal, fonts, stage);
    build_room_base(
        commands,
        pal,
        fonts,
        stage,
        "The Second Tongue — a census of names and destinations",
    );
    for (index, meta) in content::RUNE_CHAMBERS.iter().enumerate() {
        let rect = geom::door_chamber(index);
        spawn_box(
            commands,
            stage,
            rect,
            Some(pal.card),
            Some((2.0, pal.edge)),
            0.0,
        );
        spawn_text_centered(
            commands,
            stage,
            rect.cx(),
            rect.y + 4.0,
            rect.w - 8.0,
            meta.name,
            10.0,
            false,
            pal.ink,
            fonts,
        );
        spawn_text_centered(
            commands,
            stage,
            rect.cx(),
            rect.y + 42.0,
            rect.w,
            &format!(
                "{} · {:?}",
                index + 1,
                game.expedition.floor11.chambers[index].state
            ),
            9.0,
            true,
            pal.ink_dim,
            fonts,
        );
        // The predecessor chain, drawn across a locked
        // chamber's block (boundaries rung).
        if index > 0 && game.expedition.floor11.chambers[index - 1].state != ChamberState::Repaired
        {
            draw_chain_strip(commands, stage, rect, pal, fonts, index as u8);
        }
    }
    build_block(
        commands,
        pal,
        fonts,
        stage,
        geom::door_foe(),
        pal.wax,
        "THE SECOND TONGUE — TRIALS PENDING",
        &format!("{:?}", game.expedition.floor11.foe.state),
    );
    build_block(
        commands,
        pal,
        fonts,
        stage,
        geom::camp_stone(),
        pal.card,
        "CAMP",
        "rest and save",
    );
}

fn build_floor11_chamber(
    commands: &mut Commands,
    game: &Game,
    pal: &Pal,
    fonts: &Fonts,
    stage: Entity,
    index: usize,
) {
    let meta = &content::RUNE_CHAMBERS[index];
    build_menu_trigger(commands, game, pal, fonts, stage);
    build_room_base(commands, pal, fonts, stage, meta.name);
    build_panel_header(
        commands,
        pal,
        fonts,
        stage,
        meta.name,
        content::FLOOR11_KEEPER,
    );
    let progress = &game.expedition.floor11.chambers[index];
    build_slot(
        commands,
        pal,
        fonts,
        stage,
        progress.state,
        meta.slot_wants,
        progress.facet,
    );
    build_block(
        commands,
        pal,
        fonts,
        stage,
        geom::desk(),
        pal.card,
        meta.inscription_title,
        "read the inscription",
    );
    spawn_button(
        commands,
        stage,
        geom::floor11_return(),
        "Return to Runesmith",
        pal,
        false,
        fonts,
    );
    for (_, rect, label) in crate::game::floor11_controls(game, index) {
        spawn_button(commands, stage, rect, &label, pal, false, fonts);
    }
    spawn_button(
        commands,
        stage,
        rects::RESET_BTN,
        "Reset chamber",
        pal,
        false,
        fonts,
    );
    build_block(
        commands,
        pal,
        fonts,
        stage,
        geom::stone(),
        pal.card,
        "THE RULE",
        "read the inscription",
    );
}

fn build_floor12_hub(
    commands: &mut Commands,
    game: &Game,
    pal: &Pal,
    fonts: &Fonts,
    stage: Entity,
) {
    build_menu_trigger(commands, game, pal, fonts, stage);
    build_room_base(
        commands,
        pal,
        fonts,
        stage,
        "The Cell Without Windows — cells that run on almost nothing",
    );
    for (index, meta) in content::CELL_CHAMBERS.iter().enumerate() {
        let rect = geom::door_chamber(index);
        spawn_box(
            commands,
            stage,
            rect,
            Some(pal.card),
            Some((2.0, pal.edge)),
            0.0,
        );
        spawn_text_centered(
            commands,
            stage,
            rect.cx(),
            rect.y + 4.0,
            rect.w - 8.0,
            meta.name,
            10.0,
            false,
            pal.ink,
            fonts,
        );
        spawn_text_centered(
            commands,
            stage,
            rect.cx(),
            rect.y + 42.0,
            rect.w,
            &format!(
                "{} · {:?}",
                index + 1,
                game.expedition.floor12.chambers[index].state
            ),
            9.0,
            true,
            pal.ink_dim,
            fonts,
        );
        // The predecessor chain, drawn across a locked
        // chamber's block (boundaries rung).
        if index > 0 && game.expedition.floor12.chambers[index - 1].state != ChamberState::Repaired
        {
            draw_chain_strip(commands, stage, rect, pal, fonts, index as u8);
        }
    }
    build_block(
        commands,
        pal,
        fonts,
        stage,
        geom::door_foe(),
        pal.wax,
        "THE CELL WITHOUT WINDOWS — TRIALS PENDING",
        &format!("{:?}", game.expedition.floor12.foe.state),
    );
    build_block(
        commands,
        pal,
        fonts,
        stage,
        geom::camp_stone(),
        pal.card,
        "CAMP",
        "rest and save",
    );
}

fn build_floor12_chamber(
    commands: &mut Commands,
    game: &Game,
    pal: &Pal,
    fonts: &Fonts,
    stage: Entity,
    index: usize,
) {
    let meta = &content::CELL_CHAMBERS[index];
    build_menu_trigger(commands, game, pal, fonts, stage);
    build_room_base(commands, pal, fonts, stage, meta.name);
    build_panel_header(
        commands,
        pal,
        fonts,
        stage,
        meta.name,
        content::FLOOR12_KEEPER,
    );
    let progress = &game.expedition.floor12.chambers[index];
    build_slot(
        commands,
        pal,
        fonts,
        stage,
        progress.state,
        meta.slot_wants,
        progress.facet,
    );
    build_block(
        commands,
        pal,
        fonts,
        stage,
        geom::desk(),
        pal.card,
        meta.inscription_title,
        "read the inscription",
    );
    spawn_button(
        commands,
        stage,
        geom::floor12_return(),
        "Return to the Cell",
        pal,
        false,
        fonts,
    );
    for (_, rect, label) in crate::game::floor12_controls(game, index) {
        spawn_button(commands, stage, rect, &label, pal, false, fonts);
    }
    spawn_button(
        commands,
        stage,
        rects::RESET_BTN,
        "Reset chamber",
        pal,
        false,
        fonts,
    );
    build_block(
        commands,
        pal,
        fonts,
        stage,
        geom::stone(),
        pal.card,
        "THE RULE",
        "read the inscription",
    );
}
