//! Presentation — the portrait-over-world surface's data and machinery.
//!
//! The Owner's presentation ruling (2026-12-07, decision walk item 11)
//! fixes Niflheim's line as the standing art bar (D-1676/D-1677,
//! transposed): illustrated portraits over painterly pixel-art
//! environments under one unified atmospheric light, bracketed minimal
//! menus, portrait + menu over a living world view, strictly SFW, the
//! protagonist player-named. This module is the engine-independent half
//! of that surface (the `game` layer's sibling): the panel census, the
//! recipe table, the blink subsystem, the joint reaction row, the name
//! substitution, and the layout. Only `shell` renders it.
//!
//! Standards carried, per the Character Standards synthesis transfer
//! (PLAN finding A-2):
//! - STD-F1: expression is a named-recipe table over a censused panel;
//!   applying a recipe resets every channel to its default first, then
//!   applies the recipe's rows (the facestate reset-then-apply shape).
//! - STD-F2: blink is a declared subsystem — randomised 2–6 s interval,
//!   weight-gated suppression (a recipe whose suppression weight stands
//!   at or above the threshold defers the blink instead of firing it).
//! - STD-F5: panel sections are family-prefixed (`delver_brow_raise`,
//!   never a bare `brow_raise`).
//! - STD-F6: a reaction is a joint row — face + body + voice + text,
//!   never a face alone. At this tranche the voice arm names a cue;
//!   HEAD carries no audio feature, so the cue is data, not playback.
//!
//! The panel includes a cheek section from the start: the estate's
//! Wrenna panel had no cheek channel and no mouth-close key, the two
//! gaps PLAN T3 names not to repeat — so `cheek_flush` is censused
//! here and `mouth_press` is the panel's mouth-close channel.
//!
//! Honest scope: the adopted art is a flat illustrated bust per
//! character (no layered face parts exist yet — that derivation is
//! PLAN T3's gated step). The channels are therefore the surface's
//! *data of record*: recipes and blink are real state machinery with
//! deterministic behaviour, and the shell renders what flat art
//! honestly supports — the portrait plate, recipe-driven framing from
//! the gaze channels, and the blink's lid band as a declared
//! construction treatment. No channel pretends to move painted pixels
//! it cannot move.

use crate::game::Rect;

/// The token authored text uses for the Delver's player-supplied name.
/// `address` substitutes the current display name for every occurrence.
pub const NAME_TOKEN: &str = "{delver}";

/// Substitute the Delver's display name for the name token in authored
/// text (D-1677: UI text and dialogue treat the name as
/// player-supplied). Single pass over the original text — a name that
/// itself contains the token is inserted verbatim, never re-scanned.
pub fn address(text: &str, display_name: &str) -> String {
    text.replace(NAME_TOKEN, display_name)
}

/// Which adopted Delver anchor a presentation shows. Both anchors are
/// adopted of record (2026-11-29); the choice between them is player
/// state the naming-entry follow-on will own — until then the surface
/// defaults to the female anchor and this enum is the one place the
/// choice is made.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Anchor {
    /// `female-strike4-anchor.png`, sha256 `276bb760…`.
    Female,
    /// `male-strike4-anchor.png`, sha256 `546d8fc6…`.
    Male,
}

impl Anchor {
    /// The bundled asset path for this anchor.
    pub fn asset_path(self) -> &'static str {
        match self {
            Anchor::Female => "art/delver_female.png",
            Anchor::Male => "art/delver_male.png",
        }
    }
}

/// A speaker on the presentation surface. Only speakers with adopted
/// art of record exist here: the Delver (both anchors adopted
/// 2026-11-29) and Floor 1's keeper, the Oathwarden (N1a adopted,
/// D-840). N1b/N1c were NOT adopted and are never referenced.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Speaker {
    /// The player-named protagonist.
    Delver(Anchor),
    /// The Oathwarden, keeper of Floor 1 (Ownership).
    Oathwarden,
}

