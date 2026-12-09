//! Render a word in the system fonts that designers often use, one line per
//! font, to compare side by side how the letters should look. macOS only:
//! the fonts are Helvetica, Arial, Avenir Next and Futura.
//!
//!     cargo run -p loveletter-ui-macos --bin reference -- "Ююб Жж" out.png

#[cfg(target_os = "macos")]
use std::path::PathBuf;

fn main() {
    let mut args = std::env::args().skip(1);
    let (Some(text), Some(out)) = (args.next(), args.next()) else {
        eprintln!("usage: reference <text> <out.png>");
        std::process::exit(2);
    };
    #[cfg(target_os = "macos")]
    {
        if let Err(e) = render(&text, &PathBuf::from(out)) {
            eprintln!("could not render: {e}");
            std::process::exit(1);
        }
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = (text, out);
        eprintln!("the reference sheet renders Apple system fonts, so it only runs on macOS");
        std::process::exit(2);
    }
}

#[cfg(target_os = "macos")]
#[allow(deprecated)]
fn render(text: &str, out: &PathBuf) -> Result<(), String> {
    use objc2::AnyThread;
    use objc2::rc::Retained;
    use objc2::runtime::AnyObject;
    use objc2_app_kit::{
        NSBezierPath, NSBitmapImageFileType, NSBitmapImageRep, NSColor, NSFont, NSImage,
        NSStringDrawing,
    };
    use objc2_core_foundation::CGPoint;
    use objc2_foundation::{NSDictionary, NSRect, NSSize, NSString, ns_string};

    let fonts = ["Helvetica", "Arial", "Avenir Next", "Futura"];
    let size = 120.0_f64;
    let width = 1400.0_f64;
    let height = 170.0 * fonts.len() as f64;

    let image = NSImage::initWithSize(NSImage::alloc(), NSSize::new(width, height));
    image.lockFocus();

    NSColor::whiteColor().setFill();
    NSBezierPath::fillRect(NSRect::new(
        objc2_foundation::NSPoint::new(0.0, 0.0),
        NSSize::new(width, height),
    ));

    let attributes = |font: Retained<NSFont>, color: Retained<NSColor>| {
        let font_any = Retained::<AnyObject>::from(font);
        let color_any = Retained::<AnyObject>::from(color);
        NSDictionary::from_slices(
            &[
                ns_string!("NSFont"),
                ns_string!("NSForegroundColorAttributeName"),
            ],
            &[&*font_any, &*color_any],
        )
    };

    for (i, name) in fonts.iter().enumerate() {
        let name_ns = NSString::from_str(name);
        let font = NSFont::fontWithName_size(&name_ns, size)
            .unwrap_or_else(|| NSFont::systemFontOfSize(size));
        let y = height - 160.0 * (i as f64 + 1.0);

        let attrs = attributes(font, NSColor::blackColor());
        let text_ns = NSString::from_str(text);
        // SAFETY: the attributes dictionary holds a font and a color, which
        // is exactly what the call expects; both outlive the draw.
        unsafe {
            text_ns.drawAtPoint_withAttributes(CGPoint::new(20.0, y), Some(&attrs));
        }

        let label_attrs = attributes(NSFont::systemFontOfSize(16.0), NSColor::systemGrayColor());
        // SAFETY: as above.
        unsafe {
            name_ns.drawAtPoint_withAttributes(CGPoint::new(20.0, y + 135.0), Some(&label_attrs));
        }
    }

    image.unlockFocus();

    let tiff = image
        .TIFFRepresentation()
        .ok_or_else(|| "the image has no TIFF representation".to_string())?;
    let rep = NSBitmapImageRep::initWithData(NSBitmapImageRep::alloc(), &tiff)
        .ok_or_else(|| "could not read the image back as a bitmap".to_string())?;
    // SAFETY: PNG with no properties is a documented, supported representation.
    let png = unsafe {
        rep.representationUsingType_properties(NSBitmapImageFileType::PNG, &NSDictionary::new())
    }
    .ok_or_else(|| "could not encode the image as PNG".to_string())?;
    std::fs::write(out, png.to_vec()).map_err(|e| e.to_string())?;
    Ok(())
}
