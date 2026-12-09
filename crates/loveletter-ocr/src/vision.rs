//! Reading with Apple Vision, the text recogniser that macOS provides.

use objc2::AllocAnyThread;
use objc2::rc::{Retained, autoreleasepool};
use objc2_app_kit::NSBitmapImageRep;
use objc2_core_graphics::CGImage;
use objc2_foundation::{NSArray, NSData, NSDictionary, NSString};
use objc2_vision::{
    VNImageRequestHandler, VNRecognizeTextRequest, VNRequest, VNRequestTextRecognitionLevel,
};

use crate::{Line, Reading};

pub fn read(path: &str, languages: Option<&str>) -> Result<Reading, String> {
    autoreleasepool(|_| {
        let file = NSString::from_str(path);
        let data = NSData::dataWithContentsOfFile(&file)
            .ok_or_else(|| "the file could not be read".to_string())?;
        read_data(&data, languages)
    })
}

/// A word set in a plain printed hand on white paper. `--warm` reads it, so
/// that Vision loads the same accurate text model that a reading uses, and
/// compiles it once per executable. The caller does not have to supply a
/// picture.
const WARM_PICTURE: &[u8] = include_bytes!("warm.png");

/// Prepare the recogniser: read [`WARM_PICTURE`] in `languages`, as a
/// reading would, and discard the result.
pub fn warm(languages: Option<&str>) -> Result<(), String> {
    autoreleasepool(|_| read_data(&NSData::with_bytes(WARM_PICTURE), languages).map(|_| ()))
}

/// The languages of `asked` that Vision's accurate recogniser has a model
/// for. A language counts when Vision names it, or names a tag of the same
/// language (`ko-KP` is read with `ko-KR`). `None` when Vision cannot say:
/// the caller then gives no answer, so that no guess is kept as one.
pub fn can_read(asked: Vec<String>) -> Option<Vec<String>> {
    autoreleasepool(|_| {
        let request = VNRecognizeTextRequest::new();
        request.setRecognitionLevel(VNRequestTextRecognitionLevel::Accurate);
        // SAFETY: the request is set up and the call only reads it.
        let Ok(known) = (unsafe { request.supportedRecognitionLanguagesAndReturnError() }) else {
            return None;
        };
        let primary = |tag: &str| tag.split('-').next().unwrap_or(tag).to_ascii_lowercase();
        let known: Vec<String> = known.iter().map(|l| primary(&l.to_string())).collect();
        Some(
            asked
                .into_iter()
                .filter(|l| known.contains(&primary(l)))
                .collect(),
        )
    })
}