impl Speaker {
    /// The panel family prefix (STD-F5): every channel id of this
    /// speaker's panel starts with it.
    pub fn family(self) -> &'static str {
        match self {
            Speaker::Delver(_) => "delver",
            Speaker::Oathwarden => "oathwarden",
        }
    }

    /// The bundled portrait asset for this speaker.
    pub fn portrait_path(self) -> &'static str {
        match self {
            Speaker::Delver(anchor) => anchor.asset_path(),
            Speaker::Oathwarden => "art/oathwarden.png",
        }
    }

    /// The name plate the dialogue surface shows for this speaker.
    /// The Delver's plate is the player-supplied name itself (D-1677).
    pub fn label(self, display_name: &str) -> String {
        match self {
            Speaker::Delver(_) => display_name.to_string(),
            Speaker::Oathwarden => "The Oathwarden".to_string(),
        }
    }

    /// This speaker's censused panel.
    pub fn panel(self) -> &'static [Channel] {
        match self {
            Speaker::Delver(_) => &DELVER_PANEL,
            Speaker::Oathwarden => &OATHWARDEN_PANEL,
        }
    }

    /// This speaker's named recipes.
    pub fn recipes(self) -> &'static [Recipe] {
        match self {
            Speaker::Delver(_) => &DELVER_RECIPES,
            Speaker::Oathwarden => &OATHWARDEN_RECIPES,
        }
    }

    /// A recipe by name, if this speaker holds it.
    pub fn recipe(self, name: &str) -> Option<&'static Recipe> {
        self.recipes().iter().find(|recipe| recipe.name == name)
    }
}

/// One censused panel channel (STD-F1/F5). Values are unit floats in
/// `[min, max]`; `default` is the neutral the reset restores.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Channel {
    /// Family-prefixed id, e.g. `delver_brow_raise`.
    pub id: &'static str,
    /// The panel section: `brow`, `eye`, `mouth`, or `cheek`.
    pub section: &'static str,
    /// Smallest lawful value.
    pub min: f32,
    /// Largest lawful value.
    pub max: f32,
    /// The value a recipe reset restores.
    pub default: f32,
    /// Driven channels are owned by a subsystem (the lid by blink) and
    /// refuse recipe rows by name.
    pub driven: bool,
}

/// The panel shape both speakers share, built per family so the ids
/// stay prefixed (STD-F5). Sections: brow / eye / mouth / cheek.
macro_rules! panel {
    ($family:literal) => {
        [
            Channel {
                id: concat!($family, "_brow_raise"),
                section: "brow",
                min: 0.0,
                max: 1.0,
                default: 0.35,
                driven: false,
            },
            Channel {
                id: concat!($family, "_brow_furrow"),
                section: "brow",
                min: 0.0,
                max: 1.0,
                default: 0.0,
                driven: false,
            },
            Channel {
                id: concat!($family, "_eye_gaze_x"),
                section: "eye",
                min: -1.0,
                max: 1.0,
                default: 0.0,
                driven: false,
            },
            Channel {
                id: concat!($family, "_eye_gaze_y"),
                section: "eye",
                min: -1.0,
                max: 1.0,
                default: 0.0,
                driven: false,
            },
            Channel {
                id: concat!($family, "_eye_lid"),
                section: "eye",
                min: 0.0,
                max: 1.0,
                default: 0.0,
                driven: true,
            },
            Channel {
                id: concat!($family, "_mouth_smile"),
                section: "mouth",
                min: -1.0,
                max: 1.0,
                default: 0.0,
                driven: false,
            },
            Channel {
                id: concat!($family, "_mouth_open"),
                section: "mouth",
                min: 0.0,
                max: 1.0,
                default: 0.0,
                driven: false,
            },
            Channel {
                id: concat!($family, "_mouth_press"),
                section: "mouth",
                min: 0.0,
                max: 1.0,
                default: 0.0,
                driven: false,
            },
            Channel {
                id: concat!($family, "_cheek_flush"),
                section: "cheek",
                min: 0.0,
                max: 1.0,
                default: 0.0,
                driven: false,
            },
        ]
    };
}

/// The Delver's censused panel (9 channels, 4 sections).
pub static DELVER_PANEL: [Channel; 9] = panel!("delver");
/// The Oathwarden's censused panel (same shape, her family).
pub static OATHWARDEN_PANEL: [Channel; 9] = panel!("oathwarden");

