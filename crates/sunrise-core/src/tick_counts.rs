//! Temporary tick-work counters logged every 200 running server ticks.
use crate::fast_hash::FxHashMap;
use std::cell::Cell;
use std::fmt::Write as _;
use std::sync::{
    Mutex, OnceLock,
    atomic::{AtomicU64, Ordering},
};

pub const REPORT_INTERVAL: u64 = 200;

pub static TICKS: AtomicU64 = AtomicU64::new(0);

// 1. Natural spawning
pub static SPAWN_CHUNKS: AtomicU64 = AtomicU64::new(0);
pub static SPAWN_LOCAL_REFUSED: AtomicU64 = AtomicU64::new(0);
pub static SPAWN_STARTS: AtomicU64 = AtomicU64::new(0);
pub static SPAWN_SKIP_MIN_Y: AtomicU64 = AtomicU64::new(0);
pub static SPAWN_REJECT_CONDUCTOR: AtomicU64 = AtomicU64::new(0);
pub static SPAWN_PASSED: AtomicU64 = AtomicU64::new(0);
pub static SPAWN_CANDIDATES: AtomicU64 = AtomicU64::new(0);
pub static SPAWN_MOBS: AtomicU64 = AtomicU64::new(0);
pub static SPAWN_STARTS_BY_CAT: [AtomicU64; 8] = [const { AtomicU64::new(0) }; 8];
pub static SPAWN_PASS_BY_CAT: [AtomicU64; 8] = [const { AtomicU64::new(0) }; 8];

pub const CAT_NAMES: [&str; 8] = [
    "monster",
    "creature",
    "ambient",
    "axolotls",
    "underground_water_creature",
    "water_creature",
    "water_ambient",
    "misc",
];

// 2. Items
pub static ITEMS_TICKED: AtomicU64 = AtomicU64::new(0);
pub static ITEMS_GROUND_SLOW: AtomicU64 = AtomicU64::new(0);
pub static ITEMS_SAME_4T: AtomicU64 = AtomicU64::new(0);
pub static ITEMS_RESTING: AtomicU64 = AtomicU64::new(0);
pub static ITEMS_AGE_LT200: AtomicU64 = AtomicU64::new(0);
pub static ITEMS_AGE_200_1200: AtomicU64 = AtomicU64::new(0);
pub static ITEMS_AGE_GT1200: AtomicU64 = AtomicU64::new(0);

// 3. Mob rows
pub static SEEN_WALK_ROWS: AtomicU64 = AtomicU64::new(0);
pub static SEEN_WALK_DIFF: AtomicU64 = AtomicU64::new(0);
pub static SEEN_TURN_ROWS: AtomicU64 = AtomicU64::new(0);
pub static SEEN_TURN_DIFF: AtomicU64 = AtomicU64::new(0);
pub static MOB_SETTLE_CALLS: AtomicU64 = AtomicU64::new(0);
pub static MOB_SETTLE_DIFF: AtomicU64 = AtomicU64::new(0);

// 4. Mob turns
pub static MOB_TURNS: AtomicU64 = AtomicU64::new(0);
pub static MOB_TURN_RNG: AtomicU64 = AtomicU64::new(0);
pub static MOB_TURN_BLOCK: AtomicU64 = AtomicU64::new(0);
pub static MOB_TURN_SOUND: AtomicU64 = AtomicU64::new(0);
pub static MOB_TURN_SPAWN_REM: AtomicU64 = AtomicU64::new(0);
pub static MOB_TURN_DAMAGE: AtomicU64 = AtomicU64::new(0);
pub static MOB_TURN_CLEAN: AtomicU64 = AtomicU64::new(0);

// 5. Mob groups (sampled every REPORT_INTERVAL ticks only)
pub static MOB_GROUPS: AtomicU64 = AtomicU64::new(0);
pub static MOB_GROUP_MOBS: AtomicU64 = AtomicU64::new(0);
pub static MOB_GROUP_LARGEST: AtomicU64 = AtomicU64::new(0);

static ITEM_TICK: AtomicU64 = AtomicU64::new(0);
static ITEM_HIST: OnceLock<Mutex<FxHashMap<u32, ItemHist>>> = OnceLock::new();

