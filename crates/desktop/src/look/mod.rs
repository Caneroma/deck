//! The look of the DrawerDeck PC window: the Rubik faces, the picture font and
//! the names of its pictures. `fonts.rs` registers the faces with egui, and
//! `icons.rs` (generated) maps each picture name to its character.

pub mod bar;
pub mod chooser;
pub mod colors;
pub mod control;
pub mod fader;
pub mod field;
pub mod fonts;
pub mod icons;
pub mod key;
pub mod lines;
pub mod list;
pub mod media;
pub mod motion;
pub mod notice;
pub mod one_of;
pub mod seg;
pub mod switch;
pub mod wheel;

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;
    use std::sync::Arc;

    use eframe::egui::{self, FontFamily, FontId, RawInput};

    use super::fonts::{ICON_FAMILY, MEDIUM_FAMILY, TEXT_FAMILY, add_to, icon, medium, text};
    use super::icons::{NAMES, glyph};

    /// The web client's picture set. Every name in it must have a picture here.
    const WEB_ICONS: &str = include_str!("../../../../web/public/js/look/icons.js");

    /// The characters the window's words use, as `scripts/gen-static-fonts.py`
    /// requires them: printable ASCII and the four symbols the words use.
    fn word_letters() -> Vec<char> {
        (0x20u8..0x7F)
            .map(char::from)
            .chain(['·', '°', '…', '×'])
            .collect()
    }

    fn web_names() -> Vec<&'static str> {
        WEB_ICONS
            .lines()
            .filter_map(|line| line.strip_prefix("  '"))
            .filter_map(|rest| rest.split_once('\''))
            .map(|(name, _)| name)
            .collect()
    }

    /// An egui context with the look's faces registered and one pass run, so
    /// that the fonts are loaded and can be asked about.
    fn context_with_fonts() -> egui::Context {
        let ctx = egui::Context::default();
        let mut fonts = egui::FontDefinitions::default();
        add_to(&mut fonts);
        ctx.set_fonts(fonts);
        let mut output = ctx.run_ui(RawInput::default(), |_ui| {});
        // No texture is drawn here, and egui panics if a pass's texture delta is dropped unhandled.
        output.textures_delta.clear();
        ctx
    }

    /// For each character, the names of the loaded fonts that draw it in `family`.
    fn fonts_drawing(
        ctx: &egui::Context,
        family: &str,
    ) -> std::collections::BTreeMap<char, Vec<String>> {
        let family = FontFamily::Name(Arc::from(family));
        ctx.fonts_mut(|fonts| fonts.characters(&family).clone())
    }

    #[test]
    fn every_name_has_a_glyph() {
        assert!(NAMES.len() > 100, "the picture set is unexpectedly small");
        for name in NAMES {
            assert!(glyph(name).is_some(), "{name} has no glyph");
        }
    }

    #[test]
    fn names_are_sorted_and_unique() {
        assert!(NAMES.windows(2).all(|pair| pair[0] < pair[1]));
    }

    #[test]
    fn no_two_names_share_a_glyph() {
        let glyphs: BTreeSet<char> = NAMES.iter().filter_map(|name| glyph(name)).collect();
        assert_eq!(glyphs.len(), NAMES.len());
    }

    #[test]
    fn glyphs_follow_the_sorted_names_from_the_private_use_area() {
        for (index, name) in NAMES.iter().enumerate() {
            let expected = char::from_u32(0xE000 + index as u32).unwrap();
            assert_eq!(glyph(name), Some(expected), "{name}");
        }
    }

    #[test]
    fn every_library_picture_has_a_glyph_and_the_library_is_sorted() {
        let library = super::icons::LIBRARY;
        assert!(library.len() > 1500, "the library is unexpectedly small");
        assert!(library.windows(2).all(|pair| pair[0].0 < pair[1].0));
        for (name, _, _) in library {
            assert!(glyph(name).is_some(), "{name} has no glyph");
        }
    }

    #[test]
    fn unknown_names_have_no_glyph() {
        assert_eq!(glyph("no-such-picture"), None);
        assert_eq!(glyph(""), None);
        // The outline version is its own name: the filled one is not a fallback for it.
        assert_eq!(glyph("bell:x"), None);
    }

    #[test]
    fn every_name_of_the_web_picture_set_has_a_glyph() {
        let names = web_names();
        assert!(names.len() > 100, "the web picture set did not parse");
        for name in names {
            assert!(
                NAMES.contains(&name),
                "{name} is missing from the icon font"
            );
            assert!(glyph(name).is_some(), "{name} has no glyph");
        }
    }

    #[test]
    fn rubik_faces_draw_every_word_letter() {
        let ctx = context_with_fonts();
        for family in [TEXT_FAMILY, MEDIUM_FAMILY] {
            let drawn = fonts_drawing(&ctx, family);
            for letter in word_letters() {
                let by = drawn.get(&letter);
                assert!(
                    by.is_some_and(|names| names.iter().any(|name| name == family)),
                    "{letter:?} is not drawn by {family}"
                );
            }
        }
    }

    #[test]
    fn picture_font_draws_every_name() {
        let ctx = context_with_fonts();
        let drawn = fonts_drawing(&ctx, ICON_FAMILY);
        for name in NAMES {
            let picture = glyph(name).unwrap();
            assert!(
                drawn
                    .get(&picture)
                    .is_some_and(|names| names.iter().any(|font| font == ICON_FAMILY)),
                "{name} is not drawn by the picture font"
            );
        }
    }

    #[test]
    fn the_fixed_width_family_is_eguis_own_even_when_another_leads_monospace() {
        let mut fonts = egui::FontDefinitions::default();
        fonts
            .families
            .entry(FontFamily::Monospace)
            .or_default()
            .insert(0, "another-mono".to_owned());
        add_to(&mut fonts);
        let fixed = &fonts.families[&FontFamily::Name(Arc::from(super::fonts::FIXED_FAMILY))];
        assert!(!fixed.is_empty());
        assert!(!fixed.contains(&"another-mono".to_owned()));
        assert!(fixed.iter().all(|name| fonts.font_data.contains_key(name)));
    }

    #[test]
    fn helpers_choose_their_family_and_size() {
        assert_eq!(
            text(14.0),
            FontId::new(14.0, FontFamily::Name(Arc::from("rubik")))
        );
        assert_eq!(
            medium(15.5),
            FontId::new(15.5, FontFamily::Name(Arc::from("rubik-medium")))
        );
        assert_eq!(
            icon(20.0),
            FontId::new(20.0, FontFamily::Name(Arc::from("icons")))
        );
    }
}
