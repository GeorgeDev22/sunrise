// Fork only: remote entity tick timings for the PR 2921 review, never merged.
use crate::game::native_entity_refs::tests::with_game_role_client;
use std::time::{Duration, Instant};
use sunrise_client_gameplay::game::ClientGame;
use sunrise_gameplay_common::game::execution_role::ExecutionRole;
use sunrise_gameplay_common::game::test_fixtures::fixture_root;
use sunrise_level::chunk::Chunk;
use sunrise_protocol::packets::play::{self, Clientbound as C};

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
        uuid: id as u128,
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

fn sync(game: &mut ClientGame<'_>, id: i32, to: [f64; 3]) {
    game.handle_packet(C::EntityPositionSync(play::EntityPositionSync {
        id,
        path: play::PositionPath::Linear(to),
        yaw: 0.0,
        pitch: 0.0,
        on_ground: false,
    }))
    .unwrap();
}

const TICKS: u32 = 200;

#[test]
#[ignore = "bench"]
fn remote_tick_bench() {
    with_game_role_client(fixture_root(), ExecutionRole::Client, |game| {
        let (client, _server) = sunrise_protocol::connection::Pipe::pair();
        game.connect_local(client, "TickBench").unwrap();
        {
            let remote = game.client.remote.as_mut().unwrap();
            remote.logged_in = true;
            remote.loaded_sent = true;
            remote.entity_id = 7;
        }
        for x in 0..8 {
            for z in 0..2 {
                game.client
                    .streaming
                    .insert_remote(&mut game.common.world, Chunk::empty(x, z));
            }
        }
        let mut pigs = Vec::new();
        for i in 0..800 {
            let id = 1000 + i;
            let at = [
                2.0 + f64::from(i % 40) * 3.0,
                64.0,
                1.0 + f64::from(i / 40) * 1.5,
            ];
            add(game, id, "minecraft:pig", at);
            pigs.push((id, at));
        }
        for i in 0..60 {
            let at = [
                3.5 + f64::from(i % 20) * 6.0,
                64.0,
                2.5 + f64::from(i / 20) * 9.0,
            ];
            add(game, 3000 + i, "minecraft:shulker", at);
            add(
                game,
                4000 + i,
                "minecraft:oak_boat",
                [at[0] + 2.0, 64.0, at[2] + 4.0],
            );
        }
        let mut run = |game: &mut ClientGame<'_>, shift: f64| {
            let mut spent = Duration::ZERO;
            for tick in 0..TICKS {
                let step = if (tick / 20) % 2 == 0 { 0.05 } else { -0.05 };
                for (id, at) in &mut pigs {
                    at[0] += step;
                    sync(game, *id, *at);
                }
                if shift != 0.0 {
                    for (id, _) in &pigs {
                        let m = game
                            .common
                            .mob_index
                            .get_mut(&mut game.common.entities.mobs, *id as u32)
                            .unwrap();
                        m.core.position.x += shift;
                    }
                }
                let start = Instant::now();
                game.tick_remote_entities(true);
                spent += start.elapsed();
            }
            spent
        };
        run(game, 0.0);
        let mut active = Vec::new();
        let mut shifted = Vec::new();
        for _ in 0..3 {
            active.push(run(game, 0.0));
            shifted.push(run(game, 0.02));
        }
        let per_tick = |d: &Duration| d.as_secs_f64() * 1e6 / f64::from(TICKS);
        let fmt = |v: &[Duration]| {
            v.iter()
                .map(|d| format!("{:.0}", per_tick(d)))
                .collect::<Vec<_>>()
                .join(" ")
        };
        println!(
            "BENCH mobs=800+60 shulkers+60 boats ticks={TICKS} active_queue_us_per_tick=[{}]",
            fmt(&active)
        );
        println!("BENCH pose_shift_us_per_tick=[{}]", fmt(&shifted));
    });
}
