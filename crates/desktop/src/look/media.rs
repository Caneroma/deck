//! The two tiles of the deck that only show: Music (4 by 2) and AI limits (2 by 1).
//! Their parts are laid out here, as pure rectangles, and painted with the look of
//! the mock-up (`docs/mockups/step-23`). Nothing on them acts in the window, so
//! what they show is the resting look: "What is playing shows here" with empty
//! meters. The layout scales with the height of the tile and never leaves it.

use eframe::egui::{Align2, Color32, Painter, Rect, Stroke, StrokeKind, pos2, vec2};

use super::colors::{LINE, PANEL, SOFT, TEXT, TRAY, mix};

use super::{fonts, key};

/// The track of an empty meter: the normal meter's dark track.
const METER_TRACK: Color32 = Color32::from_rgb(0x1C, 0x33, 0x45);

/// The corner of a tile, as a key has it.
pub const RADIUS: f32 = 15.0;
/// What the Music tile says while nothing is read.
pub const MUSIC_REST: &str = "What is playing shows here";
/// The heights the mock-up measures by: a Music tile at a tile of 128 (2 tiles and a gap),
/// and an AI limits tile at 128.
const MUSIC_MEASURE: f32 = 268.0;
const LIMITS_MEASURE: f32 = 128.0;
/// The Music tile's cover at that height, and the padding round its parts.
const COVER: f32 = 176.0;
const PAD: f32 = 14.0;
/// The line under the music tile: its height, and the room above it.
const LINE_HEIGHT: f32 = 4.0;
const LINE_ROOM: f32 = 14.0;
/// The words of the music tile: the title's two lines at 19 points, the artist's line,
/// and the room between the words and the buttons.
const TITLE_LINES: f32 = 2.0;
const TITLE_SIZE: f32 = 19.0;
const ARTIST_LINE: f32 = 14.0;
const BLOCK_GAP: f32 = 10.0;
/// The buttons of the music tile: 46 by 44 at the measure, with 6 between.
const BUTTON: [f32; 2] = [46.0, 44.0];
const BUTTON_GAP: f32 = 6.0;
/// No text on the tiles is smaller than this.
const LEAST_TEXT: f32 = 12.0;

/// Where the parts of the Music tile stand, inside the tile.
#[derive(Clone, Debug, PartialEq)]
pub struct MusicLayout {
    pub cover: Rect,
    pub title: Rect,
    pub artist: Rect,
    pub buttons: [Rect; 3],
    pub line: Rect,
}

/// The scale of a tile of `height` points against the height `measure` it is drawn at.
fn scale(height: f32, measure: f32) -> f32 {
    (height / measure).clamp(0.5, 1.0)
}

/// Lays out the Music tile in `rect`: the cover on the left, its words and the
/// three buttons beside it, and the line along the bottom.
pub fn music_layout(rect: Rect) -> MusicLayout {
    let s = scale(rect.height(), MUSIC_MEASURE);
    let pad = PAD * s;
    let line_room = LINE_ROOM * s;
    let line = Rect::from_min_max(
        pos2(rect.left() + pad, rect.bottom() - pad - LINE_HEIGHT),
        pos2(rect.right() - pad, rect.bottom() - pad),
    );
    let top = rect.top() + pad;
    let bottom = line.top() - line_room;
    let side = (COVER * s)
        .min(bottom - top)
        .min((rect.width() * 0.42).max(0.0));
    let cover = Rect::from_min_size(pos2(rect.left() + pad, top), vec2(side, side));
    let left = cover.right() + 14.0 * s;
    let right = rect.right() - pad;
    // The words and the buttons stand as one block, centred beside the cover (as the mock-up has them).
    let title_h = TITLE_LINES * words(TITLE_SIZE, rect.height(), MUSIC_MEASURE) * 1.25;
    let artist_h = words(ARTIST_LINE, rect.height(), MUSIC_MEASURE) * 1.3;
    let button = vec2(BUTTON[0] * s, BUTTON[1] * s);
    let block = title_h + artist_h + BLOCK_GAP * s + button.y;
    let block_top = cover.top() + ((cover.height() - block) / 2.0).max(0.0);
    let title = Rect::from_min_max(pos2(left, block_top), pos2(right, block_top + title_h));
    let artist = Rect::from_min_max(
        pos2(left, title.bottom()),
        pos2(right, title.bottom() + artist_h),
    );
    let row_top = artist.bottom() + BLOCK_GAP * s;
    let gap = BUTTON_GAP * s;
    let mut buttons = [Rect::NOTHING; 3];
    for (index, slot) in buttons.iter_mut().enumerate() {
        let x = left + index as f32 * (button.x + gap);
        *slot = Rect::from_min_size(pos2(x, row_top), button);
    }
    MusicLayout {
        cover,
        title,
        artist,
        buttons,
        line,
    }
}

