//! One of a few: a row of keys, one for each output, of which the chosen one is
//! pressed down and lit. Each output has its picture and its name,
//! and a lamp that is red when it is the one chosen. An output the PC says is not
//! there is dimmed and cannot be chosen.

use eframe::egui::{Align2, Color32, CornerRadius, Painter, Rect, pos2, vec2};

use super::colors::{INK, SOFT, TEXT, Tint};
use super::fonts;
use super::key::{Lamp, paint_lamp};

/// The gap between two outputs.
pub const GAP: f32 = 3.0;
/// The side of each output's shadow under its face.
const LIP: f32 = 6.0;
/// The face of an output that is not there: the phone's dark cap.
const GONE_FACE: Color32 = Color32::from_rgb(0x1B, 0x25, 0x3A);
/// The picture and the name inside an output.
const PICTURE: f32 = 22.0;
const NAME: f32 = 14.0;
/// The state word under the name: 13 points, and a line of 17.
const WORD: f32 = 13.0;
const WORD_LINE: f32 = 17.0;

/// One output's place in the row: its rectangle. `n` outputs share `body`'s width.
pub fn segments(body: Rect, n: usize) -> Vec<Rect> {
    if n == 0 {
        return Vec::new();
    }
    let total_gap = GAP * (n as f32 - 1.0);
    let w = ((body.width() - total_gap) / n as f32).max(0.0);
    (0..n)
        .map(|i| {
            let left = body.left() + i as f32 * (w + GAP);
            Rect::from_min_size(pos2(left, body.top()), vec2(w, body.height()))
        })
        .collect()
}

/// The output whose place holds `at`, if any.
pub fn at(segments: &[Rect], at: eframe::egui::Pos2) -> Option<usize> {
    segments.iter().position(|rect| rect.contains(at))
}

/// One output as the row draws it.
pub struct Piece<'a> {
    pub name: &'a str,
    /// Its state, under the name: "On", "Off", "Not here", "Not connected", or a failure's words.
    pub word: &'a str,
    pub picture: &'a str,
    /// The output is the one chosen: pressed down, bright, with its lamp lit.
    pub chosen: bool,
    /// The PC says it is not there: dimmed, and no lamp.
    pub gone: bool,
}

/// The corners of the output at `index` of `count`: the ends of the row are round
/// on their outer side, the others are only slightly round.
fn corners(index: usize, count: usize) -> CornerRadius {
    let outer = 15;
    let inner = 5;
    let first = index == 0;
    let last = index + 1 == count;
    CornerRadius {
        nw: if first { outer } else { inner },
        sw: if first { outer } else { inner },
        ne: if last { outer } else { inner },
        se: if last { outer } else { inner },
    }
}

/// One line of `text` in `room` points: what does not fit ends with "…".
fn one_line(
    painter: &Painter,
    text: &str,
    font: eframe::egui::FontId,
    colour: Color32,
    room: f32,
) -> std::sync::Arc<eframe::egui::Galley> {
    let mut job =
        eframe::egui::text::LayoutJob::simple(text.to_owned(), font, colour, room.max(0.0));
    job.wrap.max_rows = 1;
    job.wrap.break_anywhere = true;
    job.wrap.overflow_character = Some('…');
    painter.layout_job(job)
}

/// Where an output's lamp stands: the top right of its face, as a deck key's lamp does.
fn lamp_at(face: Rect) -> Rect {
    Rect::from_min_size(
        pos2(face.right() - 11.0 - 15.0, face.top() + 11.0),
        vec2(15.0, 15.0),
    )
}

