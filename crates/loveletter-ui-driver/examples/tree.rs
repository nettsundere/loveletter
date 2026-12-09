//! Print the accessibility tree of a launched app, one node per line, so a
//! scenario that cannot find its element can be debugged on either desktop:
//!
//!     cargo run -p loveletter-ui-driver --example tree -- <app binary> [font]

use std::path::PathBuf;

use loveletter_ui_driver::{Driver, PlatformDriver};

fn main() {
    let mut args = std::env::args().skip(1);
    let Some(bin) = args.next().map(PathBuf::from) else {
        eprintln!("usage: tree <app binary> [font]");
        std::process::exit(2);
    };
    let font = args.next().map(PathBuf::from);
    let driver = match PlatformDriver::launch(&bin, font.as_deref(), &[]) {
        Ok(d) => d,
        Err(e) => {
            eprintln!("could not launch: {e}");
            std::process::exit(1);
        }
    };
    // Wait a moment while the app builds its window.
    std::thread::sleep(std::time::Duration::from_secs(3));
    match driver.tree() {
        Ok(nodes) => {
            for node in nodes {
                println!("{}\t{}\t{}\t{}", node.role, node.id, node.name, node.value);
            }
        }
        Err(e) => eprintln!("could not read the tree: {e}"),
    }
    if let Err(e) = driver.quit() {
        eprintln!("could not quit: {e}");
    }
}
