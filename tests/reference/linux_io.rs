//! Rust file operations called by the native Linux dm-flakey controller.
use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::os::unix::fs::OpenOptionsExt;
use std::process::ExitCode;

fn perform() -> io::Result<()> {
    let args: Vec<_> = std::env::args().collect();
    match args[1].as_str() {
        "read" => io::stdout().write_all(&fs::read(&args[2])?),
        "write" => {
            let mut f = OpenOptions::new()
                .create(true)
                .truncate(true)
                .write(true)
                .mode(0o600)
                .open(&args[2])?;
            f.write_all(args[3].as_bytes())?;
            if args[4] == "true" {
                f.sync_all()?;
            }
            Ok(())
        }
        _ => panic!("unknown file operation"),
    }
}

fn main() -> ExitCode {
    match perform() {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => ExitCode::from(
            e.raw_os_error()
                .and_then(|n| u8::try_from(n).ok())
                .unwrap_or(255),
        ),
    }
}
