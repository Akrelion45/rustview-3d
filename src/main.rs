#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod app;
mod camera;
mod logo;
mod model;
mod playback;
mod render;

use anyhow::{Context, Result};
use std::path::PathBuf;

fn scan(path: PathBuf, destination: Option<PathBuf>) -> Result<()> {
    let m = model::Model::open(&path, &|_, _| {})?;
    let report = serde_json::to_string_pretty(&m.report())?;
    if let Some(out) = destination {
        anyhow::ensure!(
            model::extension(&out) == "json",
            "Der Bericht benötigt die Endung .json."
        );
        std::fs::write(out, report)?;
    } else {
        println!("{report}");
    }
    Ok(())
}

fn run() -> Result<()> {
    let mut args = std::env::args_os().skip(1);
    let mut options = app::Options::default();
    while let Some(arg) = args.next() {
        let mut next = || args.next().context("Argument fehlt");
        match arg.to_string_lossy().as_ref() {
            "--scan" => return scan(next()?.into(), args.next().map(PathBuf::from)),
            "--screenshot" => options.output = Some(next()?.into()),
            "--clip" => options.clip = Some(next()?.to_string_lossy().into_owned()),
            "--time" => options.time = next()?.to_string_lossy().parse()?,
            "--size" => {
                let raw = next()?;
                let raw = raw.to_string_lossy();
                let (w, h) = raw.split_once('x').context("Größe z. B. 1280x800")?;
                options.size = [w.parse()?, h.parse()?];
            }
            "--only-model" => options.only_model = true,
            "--wire" => options.wire = true,
            "--bones" => options.bones = true,
            "--front" => options.front = true,
            "--focus" => options.focus = Some(next()?.to_string_lossy().into_owned()),
            "--zoom" => options.zoom = next()?.to_string_lossy().parse()?,
            _ if arg.to_string_lossy().starts_with("--") => {
                anyhow::bail!("Unbekanntes Argument: {arg:?}")
            }
            _ => options.path = Some(arg.into()),
        }
    }
    options.validate()?;
    app::run(options)?;
    Ok(())
}

fn main() {
    if let Err(e) = run() {
        eprintln!("{e:#}");
        let testing = cfg!(feature = "ui-smoke") && std::env::var_os("RUSTVIEW_SMOKE").is_some();
        if !testing && !std::env::args_os().any(|a| a == "--scan" || a == "--screenshot") {
            rfd::MessageDialog::new()
                .set_title("RustView")
                .set_description(format!("{e:#}"))
                .set_level(rfd::MessageLevel::Error)
                .show();
        }
        std::process::exit(1);
    }
}
