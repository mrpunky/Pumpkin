#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
#![allow(clippy::significant_drop_in_scrutinee)]
// Not warn event sending macros
#![allow(unused_labels, deprecated)]

pub mod args;
pub mod concurrent_store;
pub mod logging;
pub mod plugin;
pub mod scheduler;
pub mod signature;
pub mod state;

/// Returns a registry key in the namespaced form used by the plugin interfaces.
#[must_use]
pub fn namespaced_registry_key(key: &str) -> String {
    if key.contains(':') {
        key.to_owned()
    } else {
        format!("minecraft:{key}")
    }
}

#[cfg(test)]
mod tests {
    use super::namespaced_registry_key;
    use pumpkin_data::{Block, item::Item};

    #[test]
    fn block_item_and_bucket_keys_have_one_namespace() {
        assert_eq!(namespaced_registry_key(Block::TNT.name), "minecraft:tnt");
        assert_eq!(
            namespaced_registry_key(Item::FLINT_AND_STEEL.registry_key),
            "minecraft:flint_and_steel"
        );
        assert_eq!(
            namespaced_registry_key(Item::WATER_BUCKET.registry_key),
            "minecraft:water_bucket"
        );
        assert_eq!(namespaced_registry_key("custom:bucket"), "custom:bucket");
        assert_eq!(namespaced_registry_key("minecraft:tnt"), "minecraft:tnt");
    }
}
