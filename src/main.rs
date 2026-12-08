#![forbid(unsafe_code)]
// SPDX-License-Identifier: GPL-3.0-or-later
//! sigmaos-esp — EFI System Partition tool.
//!
//! Usage:
//!   sigmaos-esp detect              # find ESP(s)
//!   sigmaos-esp audit <mountpoint>  # check ESP contents
//!   sigmaos-esp entries <mountpoint> # list .efi boot files

use esp as lib;
use std::process::ExitCode;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().collect();
    if args.len() < 2 {
        eprintln!("usage: sigmaos-esp <detect|audit|entries> ...");
        return ExitCode::from(2);
    }
    match args[1].as_str() {
        "detect" => match lib::detect() {
            Ok(v) => {
                for e in &v {
                    println!(
                        "{}: {} uuid={} label={} mp={:?}",
                        e.device,
                        e.fstype,
                        e.uuid.as_deref().unwrap_or("-"),
                        e.label.as_deref().unwrap_or("-"),
                        e.mountpoint
                    );
                }
                println!("{} ESP candidate(s)", v.len());
                ExitCode::SUCCESS
            }
            Err(e) => {
                eprintln!("{e}");
                ExitCode::FAILURE
            }
        },
        "audit" => {
            let Some(mp) = args.get(2) else {
                eprintln!("usage: sigmaos-esp audit <mountpoint>");
                return ExitCode::from(2);
            };
            let p = std::path::Path::new(mp);
            let mut bad = false;
            for (name, ok) in lib::audit_mount(p) {
                println!("{} {}", if ok { "OK  " } else { "MISS" }, name);
                if !ok {
                    bad = true;
                }
            }
            let entries = lib::boot_entries(p);
            println!("boot entries: {}", entries.len());
            for e in entries.iter().take(10) {
                println!("  {e}");
            }
            if bad {
                ExitCode::FAILURE
            } else {
                ExitCode::SUCCESS
            }
        }
        "entries" => {
            let Some(mp) = args.get(2) else {
                eprintln!("usage: sigmaos-esp entries <mountpoint>");
                return ExitCode::from(2);
            };
            for e in lib::boot_entries(std::path::Path::new(mp)) {
                println!("{e}");
            }
            ExitCode::SUCCESS
        }
        _ => {
            eprintln!("usage: sigmaos-esp <detect|audit|entries> ...");
            ExitCode::from(2)
        }
    }
}