/// A named expression recipe (STD-F1): channel rows over the panel,
/// plus the blink-suppression weight the recipe carries (STD-F2's
/// weight gate reads it).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Recipe {
    /// The recipe's name, as dialogue and records cite it.
    pub name: &'static str,
    /// `(channel id, value)` rows, applied after the reset.
    pub rows: &'static [(&'static str, f32)],
    /// Blink-suppression weight in `[0, 1]`; at or above
    /// `SUPPRESS_THRESHOLD` a pending blink defers instead of firing.
    pub blink_suppress: f32,
}

/// The blink-suppression threshold (STD-F2 weight gate).
pub const SUPPRESS_THRESHOLD: f32 = 0.5;

/// The Delver's recipes. `Resolute` is the strike read of the adopted
/// anchors (deliberate, verdict-driven); `Grave` is for FOE rooms.
pub static DELVER_RECIPES: [Recipe; 3] = [
    Recipe {
        name: "Neutral",
        rows: &[],
        blink_suppress: 0.0,
    },
    Recipe {
        name: "Resolute",
        rows: &[
            ("delver_brow_furrow", 0.45),
            ("delver_mouth_press", 0.40),
            ("delver_eye_gaze_y", -0.10),
        ],
        blink_suppress: 0.35,
    },
    Recipe {
        name: "Grave",
        rows: &[
            ("delver_brow_raise", 0.25),
            ("delver_brow_furrow", 0.30),
            ("delver_mouth_press", 0.55),
        ],
        blink_suppress: 0.70,
    },
];

/// The Oathwarden's recipes. `Teaching` is N1a's adopted read.
/// `Stern` and `Pleased` are data rows only: D-840's production law
/// re-rolls those expressions from N1a as future art; the unadopted
/// N1b/N1c illustrations are never used.
pub static OATHWARDEN_RECIPES: [Recipe; 3] = [
    Recipe {
        name: "Teaching",
        rows: &[
            ("oathwarden_brow_raise", 0.45),
            ("oathwarden_mouth_smile", 0.25),
            ("oathwarden_eye_gaze_y", 0.05),
        ],
        blink_suppress: 0.15,
    },
    Recipe {
        name: "Stern",
        rows: &[
            ("oathwarden_brow_furrow", 0.65),
            ("oathwarden_mouth_press", 0.50),
        ],
        blink_suppress: 0.60,
    },
    Recipe {
        name: "Pleased",
        rows: &[
            ("oathwarden_brow_raise", 0.30),
            ("oathwarden_mouth_smile", 0.60),
            ("oathwarden_cheek_flush", 0.30),
        ],
        blink_suppress: 0.10,
    },
];

/// A presentation refusal, named so callers can show it verbatim.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PresentError(pub String);

impl std::fmt::Display for PresentError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for PresentError {}

/// A speaker's live face: panel values under the current recipe.
/// Applying a recipe is reset-then-apply (STD-F1): every channel
/// returns to its default, then the recipe's rows land — no residue
/// from the previous recipe can survive.
#[derive(Clone, Debug, PartialEq)]
pub struct FaceState {
    speaker: Speaker,
    recipe: &'static str,
    values: Vec<f32>,
}

impl FaceState {
    /// A neutral face for the speaker (all channels at default).
    pub fn new(speaker: Speaker) -> Self {
        Self {
            speaker,
            recipe: "Neutral",
            values: speaker.panel().iter().map(|c| c.default).collect(),
        }
    }

    /// The speaker this face belongs to.
    pub fn speaker(&self) -> Speaker {
        self.speaker
    }

