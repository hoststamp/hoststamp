// SPDX-License-Identifier: FSL-1.1-ALv2

use super::{
    LOG_TARGET, ensure_profile_generation_contract_is_current, generate::print_capacity_report,
};
use crate::Cli;
use anyhow::Context;
use clap::ValueEnum;
use hoststamp_api as server;
use hoststamp_core::{
    SERVICE_NAME,
    config::{self, Overrides},
    generator,
    profile::ProfileConfig,
    storage::ProfileStore,
};
use std::net::SocketAddr;

#[derive(Debug, Clone, Copy, ValueEnum)]
pub(crate) enum ServeMode {
    /// Serve API routes and the local UX.
    All,
    /// Serve API routes without the local UX.
    Api,
    /// Serve the local UX without API routes.
    Ux,
}

impl From<ServeMode> for server::AppMode {
    fn from(mode: ServeMode) -> Self {
        match mode {
            ServeMode::All => Self::All,
            ServeMode::Api => Self::Api,
            ServeMode::Ux => Self::Ux,
        }
    }
}

pub(crate) async fn run(
    cli: &Cli,
    addr: Option<SocketAddr>,
    mode: ServeMode,
) -> anyhow::Result<()> {
    let settings = config::load(Overrides {
        config_path: cli.config.clone(),
        addr,
        database_url: cli.database_url.clone(),
    })?;
    tracing::info!(
        target: LOG_TARGET,
        addr = %settings.addr,
        config = ?settings.config_path,
        "starting {SERVICE_NAME}"
    );
    let mut store = ProfileStore::open(&settings.database_url)?;
    let profile = store.load_or_seed_profile(&cli.profile, &ProfileConfig::default())?;
    let base = profile.config.to_generate_options(generator::DEFAULT_COUNT);
    let options = cli.generate.options(base);
    if cli.generate.capacity {
        print_capacity_report(&options, cli.generate.json)?;
        return Ok(());
    }
    ensure_profile_generation_contract_is_current(&profile)?;
    generator::validate_generate_options(&options)?;
    let atomic = server::AtomicContext::new(store, profile.slug);
    server::serve_with_atomic_and_mode(settings.addr, options, atomic, settings.auth, mode.into())
        .await
        .context("server failed")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn serve_mode_maps_to_api_app_mode() {
        assert!(matches!(
            server::AppMode::from(ServeMode::All),
            server::AppMode::All
        ));
        assert!(matches!(
            server::AppMode::from(ServeMode::Api),
            server::AppMode::Api
        ));
        assert!(matches!(
            server::AppMode::from(ServeMode::Ux),
            server::AppMode::Ux
        ));
    }
}
