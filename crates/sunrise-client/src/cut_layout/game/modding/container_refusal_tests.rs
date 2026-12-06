//! A mod can refuse an item on each route into a container that is not a menu click: an item
//! frame, a composter (a player's click, a hopper) and a dropper. A refused move changes nothing:
//! no placement, no sound, no stack change and no composter level; an allowed one is vanilla.
use mod_api::{
    CompostItemEvent, Flow, Hooks, InventoryMoveItemEvent, PlayerItemFrameChangeEvent, ServerHost,
};
use std::sync::{Arc, Mutex};
use sunrise_core::position::BlockPos;
use sunrise_gameplay::game::native_entity_refs::tests::with_game_at;
use sunrise_gameplay::game::server_side::composter::ComposterUse;
use sunrise_gameplay_common::game::native_entity_refs_common::NativeEntityRefsCommonGameExt1 as _;
use sunrise_gameplay_common::hoppers::Pos;
use sunrise_items::items::ItemStack;
use sunrise_level::{
    chunk::Chunk,
    containers::{BlockEntity, HOPPER_SLOTS},
};
use sunrise_sim::entities::ItemFrame;

const PIE: &str = "minecraft:pumpkin_pie";

/// The prepared data the server games of these tests load.
fn root() -> std::path::PathBuf {
    crate::prepared_test_root::prepared_root(&[sunrise_core::prepared_test_support::SERVER_INPUTS])
}

/// Which routes the test mod refuses, and what it heard.
#[derive(Clone, Copy, Default)]
struct Refuse {
    frame: bool,
    compost: bool,
    moved: bool,
}

struct Refuser {
    refuse: Refuse,
    heard: Arc<Mutex<Vec<String>>>,
}

#[mod_api::__subscriptions]
impl Hooks for Refuser {
    fn player_item_frame_change(
        &self,
        _: &mut dyn ServerHost,
        event: &mut PlayerItemFrameChangeEvent<'_>,
    ) -> Flow {
        self.heard
            .lock()
            .unwrap()
            .push(format!("frame {} {}", event.action, event.item));
        event.cancelled = self.refuse.frame;
        Flow::Continue
    }
    fn compost_item(&self, _: &mut dyn ServerHost, event: &mut CompostItemEvent<'_>) -> Flow {
        self.heard
            .lock()
            .unwrap()
            .push(format!("compost {}", event.item));
        event.cancelled = self.refuse.compost;
        Flow::Continue
    }
    fn inventory_move_item(
        &self,
        _: &dyn mod_api::Host,
        event: &mut InventoryMoveItemEvent<'_>,
    ) -> Flow {
        self.heard.lock().unwrap().push(format!(
            "move {:?} {:?} {}",
            event.source, event.destination, event.item
        ));
        event.cancelled = self.refuse.moved;
        Flow::Continue
    }
}