    /// The current recipe's name.
    pub fn recipe(&self) -> &'static str {
        self.recipe
    }

    /// The current recipe's blink-suppression weight.
    pub fn blink_suppress(&self) -> f32 {
        self.speaker
            .recipe(self.recipe)
            .map(|recipe| recipe.blink_suppress)
            .unwrap_or(0.0)
    }

    /// A channel's current value, if the panel censuses it.
    pub fn channel(&self, id: &str) -> Option<f32> {
        self.speaker
            .panel()
            .iter()
            .position(|c| c.id == id)
            .map(|index| self.values[index])
    }

    /// Reset every channel to default, then apply the named recipe's
    /// rows. Refusals are by name: an unknown recipe, a row naming a
    /// channel the panel does not census, a row for a driven channel,
    /// or a value outside the channel's range — and a refused apply
    /// leaves the face untouched.
    pub fn apply_recipe(&mut self, name: &str) -> Result<(), PresentError> {
        let recipe = self.speaker.recipe(name).ok_or_else(|| {
            PresentError(format!(
                "no recipe {name:?} for speaker {}",
                self.speaker.family()
            ))
        })?;
        // Validate every row before mutating, so a refusal is atomic.
        let mut staged: Vec<(usize, f32)> = Vec::with_capacity(recipe.rows.len());
        for (id, value) in recipe.rows {
            let index = self
                .speaker
                .panel()
                .iter()
                .position(|c| c.id == *id)
                .ok_or_else(|| {
                    PresentError(format!("recipe {name:?} names uncensused channel {id:?}"))
                })?;
            let channel = &self.speaker.panel()[index];
            if channel.driven {
                return Err(PresentError(format!(
                    "channel {id:?} is driven by its subsystem and refuses recipe rows"
                )));
            }
            if *value < channel.min || *value > channel.max {
                return Err(PresentError(format!(
                    "recipe {name:?} sets {id:?} to {value}, outside [{}, {}]",
                    channel.min, channel.max
                )));
            }
            staged.push((index, *value));
        }
        for (index, channel) in self.speaker.panel().iter().enumerate() {
            self.values[index] = channel.default;
        }
        for (index, value) in staged {
            self.values[index] = value;
        }
        self.recipe = recipe.name;
        Ok(())
    }

    /// The portrait framing offset the gaze channels ask for, in
    /// design pixels: the shell shifts the bust inside its plate by
    /// this much. Bounded by construction (gaze is in `[-1, 1]`).
    pub fn framing_offset(&self) -> (f32, f32) {
        let family = self.speaker.family();
        let gaze_x = self.channel(&format!("{family}_eye_gaze_x")).unwrap_or(0.0);
        let gaze_y = self.channel(&format!("{family}_eye_gaze_y")).unwrap_or(0.0);
        (gaze_x * 6.0, gaze_y * 4.0)
    }
}

/// The blink subsystem (STD-F2): a deterministic clock drawing its
/// interval in `[2, 6]` seconds from a seeded splitmix64 stream, so
/// the same seed and the same step sequence give the same blink
/// pattern, twin-run. While the current recipe's suppression weight
/// stands at or above `SUPPRESS_THRESHOLD`, a due blink defers by
/// `DEFER_SECONDS` instead of firing.
#[derive(Clone, Debug, PartialEq)]
pub struct BlinkClock {
    rng: u64,
    elapsed: f32,
    next_at: f32,
    lid_since: Option<f32>,
}

/// Seconds a suppressed blink waits before it is reconsidered.
pub const DEFER_SECONDS: f32 = 0.4;
/// The lid's full travel time: close, hold, open.
pub const LID_SECONDS: f32 = 0.18;

impl BlinkClock {
    /// A clock seeded for one presentation. The first interval is
    /// drawn immediately, so two clocks on one seed agree from birth.
    pub fn new(seed: u64) -> Self {
        let mut clock = Self {
            rng: seed,
            elapsed: 0.0,
            next_at: 0.0,
            lid_since: None,
        };
        clock.next_at = clock.draw_interval();
        clock
    }

    fn next_unit(&mut self) -> f32 {
        // splitmix64: deterministic, seedable, no state beyond `rng`.
        self.rng = self.rng.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.rng;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^= z >> 31;
        (z >> 40) as f32 / (1u64 << 24) as f32
    }

    fn draw_interval(&mut self) -> f32 {
        2.0 + 4.0 * self.next_unit()
    }