/// Where the parts of the AI limits tile stand, inside the tile: the head line, and one
/// line for each period, its words over its meter.
#[derive(Clone, Debug, PartialEq)]
pub struct LimitsLayout {
    pub head: Rect,
    pub rows: Vec<LimitRow>,
}

/// One period's line: its words, and the meter under them.
#[derive(Clone, Debug, PartialEq)]
pub struct LimitRow {
    pub words: Rect,
    pub meter: Rect,
}

/// Lays out the AI limits tile in `rect` for `periods` lines: the head, then the lines
/// from the top down, each at most 26 points high (scaled with the tile).
pub fn limits_layout(rect: Rect, periods: usize) -> LimitsLayout {
    let s = scale(rect.height(), LIMITS_MEASURE);
    let pad = 10.0 * s;
    let inner = rect.shrink2(vec2(pad, pad));
    let head = Rect::from_min_size(inner.min, vec2(inner.width(), 20.0 * s));
    let top = head.bottom() + 8.0 * s;
    let pitch = ((inner.bottom() - top) / periods.max(1) as f32).min(26.0 * s);
    let rows = (0..periods)
        .map(|index| {
            let line = top + index as f32 * pitch;
            let words = Rect::from_min_max(
                pos2(inner.left(), line),
                pos2(inner.right(), line + pitch * 0.62),
            );
            let meter_top = line + pitch * 0.62 + 3.0 * s;
            let meter = Rect::from_min_max(
                pos2(inner.left(), meter_top),
                pos2(inner.right(), meter_top + 6.0 * s),
            );
            LimitRow { words, meter }
        })
        .collect();
    LimitsLayout { head, rows }
}

/// The periods a provider's limits have, as its service reports them: Claude and
/// Antigravity have 5 hours and a week, OpenCode Go a month too. An unknown
/// provider shows the first two.
pub fn periods(provider: Option<&str>) -> &'static [&'static str] {
    match provider {
        Some("opencode") => &["5 hours", "Week", "Month"],
        _ => &["5 hours", "Week"],
    }
}

/// The font size of a tile's words: `size` at its measure, never under 12 points.
fn words(size: f32, height: f32, measure: f32) -> f32 {
    (size * scale(height, measure)).max(LEAST_TEXT)
}

/// Paints the Music tile in `rect`, resting: its words say what to do, its
/// buttons are flat and its line has no knob.
pub fn paint_music(painter: &Painter, rect: Rect, title: &str) {
    painter.rect_filled(rect, key::corners(RADIUS), PANEL);
    let layout = music_layout(rect);
    let s = scale(rect.height(), MUSIC_MEASURE);
    painter.rect_filled(layout.cover, key::corners(10.0 * s), LINE);
    key::picture(
        painter,
        layout.cover.center(),
        "music-notes",
        (layout.cover.width() * 0.36).max(12.0),
        SOFT,
    );
    let size = words(19.0, rect.height(), MUSIC_MEASURE);
    let galley = painter.layout(
        title.to_owned(),
        fonts::medium(size),
        SOFT,
        layout.title.width().max(0.0),
    );
    painter.galley(layout.title.left_top(), galley, SOFT);
    let face = mix(PANEL, TEXT, 0.06);
    for (button, picture) in layout
        .buttons
        .iter()
        .zip(["skip-back", "play", "skip-forward"])
    {
        painter.rect_filled(*button, key::corners(12.0 * s), face);
        key::picture(painter, button.center(), picture, 20.0 * s, SOFT);
    }
    painter.rect_filled(layout.line, key::corners(LINE_HEIGHT / 2.0), TRAY);
}

