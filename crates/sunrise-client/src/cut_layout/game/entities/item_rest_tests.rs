//! Bit-exact parity between the resting-item short path and the full `tick_item_body` path.
use std::sync::Arc;
use sunrise_core::geometry::Vec3;
use sunrise_gameplay::game::{ServerGame, game_tests::tests::server_game, server_side::ServerTurn};
use sunrise_gameplay_common::game::boats_common::{Boat, boat_keys};
use sunrise_items::items::ItemStack;
use sunrise_level::chunk::Chunk;
use sunrise_sim::{
    entities::{ItemEntity, ItemRest},
    motion::PlayerMotion,
    store::{
        base::{BaseFlags, DEFAULT_MAX_AIR, EntityBase, SyncedBase},
        cold::ColdBase,
        entity_store::SyncBits,
        key::EntityKey,
    },
};

#[derive(Debug, PartialEq)]
struct ItemSnapshot {
    id: u32,
    pos: [u64; 3],
    vel: [u64; 3],
    fall: u64,
    fire: i32,
    portal_cooldown: i32,
    tick_count: u32,
    flags: BaseFlags,
    synced: SyncedBase,
    removed: bool,
    health: i32,
    synced_fire: bool,
    stack: ItemStack,
    thrower: Option<[i32; 4]>,
    target: Option<[i32; 4]>,
    previous: [u64; 3],
    ground: sunrise_world::ground_support::GroundState,
    age: i32,
    lifespan: i32,
    pickup_delay: i32,
    stack_revision: u64,
    sync_delta: SyncBits,
    stuck: [u64; 3],
    was_touching_water: bool,
    no_gravity: bool,
    vertical_collision: bool,
    size_answer: Option<sunrise_sim::pose::SizeAnswer>,
}

fn bits(v: Vec3) -> [u64; 3] {
    [v.x.to_bits(), v.y.to_bits(), v.z.to_bits()]
}

fn snapshot(lp: &ServerTurn, key: EntityKey) -> Option<ItemSnapshot> {
    let base = lp.common.lv.store.base(key)?;
    let item = lp.common.lv.bodies.items.get(key)?;
    Some(ItemSnapshot {
        id: base.id.get(),
        pos: bits(base.position()),
        vel: bits(base.velocity),
        fall: base.fall_distance.to_bits(),
        fire: base.fire_ticks,
        portal_cooldown: base.portal_cooldown,
        tick_count: base.tick_count,
        flags: base.flags,
        synced: *base.synced(),
        removed: base.is_removed(),
        health: item.health,
        synced_fire: item.synced_fire,
        stack: item.stack.clone(),
        thrower: item.thrower,
        target: item.target,
        previous: bits(item.previous),
        ground: item.ground,
        age: item.age,
        lifespan: item.lifespan,
        pickup_delay: item.pickup_delay,
        stack_revision: item.stack_revision,
        sync_delta: item.sync_delta,
        stuck: bits(item.stuck),
        was_touching_water: item.was_touching_water,
        no_gravity: item.no_gravity,
        vertical_collision: item.vertical_collision,
        size_answer: item.size_answer,
    })
}

fn is_certified(lp: &ServerTurn, key: EntityKey) -> bool {
    matches!(
        lp.common
            .lv
            .bodies
            .items
            .get(key)
            .and_then(|item| item.rest.as_deref()),
        Some(ItemRest::Certified(_))
    )
}

fn setup_scene(
    game: &mut ServerGame<'_>,
    lp: &mut ServerTurn,
    vel: [f64; 3],
    pickup_delay: i32,
) -> EntityKey {
    lp.common
        .pl
        .player
        .set_live(PlayerMotion::new(game.motion, Vec3::new(8.5, 65.0, 8.5)));
    for x in -1..=2 {
        for z in -1..=2 {
            lp.common
                .lv
                .world
                .chunks
                .insert((x, z), Arc::new(Chunk::empty(x, z)));
        }
    }
    let stone = game
        .pack
        .assets
        .registry
        .default_state("minecraft:stone")
        .unwrap();
    for x in 6..=11 {
        for z in 6..=11 {
            lp.common.lv.world.set(x, 63, z, stone).unwrap();
        }
    }
    game.update_chunk_tickets(lp);
    game.server.ticked_entities_through = u32::MAX;
    game.spawn_item(
        lp,
        ItemStack::new("minecraft:stone", 10),
        [8.5, 64.0, 8.5],
        vel,
        pickup_delay,
    );
    lp.common.lv.bodies.items.iter().next().unwrap().0
}

fn tick_once(
    game: &mut ServerGame<'_>,
    lp: &mut ServerTurn,
    key: EntityKey,
    force_full: bool,
) -> (Option<ItemSnapshot>, Option<SyncBits>) {
    if force_full && let Some(item) = lp.common.lv.bodies.items.get_mut(key) {
        item.rest = None;
    }
    game.tick_item_body(lp, key).unwrap();
    let drained = lp
        .common
        .lv
        .bodies
        .items
        .get_mut(key)
        .map(ItemEntity::take_sync_delta);
    (snapshot(lp, key), drained)
}

fn spawn_boat_near(game: &mut ServerGame<'_>, lp: &mut ServerTurn, id: u32, at: Vec3) {
    let kind = boat_keys("oak").unwrap()[0];
    let base = EntityBase::new(
        mod_api::EntityId::new(id).unwrap(),
        kind,
        [0, 0, 0, id as i32],
        at,
        DEFAULT_MAX_AIR,
    );
    let _ = game.admit_new_boat(lp, base, ColdBase::new(), Boat::new("oak".into(), at, 0.0));
}

