// SPDX-License-Identifier: FSL-1.1-ALv2

use hoststamp_core::{profile::ProfileConfig, storage::StoredProfile};

pub(crate) fn print_profile_show(profile: &StoredProfile) {
    println!("[profile]");
    println!("slug = {:?}", profile.slug.as_str());
    println!("id = {:?}", profile.id.to_string());
    println!("access = {:?}", profile.access.to_string());
    println!("last_atomic_value = {}", profile.last_atomic_value);
    println!("config_hash = {:?}", hex_string(&profile.config_hash));
    println!();
    print_profile_config("profile.config", &profile.config);
}

fn print_profile_config(prefix: &str, config: &ProfileConfig) {
    println!("[{prefix}]");
    println!("engine = {:?}", config.engine.to_string());
    println!("dictionary_version = {}", config.dictionary_version);
    println!(
        "dictionary_version_hash = {:?}",
        config.dictionary_version_hash
    );
    println!("blocklist_version = {}", config.blocklist_version);
    println!(
        "blocklist_version_hash = {:?}",
        config.blocklist_version_hash
    );
    println!();

    println!("[{prefix}.word1]");
    println!("enabled = {}", config.word1.enabled);
    print_lengths("lengths", config.word1.lengths.as_deref());
    print_string_array("categories", &config.word1.categories);
    println!("pool_hash = {:?}", config.word1.pool_hash);
    println!();

    println!("[{prefix}.word2]");
    println!("enabled = {}", config.word2.enabled);
    print_lengths("lengths", config.word2.lengths.as_deref());
    print_string_array("categories", &config.word2.categories);
    println!("pool_hash = {:?}", config.word2.pool_hash);
    println!();

    println!("[{prefix}.suffix]");
    println!("enabled = {}", config.suffix.enabled);
    println!("min_length = {}", config.suffix.min_length);
}

pub(crate) fn print_lengths(key: &str, lengths: Option<&[usize]>) {
    match lengths {
        Some(lengths) => {
            let values = lengths
                .iter()
                .map(usize::to_string)
                .collect::<Vec<_>>()
                .join(", ");
            println!("{key} = [{values}]");
        }
        None => println!("{key} = \"any\""),
    }
}

pub(crate) fn print_string_array(key: &str, values: &[String]) {
    let values = values
        .iter()
        .map(|value| format!("{value:?}"))
        .collect::<Vec<_>>()
        .join(", ");
    println!("{key} = [{values}]");
}

pub(crate) fn hex_string(bytes: &[u8]) -> String {
    let mut hex = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        use std::fmt::Write as _;
        let _ = write!(hex, "{byte:02x}");
    }
    hex
}
