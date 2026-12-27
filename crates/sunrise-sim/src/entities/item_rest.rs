//! Memoized certificate for a dropped item resting on flat, uneventful ground.
use super::ItemEntity;
use crate::{
    blocks::{BlockFacts, Fluid},
    chunk::Section,
    motion::{FluidResources, block_speed_factor_at, block_support_at},
    world::World,
};
use std::sync::{Arc, Weak};
use sunrise_core::{
    geometry::{Aabb, Vec3, border::BorderGeometry},
    position::BlockPos,
};
use sunrise_items::blocks::BlockClass;
use sunrise_world::{
    fluid::FluidKind, ground_support::GroundState, movement_properties::BoundMovementProperties,
    movement_support::LEGACY_SUPPORT_OFFSET, native_load_context::LoopContext,
};

const MAX_REST_HORIZONTAL_SQ: f64 = 1.0e-7;
const REST_GRAVITY: f64 = 0.04;
const REST_VERTICAL_FALL: f64 = 0.16;
const REST_AIR_DRAG: f32 = 0.98;
const REST_BORDER_MARGIN: f64 = 2.0;

#[derive(Clone, Debug)]
struct WatchedChunk {
    key: (i32, i32),
    sections: [Weak<Section>; 2],
}

impl WatchedChunk {
    const EMPTY: Self = Self {
        key: (0, 0),
        sections: [Weak::new(), Weak::new()],
    };
}

/// Proof that a resting item completed one four-tick cycle ending bit-exact where it began
/// and that none of the inputs read by `tick_item_body` have changed since.
#[derive(Clone, Debug)]
pub enum ItemRest {
    Pending {
        id: u32,
        start_tick: u32,
        pos: [u64; 3],
        supporting_block: BlockPos,
    },
    Certified(CertifiedRest),
}

#[derive(Clone, Debug)]
pub struct CertifiedRest {
    id: u32,
    pos: [u64; 3],
    expected_vel: [u64; 3],
    fall: u64,
    fire: i32,
    expected_tick: u32,
    ground: GroundState,
    vertical_collision: bool,
    previous: [u64; 3],
    age: i32,
    lifespan: i32,
    pickup_delay: i32,
    health: i32,
    stack_revision: u64,
    stack_count: u32,
    stack_item: Arc<str>,
    speed_factor: f32,
    friction: f32,
    facts_ptr: usize,
    collision_ptr: usize,
    content_rev: u64,
    membership_rev: u64,
    shape_min_y: i32,
    chunk_min_y: i32,
    sy_lo: i32,
    sy_count: u8,
    present_mask: u8,
    in_range_mask: u8,
    chunk_count: u8,
    chunks: [WatchedChunk; 4],
}

/// Live base fields needed to check or advance a resting certificate.
#[derive(Clone, Copy)]
pub struct RestBase {
    pub id: u32,
    pub pos: Vec3,
    pub vel: Vec3,
    pub fall: f64,
    pub fire: i32,
    pub ticks: u32,
    pub portal_cooldown: i32,
    pub on_ground: bool,
    pub has_visual_fire: bool,
    pub synced_fire: bool,
    pub synced_no_gravity: bool,
    pub has_raw: bool,
    pub riding: bool,
}

/// Output of advancing one tick through a valid resting certificate.
#[derive(Clone, Copy, Debug)]
pub struct RestStep {
    pub next_tick: u32,
    pub next_vel: Vec3,
    pub next_age: i32,
    pub next_pickup_delay: i32,
    pub needs_sync: bool,
    pub run_merge: bool,
}

/// Static block and resource context read when certifying or validating a resting item.
pub struct RestEnv<'a> {
    pub world: &'a World,
    pub facts: &'a BlockFacts,
    pub fluids: &'a FluidResources,
    pub blocks: &'a BoundMovementProperties,
    pub context: &'a LoopContext,
    pub border: &'a BorderGeometry,
    pub facts_ptr: usize,
    pub collision_ptr: usize,
    pub in_falling_items: bool,
}

#[inline]
fn vec3_bits(v: Vec3) -> [u64; 3] {
    [v.x.to_bits(), v.y.to_bits(), v.z.to_bits()]
}

#[inline]
pub fn item_reach(pos: Vec3, vel: Vec3) -> Aabb {
    let h = ItemEntity::WIDTH / 2.0;
    Aabb::new(
        Vec3::new(pos.x - h, pos.y, pos.z - h),
        Vec3::new(pos.x + h, pos.y + ItemEntity::WIDTH, pos.z + h),
    )
    .expand_towards(vel)
    .inflate(Vec3::new(1.0, 1.0, 1.0))
}

