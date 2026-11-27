use crate::block::entities::BlockEntity;
use crate::entity::{EntityBase, living::LivingEntity};
use crate::world::World;
use arc_swap::ArcSwapOption;
use crossbeam::atomic::AtomicCell;
use pumpkin_data::block_properties::HorizontalFacing;
use pumpkin_data::effect::StatusEffect;
use pumpkin_data::potion::Effect;
use pumpkin_data::sound::{Sound, SoundCategory};
use pumpkin_data::tag::{self, Taggable};
use pumpkin_nbt::compound::NbtCompound;
use pumpkin_util::math::{boundingbox::BoundingBox, position::BlockPos};
use std::any::Any;
use std::sync::{Arc, Weak};

struct NearbyRaiders {
    scan_tick: i64,
    entities: Vec<Weak<dyn EntityBase>>,
}

impl NearbyRaiders {
    fn within(
        &self,
        position: BlockPos,
        radius: f64,
    ) -> impl Iterator<Item = Arc<dyn EntityBase>> + '_ {
        let center = position.to_centered_f64();
        self.entities
            .iter()
            .filter_map(Weak::upgrade)
            .filter(move |entity| {
                entity
                    .get_living_entity()
                    .is_some_and(LivingEntity::is_alive)
                    && center.squared_distance_to_vec(&entity.get_entity().pos.load())
                        < radius * radius
            })
    }
}

pub struct BellBlockEntity {
    pub position: BlockPos,
    pub last_side_hit: AtomicCell<Option<HorizontalFacing>>,
    pub ring_ticks: AtomicCell<i32>,
    pub ringing: AtomicCell<bool>,
    nearby_raiders: ArcSwapOption<NearbyRaiders>,
    resonating: AtomicCell<bool>,
    resonate_time: AtomicCell<i32>,
}

impl BellBlockEntity {
    pub const ID: &'static str = "minecraft:bell";
    #[must_use]
    pub fn new(position: BlockPos) -> Self {
        Self {
            position,
            last_side_hit: AtomicCell::new(None),
            ring_ticks: AtomicCell::new(0),
            resonate_time: AtomicCell::new(0),
            nearby_raiders: ArcSwapOption::empty(),
            resonating: AtomicCell::new(false),
            ringing: AtomicCell::new(false),
        }
    }
    pub fn activate(&self, world: &World, direction: HorizontalFacing) {
        let tick = world.get_world_age();
        if self
            .nearby_raiders
            .load()
            .as_ref()
            .is_none_or(|cache| tick > cache.scan_tick + 60)
        {
            let area = BoundingBox::from_block(&self.position).expand_all(48.0);
            let entities = world.get_entities_of_type_at_box(&area, |kind| {
                kind.has_tag(&tag::EntityType::MINECRAFT_RAIDERS)
            });
            self.nearby_raiders.store(Some(Arc::new(NearbyRaiders {
                scan_tick: tick,
                entities: entities.iter().map(Arc::downgrade).collect(),
            })));
        }
        self.last_side_hit.store(Some(direction));
        self.ring_ticks.store(0);
        self.resonate_time.store(0);
        self.ringing.store(true);
    }
}

impl BlockEntity for BellBlockEntity {
    fn write_nbt(&self, _nbt: &mut NbtCompound) {}

    fn from_nbt(_nbt: &NbtCompound, position: BlockPos) -> Self
    where
        Self: Sized,
    {
        Self::new(position)
    }

    fn tick(&self, world: &Arc<World>) {
        if self.ringing.load() {
            self.ring_ticks.fetch_add(1);
        }
        if self.ring_ticks.load() >= 50 {
            self.ringing.store(false);
            self.ring_ticks.store(0);
        }
        if !self.ringing.load() && !self.resonating.load() {
            return;
        }
        let Some(raiders) = self.nearby_raiders.load_full() else {
            return;
        };
        if self.ring_ticks.load() >= 5
            && self.resonate_time.load() == 0
            && raiders.within(self.position, 32.0).next().is_some()
        {
            self.resonating.store(true);
            world.play_sound_fine(
                Sound::BlockBellResonate,
                SoundCategory::Blocks,
                &self.position.to_f64(),
                1.0,
                1.0,
            );
        }

        if self.resonating.load() {
            if self.resonate_time.load() < 40 {
                self.resonate_time.fetch_add(1);
            } else {
                for entity in raiders.within(self.position, 48.0) {
                    if let Some(living) = entity.get_living_entity() {
                        living.add_effect(Effect {
                            effect_type: &StatusEffect::GLOWING,
                            duration: 60,
                            amplifier: 0,
                            ambient: false,
                            show_particles: true,
                            show_icon: true,
                            blend: false,
                        });
                    }
                }
                self.resonating.store(false);
            }
        }
    }

    fn resource_location(&self) -> &'static str {
        Self::ID
    }

    fn get_position(&self) -> BlockPos {
        self.position
    }

    fn bedrock_block_actor_data(
        &self,
        _state_id: pumpkin_data::BlockStateId,
    ) -> Option<NbtCompound> {
        let direction = match self.last_side_hit.load() {
            Some(HorizontalFacing::South) => 0,
            Some(HorizontalFacing::West) => 1,
            Some(HorizontalFacing::North) => 2,
            Some(HorizontalFacing::East) => 3,
            None => 255,
        };
        Some(
            super::bedrock::BedrockBlockActorBuilder::new("Bell", self.position)
                .movable(false)
                .put_bool("Ringing", self.ringing.load())
                .put_int("Ticks", self.ring_ticks.load())
                .put_int("Direction", direction)
                .finish(),
        )
    }

    fn as_any(&self) -> &dyn Any {
        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::entity::{Entity, mob::pillager::PillagerEntity};
    use pumpkin_data::entity::EntityType;

    #[tokio::test]
    async fn bell_resonance_requires_a_close_raider_and_reveals_raiders_further_away() {
        let folder = tempfile::tempdir().unwrap();
        let world = crate::entity::ai::test_support::world(&folder);
        let pos = BlockPos::new(8, 64, 8);
        let bell = BellBlockEntity::new(pos);
        let raider = |distance: f64| {
            let mut at = pos.to_centered_f64();
            at.x += distance;
            let entity = PillagerEntity::new(Entity::new(world.clone(), at, &EntityType::PILLAGER));
            world.add_entity_silent(entity.clone());
            entity
        };
        let near = raider(31.0);
        let far = raider(47.0);
        let outside = raider(48.0);
        bell.activate(&world, HorizontalFacing::North);
        for _ in 0..44 {
            bell.tick(&world);
        }
        let effect = |mob: &PillagerEntity| {
            mob.get_living_entity()
                .unwrap()
                .get_effect(&StatusEffect::GLOWING)
        };
        assert!(effect(&near).is_none());
        bell.tick(&world);
        assert_eq!(effect(&near).unwrap().duration, 60);
        assert_eq!(effect(&far).unwrap().duration, 60);
        assert!(effect(&outside).is_none());

        near.get_entity().pos.store(
            pos.to_centered_f64() + pumpkin_util::math::vector3::Vector3::new(32.0, 0.0, 0.0),
        );
        bell.activate(&world, HorizontalFacing::North);
        for _ in 0..5 {
            bell.tick(&world);
        }
        assert!(!bell.resonating.load());
    }
}