/// Paints the outputs of one of a few in `body`, in their order. The chosen output
/// stands level with the others, as on the phone; it is the bright one, with its lamp
/// lit. The others have the lamp of a deck key, dark. An output that is not there has
/// no lamp, a dark face and its name dimmed.
pub fn paint(painter: &Painter, body: Rect, tint: Tint, pieces: &[Piece]) {
    for (index, (piece, place)) in pieces.iter().zip(segments(body, pieces.len())).enumerate() {
        let radius = corners(index, pieces.len());
        let (face, side, ink) = if piece.gone {
            (GONE_FACE, GONE_FACE, SOFT)
        } else if piece.chosen {
            (tint.bright, tint.lit_side(), INK)
        } else {
            (tint.deep, tint.side, TEXT)
        };
        painter.rect_filled(place.translate(vec2(0.0, LIP)), radius, side);
        painter.rect_filled(place, radius, face);
        let picture_colour = if piece.gone {
            SOFT
        } else if piece.chosen {
            INK
        } else {
            tint.bright
        };
        let picture_at = pos2(
            place.left() + 11.0 + PICTURE / 2.0,
            place.top() + 10.0 + PICTURE / 2.0,
        );
        super::key::picture(painter, picture_at, piece.picture, PICTURE, picture_colour);
        // The name, and under it the state in words, as a deck key shows its second line.
        // Each is one line that stays inside its output, what does not fit ends with "…".
        let inside = painter.with_clip_rect(place);
        let room = place.width() - 2.0 * 11.0;
        let name_line = one_line(painter, piece.name, fonts::medium(NAME), ink, room);
        let word_colour = if piece.chosen || piece.gone {
            ink
        } else {
            SOFT
        };
        let word_line = one_line(painter, piece.word, fonts::text(WORD), word_colour, room);
        let name_bottom = place.bottom() - 8.0 - WORD_LINE;
        inside.galley(
            pos2(place.left() + 11.0, name_bottom - name_line.size().y),
            name_line,
            ink,
        );
        inside.galley(
            pos2(
                place.left() + 11.0,
                place.bottom() - 8.0 - word_line.size().y,
            ),
            word_line,
            word_colour,
        );
        if !piece.gone {
            let lamp = if piece.chosen { Lamp::On } else { Lamp::Off };
            paint_lamp(painter, lamp_at(place), lamp, 0.0);
        }
    }
}

/// Paints the outputs of one of a few on the last page: the outputs
/// alone, as tall as `body`, the picture at the top left and the name at the bottom, with
/// the lamp. No state words: the lit output says which one is on, a dimmed one is not there.
pub fn paint_plain(painter: &Painter, body: Rect, tint: Tint, pieces: &[Piece]) {
    let places = segments(body, pieces.len());
    // One size for every name, so that a long name never shrinks alone; each name keeps
    // NAME_SIDE points clear on both sides.
    let room = places
        .iter()
        .map(|place| place.width())
        .fold(f32::INFINITY, f32::min)
        - 2.0 * NAME_SIDE;
    let names: Vec<&str> = pieces.iter().map(|piece| piece.name).collect();
    let (size, words) = name_fit(&names, room, |text, size| {
        painter
            .layout_no_wrap(text.to_string(), fonts::medium(size), TEXT)
            .size()
            .x
    });
    for (index, (piece, place)) in pieces.iter().zip(places).enumerate() {
        let radius = corners(index, pieces.len());
        let (face, side, ink) = if piece.gone {
            (GONE_FACE, GONE_FACE, SOFT)
        } else if piece.chosen {
            (tint.bright, tint.lit_side(), INK)
        } else {
            (tint.deep, tint.side, TEXT)
        };
        painter.rect_filled(place.translate(vec2(0.0, LIP)), radius, side);
        painter.rect_filled(place, radius, face);
        let picture_colour = if piece.gone {
            SOFT
        } else if piece.chosen {
            INK
        } else {
            tint.bright
        };
        let picture_at = pos2(
            place.left() + 11.0 + PICTURE / 2.0,
            place.top() + 10.0 + PICTURE / 2.0,
        );
        super::key::picture(painter, picture_at, piece.picture, PICTURE, picture_colour);
        painter.text(
            pos2(place.left() + NAME_SIDE, place.bottom() - 9.0),
            Align2::LEFT_BOTTOM,
            &words[index],
            fonts::medium(size),
            ink,
        );
        if !piece.gone {
            let lamp = if piece.chosen { Lamp::On } else { Lamp::Off };
            paint_lamp(painter, lamp_at(place), lamp, 0.0);
        }
    }
}

/// The clear space either side of a name in an output (points), and the sizes a name is
/// drawn in, the largest first. The smallest is the last one.
const NAME_SIDE: f32 = 5.0;
const NAME_SIZES: [f32; 4] = [NAME, 13.0, 12.0, 11.0];