#[inline]
fn border_clear(border: &BorderGeometry, pos: Vec3) -> bool {
    let [min_x, min_z, max_x, max_z] = border.bounds(0.0);
    pos.x - min_x >= REST_BORDER_MARGIN
        && max_x - pos.x >= REST_BORDER_MARGIN
        && pos.z - min_z >= REST_BORDER_MARGIN
        && max_z - pos.z >= REST_BORDER_MARGIN
}

fn special_block(name: &str) -> bool {
    matches!(
        name,
        "minecraft:honey_block"
            | "minecraft:cobweb"
            | "minecraft:powder_snow"
            | "minecraft:bubble_column"
            | "minecraft:slime_block"
            | "minecraft:lava_cauldron"
            | "minecraft:nether_portal"
            | "minecraft:end_portal"
            | "minecraft:end_gateway"
    )
}

fn in_box(p: BlockPos, lo: [i32; 3], hi: [i32; 3]) -> bool {
    p.x >= lo[0] && p.x <= hi[0] && p.y >= lo[1] && p.y <= hi[1] && p.z >= lo[2] && p.z <= hi[2]
}

fn eligible(
    item: &ItemEntity,
    base: &RestBase,
    border: &BorderGeometry,
    min_y: i32,
    zero_vy: bool,
) -> bool {
    let (pos, vel) = (base.pos, base.vel);
    !base.has_raw
        && !base.riding
        && !base.has_visual_fire
        && !base.synced_fire
        && !base.synced_no_gravity
        && base.on_ground
        && base.portal_cooldown == 0
        && base.fall.to_bits() == 0
        && base.fire <= 0
        && !item.no_gravity
        && !item.synced_fire
        && !item.was_touching_water
        && item.size_answer.is_none()
        && item.ground.on_ground
        && item.ground.supporting_block.is_some()
        && vec3_bits(item.stuck) == [0; 3]
        && item.stack.count > 0
        && &*item.stack.item != "minecraft:air"
        && item.health > 0
        && (item.age == ItemEntity::INFINITE_LIFETIME || item.age < item.lifespan.saturating_sub(1))
        && pos.x.is_finite()
        && pos.y.is_finite()
        && pos.z.is_finite()
        && pos.y >= f64::from(min_y - 64)
        && vel.x.is_finite()
        && vel.y.is_finite()
        && vel.z.is_finite()
        && (!zero_vy || vel.y.to_bits() == 0)
        && vel.x * vel.x + vel.z * vel.z <= MAX_REST_HORIZONTAL_SQ
        && (pos.x + vel.x).to_bits() == pos.x.to_bits()
        && (pos.z + vel.z).to_bits() == pos.z.to_bits()
        && vec3_bits(item.previous) == vec3_bits(pos)
        && border_clear(border, pos)
}

