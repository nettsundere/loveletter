//! One glyph's review, worked out off the main thread. The editor shows the
//! review's remarks beside the drawing. To review one character in a font
//! of 21k glyphs, the review measures the whole set for its medians. On the
//! main thread, that work would freeze the window on every selection. This
//! type asks for the review of the shown glyph and hands it back when it is
//! ready. If a newer selection comes in meanwhile, it replaces the waiting one.

use std::sync::atomic::AtomicBool;

use loveletter_font::{BackgroundTask, Font, GlyphReview, Polled};

#[derive(Debug, Default)]
pub struct GlyphReviewReading {
    running: Option<(String, BackgroundTask<GlyphReview>)>,
    next: Option<(Font, String)>,
}

impl Drop for GlyphReviewReading {
    fn drop(&mut self) {
        self.cancel();
    }
}

impl GlyphReviewReading {
    /// Review `glyph` of `font`: now, or once the review under way is done.
    pub fn ask(&mut self, font: Font, glyph: &str) {
        if self.running.is_some() {
            self.next = Some((font, glyph.to_owned()));
        } else {
            self.start(font, glyph.to_owned());
        }
    }

    fn start(&mut self, font: Font, glyph: String) {
        let name = glyph.clone();
        // The review runs on a pool of its own, so an edit that the window
        // makes meanwhile never waits in a queue behind a review.
        let task = BackgroundTask::start_apart(move |_: &AtomicBool| {
            let findings = font
                .glyph(&name)
                .and_then(|glyph| loveletter_font::review_glyph(&font, glyph))
                .unwrap_or_default();
            GlyphReview {
                glyph: name.clone(),
                findings,
            }
        });
        self.running = Some((glyph, task));
    }

    /// Cancel the review, because the editor is closing.
    pub fn cancel(&mut self) {
        self.next = None;
        if let Some((_, task)) = self.running.take() {
            task.cancel();
        }
    }

    /// Whether a review is under way or waiting to start.
    pub fn busy(&self) -> bool {
        self.running.is_some() || self.next.is_some()
    }

    /// The review, once the requested review has finished. The review of the
    /// newest selection then starts.
    pub fn poll(&mut self) -> Option<GlyphReview> {
        let (_, task) = self.running.as_ref()?;
        let done = match task.poll() {
            Polled::Running => return None,
            Polled::Done(done) => Some(done),
            Polled::Stopped => None,
        };
        self.running = None;
        if let Some((font, glyph)) = self.next.take() {
            self.start(font, glyph);
            return None;
        }
        done
    }
}
