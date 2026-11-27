#[allow(clippy::wildcard_imports)]
use super::*;

impl BedrockClient {
    pub fn handle_block_pick_request(&self, player: &Arc<Player>, packet: &SBlockPickRequest) {
        if !player.can_interact_with_block_at(&packet.position, 1.0) {
            return;
        }

        let world = player.world();
        let block = world.get_block(&packet.position);

        if block.item_id == 0 {
            return;
        }

        let Some(item) = pumpkin_data::item::Item::from_id(block.item_id) else {
            return;
        };
        let stack = ItemStack::new(1, item);

        let selected = usize::from(player.inventory.get_selected_slot());
        let target = pick_block_slot(
            &mut player
                .inventory
                .main_inventory
                .write()
                .unwrap_or_else(std::sync::PoisonError::into_inner),
            selected,
            packet.max_slots,
            stack,
            player.gamemode.load() == GameMode::Creative,
        );
        let Some(target) = target else { return };
        player.inventory.set_selected_slot(target as u8);

        // Send hotbar updates
        player.client.try_enqueue_packet_editioned(
            &CSetSelectedSlot::new(player.inventory.get_selected_slot() as i8),
            &CPlayerHotbar {
                selected_slot: VarUInt(player.inventory.get_selected_slot() as u32),
                container_id: 0,
                should_select_slot: true,
            },
        );

        // Send screen handler / Java inventory updates
        player
            .player_screen_handler
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .send_content_updates();

        // Sync main hand equipment to other players
        let stack_in_hand = player.inventory().held_item();
        let equipment = &[(EquipmentSlot::MAIN_HAND, stack_in_hand)];
        player.living_entity.send_equipment_changes(equipment);

        // Sync bedrock inventory updates
        let slots = player
            .inventory()
            .main_inventory
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .iter()
            .map(NetworkItemStackDescriptor::from)
            .collect();
        self.try_enqueue_client_packet(&CInventoryContent {
            container_id: VarUInt(0),
            slots,
            full_container_name: FullContainerName {
                container_name: ContainerName::Inventory,
                dynamic_id: None,
            },
            storage_item: NetworkItemStackDescriptor::default(),
        });
    }
}

fn pick_block_slot(
    slots: &mut [ItemStack; PlayerInventory::MAIN_SIZE],
    selected: usize,
    max_slots: u8,
    stack: ItemStack,
    creative: bool,
) -> Option<usize> {
    let limit = usize::from(max_slots.min(9));
    if limit == 0 {
        return None;
    }
    let source = slots
        .iter()
        .position(|item| !item.is_empty() && item.are_items_and_components_equal(&stack));
    if let Some(slot) = source
        && slot < limit
    {
        return Some(slot);
    }
    let start = if selected < limit { selected } else { 0 };
    let target = (start..limit)
        .chain(0..start)
        .find(|&slot| slots[slot].is_empty())
        .unwrap_or(start);
    if let Some(source) = source {
        slots.swap(source, target);
    } else if creative {
        if !slots[target].is_empty()
            && let Some(empty) = slots.iter().position(ItemStack::is_empty)
        {
            slots.swap(target, empty);
        }
        slots[target] = stack;
    } else {
        return None;
    }
    Some(target)
}

#[cfg(test)]
mod tests {
    use super::*;
    use pumpkin_data::item::Item;

    #[test]
    fn bedrock_block_pick_uses_available_hotbar_slots() {
        let mut slots = std::array::from_fn(|_| ItemStack::EMPTY.clone());
        let stone = ItemStack::new(1, &Item::STONE);
        let dirt = ItemStack::new(1, &Item::DIRT);
        assert_eq!(
            pick_block_slot(&mut slots, 7, 9, stone.clone(), true),
            Some(7)
        );
        assert_eq!(
            pick_block_slot(&mut slots, 0, 9, stone.clone(), false),
            Some(7)
        );
        slots[0] = dirt.clone();
        slots[1] = dirt.clone();
        assert_eq!(
            pick_block_slot(&mut slots, 7, 2, stone.clone(), false),
            Some(0)
        );
        assert!(slots[7].are_items_and_components_equal(&dirt));
        assert!(slots[0].are_items_and_components_equal(&stone));
        assert_eq!(pick_block_slot(&mut slots, 0, 0, dirt.clone(), true), None);
        assert_eq!(pick_block_slot(&mut slots, 8, 255, dirt, false), Some(1));
        let book = ItemStack::new(1, &Item::BOOK);
        assert_eq!(pick_block_slot(&mut slots, 0, 1, book.clone(), false), None);
        assert_eq!(pick_block_slot(&mut slots, 0, 1, book, true), Some(0));
        assert!(slots[2].are_items_and_components_equal(&stone));
    }
}