fn capture(item: &ItemEntity, base: &RestBase, env: &RestEnv<'_>) -> Option<CertifiedRest> {
    if env.in_falling_items || !eligible(item, base, env.border, env.world.shape.min_y, true) {
        return None;
    }
    let supporting_block = item.ground.supporting_block?;
    let pos = base.pos;
    let h = ItemEntity::WIDTH / 2.0;
    let lo = [
        (pos.x - h - 0.001).floor() as i32 - 1,
        (pos.y - REST_VERTICAL_FALL - 0.001).floor() as i32 - 1,
        (pos.z - h - 0.001).floor() as i32 - 1,
    ];
    let hi = [
        (pos.x + h + 0.001).ceil() as i32 + 1,
        (pos.y + ItemEntity::WIDTH + 0.001).ceil() as i32 + 1,
        (pos.z + h + 0.001).ceil() as i32 + 1,
    ];
    let (cx_lo, cx_hi) = (lo[0] >> 4, hi[0] >> 4);
    let (cz_lo, cz_hi) = (lo[2] >> 4, hi[2] >> 4);
    let (sy_lo, sy_hi) = (lo[1] >> 4, hi[1] >> 4);
    if !in_box(supporting_block, lo, hi)
        || cx_hi - cx_lo > 1
        || cz_hi - cz_lo > 1
        || sy_hi - sy_lo > 1
    {
        return None;
    }
    for x in lo[0]..=hi[0] {
        for y in lo[1]..=hi[1] {
            for z in lo[2]..=hi[2] {
                let state = env.world.block(x, y, z);
                let fact = env.facts.get(state);
                if fact.fluid != Fluid::None
                    || env.fluids.fluid(state).kind() != FluidKind::Empty
                    || fact.class_bits.contains(BlockClass::POWDER_SNOW)
                    || special_block(&fact.name)
                {
                    return None;
                }
            }
        }
    }
    let legacy_pos = block_support_at(
        env.world,
        Some(env.blocks),
        pos,
        Some(supporting_block),
        LEGACY_SUPPORT_OFFSET,
    );
    let below_friction = BlockPos::containing(pos.subtract(Vec3::new(0.0, 0.999_999, 0.0)));
    if !in_box(legacy_pos, lo, hi) || !in_box(below_friction, lo, hi) {
        return None;
    }
    let props = env
        .blocks
        .get(env.world.block(legacy_pos.x, legacy_pos.y, legacy_pos.z))
        .ok()?;
    if props.coefficients.bounce_restitution != 0.0 && !props.suppresses_bounce {
        return None;
    }
    let friction = env
        .facts
        .get(
            env.world
                .block(below_friction.x, below_friction.y, below_friction.z),
        )
        .friction;
    // Matches `BodyMotion::apply_block_speed`, which passes `None` for supporting_block.
    let speed_factor = block_speed_factor_at(env.world, env.blocks, env.context, pos, None);
    if !friction.is_finite()
        || !(0.0..=1.0).contains(&friction)
        || !speed_factor.is_finite()
        || !(0.0..=1.0).contains(&speed_factor)
    {
        return None;
    }

    let sy_count = (sy_hi - sy_lo + 1) as u8;
    let mut chunks = [
        WatchedChunk::EMPTY,
        WatchedChunk::EMPTY,
        WatchedChunk::EMPTY,
        WatchedChunk::EMPTY,
    ];
    let (mut chunk_count, mut present_mask, mut in_range_mask) = (0usize, 0u8, 0u8);
    let (mut chunk_min_y, mut saw_chunk) = (env.world.shape.min_y, false);
    for cx in cx_lo..=cx_hi {
        for cz in cz_lo..=cz_hi {
            chunks[chunk_count].key = (cx, cz);
            if let Some(chunk) = env.world.chunks.get(&(cx, cz)) {
                if saw_chunk && chunk.min_y() != chunk_min_y {
                    return None;
                }
                saw_chunk = true;
                chunk_min_y = chunk.min_y();
                present_mask |= 1 << chunk_count;
                let min_section = chunk_min_y >> 4;
                for s in 0..usize::from(sy_count) {
                    let idx = sy_lo + s as i32 - min_section;
                    if idx >= 0
                        && let Some(section) = chunk.sections.get(idx as usize)
                    {
                        in_range_mask |= 1 << (chunk_count * 2 + s);
                        chunks[chunk_count].sections[s] = Arc::downgrade(section);
                    }
                }
            }
            chunk_count += 1;
        }
    }

    Some(CertifiedRest {
        id: base.id,
        pos: vec3_bits(pos),
        expected_vel: vec3_bits(base.vel),
        fall: base.fall.to_bits(),
        fire: base.fire,
        expected_tick: base.ticks,
        ground: item.ground,
        vertical_collision: item.vertical_collision,
        previous: vec3_bits(item.previous),
        age: item.age,
        lifespan: item.lifespan,
        pickup_delay: item.pickup_delay,
        health: item.health,
        stack_revision: item.stack_revision,
        stack_count: item.stack.count,
        stack_item: Arc::clone(&item.stack.item),
        speed_factor,
        friction,
        facts_ptr: env.facts_ptr,
        collision_ptr: env.collision_ptr,
        content_rev: env.world.chunks.content_revision(),
        membership_rev: env.world.chunks.membership_revision(),
        shape_min_y: env.world.shape.min_y,
        chunk_min_y,
        sy_lo,
        sy_count,
        present_mask,
        in_range_mask,
        chunk_count: chunk_count as u8,
        chunks,
    })
}

