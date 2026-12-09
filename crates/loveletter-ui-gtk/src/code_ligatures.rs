//! Font > Add Code Ligatures does what `font add-code-ligatures` does, as one
//! undo step. The status line reports what was added and what could not be
//! drawn from the font's letters.

use loveletter_ui_ids as ids;
use loveletter_ui_text::tr;

use crate::app::Shell;

pub fn add(shell: &Shell) {
    let failed = tr!("Could not add the code ligatures");
    let Some(found) = shell.with_font(loveletter_font::code_ligatures::add_standard_set) else {
        shell.set_status(tr!("Open or create a font first."));
        return;
    };
    let addition = match found {
        Ok(addition) => addition,
        Err(e) => return shell.set_status(&crate::app::plain_error(failed, &e)),
    };
    let skipped: Vec<String> = addition.skipped.iter().map(|s| s.glyph.clone()).collect();
    if let Err(text) = shell.op_execute(addition.op, failed) {
        return shell.set_status(&text);
    }
    shell.set_status(&ids::code_ligatures_line(
        addition.added.len(),
        addition.replaced.len(),
        &skipped,
    ));
    // The new glyphs are at the end of a long grid, so scroll the grid to them.
    if let Some(first) = addition.added.first() {
        shell.reveal_group_in_grid(first);
    }
}