/// Paints the AI limits tile in `rect`, resting: its head (the provider's name), and
/// two empty meters with no value.
/// The timer tile at rest (1 by 1, the phone's look): sunk, the stopwatch at the top left, "Set timer" at the
/// bottom left and the small arrow at the top right, because a tap opens its list. The PC runs no countdown here.
pub fn paint_timer(painter: &Painter, rect: Rect) {
    painter.rect_filled(
        rect,
        key::corners(RADIUS),
        Color32::from_rgb(0x0E, 0x16, 0x28),
    );
    painter.rect_stroke(
        rect,
        key::corners(RADIUS),
        Stroke::new(1.5, Color32::from_rgb(0x2A, 0x37, 0x53)),
        StrokeKind::Inside,
    );
    let k = (rect.width() / 84.0).clamp(0.75, 1.5);
    let pad = 9.0 * k;
    key::picture(
        painter,
        pos2(rect.left() + pad + 11.0 * k, rect.top() + pad + 11.0 * k),
        "timer",
        22.0 * k,
        Color32::from_rgb(0xAC, 0x93, 0xFF),
    );
    key::picture(
        painter,
        pos2(rect.right() - pad - 7.0 * k, rect.top() + pad + 7.0 * k),
        "caret-down",
        14.0 * k,
        SOFT,
    );
    painter.text(
        pos2(rect.left() + pad, rect.bottom() - pad),
        Align2::LEFT_BOTTOM,
        "Set timer",
        fonts::medium(15.0 * k),
        TEXT,
    );
}

/// Paints the AI limits tile in `rect`, resting: its head (the provider's name, and
/// "resets in" at the right), and for each period its words with an empty meter.
pub fn paint_limits(painter: &Painter, rect: Rect, head: &str, periods: &[&str]) {
    painter.rect_filled(
        rect,
        key::corners(RADIUS),
        Color32::from_rgb(0x0E, 0x16, 0x28),
    );
    painter.rect_stroke(
        rect,
        key::corners(RADIUS),
        Stroke::new(1.5, Color32::from_rgb(0x2A, 0x37, 0x53)),
        StrokeKind::Inside,
    );
    let layout = limits_layout(rect, periods.len());
    let s = scale(rect.height(), LIMITS_MEASURE);
    painter.text(
        layout.head.left_center(),
        Align2::LEFT_CENTER,
        head,
        fonts::medium(words(15.5, rect.height(), LIMITS_MEASURE)),
        TEXT,
    );
    painter.text(
        layout.head.right_center(),
        Align2::RIGHT_CENTER,
        "resets in",
        fonts::text(words(13.0, rect.height(), LIMITS_MEASURE)),
        SOFT,
    );
    for (row, period) in layout.rows.iter().zip(periods) {
        painter.text(
            row.words.left_center(),
            Align2::LEFT_CENTER,
            *period,
            fonts::medium(words(15.0, rect.height(), LIMITS_MEASURE)),
            TEXT,
        );
        painter.rect_filled(row.meter, key::corners(3.0 * s), METER_TRACK);
    }
}