impl CertifiedRest {
    /// Verifies every certified input and, if unchanged, advances the certificate by one tick.
    pub fn try_step(
        &mut self,
        item: &ItemEntity,
        base: &RestBase,
        env: &RestEnv<'_>,
    ) -> Option<RestStep> {
        if env.in_falling_items
            || env.facts_ptr != self.facts_ptr
            || env.collision_ptr != self.collision_ptr
            || env.world.shape.min_y != self.shape_min_y
            || base.id != self.id
            || vec3_bits(base.pos) != self.pos
            || vec3_bits(base.vel) != self.expected_vel
            || base.fall.to_bits() != self.fall
            || base.fire != self.fire
            || base.ticks != self.expected_tick
            || item.ground != self.ground
            || item.vertical_collision != self.vertical_collision
            || vec3_bits(item.previous) != self.previous
            || item.age != self.age
            || item.lifespan != self.lifespan
            || item.pickup_delay != self.pickup_delay
            || item.health != self.health
            || item.stack_revision != self.stack_revision
            || item.stack.count != self.stack_count
            || !Arc::ptr_eq(&item.stack.item, &self.stack_item)
            || !eligible(item, base, env.border, env.world.shape.min_y, false)
            || !self.sections_match(env.world)
        {
            return None;
        }
        let next_tick = base.ticks.wrapping_add(1);
        let next_pickup_delay = if item.pickup_delay > 0 && !item.has_infinite_pickup_delay() {
            item.pickup_delay - 1
        } else {
            item.pickup_delay
        };
        let old_vel = base.vel;
        let mut next_vel = old_vel;
        next_vel.y -= REST_GRAVITY;
        if next_tick.wrapping_add(base.id).is_multiple_of(4) {
            next_vel.y = 0.0;
            let (speed, drag) = (
                f64::from(self.speed_factor),
                f64::from(REST_AIR_DRAG * self.friction),
            );
            next_vel.x = (next_vel.x * speed) * drag;
            next_vel.z = (next_vel.z * speed) * drag;
        }
        let needs_sync = next_vel.subtract(old_vel).length_squared() > 0.01;
        let next_age = if item.age != ItemEntity::INFINITE_LIFETIME {
            item.age.wrapping_add(1)
        } else {
            item.age
        };
        self.expected_tick = next_tick;
        self.expected_vel = vec3_bits(next_vel);
        self.age = next_age;
        self.pickup_delay = next_pickup_delay;
        Some(RestStep {
            next_tick,
            next_vel,
            next_age,
            next_pickup_delay,
            needs_sync,
            run_merge: next_tick.is_multiple_of(40),
        })
    }

    fn sections_match(&mut self, world: &World) -> bool {
        let content_rev = world.chunks.content_revision();
        let membership_rev = world.chunks.membership_revision();
        if content_rev == self.content_rev && membership_rev == self.membership_rev {
            return true;
        }
        for c in 0..usize::from(self.chunk_count) {
            let present = (self.present_mask & (1 << c)) != 0;
            let Some(chunk) = world.chunks.get(&self.chunks[c].key) else {
                if present {
                    return false;
                }
                continue;
            };
            if !present || chunk.min_y() != self.chunk_min_y {
                return false;
            }
            let min_section = self.chunk_min_y >> 4;
            for s in 0..usize::from(self.sy_count) {
                let idx = self.sy_lo + s as i32 - min_section;
                let in_range = (self.in_range_mask & (1 << (c * 2 + s))) != 0;
                let live = (idx >= 0)
                    .then(|| chunk.sections.get(idx as usize))
                    .flatten();
                match (in_range, live) {
                    (true, Some(section))
                        if self.chunks[c].sections[s].as_ptr() == Arc::as_ptr(section) => {}
                    (false, None) => {}
                    _ => return false,
                }
            }
        }
        self.content_rev = content_rev;
        self.membership_rev = membership_rev;
        true
    }
}

impl ItemRest {
    /// Updates the resting observation after a full `tick_item_body` completed.
    pub fn record_after_full_tick(
        item: &mut ItemEntity,
        base: &RestBase,
        env: &RestEnv<'_>,
        blocked: bool,
    ) {
        let is_move_tick = base.ticks.wrapping_add(base.id).is_multiple_of(4);
        if blocked
            || env.in_falling_items
            || !eligible(item, base, env.border, env.world.shape.min_y, is_move_tick)
        {
            item.rest = None;
            return;
        }
        let supporting_block = item.ground.supporting_block.expect("eligible has support");
        let pos_bits = vec3_bits(base.pos);
        let pending_matches = |offset_check: fn(u32, u32) -> bool| {
            matches!(
                item.rest.as_deref(),
                Some(ItemRest::Pending { id, start_tick, pos, supporting_block: sup })
                    if *id == base.id
                        && offset_check(base.ticks, *start_tick)
                        && *pos == pos_bits
                        && *sup == supporting_block
            )
        };
        if !is_move_tick {
            if !pending_matches(|now, start| now.wrapping_sub(start) < 4) {
                item.rest = None;
            }
            return;
        }
        if pending_matches(|now, start| now == start.wrapping_add(4)) {
            item.rest = capture(item, base, env).map(|cert| Box::new(ItemRest::Certified(cert)));
            return;
        }
        item.rest = Some(Box::new(ItemRest::Pending {
            id: base.id,
            start_tick: base.ticks,
            pos: pos_bits,
            supporting_block,
        }));
    }
}