/// The one size every output's name is drawn in, for all of them together: the largest that fits
/// every name in `room`, so that a name is never shrunk alone. When even the smallest size does
/// not fit a name, that name ends with "…" (every name is still in the same size). `measure`
/// gives a name's width at a size.
pub fn name_fit(
    names: &[&str],
    room: f32,
    measure: impl Fn(&str, f32) -> f32,
) -> (f32, Vec<String>) {
    for size in NAME_SIZES {
        if names.iter().all(|name| measure(name, size) <= room) {
            return (size, names.iter().map(|name| (*name).to_string()).collect());
        }
    }
    let smallest = NAME_SIZES[NAME_SIZES.len() - 1];
    let ended = names
        .iter()
        .map(|name| {
            let mut kept: Vec<char> = name.chars().collect();
            while !kept.is_empty() {
                let text: String = kept.iter().collect::<String>() + "…";
                if measure(&text, smallest) <= room {
                    return text;
                }
                kept.pop();
            }
            "…".to_string()
        })
        .collect();
    (smallest, ended)
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::egui::{pos2, vec2};

    /// A name is about 0.55 of its size wide per letter: a stand-in for the font.
    fn measure(text: &str, size: f32) -> f32 {
        text.chars().count() as f32 * size * 0.55
    }

    /// When every name fits at the largest size, all are drawn at it, unchanged.
    #[test]
    fn names_that_fit_keep_the_largest_size_and_their_words() {
        let (size, words) = name_fit(&["Speakers", "Headset", "Screen"], 200.0, measure);
        assert_eq!(size, NAME_SIZES[0]);
        assert_eq!(words, ["Speakers", "Headset", "Screen"]);
    }

    /// One long name makes all of them smaller: never one name alone at another size.
    #[test]
    fn one_long_name_makes_every_name_the_same_smaller_size() {
        let room = 8.0 * 12.0 * 0.55 + 0.1;
        let (size, words) = name_fit(&["Speakers", "Headset", "Screen"], room, measure);
        assert_eq!(
            size, 12.0,
            "the longest name fits at twelve, so all are twelve"
        );
        assert_eq!(words, ["Speakers", "Headset", "Screen"]);
    }

    /// A name that fits at no size is ended with "…" inside its room; the others keep the smallest size.
    #[test]
    fn a_name_that_fits_nowhere_is_ended_inside_its_room() {
        let room = 6.0 * 11.0 * 0.55;
        let (size, words) = name_fit(&["Speakers", "Headset"], room, measure);
        assert_eq!(size, NAME_SIZES[NAME_SIZES.len() - 1]);
        for word in &words {
            assert!(measure(word, size) <= room, "{word} is inside its room");
        }
        assert!(words[0].ends_with('…'), "{:?}", words);
    }

    #[test]
    fn the_outputs_share_the_row_with_a_gap_between_them() {
        let body = Rect::from_min_size(pos2(0.0, 0.0), vec2(300.0, 84.0));
        let places = segments(body, 3);
        assert_eq!(places.len(), 3);
        assert!((places[0].width() - (300.0 - 2.0 * GAP) / 3.0).abs() < 1e-4);
        assert!((places[1].left() - places[0].right() - GAP).abs() < 1e-4);
        assert!((places[2].right() - 300.0).abs() < 1e-4);
        for place in &places {
            assert_eq!(place.height(), 84.0);
        }
    }

    #[test]
    fn a_press_lands_on_the_output_under_it_and_nowhere_in_the_gaps() {
        let body = Rect::from_min_size(pos2(0.0, 0.0), vec2(300.0, 84.0));
        let places = segments(body, 3);
        assert_eq!(at(&places, pos2(10.0, 40.0)), Some(0));
        assert_eq!(at(&places, pos2(150.0, 40.0)), Some(1));
        assert_eq!(at(&places, pos2(290.0, 40.0)), Some(2));
        let gap_x = places[0].right() + GAP / 2.0;
        assert_eq!(at(&places, pos2(gap_x, 40.0)), None);
        assert_eq!(at(&places, pos2(10.0, 200.0)), None, "below the row");
    }

    #[test]
    fn no_outputs_means_no_places() {
        let body = Rect::from_min_size(pos2(0.0, 0.0), vec2(300.0, 84.0));
        assert!(segments(body, 0).is_empty());
    }

    #[test]
    fn a_name_that_does_not_fit_its_output_stays_on_one_line_and_ends_with_dots() {
        let ctx = eframe::egui::Context::default();
        let mut fonts = eframe::egui::FontDefinitions::default();
        fonts::add_to(&mut fonts);
        ctx.set_fonts(fonts);
        let mut result = (0, String::new());
        let mut output = ctx.run_ui(eframe::egui::RawInput::default(), |ui| {
            let line = one_line(
                ui.painter(),
                "Not connected at all",
                fonts::text(13.0),
                TEXT,
                60.0,
            );
            let shown: String = line.rows[0].glyphs.iter().map(|g| g.chr).collect();
            result = (line.rows.len(), shown);
        });
        output.textures_delta.clear();
        assert_eq!(result.0, 1, "{result:?}");
        assert!(result.1.ends_with('…'), "{result:?}");
        assert!(result.1.len() < "Not connected at all".len(), "{result:?}");
    }
}