fn read_data(data: &NSData, languages: Option<&str>) -> Result<Reading, String> {
    let rep = NSBitmapImageRep::imageRepWithData(data)
        .ok_or_else(|| "this is not an image the system can read".to_string())?;
    // The picture can be read, but the Mac cannot read it now. Report that
    // at once, rather than after the watchdog's wait.
    if crate::screen_is_locked() == Some(true) {
        return Err(crate::LOCKED.to_owned());
    }
    let image = rep
        .CGImage()
        .ok_or_else(|| "the image carries no bitmap".to_string())?;
    let width = CGImage::width(Some(&image));
    let height = CGImage::height(Some(&image));

    let request = VNRecognizeTextRequest::new();
    request.setRecognitionLevel(VNRequestTextRecognitionLevel::Accurate);
    // Spelling correction would turn archaic letters into modern ones (ѣ
    // into е), and the archaic letter is the one we are trying to read.
    request.setUsesLanguageCorrection(false);
    let wanted: Vec<Retained<NSString>> = languages
        .unwrap_or("ru-RU,en-US")
        .split(',')
        .map(|l| {
            let l = l.trim();
            // North Korean text uses the same jamo as South Korean, and
            // Vision supports the locale only as ko-KR. So any Korean tag is
            // read as ko-KR.
            let l = if l
                .split('-')
                .next()
                .is_some_and(|c| c.eq_ignore_ascii_case("ko"))
            {
                "ko-KR"
            } else {
                l
            };
            NSString::from_str(l)
        })
        .collect();
    request.setRecognitionLanguages(&NSArray::from_retained_slice(&wanted));

    // SAFETY: the image outlives the handler, which only reads it, and
    // the options dictionary is empty.
    let handler = unsafe {
        VNImageRequestHandler::initWithCGImage_options(
            VNImageRequestHandler::alloc(),
            &image,
            &NSDictionary::new(),
        )
    };
    // VNRecognizeTextRequest -> VNImageBasedRequest -> VNRequest.
    let one: Retained<VNRequest> =
        Retained::into_super(Retained::into_super(Retained::clone(&request)));
    let requests = NSArray::from_retained_slice(&[one]);
    // When resources are contended (another reader loading the model, or
    // a busy Mac), Vision fails a request outright
    // (`CRImageReaderError error 1`). It then reads the same picture a
    // moment later. So a failed request is tried again, with a growing
    // pause between tries. After ten seconds in all, it counts as a failure.
    let mut outcome = handler.performRequests_error(&requests);
    for pause in [500, 1500, 3000, 5000] {
        if outcome.is_ok() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(pause));
        outcome = handler.performRequests_error(&requests);
    }
    outcome.map_err(|e| {
            // Vision fails without an error when its recogniser cannot run
            // on this machine's graphics (a virtual Mac on macOS 27). objc2
            // then returns a placeholder whose text means nothing to a
            // person.
            if e.domain().to_string().contains("missingError") {
                "Apple Vision's text recogniser could not run on this Mac and gave no reason (a virtual Mac on macOS 27 cannot run it)".to_string()
            } else {
                let said = e.localizedDescription().to_string();
                match free_gigabytes() {
                    Some(free) if free < LOW_DISK_GB => format!(
                        "{said} The disk has only {free:.1} GB free, and Vision fails every reading when it has no room for its text model: free some space and read again."
                    ),
                    _ => said,
                }
            }
        })?;

    let mut lines: Vec<(f64, f64, Line)> = Vec::new();
    for obs in request.results().unwrap_or_default().iter() {
        let Some(text) = obs.topCandidates(1).firstObject() else {
            continue;
        };
        // SAFETY: `boundingBox` is a property of VNObservation, which
        // VNRecognizedTextObservation inherits; it returns a struct.
        let box_ = unsafe { obs.boundingBox() };
        let bounds = [
            box_.origin.x * width as f64,
            (1.0 - (box_.origin.y + box_.size.height)) * height as f64,
            box_.size.width * width as f64,
            box_.size.height * height as f64,
        ];
        lines.push((
            bounds[1],
            bounds[0],
            Line {
                text: text.string().to_string(),
                bounds,
            },
        ));
    }
    // Reading order: top to bottom, then left to right.
    lines.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.total_cmp(&b.1)));
    Ok(Reading {
        width,
        height,
        lines: lines.into_iter().map(|(_, _, line)| line).collect(),
    })
}

/// Below this much free space on the disk that holds the home folder, Vision
/// fails every reading with `CRImageReaderError error 1` (seen at 4 GB).
const LOW_DISK_GB: f64 = 10.0;

/// The free space, in gigabytes, on the disk that holds the home folder,
/// as `df` reports it. `None` when `df` gives no answer.
fn free_gigabytes() -> Option<f64> {
    let home = std::env::var_os("HOME")?;
    let out = std::process::Command::new("/bin/df")
        .arg("-Pk")
        .arg(home)
        .output()
        .ok()?;
    let text = String::from_utf8(out.stdout).ok()?;
    // The second line: file system, size, used, available, ...
    let available: f64 = text
        .lines()
        .nth(1)?
        .split_whitespace()
        .nth(3)?
        .parse()
        .ok()?;
    Some(available / 1024.0 / 1024.0)
}

// Why not the CLI or the UI: a blackbox test cannot fill the disk to see the reader's message,
// so this test checks only that the reader finds the free space at all.
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_free_space_on_the_disk_is_read() {
        assert!(free_gigabytes().is_some_and(|free| free > 0.0));
    }
}