    /// Advance the clock by `dt` seconds under the current recipe's
    /// suppression weight; returns the lid amount in `[0, 1]`
    /// (0 = open, 1 = fully closed). The lid curve is a triangle over
    /// `LID_SECONDS`: close, brief hold, open.
    pub fn advance(&mut self, dt: f32, suppress: f32) -> f32 {
        self.elapsed += dt.max(0.0);
        if let Some(since) = self.lid_since {
            let phase = self.elapsed - since;
            if phase >= LID_SECONDS {
                self.lid_since = None;
                self.next_at = self.elapsed + self.draw_interval();
                return 0.0;
            }
            return lid_curve(phase);
        }
        if self.elapsed >= self.next_at {
            if suppress >= SUPPRESS_THRESHOLD {
                self.next_at = self.elapsed + DEFER_SECONDS;
            } else {
                self.lid_since = Some(self.elapsed);
                return lid_curve(0.0);
            }
        }
        0.0
    }

    /// The lid amount quantised to fifths — the shell rebuilds only
    /// when this level moves, so blink costs a handful of rebuilds
    /// per blink, not one per frame.
    pub fn lid_level(&self) -> u8 {
        match self.lid_since {
            None => 0,
            Some(since) => {
                let phase = self.elapsed - since;
                if phase >= LID_SECONDS {
                    0
                } else {
                    (lid_curve(phase) * 4.0).round() as u8
                }
            }
        }
    }
}

/// The lid's travel curve over one blink: close over the first
/// third, hold, open over the last third.
fn lid_curve(phase: f32) -> f32 {
    let t = (phase / LID_SECONDS).clamp(0.0, 1.0);
    if t < 1.0 / 3.0 {
        t * 3.0
    } else if t > 2.0 / 3.0 {
        (1.0 - t) * 3.0
    } else {
        1.0
    }
}

/// A joint reaction row (STD-F6): face + body + voice + text. A
/// presentation is one of these, presented whole — never a face
/// alone.
#[derive(Clone, Debug, PartialEq)]
pub struct ReactionRow {
    /// Who is presented.
    pub speaker: Speaker,
    /// The face recipe in force.
    pub recipe: &'static str,
    /// The body arm: where the presented figure stands and does.
    pub body: &'static str,
    /// The voice arm: the cue's name. HEAD has no audio feature, so
    /// this names the cue the audio tranche will bind; `None` is an
    /// honest silence, not a missing arm.
    pub voice: Option<&'static str>,
    /// The text arm: the line, with the Delver's name substituted.
    pub text: String,
}

impl ReactionRow {
    /// Compose a row: the recipe must be one the speaker holds, and
    /// the text passes through `address` so the Delver is named as
    /// the player named them.
    pub fn compose(
        speaker: Speaker,
        recipe: &str,
        body: &'static str,
        voice: Option<&'static str>,
        raw_text: &str,
        display_name: &str,
    ) -> Result<Self, PresentError> {
        let recipe = speaker.recipe(recipe).ok_or_else(|| {
            PresentError(format!(
                "no recipe {recipe:?} for speaker {}",
                speaker.family()
            ))
        })?;
        Ok(Self {
            speaker,
            recipe: recipe.name,
            body,
            voice,
            text: address(raw_text, display_name),
        })
    }
}

/// The Oathwarden's greeting on her own floor — the one line this
/// tranche authors, because D-1677's name-in-dialogue rule needs a
/// line that addresses the Delver by name, and no censused line did.
/// `{delver}` is the name token; `address` substitutes it.
pub const OATHWARDEN_GREETING: &str =
    "Mind the holds, {delver} — the Vaults audit every hand that signs.";

/// The header band's name line (a menu surface): the expedition is
/// the named Delver's, and the header says so.
pub fn header_name_line(display_name: &str) -> String {
    format!("Delver · {display_name}")
}

/// The presentation plate's attendance line, shown when a keeper
/// speaks: who is being addressed, by their player-supplied name.
pub fn attendance_line(display_name: &str) -> String {
    format!("{display_name}, attending")
}

/// A bracketed minimal-menu row (the art bar's menu law): the label
/// in square brackets, nothing else.
pub fn bracketed(label: &str) -> String {
    format!("[ {label} ]")
}