struct ItemHist {
    last_tick: u64,
    samples: [(u64, [u64; 3]); 4],
}

thread_local! {
    static LAST_ITEM_FLUID: Cell<bool> = const { Cell::new(false) };
}

#[inline]
pub fn inc(counter: &AtomicU64) {
    counter.fetch_add(1, Ordering::Relaxed);
}

#[inline]
pub fn inc_cat(counters: &[AtomicU64; 8], index: usize) {
    if let Some(c) = counters.get(index) {
        c.fetch_add(1, Ordering::Relaxed);
    }
}

#[inline]
pub fn set_last_item_fluid(touched: bool) {
    LAST_ITEM_FLUID.with(|c| c.set(touched));
}

#[inline]
pub fn take_last_item_fluid() -> bool {
    LAST_ITEM_FLUID.with(|c| c.replace(false))
}

#[inline]
pub fn begin_tick() -> u64 {
    ITEM_TICK.fetch_add(1, Ordering::Relaxed);
    TICKS.fetch_add(1, Ordering::Relaxed) + 1
}

pub fn record_item(
    id: u32,
    pos_bits: [u64; 3],
    on_ground: bool,
    slow_h: bool,
    touched_fluid: bool,
    age: i32,
) {
    inc(&ITEMS_TICKED);
    if on_ground && slow_h {
        inc(&ITEMS_GROUND_SLOW);
    }
    if age < 200 {
        inc(&ITEMS_AGE_LT200);
    } else if age <= 1200 {
        inc(&ITEMS_AGE_200_1200);
    } else {
        inc(&ITEMS_AGE_GT1200);
    }
    let tick = ITEM_TICK.load(Ordering::Relaxed);
    let slot = (tick % 4) as usize;
    let map = ITEM_HIST.get_or_init(|| Mutex::new(FxHashMap::default()));
    let mut guard = match map.lock() {
        Ok(g) => g,
        Err(poisoned) => poisoned.into_inner(),
    };
    let entry = guard.entry(id).or_insert(ItemHist {
        last_tick: tick,
        samples: [(u64::MAX, [0; 3]); 4],
    });
    let (sample_tick, sample_pos) = entry.samples[slot];
    let same_4t =
        sample_tick != u64::MAX && sample_tick.saturating_add(4) == tick && sample_pos == pos_bits;
    entry.samples[slot] = (tick, pos_bits);
    entry.last_tick = tick;
    drop(guard);
    if same_4t {
        inc(&ITEMS_SAME_4T);
        if on_ground && !touched_fluid {
            inc(&ITEMS_RESTING);
        }
    }
}

pub fn record_level_groups(groups: u64, mobs: u64, largest_mobs: u64) {
    MOB_GROUPS.fetch_add(groups, Ordering::Relaxed);
    MOB_GROUP_MOBS.fetch_add(mobs, Ordering::Relaxed);
    MOB_GROUP_LARGEST.fetch_max(largest_mobs, Ordering::Relaxed);
}

fn take(c: &AtomicU64) -> u64 {
    c.swap(0, Ordering::Relaxed)
}

