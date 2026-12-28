#![cfg_attr(windows, windows_subsystem = "windows")]

use lyutsik::profile::Profile;
mod platform;
use std::{env, path::PathBuf, process::ExitCode};

fn main() -> ExitCode {
    let mut args = env::args_os().skip(1);
    let arg = args.next();
    if arg.as_deref() == Some("--check-profile".as_ref()) && args.len() == 1 {
        let path = PathBuf::from(args.next().unwrap());
        return match Profile::read(&path) {
            Ok(profile) => {
                println!("OK v1 — {}", profile.name);
                ExitCode::SUCCESS
            }
            Err(error) => {
                eprintln!("{error}");
                ExitCode::FAILURE
            }
        };
    }
    // The Win32 test bench may run alongside the family copy. Its registry
    // file, mutex and window classes form a separate instance namespace.
    let (test_hive, arg) = if arg.as_deref() == Some("--test-hive".as_ref()) {
        let Some(file) = args.next().map(PathBuf::from) else {
            return ExitCode::from(2);
        };
        if !file.is_absolute() || file.extension().is_none_or(|ext| ext != "hiv") {
            return ExitCode::from(2);
        }
        (Some(file), args.next())
    } else {
        (None, arg)
    };
    let startup = arg.as_deref() == Some("--startup".as_ref());
    if arg.is_some() && (!startup || args.len() != 0) {
        eprintln!("Люцик.exe --check-profile <путь к JSON>");
        return ExitCode::from(2);
    }
    if platform::windows::run(startup, test_hive.as_deref()) {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}
