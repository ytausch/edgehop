use std::{path::PathBuf, thread, time::Instant};

use anyhow::{Result, bail};
use clap::Parser;
use log::{LevelFilter, info};

use edgehop::{
    THIRD_PARTY_LICENSES,
    cli::{Cli, Mode},
    config::{Channel, Config},
    discover, switch,
    watch::{POLL_INTERVAL, Watcher},
};

mod sys;

fn main() -> Result<()> {
    let cli = Cli::parse();
    env_logger::Builder::new()
        .filter_module(
            "edgehop",
            if cli.verbose {
                LevelFilter::Debug
            } else {
                LevelFilter::Info
            },
        )
        .format_target(false)
        .init();

    match cli.mode() {
        Mode::List => list(&mut sys::HidApi::new()?),
        Mode::Switch(channel) => {
            switch(&load_config(cli.config)?, &mut sys::HidApi::new()?, channel)
        }
        Mode::Watch => watch(&load_config(cli.config)?, &mut sys::HidApi::new()?),
        Mode::Licenses => {
            print!("{THIRD_PARTY_LICENSES}");
            Ok(())
        }
        Mode::CheckAccess => {
            if !sys::access_granted() {
                bail!("Input Monitoring is not granted");
            }
            Ok(())
        }
    }
}

fn load_config(path: Option<PathBuf>) -> Result<Config> {
    let path = match path {
        Some(path) => path,
        None => sys::config_path()?,
    };
    let config = Config::load(&path)?;
    info!("using {}", path.display());
    Ok(config)
}

fn list(hid: &mut sys::HidApi) -> Result<()> {
    print!("{}", discover::report(&discover::discover(hid)?));
    Ok(())
}

fn switch(config: &Config, hid: &mut sys::HidApi, channel: Channel) -> Result<()> {
    if !switch::switch_all(hid, &config.devices, channel).is_empty() {
        bail!("not every device switched to channel {channel}");
    }
    Ok(())
}

fn watch(config: &Config, hid: &mut sys::HidApi) -> Result<()> {
    let desktop = sys::Desktop::new()?;
    let mut watcher = Watcher::new(config)?;
    let mut access = sys::AccessWatch::new()?;
    info!("watching the cursor");
    loop {
        let now = Instant::now();
        watcher.poll(&desktop, hid, now);
        if let Some(access) = &mut access {
            access.poll(now)?;
        }
        thread::sleep(POLL_INTERVAL);
    }
}