/// The outline of a chosen tile: 3 points outside it, as a chosen key has.
pub fn outline(painter: &Painter, rect: Rect, radius: f32) {
    key::outline(painter, rect, radius);
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::egui::Rect;

    /// A tile of the PC window at its largest, and at the smallest of the window
    /// that is 1000 wide (78 points), as tiles are drawn: a 4 by 2 and a 2 by 1.
    fn music_at(tile: f32) -> Rect {
        Rect::from_min_size(pos2(0.0, 0.0), vec2(4.0 * tile + 36.0, 2.0 * tile + 12.0))
    }

    fn limits_at(tile: f32) -> Rect {
        Rect::from_min_size(pos2(0.0, 0.0), vec2(2.0 * tile + 12.0, tile))
    }

    fn inside(outer: Rect, inner: Rect) -> bool {
        outer.expand(0.01).contains_rect(inner)
    }

    /// Every part of the music tile is inside it, and the line is along its bottom.
    #[test]
    fn the_music_tile_keeps_every_part_inside_it_at_every_size() {
        for tile in [78.0, 100.0, 128.0] {
            let rect = music_at(tile);
            let layout = music_layout(rect);
            for part in [layout.cover, layout.title, layout.artist, layout.line]
                .into_iter()
                .chain(layout.buttons)
            {
                assert!(inside(rect, part), "{part:?} leaves {rect:?} at {tile}");
            }
            assert!(layout.line.bottom() > rect.bottom() - 16.0 * tile / 128.0);
        }
    }

    /// The cover is a square, and the buttons stand beside it, not over it.
    #[test]
    fn the_cover_is_square_and_the_buttons_stand_beside_it() {
        let layout = music_layout(music_at(128.0));
        assert!((layout.cover.width() - layout.cover.height()).abs() < 0.01);
        for button in layout.buttons {
            assert!(
                button.left() >= layout.cover.right(),
                "{button:?} is over the cover"
            );
        }
    }

    /// The three buttons are as wide as the mock-up has them at a tile of 128.
    #[test]
    fn the_buttons_are_the_mock_up_size_at_the_measure() {
        let layout = music_layout(music_at(128.0));
        let size = layout.buttons[0].size();
        assert!(
            (size.x - 46.0).abs() < 0.01 && (size.y - 44.0).abs() < 0.01,
            "{size:?}"
        );
        assert!((layout.buttons[1].left() - layout.buttons[0].right() - 6.0).abs() < 0.01);
    }

    /// Each provider has the periods its service reports: Claude 5 hours and Week, OpenCode
    /// Go also Month, Antigravity 5 hours and Week.
    #[test]
    fn each_provider_shows_the_periods_its_service_reports() {
        assert_eq!(periods(Some("claude")), ["5 hours", "Week"]);
        assert_eq!(periods(Some("opencode")), ["5 hours", "Week", "Month"]);
        assert_eq!(periods(Some("antigravity")), ["5 hours", "Week"]);
        assert_eq!(periods(None), ["5 hours", "Week"]);
    }

    /// One line for each period, its words above its meter, in order, inside the tile:
    /// two lines for Claude and three for OpenCode Go, at both sizes of the window.
    #[test]
    fn each_period_has_a_line_with_its_meter_under_it_inside_the_tile() {
        for tile in [78.0, 128.0] {
            let rect = limits_at(tile);
            for count in 1..=3 {
                let layout = limits_layout(rect, count);
                assert_eq!(layout.rows.len(), count);
                let mut above = f32::MIN;
                for row in &layout.rows {
                    assert!(
                        inside(rect, row.words) && inside(rect, row.meter),
                        "{tile} {count}"
                    );
                    assert!(row.words.top() >= above, "the lines keep their order");
                    assert!(
                        row.meter.top() >= row.words.bottom() - 0.01,
                        "meter under words"
                    );
                    assert!(row.words.height() > 0.0 && row.meter.height() > 0.0);
                    above = row.meter.bottom();
                }
            }
        }
    }

    /// The head holds the program's name at the left and the words "resets in" at the right, on one line.
    #[test]
    fn the_head_is_one_line_with_the_name_and_the_reset_words() {
        for tile in [78.0, 128.0] {
            let rect = limits_at(tile);
            let layout = limits_layout(rect, 2);
            assert!(inside(rect, layout.head));
            assert!(layout.rows[0].words.top() > layout.head.bottom());
        }
    }

    /// The words are the mock-up's at its measure, and never under twelve points.
    #[test]
    fn no_word_is_under_twelve_points_and_the_words_are_as_measured() {
        assert_eq!(words(19.0, MUSIC_MEASURE, MUSIC_MEASURE), 19.0);
        assert_eq!(words(19.0, 60.0, MUSIC_MEASURE), 12.0);
        assert_eq!(words(13.0, 40.0, LIMITS_MEASURE), 12.0);
    }
}
