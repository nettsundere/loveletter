//! This Mac's text recogniser, lent to the macOS VM for one run.
//!
//! A macOS 27 guest cannot run Apple Vision's accurate recogniser (its model
//! compiler fails on the VM's paravirtual graphics, `e5rt_e5_compiler_compile
//! call failed`), and the fast one cannot read Cyrillic. The app and the CLI
//! already take their reader from `LOVELETTER_OCR`. Inside the VM that
//! variable names `tools/macos-vm/read-on-host.sh`, which sends each picture
//! here. This Mac reads the picture with its own `loveletter-ocr` and sends
//! the reply back.
//!
//! The listener is on this Mac's loopback only, so no firewall prompts the
//! owner. The SSH session that runs the suite forwards it into the VM
//! (`ssh -R`). So only the VM can reach it, and it ends with the run.
//!
//! Each connection carries one picture. The request is a line with the
//! languages (it may be empty), a line with the picture's size in bytes, and
//! then the picture. The reply is a line `0` and the reader's JSON, or a line
//! `1` and the reason why it could not read.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{Ipv4Addr, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::Command;

use anyhow::{Context, Result, bail};

/// The port the reader has inside the VM, on the guest's loopback.
pub const GUEST_PORT: u16 = 7787;

/// A sheet photographed at full resolution is a few megabytes; anything far
/// larger is not a picture the suite sends.
const LARGEST_PICTURE: u64 = 64 << 20;

/// Listen on this Mac's loopback and answer each picture with `reader`. The
/// reader is prepared first (`--warm`), so the suite's first reading does not
/// wait while Apple Vision compiles its model. Returns the port; the listener
/// runs until xtask exits.
pub fn lend(reader: PathBuf) -> Result<u16> {
    // A locked Mac reads nothing, not even for the VM. This is reported once
    // here, and the scenarios that read see the reader refuse, as the CLI does.
    if crate::screen_is_locked() {
        println!(
            "The screen is locked, and Apple Vision does not read while it is: the scenarios \
             that read through this Mac (join_legibility and the like) will see the reader \
             refuse, as the CLI they check against does, but for the readings this Mac \
             remembers from before. Unlock the Mac to have them read."
        );
    } else {
        warm(&reader);
    }
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))
        .context("listen on this Mac's loopback for the VM's pictures")?;
    let port = listener.local_addr()?.port();
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let reader = reader.clone();
            std::thread::spawn(move || {
                if let Err(e) = answer(&reader, &stream) {
                    let _ = write!(&stream, "1\n{e:#}");
                }
            });
        }
    });
    Ok(port)
}

/// Prepare this Mac's recogniser once, before the run. `loveletter-ocr
/// --warm` waits for any other reading on the Mac, then lets Vision compile
/// its text model (minutes, the first time). Otherwise the suite's first
/// picture would do it under a scenario's timeout. A reader that cannot
/// prepare is reported and lent all the same. The scenarios that read then
/// report what went wrong in their own words.
fn warm(reader: &Path) {
    println!("Preparing this Mac's text recogniser for the VM (once; minutes the first time)…");
    match Command::new(reader).arg("--warm").output() {
        Ok(out) if out.status.success() => {
            println!(
                "The text recogniser is ready: {}",
                String::from_utf8_lossy(&out.stdout).trim()
            );
        }
        Ok(out) => println!(
            "The text recogniser could not prepare: {}",
            String::from_utf8_lossy(&out.stderr).trim()
        ),
        Err(e) => println!("cannot run {}: {e}", reader.display()),
    }
}

fn answer(reader: &Path, stream: &TcpStream) -> Result<()> {
    let mut input = BufReader::new(stream);
    let mut languages = String::new();
    input.read_line(&mut languages)?;
    let mut size = String::new();
    input.read_line(&mut size)?;
    let size: u64 = size.trim().parse().context("the VM sent no picture size")?;
    if size > LARGEST_PICTURE {
        bail!("the picture is {size} bytes, more than a sheet ever is");
    }
    let mut picture = Vec::new();
    input.take(size).read_to_end(&mut picture)?;
    let mut file = tempfile::NamedTempFile::new()?;
    file.write_all(&picture)?;
    let mut command = Command::new(reader);
    command.arg(file.path());
    let languages = languages.trim();
    if !languages.is_empty() {
        command.args(["--languages", languages]);
    }
    let out = command
        .output()
        .with_context(|| format!("run {}", reader.display()))?;
    let mut reply = stream;
    if out.status.success() {
        reply.write_all(b"0\n")?;
        reply.write_all(&out.stdout)?;
    } else {
        reply.write_all(b"1\n")?;
        reply.write_all(&out.stderr)?;
    }
    Ok(())
}
