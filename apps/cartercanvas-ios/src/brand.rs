//! The carterware brand: IBM Plex Sans and Plex Mono for the interface, Outfit for headings
//! (SIL OFL 1.1, embedded from a carterware-fonts checkout: `brand-fonts.txt`, `build.rs`), applied
//! with the Carterware theme, and the CarterCanvas mark in the title bar (`tools/make-icons.py`
//! draws it and the app icon).

use photocraft_ui_egui::theme::{UiFaces, set_ui_faces};

pub const MARK_PNG: &[u8] = include_bytes!("../assets/brand/mark-128.png");

include!(concat!(env!("OUT_DIR"), "/brand_faces.rs"));

pub const PRODUCT_NAME: &str = "CarterCanvas";

pub const LINKS: photocraft_ui_egui::links::BrandLinks =
    photocraft_ui_egui::links::BrandLinks { website: "https://carterware.net", support: "https://carterware.net/products/cartercanvas" };

/// Register the product name, brand faces and mark; call before the egui context's fonts are
/// installed.
pub fn install() {
    photocraft_ui_egui::i18n::set_product_name(PRODUCT_NAME);
    photocraft_ui_egui::links::set_brand_links(LINKS);
    if let Some(faces) = BRAND_FACES {
        set_ui_faces(faces);
    }
    photocraft_ui_egui::brand::set_mark_png(MARK_PNG);
}

#[cfg(test)]
mod tests {
    use skrifa::MetadataProvider;
    use skrifa::raw::FileRef;
    use skrifa::string::StringId;

    fn family(bytes: &[u8]) -> String {
        let FileRef::Font(font) = FileRef::new(bytes).expect("a font file") else { panic!("expected a single font") };
        font.localized_strings(StringId::FAMILY_NAME).english_or_first().expect("a family name").chars().collect()
    }

    #[test]
    fn brand_faces_are_the_fonts_they_claim() {
        let Some(f) = super::BRAND_FACES else {
            eprintln!("skipped: built without CARTERWARE_FONTS_DIR");
            return;
        };
        assert!(family(f.regular).starts_with("IBM Plex Sans"));
        assert!(family(f.medium).starts_with("IBM Plex Sans"));
        assert!(family(f.semibold).starts_with("IBM Plex Sans"));
        assert!(family(f.mono).starts_with("IBM Plex Mono"));
        assert!(family(f.display.unwrap()).starts_with("Outfit"));
    }

    #[test]
    fn the_interface_names_cartercanvas() {
        super::install();
        let i18n = |s| photocraft_ui_egui::i18n::t(s);
        assert_eq!(i18n("About PhotoCraft"), "About CarterCanvas");
        assert_eq!(i18n("PhotoCraft Updates"), "CarterCanvas Updates");
        assert_eq!(i18n("Layers"), "Layers", "other strings are untouched");
        assert_eq!(std::ptr::from_ref(i18n("About PhotoCraft")), std::ptr::from_ref(i18n("About PhotoCraft")), "interned once");
        let app = photocraft_ui_egui::PhotocraftApp::new(photocraft_engine::Session::new(), photocraft_ui_egui::Services::default());
        assert_eq!(photocraft_ui_egui::panels::window_title(&app), "CarterCanvas");
        let help: Vec<String> = photocraft_ui_egui::menus::menu_items(&app).into_iter().filter(|i| i.path == ["Help"] && i.id != "---").map(|i| i.id).collect();
        assert_eq!(help, ["help.website", "help.reportIssue", "help.systemInfo", "help.about"], "no PhotoCraft or ArtCraft community links");
        assert_eq!(photocraft_ui_egui::links::url_for("help.website"), Some(super::LINKS.website));
        assert_eq!(photocraft_ui_egui::links::url_for("help.discord"), None);
    }

    #[test]
    fn the_mark_is_a_rounded_crimson_128_px_tile() {
        use photocraft_codecs::{ChannelLayout, SampleType};
        let img = photocraft_codecs::decode(super::MARK_PNG).unwrap().convert(ChannelLayout::Rgba, SampleType::U8);
        assert_eq!((img.width(), img.height()), (128, 128));
        let px = |x: usize, y: usize| &img.data()[(y * 128 + x) * 4..][..4];
        assert_eq!(px(0, 0)[3], 0, "rounded corner");
        assert_eq!(px(12, 64), &[228, 0, 43, 255], "full-bleed #E4002B");
    }

    #[test]
    fn help_links_go_to_the_product_page_on_carterware_net() {
        assert_eq!(super::LINKS.website, "https://carterware.net");
        assert_eq!(super::LINKS.support, "https://carterware.net/products/cartercanvas");
    }
}
