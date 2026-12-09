//! Print the density numbers of a few glyphs of a font, and how long the
//! font-crate review takes for one of them: `cargo run -p loveletter-cli
//! --example white -- <font> <glyph>…`
use std::path::Path;
use std::time::Instant;

use loveletter_font::{Session, han_evenness::measure_han_glyph};
use loveletter_format::UfoStore;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().collect();
    let path = Path::new(&args[1]);
    let store = UfoStore::open_style(path, None)?;
    let session = Session::open(store, "cli")?;
    let font = session.font();
    for name in &args[2..] {
        let glyph = font.glyph(name)?;
        if let Some(m) = measure_han_glyph(font, glyph)? {
            println!(
                "{name}: ink {} white {} pen {} scale {} face {}x{}",
                m.ink, m.white, m.pen, m.pen_scale, m.face_width, m.face_height
            );
        }
        let started = Instant::now();
        let reviewed = loveletter_font::review_glyph(font, glyph)?;
        println!("{name}: reviewed in {:?} ({reviewed:?})", started.elapsed());
    }
    Ok(())
}