// ---------------------------------------------------------------------------
// Layout, in design coordinates (1280x800). The world view is the room
// itself; the surface plates over it: vista plate top-left, portrait
// plate right, menu plate bottom-left (N3a's declared-plate finish:
// the plate is drawn by code, the text typeset by code).
// ---------------------------------------------------------------------------

/// The adopted Stratum I vista plate (N2b, D-841).
pub const VISTA_RECT: Rect = Rect::new(36.0, 118.0, 560.0, 330.0);
/// The speaker's portrait plate.
pub const PORTRAIT_RECT: Rect = Rect::new(916.0, 118.0, 328.0, 560.0);
/// The declared menu plate: speaker, line, and bracketed verb rows.
pub const MENU_RECT: Rect = Rect::new(36.0, 470.0, 844.0, 200.0);

/// The blink lid band over a portrait plate: a stone band across the
/// eye line whose height follows the lid amount. Declared
/// construction treatment — flat bust art has no eyelid layer yet
/// (that derivation is PLAN T3's), so the band is the plate's own
/// stone tone, and the record says so.
pub fn eye_band(portrait: Rect, lid: f32) -> Rect {
    Rect::new(
        portrait.x + portrait.w * 0.28,
        portrait.y + portrait.h * 0.30,
        portrait.w * 0.44,
        30.0 * lid.clamp(0.0, 1.0),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    // -- Validation half ------------------------------------------------

    #[test]
    fn address_substitutes_the_name_token() {
        assert_eq!(
            address("Mind the holds, {delver}.", "Sigrun"),
            "Mind the holds, Sigrun."
        );
        assert_eq!(address("No token here.", "Sigrun"), "No token here.");
        assert_eq!(address("{delver} and {delver}", "Bo"), "Bo and Bo");
    }

    #[test]
    fn panels_are_family_prefixed_and_census_the_cheek() {
        for speaker in [Speaker::Delver(Anchor::Female), Speaker::Oathwarden] {
            let panel = speaker.panel();
            assert_eq!(panel.len(), 9);
            for channel in panel {
                assert!(
                    channel.id.starts_with(speaker.family()),
                    "channel {} lacks the {} prefix",
                    channel.id,
                    speaker.family()
                );
                assert!(channel.min <= channel.default && channel.default <= channel.max);
            }
            let sections: Vec<&str> = panel.iter().map(|c| c.section).collect();
            for section in ["brow", "eye", "mouth", "cheek"] {
                assert!(sections.contains(&section), "no {section} section");
            }
            // The Wrenna gaps, not repeated: a cheek channel and a
            // mouth-close channel are both censused.
            assert!(panel.iter().any(|c| c.id.ends_with("_cheek_flush")));
            assert!(panel.iter().any(|c| c.id.ends_with("_mouth_press")));
        }
    }

    #[test]
    fn every_recipe_row_is_censused_and_in_range() {
        for speaker in [Speaker::Delver(Anchor::Male), Speaker::Oathwarden] {
            for recipe in speaker.recipes() {
                assert!(recipe.blink_suppress >= 0.0 && recipe.blink_suppress <= 1.0);
                let mut face = FaceState::new(speaker);
                face.apply_recipe(recipe.name)
                    .unwrap_or_else(|e| panic!("recipe {} refused: {e}", recipe.name));
                assert_eq!(face.recipe(), recipe.name);
            }
        }
    }

    #[test]
    fn apply_recipe_is_reset_then_apply() {
        let mut face = FaceState::new(Speaker::Oathwarden);
        face.apply_recipe("Stern").unwrap();
        assert_eq!(face.channel("oathwarden_brow_furrow"), Some(0.65));
        face.apply_recipe("Teaching").unwrap();
        // Stern's furrow is gone: the reset ran before Teaching's rows.
        assert_eq!(face.channel("oathwarden_brow_furrow"), Some(0.0));
        assert_eq!(face.channel("oathwarden_brow_raise"), Some(0.45));
    }

    #[test]
    fn blink_is_deterministic_twin_run() {
        let script: Vec<f32> = (0..600).map(|i| 0.05 + (i % 7) as f32 * 0.01).collect();
        let run = |seed: u64| -> Vec<u8> {
            let mut clock = BlinkClock::new(seed);
            script
                .iter()
                .map(|dt| {
                    clock.advance(*dt, 0.0);
                    clock.lid_level()
                })
                .collect()
        };
        assert_eq!(run(42), run(42), "same seed, same steps, same blinks");
        assert_ne!(run(42), run(7), "the seed must actually matter");
    }

    #[test]
    fn blink_fires_within_the_declared_interval() {
        let mut clock = BlinkClock::new(3);
        let mut fired_at = None;
        for step in 0..200 {
            if clock.advance(0.05, 0.0) > 0.0 {
                fired_at = Some(step as f32 * 0.05);
                break;
            }
        }
        let at = fired_at.expect("an unsuppressed blink must fire");
        assert!((2.0..=6.05).contains(&at), "blink fired at {at}s");
    }

    #[test]
    fn compose_builds_a_joint_row_with_the_name_in_the_text() {
        let row = ReactionRow::compose(
            Speaker::Oathwarden,
            "Teaching",
            "standing at the issue desk",
            None,
            OATHWARDEN_GREETING,
            "Sigrun",
        )
        .unwrap();
        assert_eq!(
            row.text,
            "Mind the holds, Sigrun — the Vaults audit every hand that signs."
        );
        assert_eq!(row.speaker.label("Sigrun"), "The Oathwarden");
        assert_eq!(
            Speaker::Delver(Anchor::Female).label("Sigrun"),
            "Sigrun",
            "the Delver's name plate is the player's own name"
        );
    }

    #[test]
    fn menu_and_header_lines_carry_the_name() {
        assert_eq!(header_name_line("Sigrun"), "Delver · Sigrun");
        assert_eq!(attendance_line("Sigrun"), "Sigrun, attending");
        assert_eq!(bracketed("Examine · E"), "[ Examine · E ]");
    }

    // -- Adversarial half -----------------------------------------------

    #[test]
    fn address_does_not_rescan_the_inserted_name() {
        // A player who names themselves after the token gets their
        // name verbatim, not an infinite regress or a second pass.
        assert_eq!(address("{delver}", "{delver}"), "{delver}");
        assert_eq!(address("{delver}", "A { B"), "A { B");
    }

    #[test]
    fn unknown_recipe_is_refused_by_name() {
        let mut face = FaceState::new(Speaker::Delver(Anchor::Female));
        let err = face.apply_recipe("Smug").unwrap_err();
        assert!(err.0.contains("Smug"), "refusal names the recipe: {err}");
        // The refusal is atomic: the face is still neutral.
        assert_eq!(face.recipe(), "Neutral");
        assert_eq!(face.channel("delver_brow_raise"), Some(0.35));
    }

    #[test]
    fn a_recipe_from_the_wrong_family_is_refused() {
        // The Delver holds no "Teaching"; the Oathwarden holds no
        // "Grave". Cross-family rows can never type-check by accident
        // because the ids are prefixed — and the name lookup refuses.
        let mut face = FaceState::new(Speaker::Delver(Anchor::Male));
        assert!(face.apply_recipe("Teaching").is_err());
        let mut face = FaceState::new(Speaker::Oathwarden);
        assert!(face.apply_recipe("Grave").is_err());
    }

    #[test]
    fn suppression_defers_every_blink() {
        let mut clock = BlinkClock::new(9);
        for _ in 0..1200 {
            // 60 simulated seconds at full suppression: no lid travel.
            assert_eq!(clock.advance(0.05, 1.0), 0.0);
        }
        // And the moment suppression lifts, the deferred blink fires
        // promptly (it was deferred, not forgotten).
        let mut fired = false;
        for _ in 0..20 {
            if clock.advance(0.05, 0.0) > 0.0 {
                fired = true;
                break;
            }
        }
        assert!(fired, "a deferred blink must fire once suppression lifts");
    }

    #[test]
    fn framing_offset_is_bounded_by_the_gaze_range() {
        let mut face = FaceState::new(Speaker::Delver(Anchor::Female));
        face.apply_recipe("Resolute").unwrap();
        let (dx, dy) = face.framing_offset();
        assert!(dx.abs() <= 6.0 && dy.abs() <= 4.0, "offset ({dx}, {dy})");
    }
}
