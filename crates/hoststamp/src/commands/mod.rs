// SPDX-License-Identifier: FSL-1.1-ALv2

pub(crate) mod backup;
pub(crate) mod config;
pub(crate) mod events;
pub(crate) mod fleet;
pub(crate) mod generate;
pub(crate) mod lookup;
mod output;
pub(crate) mod profile;
pub(crate) mod serve;

use hoststamp_core::{
    config::{self as core_config, Overrides},
    storage::{ProfileStore, StoredProfile},
};
use std::path::PathBuf;

// Without this, log lines would show the module that wrote them.
const LOG_TARGET: &str = "hoststamp";

fn load_profile_store(
    config_path: Option<PathBuf>,
    database_url: Option<String>,
) -> anyhow::Result<(core_config::Settings, ProfileStore)> {
    let settings = core_config::load(Overrides {
        config_path,
        addr: None,
        database_url,
    })?;
    let store = ProfileStore::open(&settings.database_url)?;
    Ok((settings, store))
}

fn ensure_profile_generation_contract_is_current(profile: &StoredProfile) -> anyhow::Result<()> {
    if profile.config.uses_current_generation_contract() {
        return Ok(());
    }

    anyhow::bail!(
        "profile {:?} was created with a generation engine, dictionary/blocklist versions, or resolved word pools that do not match this binary; profile-backed generation cannot run safely across generation contract changes",
        profile.slug.as_str()
    )
}
