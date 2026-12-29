#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod association;
mod cleanup;
mod dashboard;
mod decisions;
mod demo;
mod duplicates;
mod emblem;
mod graphite;
mod identity;
mod intake;
mod ledger;
mod native;
mod review;
mod scope;
mod settings;
mod tray;
use eframe::egui;
use std::{path::Path, time::Duration};

fn data_dir() -> std::path::PathBuf {
    std::path::PathBuf::from(std::env::var_os("LOCALAPPDATA").expect("Missing user data directory"))
        .join("Slave Driver Public")
}
fn workspace() -> std::path::PathBuf {
    std::path::PathBuf::from(std::env::var_os("USERPROFILE").expect("Missing user profile"))
        .join("Slave Driver")
}

fn intake_root() -> &'static Path {
    static ROOT: std::sync::LazyLock<std::path::PathBuf> =
        std::sync::LazyLock::new(|| workspace().join("Intake"));
    &ROOT
}

fn cleanup_root() -> &'static Path {
    static ROOT: std::sync::LazyLock<std::path::PathBuf> =
        std::sync::LazyLock::new(|| workspace().join("Cleanup"));
    &ROOT
}

fn prepare_workspace() -> std::io::Result<()> {
    let base = workspace();
    for path in [base.parent().unwrap(), &base, intake_root(), cleanup_root()] {
        if !path.try_exists()? {
            std::fs::create_dir(path)?;
        }
        intake::identify(path)?;
        if !path.is_dir() {
            return Err(std::io::Error::other("Expected an ordinary folder"));
        }
    }
    Ok(())
}

fn live_mode(args: &[String]) -> Option<bool> {
    match args {
        [command]
            if matches!(
                command.as_str(),
                "--cleanup-check" | "--install-cleanup" | "--audit"
            ) =>
        {
            Some(true)
        }
        _ if args.iter().all(|arg| {
            matches!(
                arg.as_str(),
                "--demo" | "--preview" | "--check-window" | "--compact" | "--cleanup-view"
            )
        }) =>
        {
            Some(
                !args
                    .iter()
                    .any(|arg| matches!(arg.as_str(), "--demo" | "--preview" | "--check-window")),
            )
        }
        _ => None,
    }
}

#[test]
fn demo_cannot_start_a_live_command() {
    for command in ["--cleanup-check", "--install-cleanup", "--audit"] {
        assert_eq!(live_mode(&[command.into(), "--demo".into()]), None);
        assert_eq!(live_mode(&[command.into()]), Some(true));
    }
    assert_eq!(
        live_mode(&["--preview".into(), "--compact".into()]),
        Some(false)
    );
    assert_eq!(live_mode(&["--demo".into()]), Some(false));
    assert_eq!(live_mode(&[]), Some(true));
}

fn main() -> eframe::Result {
    match live_mode(&std::env::args().skip(1).collect::<Vec<_>>()) {
        None => std::process::exit(2),
        Some(true) => prepare_workspace().expect("Check the local Slave Driver folders"),
        Some(false) => {}
    }
    if std::env::args().any(|a| a == "--install-cleanup") {
        if let Err(error) = cleanup::install() {
            eprintln!("{error}");
            std::process::exit(1);
        }
        return Ok(());
    }
    if std::env::args().any(|a| a == "--cleanup-check") {
        if let Err(error) = cleanup::daily() {
            eprintln!("{error}");
            std::process::exit(1);
        }
        return Ok(());
    }
    if std::env::args().any(|a| a == "--audit") {
        let settings = settings::Settings::load(&data_dir().join("monitor.txt"))
            .expect("Invalid monitor settings");
        let first = intake::scan_filtered(crate::intake_root(), &settings).expect("Read Intake");
        std::thread::sleep(Duration::from_secs(2));
        let scan = intake::scan_filtered(crate::intake_root(), &settings).expect("Verify Intake");
        let stable = review::ready(&first.items, &scan.items);
        println!(
            "Stable entries {} | groups {} | excluded {} | errors {} | partial {} | SQLite {} | {}",
            stable.len(),
            review::groups(&stable, &[]).len(),
            scan.excluded,
            scan.errors,
            scan.incomplete,
            rusqlite::version(),
            review::ENGINE
        );
        return Ok(());
    }
    if !tray::singleton() {
        return Ok(());
    }
    let compact = std::env::args().any(|a| a == "--compact");
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size(if compact { [920., 650.] } else { [1160., 760.] })
            .with_min_inner_size([920., 650.])
            .with_icon(tray::icon(128)),
        ..Default::default()
    };
    eframe::run_native(
        "Slave Driver Public",
        options,
        Box::new(|cc| Ok(Box::new(dashboard::Dashboard::new(&cc.egui_ctx)?))),
    )
}
