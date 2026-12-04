use crate::game::native_entity_refs::tests::with_game_role_client;
use sunrise_client_gameplay::game::ClientGame;
use sunrise_gameplay_common::game::execution_role::ExecutionRole;
use sunrise_gameplay_common::game::test_fixtures::fixture_root;
use sunrise_level::chunk::Chunk;
use sunrise_protocol::packets::play::{self, Clientbound as C};
use sunrise_sim::mobs::Mob;

/// Joins a local pipe and loads the chunks x 0 and x 7, so distance rather
/// than chunk availability decides whether a sync interpolates.
fn join(game: &mut ClientGame<'_>) {
    let (client, _server) = sunrise_protocol::connection::Pipe::pair();
    game.connect_local(client, "MobInterpolation").unwrap();
    let remote = game.client.remote.as_mut().unwrap();
    remote.logged_in = true;
    remote.loaded_sent = true;
    remote.entity_id = 7;
    for x in [0, 7] {
        game.client
            .streaming
            .insert_remote(&mut game.common.world, Chunk::empty(x, 0));
    }
}

fn add(game: &mut ClientGame<'_>, id: i32, kind: &str, position: [f64; 3]) {
    let kind = game
        .client
        .remote
        .as_ref()
        .unwrap()
        .builtin
        .get("minecraft:entity_type")
        .unwrap()
        .id(kind)
        .unwrap();
    game.handle_packet(C::AddEntity(play::AddEntity {
        id,
        uuid: id.try_into().unwrap(),
        kind,
        position,
        velocity: [0.0; 3],
        pitch: 0,
        yaw: 0,
        head_yaw: 0,
        data: 0,
    }))
    .unwrap();
}

fn sync(game: &mut ClientGame<'_>, id: i32, to: [f64; 3], yaw: f32) {
    game.handle_packet(C::EntityPositionSync(play::EntityPositionSync {
        id,
        path: play::PositionPath::Linear(to),
        yaw,
        pitch: 0.0,
        on_ground: false,
    }))
    .unwrap();
}

fn mob<'a>(game: &'a ClientGame<'_>, id: u32) -> &'a Mob {
    game.common
        .entities
        .mobs
        .iter()
        .find(|m| m.core.id == id)
        .unwrap()
}

/// `handleEntityPositionSync`'s `snapTo` leaves the interpolation running:
/// its next step carries what is left by the jump, and the mob keeps the
/// motion it has instead of decaying it.
#[test]
#[ignore = "daily"]
fn a_far_position_sync_keeps_the_interpolation_and_the_motion() {
    with_game_role_client(fixture_root(), ExecutionRole::Client, |game| {
        join(game);
        add(game, 60, "minecraft:pig", [10.0, 64.0, 5.0]);
        game.handle_packet(C::SetEntityMotion(play::SetEntityMotion {
            id: 60,
            velocity: [3.0, 0.0, 0.0],
        }))
        .unwrap();
        sync(game, 60, [11.0, 64.0, 5.0], 0.0);
        sync(game, 60, [120.0, 64.0, 5.0], 0.0);
        game.tick_remote_entities(true);
        let pig = mob(game, 60);
        // A third of the way to the target the jump carried to x 121.
        assert!((pig.core.position.x - (120.0 + 1.0 / 3.0)).abs() < 1e-6);
        assert_eq!(pig.core.velocity.x, 3.0);
    });
}

/// `adjustInterpolationPosition`: a mob's own move carries its target only
/// where `level.noCollision(mob, box)` holds, a solid mob included.
#[test]
#[ignore = "daily"]
fn an_observed_mobs_own_move_carries_its_target_only_where_it_fits() {
    with_game_role_client(fixture_root(), ExecutionRole::Client, |game| {
        join(game);
        add(game, 60, "minecraft:pig", [10.0, 64.0, 5.0]);
        add(game, 61, "minecraft:pig", [10.0, 64.0, 12.5]);
        add(game, 62, "minecraft:shulker", [13.5, 64.0, 12.5]);
        for id in [60, 61] {
            let z = if id == 60 { 5.0 } else { 12.5 };
            sync(game, id, [11.0, 64.0, z], 0.0);
            let m = game
                .common
                .mob_index
                .get_mut(&mut game.common.entities.mobs, id as u32)
                .unwrap();
            m.core.position.x += 2.5;
        }
        game.tick_remote_entities(true);
        // Free: the target moved to x 13.5 with it. Inside the shulker's block:
        // it stayed at x 11, and the step pulls the mob back toward it.
        assert!((mob(game, 60).core.position.x - (12.5 + 1.0 / 3.0)).abs() < 1e-6);
        assert!((mob(game, 61).core.position.x - (10.0 + 1.0 / 3.0)).abs() < 1e-6);
    });
}

/// `handleEntityPositionSync` measures `tooBigToInterpolate` from the entity,
/// which a shulker's `setPos` placed at its block's centre.
#[test]
#[ignore = "daily"]
fn a_shulkers_sync_is_measured_from_where_it_stands() {
    with_game_role_client(fixture_root(), ExecutionRole::Client, |game| {
        join(game);
        add(game, 61, "minecraft:shulker", [10.0, 64.0, 5.0]);
        sync(game, 61, [10.0, 64.0, 5.0], 0.0);
        // 63.9 blocks from x 10.5, 64.4 from the packet's x 10: not a snap, so
        // setRot keeps the yaw within a turn.
        sync(game, 61, [74.4, 64.0, 5.0], 570.0);
        assert_eq!(mob(game, 61).yaw.to_bits(), 210.0f32.to_bits());
    });
}

/// `setValuesFromPositionPacket` calls `setPos` before the angles, so
/// `Shulker.setPos` sees the block it leaves and starts its slide from there.
#[test]
#[ignore = "daily"]
fn a_far_teleport_slides_a_shulker_from_the_block_it_left() {
    with_game_role_client(fixture_root(), ExecutionRole::Client, |game| {
        join(game);
        add(game, 61, "minecraft:shulker", [10.0, 64.0, 5.0]);
        game.tick_remote_entities(true);
        game.handle_packet(C::TeleportEntity(play::TeleportEntity {
            id: 61,
            position: [200.2, 64.0, 5.2],
            delta: [0.0; 3],
            yaw: 0.0,
            pitch: 0.0,
            relatives: 0,
            on_ground: false,
        }))
        .unwrap();
        let offset = sunrise_sim::mobs::shulker::render_offset(mob(game, 61), 0.0);
        assert_eq!(offset.x, -190.0);
    });
}
