//! Inventory ELF load alignment in the APK and in Chaquopy's nested archives.

#[path = "check_android_native/inventory.rs"]
mod inventory;

use std::{env, path::Path, process::ExitCode};

use hokace_core::pyos::{self, Layout};

fn run() -> Result<ExitCode, Box<dyn std::error::Error>> {
    let mut args = env::args_os().skip(1);
    let (Some(apk), Some(flag), Some(report), None) =
        (args.next(), args.next(), args.next(), args.next())
    else {
        return Err("Usage: check_android_native <apk> --report <path>".into());
    };
    if flag != "--report" {
        return Err("Usage: check_android_native <apk> --report <path>".into());
    }
    let (value, failed) = inventory::report(Path::new(&apk))?;
    pyos::write_text(Path::new(&report), &pyos::dumps(&value, Layout::Indent2))?;
    println!(
        "Inspected {} native libraries; {} lack 16 KB ELF alignment",
        value["libraries"]
            .as_object()
            .expect("library inventory")
            .len(),
        failed.len()
    );
    for name in &failed {
        println!("{name}");
    }
    Ok(ExitCode::from(u8::from(!failed.is_empty())))
}

fn main() -> ExitCode {
    match run() {
        Ok(status) => status,
        Err(error) => {
            eprintln!("{error}");
            ExitCode::FAILURE
        }
    }
}