/// Resets all interval counters, prunes stale item histories, and formats the `COUNT ` line.
pub fn take_report() -> String {
    let ticks = take(&TICKS).max(1);
    let inv = 1.0 / ticks as f64;
    let avg = |c: &AtomicU64| take(c) as f64 * inv;

    let spawn_chunks = avg(&SPAWN_CHUNKS);
    let spawn_local_refused = avg(&SPAWN_LOCAL_REFUSED);
    let spawn_starts = avg(&SPAWN_STARTS);
    let spawn_skip_min_y = avg(&SPAWN_SKIP_MIN_Y);
    let spawn_reject_conductor = avg(&SPAWN_REJECT_CONDUCTOR);
    let spawn_passed = avg(&SPAWN_PASSED);
    let spawn_candidates = avg(&SPAWN_CANDIDATES);
    let spawn_mobs = avg(&SPAWN_MOBS);

    let items_ticked = avg(&ITEMS_TICKED);
    let items_ground_slow = avg(&ITEMS_GROUND_SLOW);
    let items_same_4t = avg(&ITEMS_SAME_4T);
    let items_resting = avg(&ITEMS_RESTING);
    let items_age_lt200 = avg(&ITEMS_AGE_LT200);
    let items_age_200_1200 = avg(&ITEMS_AGE_200_1200);
    let items_age_gt1200 = avg(&ITEMS_AGE_GT1200);

    let seen_walk_rows = avg(&SEEN_WALK_ROWS);
    let seen_walk_diff = avg(&SEEN_WALK_DIFF);
    let seen_turn_rows = avg(&SEEN_TURN_ROWS);
    let seen_turn_diff = avg(&SEEN_TURN_DIFF);
    let mob_settle_calls = avg(&MOB_SETTLE_CALLS);
    let mob_settle_diff = avg(&MOB_SETTLE_DIFF);

    let mob_turns = avg(&MOB_TURNS);
    let mob_turn_rng = avg(&MOB_TURN_RNG);
    let mob_turn_block = avg(&MOB_TURN_BLOCK);
    let mob_turn_sound = avg(&MOB_TURN_SOUND);
    let mob_turn_spawn_rem = avg(&MOB_TURN_SPAWN_REM);
    let mob_turn_damage = avg(&MOB_TURN_DAMAGE);
    let mob_turn_clean = avg(&MOB_TURN_CLEAN);

    let mob_groups = take(&MOB_GROUPS);
    let mob_group_mobs = take(&MOB_GROUP_MOBS);
    let mob_group_largest = take(&MOB_GROUP_LARGEST);
    let mob_group_largest_share = if mob_group_mobs > 0 {
        mob_group_largest as f64 / mob_group_mobs as f64
    } else {
        0.0
    };

    if let Some(map) = ITEM_HIST.get() {
        let now = ITEM_TICK.load(Ordering::Relaxed);
        let mut guard = match map.lock() {
            Ok(g) => g,
            Err(poisoned) => poisoned.into_inner(),
        };
        guard.retain(|_, entry| now.saturating_sub(entry.last_tick) <= 8);
    }

    let mut out = format!(
        "COUNT ticks={ticks} \
         spawn_chunks={spawn_chunks:.2} spawn_local_refused={spawn_local_refused:.2} \
         spawn_starts={spawn_starts:.2} spawn_skip_min_y={spawn_skip_min_y:.2} \
         spawn_reject_conductor={spawn_reject_conductor:.2} spawn_passed={spawn_passed:.2} \
         spawn_candidates={spawn_candidates:.2} spawn_mobs={spawn_mobs:.2} \
         items_ticked={items_ticked:.2} items_ground_slow={items_ground_slow:.2} \
         items_same_4t={items_same_4t:.2} items_resting={items_resting:.2} \
         items_age_lt200={items_age_lt200:.2} items_age_200_1200={items_age_200_1200:.2} \
         items_age_gt1200={items_age_gt1200:.2} \
         seen_walk_rows={seen_walk_rows:.2} seen_walk_diff={seen_walk_diff:.2} \
         seen_turn_rows={seen_turn_rows:.2} seen_turn_diff={seen_turn_diff:.2} \
         mob_settle_calls={mob_settle_calls:.2} mob_settle_diff={mob_settle_diff:.2} \
         mob_turns={mob_turns:.2} mob_turn_rng={mob_turn_rng:.2} \
         mob_turn_block={mob_turn_block:.2} mob_turn_sound={mob_turn_sound:.2} \
         mob_turn_spawn_rem={mob_turn_spawn_rem:.2} mob_turn_damage={mob_turn_damage:.2} \
         mob_turn_clean={mob_turn_clean:.2} \
         mob_groups={mob_groups} mob_group_mobs={mob_group_mobs} \
         mob_group_largest={mob_group_largest} mob_group_largest_share={mob_group_largest_share:.4}"
    );
    for (i, name) in CAT_NAMES.iter().enumerate() {
        let starts = avg(&SPAWN_STARTS_BY_CAT[i]);
        let passes = avg(&SPAWN_PASS_BY_CAT[i]);
        let _ = write!(
            out,
            " spawn_starts_{name}={starts:.2} spawn_pass_{name}={passes:.2}"
        );
    }
    out
}