/// A server game with the refusing mod loaded and an empty column; `test` gets what the mod heard.
fn with_refuser(
    refuse: Refuse,
    test: impl FnOnce(&mut sunrise_gameplay::game::ServerGame<'_>, &Mutex<Vec<String>>),
) {
    let heard = Arc::new(Mutex::new(Vec::new()));
    let mods: mod_api::Mods = vec![mod_api::ModEntry::new(
        "refuser",
        Box::new(Refuser {
            refuse,
            heard: heard.clone(),
        }),
    )]
    .into();
    mod_platform::testing::with_mods(mods, || {
        with_game_at(root(), |game| {
            // A server hears these hooks.
            game.options.dedicated = Some(Vec::new());
            game.world.chunks.insert(
                (0, 0),
                Arc::new({
                    let mut chunk = Chunk::empty(0, 0);
                    chunk.lit = true;
                    chunk
                }),
            );
            game.block_ticks
                .add_empty_chunk(sunrise_core::position::ChunkPos::new(0, 0))
                .unwrap();
            test(game, &heard);
        })
    });
}

fn block(game: &mut sunrise_gameplay::game::ServerGame<'_>, at: Pos, name: &str, level: &str) {
    let state = sunrise_world::chunk::BlockState {
        name: name.into(),
        properties: if level.is_empty() {
            Default::default()
        } else {
            [("level".into(), level.to_owned())].into_iter().collect()
        },
    };
    let state = game.pack.assets.registry.resolve(&state).unwrap();
    game.world.set(at.0, at.1, at.2, state).unwrap();
}

fn frame() -> ItemFrame {
    ItemFrame {
        attachment_lifetime: Default::default(),
        join: Default::default(),
        id: 1,
        pos: [0, 64, 1],
        facing: 3,
        glow: false,
        item: None,
        rotation: 0,
        drop_chance: 1.0,
        fixed: false,
        invisible: false,
        check_interval: 0,
        ticks: 0,
        custom_name: None,
        random: sunrise_core::random::LegacyRandom::new(0),
    }
}

fn click() -> Option<sunrise_gameplay_common::game::InteractTarget> {
    Some(sunrise_gameplay_common::game::InteractTarget {
        id: 1,
        location: [0.0; 3],
    })
}

/// A player (the acting guest) holds three sticks and clicks an empty frame.
fn put_in_frame(refuse: bool) {
    let refuse = Refuse {
        frame: refuse,
        ..Default::default()
    };
    with_refuser(refuse, |game, heard| {
        game.entities.item_frames.push(frame());
        game.server.lan_acting_uuid = Some(7);
        game.server.lan_acting_name = Some("Alex".into());
        *game.held_mut() = Some(ItemStack::new("minecraft:stick", 3));
        game.start_audio_capture();
        game.server.pending_sounds.clear();

        assert!(game.interact_frame(click()));

        assert_eq!(*heard.lock().unwrap(), ["frame put minecraft:stick"]);
        let framed = game.entities.item_frames[0].item.as_ref();
        let sounded = !game.server.pending_sounds.is_empty();
        if refuse.frame {
            assert!(framed.is_none(), "a refused item is not framed");
            assert_eq!(game.held().map(|s| s.count), Some(3), "the hand keeps it");
            assert!(!sounded, "a refused put makes no sound");
        } else {
            assert_eq!(framed.map(|s| &*s.item), Some("minecraft:stick"));
            assert_eq!(game.held().map(|s| s.count), Some(2));
            assert!(sounded);
        }
    });
}

#[test]
#[ignore = "daily"]
fn an_item_frame_takes_the_item_when_no_mod_refuses() {
    put_in_frame(false);
}

#[test]
#[ignore = "daily"]
fn a_mod_can_refuse_an_item_going_into_a_frame() {
    put_in_frame(true);
}

/// A frame already holding a stick is turned by the acting guest.
fn rotate_frame(refuse: bool) {
    let refuse = Refuse {
        frame: refuse,
        ..Default::default()
    };
    with_refuser(refuse, |game, heard| {
        let mut held = frame();
        held.item = Some(ItemStack::new("minecraft:stick", 1));
        game.entities.item_frames.push(held);
        game.server.lan_acting_uuid = Some(7);
        game.server.lan_acting_name = Some("Alex".into());
        game.start_audio_capture();
        game.server.pending_sounds.clear();

        assert!(game.interact_frame(click()));

        assert_eq!(*heard.lock().unwrap(), ["frame rotate minecraft:stick"]);
        let turned = game.entities.item_frames[0].rotation;
        let sounded = !game.server.pending_sounds.is_empty();
        assert_eq!(
            (turned, sounded),
            if refuse.frame { (0, false) } else { (1, true) }
        );
    });
}

#[test]
#[ignore = "daily"]
fn an_item_frame_turns_when_no_mod_refuses() {
    rotate_frame(false);
}

#[test]
#[ignore = "daily"]
fn a_mod_can_refuse_turning_a_frame() {
    rotate_frame(true);
}

const COMPOSTER: Pos = (8, 64, 8);

/// A player uses a pumpkin pie (a sure layer) on an empty composter.
fn player_composts(refuse: bool) {
    let refuse = Refuse {
        compost: refuse,
        ..Default::default()
    };
    with_refuser(refuse, |game, heard| {
        block(game, COMPOSTER, "minecraft:composter", "0");
        let before = game.world.block(COMPOSTER.0, COMPOSTER.1, COMPOSTER.2);
        let pie = ItemStack::new(PIE, 2);
        *game.held_mut() = Some(pie.clone());
        game.start_audio_capture();
        game.server.pending_sounds.clear();

        let at = [COMPOSTER.0, COMPOSTER.1, COMPOSTER.2];
        let expected = if refuse.compost {
            // A refused click is spent without the arm swing a use makes.
            ComposterUse::Refused
        } else {
            ComposterUse::Used
        };
        assert_eq!(game.use_composter(at, Some(&pie)), expected);

        assert_eq!(*heard.lock().unwrap(), [format!("compost {PIE}")]);
        let after = game.world.block(COMPOSTER.0, COMPOSTER.1, COMPOSTER.2);
        if refuse.compost {
            assert_eq!(after, before, "a refused item adds no layer");
            assert_eq!(
                game.held().map(|s| s.count),
                Some(2),
                "the stack is not used"
            );
            assert!(game.server.pending_sounds.is_empty());
        } else {
            assert_ne!(after, before);
            assert_eq!(game.held().map(|s| s.count), Some(1));
        }
    });
}

#[test]
#[ignore = "daily"]
fn a_composter_takes_a_players_item_when_no_mod_refuses() {
    player_composts(false);
}

#[test]
#[ignore = "daily"]
fn a_mod_can_refuse_a_players_item_going_into_a_composter() {
    player_composts(true);
}

/// A hopper above the composter holds a pumpkin pie and moves it on.
fn hopper_composts(refuse: bool) {
    let refuse = Refuse {
        compost: refuse,
        ..Default::default()
    };
    with_refuser(refuse, |game, heard| {
        let hopper = (COMPOSTER.0, COMPOSTER.1 + 1, COMPOSTER.2);
        block(game, COMPOSTER, "minecraft:composter", "0");
        block(game, hopper, "minecraft:hopper", "");
        let mut slots = vec![None; HOPPER_SLOTS];
        slots[0] = Some(ItemStack::new(PIE, 1));
        game.world
            .block_entities
            .insert(hopper, BlockEntity::Chest(slots));
        let before = game.world.block(COMPOSTER.0, COMPOSTER.1, COMPOSTER.2);

        game.hopper_try_move_items(hopper);

        assert!(
            heard.lock().unwrap().contains(&format!("compost {PIE}")),
            "the composter hook hears the hopper"
        );
        let after = game.world.block(COMPOSTER.0, COMPOSTER.1, COMPOSTER.2);
        let containers = game.containers();
        let held = containers.get(&containers.view(hopper, false).unwrap(), 0);
        if refuse.compost {
            assert_eq!(after, before, "a refused item adds no layer");
            assert_eq!(held.map(|s| s.count), Some(1), "the hopper keeps it");
        } else {
            assert_ne!(after, before);
            assert!(held.is_none());
        }
    });
}

#[test]
#[ignore = "daily"]
fn a_composter_takes_a_hoppers_item_when_no_mod_refuses() {
    hopper_composts(false);
}

#[test]
#[ignore = "daily"]
fn a_mod_can_refuse_a_hoppers_item_going_into_a_composter() {
    hopper_composts(true);
}

/// A dropper facing west holds two sticks and a chest sits in front of it.
fn dropper_moves(refuse: bool) {
    let refuse = Refuse {
        moved: refuse,
        ..Default::default()
    };
    with_refuser(refuse, |game, heard| {
        let level = game.level("minecraft:overworld").unwrap();
        let dropper = game
            .pack
            .assets
            .registry
            .resolve(&sunrise_world::chunk::BlockState {
                name: "minecraft:dropper".into(),
                properties: [("facing".into(), "west".into())].into_iter().collect(),
            })
            .unwrap();
        assert_eq!(
            game.level_set_block(
                level,
                [2, 64, 8],
                dropper,
                mod_api::BlockUpdateFlags::NEIGHBORS
            ),
            Ok(true)
        );
        block(game, (1, 64, 8), "minecraft:chest", "");
        game.world
            .block_entities
            .insert((1, 64, 8), BlockEntity::Chest(vec![None; 27]));
        if let Some(BlockEntity::Chest(items)) = game.world.block_entities.get_mut(&(2, 64, 8)) {
            items[0] = Some(ItemStack::new("minecraft:stick", 2));
        }

        game.dispense_from(BlockPos::new(2, 64, 8), dropper)
            .unwrap();

        assert_eq!(
            *heard.lock().unwrap(),
            ["move [2, 64, 8] [1, 64, 8] minecraft:stick"]
        );
        let count = |at| match game.world.block_entities.get(&at) {
            Some(BlockEntity::Chest(items)) => items.iter().flatten().map(|s| s.count).sum::<u32>(),
            _ => panic!("no container at {at:?}"),
        };
        let counts = (count((2, 64, 8)), count((1, 64, 8)));
        assert_eq!(counts, if refuse.moved { (2, 0) } else { (1, 1) });
        assert!(
            game.entities.dropped.is_empty(),
            "a container in front never gets a dropped item"
        );
    });
}

#[test]
#[ignore = "daily"]
fn a_dropper_fills_a_container_when_no_mod_refuses() {
    dropper_moves(false);
}

#[test]
#[ignore = "daily"]
fn a_mod_can_refuse_a_dropper_filling_a_container() {
    dropper_moves(true);
}

/// As a hopper, a dropper does not ask about a move into a full container.
#[test]
#[ignore = "daily"]
fn a_dropper_does_not_ask_about_a_move_into_a_full_container() {
    with_refuser(Refuse::default(), |game, heard| {
        let dropper = dropper_at(game, [2, 64, 8], "west");
        block(game, (1, 64, 8), "minecraft:chest", "");
        let full = vec![Some(ItemStack::new("minecraft:dirt", 64)); 27];
        game.world
            .block_entities
            .insert((1, 64, 8), BlockEntity::Chest(full));
        set_slot(game, (2, 64, 8), ItemStack::new("minecraft:stick", 2));

        game.dispense_from(BlockPos::new(2, 64, 8), dropper)
            .unwrap();

        assert!(heard.lock().unwrap().is_empty());
        assert_eq!(slot(game, (2, 64, 8)), Some(("minecraft:stick".into(), 2)));
        assert!(game.entities.dropped.is_empty());
    });
}

fn dropper_at(
    game: &mut sunrise_gameplay::game::ServerGame<'_>,
    at: [i32; 3],
    facing: &str,
) -> sunrise_world::registry::BlockStateId {
    let level = game.level("minecraft:overworld").unwrap();
    let dropper = game
        .pack
        .assets
        .registry
        .resolve(&sunrise_world::chunk::BlockState {
            name: "minecraft:dropper".into(),
            properties: [("facing".into(), facing.to_owned())].into_iter().collect(),
        })
        .unwrap();
    assert_eq!(
        game.level_set_block(level, at, dropper, mod_api::BlockUpdateFlags::NEIGHBORS),
        Ok(true)
    );
    dropper
}

fn set_slot(game: &mut sunrise_gameplay::game::ServerGame<'_>, at: Pos, stack: ItemStack) {
    match game.world.block_entities.get_mut(&at) {
        Some(BlockEntity::Chest(items)) => items[0] = Some(stack),
        _ => panic!("no container at {at:?}"),
    }
}

/// The first slot of the container at `at`: its item and count.
fn slot(game: &sunrise_gameplay::game::ServerGame<'_>, at: Pos) -> Option<(String, u32)> {
    match game.world.block_entities.get(&at) {
        Some(BlockEntity::Chest(items)) => items[0].as_ref().map(|s| (s.item.to_string(), s.count)),
        _ => panic!("no container at {at:?}"),
    }
}

/// A player looks at the frame from two blocks away, as the frame tests do.
fn look_at_frame(game: &mut sunrise_gameplay::game::ServerGame<'_>) {
    let feet = sunrise_core::geometry::Vec3::new(0.5, 64.5 - 1.62, -1.0);
    game.player = Some(sunrise_sim::motion::PlayerMotion::new(game.motion, feet));
    game.yaw = 0.0;
    game.pitch = 0.0;
}

/// The acting player hits a frame holding a stick (`remove_item`) or an empty one (`break`).
fn hit_frame(refuse: bool, holding: bool) {
    let refuse = Refuse {
        frame: refuse,
        ..Default::default()
    };
    with_refuser(refuse, |game, heard| {
        let mut hit = frame();
        hit.item = holding.then(|| ItemStack::new("minecraft:stick", 1));
        game.entities.item_frames.push(hit);
        game.server.lan_acting_uuid = Some(7);
        game.server.lan_acting_name = Some("Alex".into());
        look_at_frame(game);
        game.start_audio_capture();
        game.server.pending_sounds.clear();

        assert!(game.attack_frame(), "the frame is in reach");

        let action = if holding { "remove_item" } else { "break" };
        let item = if holding { " minecraft:stick" } else { " " };
        assert_eq!(*heard.lock().unwrap(), [format!("frame {action}{item}")]);
        let kept = if holding {
            game.entities
                .item_frames
                .first()
                .is_some_and(|f| f.item.is_some())
        } else {
            !game.entities.item_frames.is_empty()
        };
        assert_eq!(kept, refuse.frame);
        if refuse.frame {
            assert!(game.server.pending_sounds.is_empty());
            assert!(
                game.entities.dropped.is_empty(),
                "a refused hit drops nothing"
            );
        }
    });
}

#[test]
#[ignore = "daily"]
fn a_hit_takes_the_item_out_of_a_frame_when_no_mod_refuses() {
    hit_frame(false, true);
}

#[test]
#[ignore = "daily"]
fn a_mod_can_refuse_a_hit_taking_the_item_out_of_a_frame() {
    hit_frame(true, true);
}

#[test]
#[ignore = "daily"]
fn a_hit_breaks_an_empty_frame_when_no_mod_refuses() {
    hit_frame(false, false);
}

#[test]
#[ignore = "daily"]
fn a_mod_can_refuse_a_hit_breaking_an_empty_frame() {
    hit_frame(true, false);
}

/// Listeners that return `Continue` but change the world while the game is inside the hook: the
/// game finds the frame, the composter and the hand again and spends the click.
mod listener_changes {
    use super::*;
    use crate::game::server_side::hook_meddler_tests::with_meddler_at;

    const COMPOSTER_AT: [i32; 3] = [8, 64, 8];

    fn acting(game: &mut sunrise_gameplay::game::ServerGame<'_>) {
        game.server.lan_acting_uuid = Some(7);
        game.server.lan_acting_name = Some("Alex".into());
    }

    #[test]
    #[ignore = "daily"]
    fn a_frame_the_listener_removed_during_a_put_takes_nothing() {
        with_meddler_at(
            root(),
            |host| {
                assert!(
                    host.commands()
                        .run_command("kill @e[type=minecraft:item_frame]")
                );
            },
            |game, gate| {
                game.entities.item_frames.extend([frame(), {
                    let mut other = frame();
                    other.id = 2;
                    other.pos = [4, 64, 1];
                    other
                }]);
                acting(game);
                *game.held_mut() = Some(ItemStack::new("minecraft:stick", 3));
                gate.arm();
                assert!(game.interact_frame(click()));
                assert!(gate.fired());
                assert!(game.entities.item_frames.is_empty());
                assert_eq!(game.held().map(|s| s.count), Some(3), "the hand keeps it");
            },
        );
    }

    #[test]
    #[ignore = "daily"]
    fn a_frame_the_listener_filled_during_a_put_keeps_its_item() {
        with_meddler_at(
            root(),
            |host| {
                assert!(host.commands().run_command(
                    "item replace entity @e[type=minecraft:item_frame,limit=1] container.0 with minecraft:diamond"
                ));
            },
            |game, gate| {
                game.entities.item_frames.push(frame());
                acting(game);
                *game.held_mut() = Some(ItemStack::new("minecraft:stick", 3));
                gate.arm();
                assert!(game.interact_frame(click()));
                assert!(gate.fired());
                let framed = game.entities.item_frames[0].item.as_ref();
                assert_eq!(framed.map(|s| &*s.item), Some("minecraft:diamond"));
                assert_eq!(
                    game.held().map(|s| s.count),
                    Some(3),
                    "the stick stays in the hand"
                );
            },
        );
    }

    #[test]
    #[ignore = "daily"]
    fn a_frame_the_listener_removed_during_a_turn_is_not_turned() {
        with_meddler_at(
            root(),
            |host| {
                assert!(
                    host.commands()
                        .run_command("kill @e[type=minecraft:item_frame]")
                );
            },
            |game, gate| {
                let mut held = frame();
                held.item = Some(ItemStack::new("minecraft:stick", 1));
                game.entities.item_frames.push(held);
                acting(game);
                gate.arm();
                assert!(game.interact_frame(click()));
                assert!(gate.fired());
                assert!(game.entities.item_frames.is_empty());
            },
        );
    }

    #[test]
    #[ignore = "daily"]
    fn a_frame_the_listener_removed_during_a_hit_drops_nothing() {
        with_meddler_at(
            root(),
            |host| {
                assert!(
                    host.commands()
                        .run_command("kill @e[type=minecraft:item_frame]")
                );
            },
            |game, gate| {
                let mut hit = frame();
                hit.item = Some(ItemStack::new("minecraft:stick", 1));
                game.entities.item_frames.push(hit);
                acting(game);
                look_at_frame(game);
                let dropped = game.entities.dropped.len();
                gate.arm();
                assert!(game.attack_frame());
                assert!(gate.fired());
                assert!(game.entities.item_frames.is_empty());
                assert_eq!(game.entities.dropped.len(), dropped, "nothing dropped");
            },
        );
    }

    fn pie_on_composter(game: &mut sunrise_gameplay::game::ServerGame<'_>) -> ItemStack {
        game.world
            .chunks
            .insert((0, 0), Arc::new(Chunk::empty(0, 0)));
        block(game, (8, 64, 8), "minecraft:composter", "0");
        let pie = ItemStack::new(PIE, 2);
        *game.held_mut() = Some(pie.clone());
        pie
    }

    #[test]
    #[ignore = "daily"]
    fn a_composter_the_listener_broke_during_a_player_use_composts_nothing() {
        with_meddler_at(
            root(),
            |host| {
                assert!(host.commands().run_command("setblock 8 64 8 minecraft:air"));
            },
            |game, gate| {
                let pie = pie_on_composter(game);
                gate.arm();
                assert_eq!(
                    game.use_composter(COMPOSTER_AT, Some(&pie)),
                    ComposterUse::Refused
                );
                assert!(gate.fired());
                let air = game
                    .pack
                    .assets
                    .registry
                    .default_state("minecraft:air")
                    .unwrap();
                assert_eq!(
                    game.world.block(8, 64, 8),
                    air,
                    "no layer is added to the air"
                );
                assert_eq!(
                    game.held().map(|s| s.count),
                    Some(2),
                    "the stack is not used"
                );
            },
        );
    }

    #[test]
    #[ignore = "daily"]
    fn a_composter_the_listener_broke_during_a_hoppers_move_keeps_the_item_in_the_hopper() {
        with_meddler_at(
            root(),
            |host| {
                assert!(host.commands().run_command("setblock 8 64 8 minecraft:air"));
            },
            |game, gate| {
                pie_on_composter(game);
                let hopper = (8, 65, 8);
                block(game, hopper, "minecraft:hopper", "");
                let mut slots = vec![None; HOPPER_SLOTS];
                slots[0] = Some(ItemStack::new(PIE, 1));
                game.world
                    .block_entities
                    .insert(hopper, BlockEntity::Chest(slots));
                gate.arm();
                game.hopper_try_move_items(hopper);
                assert!(gate.fired());
                let air = game
                    .pack
                    .assets
                    .registry
                    .default_state("minecraft:air")
                    .unwrap();
                assert_eq!(game.world.block(8, 64, 8), air);
                let containers = game.containers();
                let held = containers.get(&containers.view(hopper, false).unwrap(), 0);
                assert_eq!(held.map(|s| s.count), Some(1), "the hopper keeps the item");
            },
        );
    }

    const SWAP: &str = "item replace block 8 65 8 container.0 with minecraft:diamond";

    #[test]
    #[ignore = "daily"]
    fn a_refusal_after_the_hopper_slot_changed_leaves_the_new_item_alone() {
        with_meddler_at(
            root(),
            |host| {
                assert!(host.commands().run_command(SWAP));
            },
            |game, gate| {
                pie_on_composter(game);
                let before = game.world.block(8, 64, 8);
                let hopper = (8, 65, 8);
                block(game, hopper, "minecraft:hopper", "");
                game.world
                    .block_entities
                    .insert(hopper, BlockEntity::Chest(vec![None; HOPPER_SLOTS]));
                set_slot(game, hopper, ItemStack::new(PIE, 1));
                gate.arm_to_cancel();
                game.hopper_try_move_items(hopper);
                assert!(gate.fired());
                assert_eq!(slot(game, hopper), Some(("minecraft:diamond".into(), 1)));
                assert_eq!(game.world.block(8, 64, 8), before);
            },
        );
    }

    /// A dropper above the composter holds two pies; the listener swaps them for a diamond
    /// and refuses (`cancel`) or lets the move go on.
    fn swap_the_droppers_slot(cancel: bool) {
        with_meddler_at(
            root(),
            |host| {
                assert!(host.commands().run_command(SWAP));
            },
            move |game, gate| {
                pie_on_composter(game);
                let before = game.world.block(8, 64, 8);
                let dropper = dropper_at(game, [8, 65, 8], "down");
                set_slot(game, (8, 65, 8), ItemStack::new(PIE, 2));
                if cancel {
                    gate.arm_to_cancel();
                } else {
                    gate.arm();
                }
                game.dispense_from(BlockPos::new(8, 65, 8), dropper)
                    .unwrap();
                assert!(gate.fired());
                assert_eq!(
                    slot(game, (8, 65, 8)),
                    Some(("minecraft:diamond".into(), 1))
                );
                assert_eq!(game.world.block(8, 64, 8), before);
            },
        );
    }

    #[test]
    #[ignore = "daily"]
    fn a_refusal_after_the_dropper_slot_changed_leaves_the_new_item_alone() {
        swap_the_droppers_slot(true);
    }

    #[test]
    #[ignore = "daily"]
    fn a_dropper_slot_changed_by_a_listener_is_not_composted_or_overwritten() {
        swap_the_droppers_slot(false);
    }

    const FIX_FRAME: &str = "data merge entity @e[type=minecraft:item_frame,limit=1] {Fixed:1b}";

    #[test]
    #[ignore = "daily"]
    fn a_frame_the_listener_fixed_during_a_put_takes_nothing() {
        with_meddler_at(
            root(),
            |host| {
                assert!(host.commands().run_command(FIX_FRAME));
            },
            |game, gate| {
                game.entities.item_frames.push(frame());
                acting(game);
                *game.held_mut() = Some(ItemStack::new("minecraft:stick", 3));
                gate.arm();
                assert!(game.interact_frame(click()));
                assert!(gate.fired());
                assert!(game.entities.item_frames[0].fixed);
                assert!(game.entities.item_frames[0].item.is_none());
                assert_eq!(game.held().map(|s| s.count), Some(3));
            },
        );
    }

    #[test]
    #[ignore = "daily"]
    fn a_frame_the_listener_fixed_during_a_hit_keeps_its_item() {
        with_meddler_at(
            root(),
            |host| {
                assert!(host.commands().run_command(FIX_FRAME));
            },
            |game, gate| {
                let mut hit = frame();
                hit.item = Some(ItemStack::new("minecraft:stick", 1));
                game.entities.item_frames.push(hit);
                acting(game);
                look_at_frame(game);
                gate.arm();
                assert!(game.attack_frame());
                assert!(gate.fired());
                assert!(game.entities.item_frames[0].item.is_some());
                assert!(game.entities.dropped.is_empty());
            },
        );
    }
}