#[test]
#[ignore = "daily"]
fn resting_item_short_path_matches_full_tick_bit_for_bit() {
    let (mut full_res, mut fast_res) = (None, None);
    let mut full = server_game(&mut full_res);
    let mut fast = server_game(&mut fast_res);
    full.game_mut().with_turn(|full_game, full_lp| {
        fast.game_mut().with_turn(|fast_game, fast_lp| {
            // Tiny non-zero horizontal velocity decays every 4 ticks without changing position.
            let full_key = setup_scene(full_game, full_lp, [1.0e-18, 0.0, -1.0e-18], 12);
            let fast_key = setup_scene(fast_game, fast_lp, [1.0e-18, 0.0, -1.0e-18], 12);
            let mut saw_certified = false;
            let mut saw_sync = false;
            for tick in 0..240 {
                let (full_snap, full_sync) = tick_once(full_game, full_lp, full_key, true);
                let (fast_snap, fast_sync) = tick_once(fast_game, fast_lp, fast_key, false);
                assert_eq!(fast_snap, full_snap, "state diverged on tick {tick}");
                assert_eq!(fast_sync, full_sync, "sync flags diverged on tick {tick}");
                saw_certified |= is_certified(fast_lp, fast_key);
                saw_sync |= fast_sync.is_some_and(|bits| bits.contains(SyncBits::NEEDS));
            }
            assert!(saw_certified, "expected item to certify within 240 ticks");
            assert!(saw_sync, "expected periodic NEEDS sync on move ticks");
        });
    });
}

#[derive(Clone, Copy, Debug)]
enum Disturbance {
    BlockBelowRemoved,
    WaterFlowsIn,
    BoatArrives,
    ItemPushed,
    StackMerged,
}

#[test]
#[ignore = "daily"]
fn disturbances_void_rest_certificate_and_match_full_tick() {
    let cases = [
        Disturbance::BlockBelowRemoved,
        Disturbance::WaterFlowsIn,
        Disturbance::BoatArrives,
        Disturbance::ItemPushed,
        Disturbance::StackMerged,
    ];
    for case in cases {
        let (mut full_res, mut fast_res) = (None, None);
        let mut full = server_game(&mut full_res);
        let mut fast = server_game(&mut fast_res);
        full.game_mut().with_turn(|full_game, full_lp| {
            fast.game_mut().with_turn(|fast_game, fast_lp| {
                let full_key = setup_scene(full_game, full_lp, [0.0, 0.0, 0.0], 0);
                let fast_key = setup_scene(fast_game, fast_lp, [0.0, 0.0, 0.0], 0);
                // Advance until certified and aligned just before a tick-40 merge when needed.
                let warmup = if matches!(case, Disturbance::StackMerged) {
                    39
                } else {
                    12
                };
                for tick in 0..warmup {
                    let (full_snap, full_sync) = tick_once(full_game, full_lp, full_key, true);
                    let (fast_snap, fast_sync) = tick_once(fast_game, fast_lp, fast_key, false);
                    assert_eq!(fast_snap, full_snap, "{case:?} warmup tick {tick}");
                    assert_eq!(fast_sync, full_sync, "{case:?} warmup sync {tick}");
                }
                assert!(
                    is_certified(fast_lp, fast_key),
                    "{case:?}: expected item to be certified before disturbance"
                );
                let apply =
                    |game: &mut ServerGame<'_>, lp: &mut ServerTurn, key: EntityKey| match case {
                        Disturbance::BlockBelowRemoved => {
                            let air = lp.common.lv.world.air;
                            lp.common.lv.world.set(8, 63, 8, air).unwrap();
                        }
                        Disturbance::WaterFlowsIn => {
                            let water = game
                                .pack
                                .assets
                                .registry
                                .default_state("minecraft:water")
                                .unwrap();
                            lp.common.lv.world.set(8, 64, 8, water).unwrap();
                        }
                        Disturbance::BoatArrives => {
                            spawn_boat_near(game, lp, 900_001, Vec3::new(8.5, 64.0, 9.0));
                        }
                        Disturbance::ItemPushed => {
                            let mut edit = game.edit_server(lp);
                            if let Some((mut actor, _)) = edit.turn_view(key) {
                                actor.set_velocity(Vec3::new(0.2, 0.1, 0.0));
                            }
                        }
                        Disturbance::StackMerged => {
                            game.spawn_item(
                                lp,
                                ItemStack::new("minecraft:stone", 3),
                                [8.5, 64.0, 8.5],
                                [0.0, 0.0, 0.0],
                                0,
                            );
                        }
                    };
                apply(full_game, full_lp, full_key);
                apply(fast_game, fast_lp, fast_key);
                for tick in 0..16 {
                    let (full_snap, full_sync) = tick_once(full_game, full_lp, full_key, true);
                    let (fast_snap, fast_sync) = tick_once(fast_game, fast_lp, fast_key, false);
                    assert_eq!(fast_snap, full_snap, "{case:?} after tick {tick}");
                    assert_eq!(fast_sync, full_sync, "{case:?} after sync {tick}");
                    if tick == 0 {
                        assert!(
                            !is_certified(fast_lp, fast_key),
                            "{case:?}: certificate should be cleared on disturbance"
                        );
                    }
                }
            });
        });
    }
}
