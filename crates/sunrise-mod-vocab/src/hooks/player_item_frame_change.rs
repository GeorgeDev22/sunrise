//! The `player_item_frame_change` hook: declarations the mod API generator reads (see `hooks/mod.rs`).

pub trait Hooks {
    /// A server player is about to change an item frame (`ItemFrame.interact`, and the player's
    /// hit through `ItemFrame.hurtServer`), before the frame, the player's hand, any sound,
    /// comparator output or game event changes. `action` is `put` (the held item goes in; the
    /// click does not reach this hook in a frame that already holds one), `rotate`,
    /// `remove_item` or `break`; `item` is the item the frame holds after the change, empty when
    /// none remains (the removed item for `remove_item`), and `rotation` is the step it will
    /// have. Set `cancel` and nothing changes: the held item stays in the hand, no sound plays,
    /// no comparator or game event follows, and the click or hit is spent. Server-side.
    #[hook(
        target = "sunrise_gameplay::game::native_hooks::base::ServerGame<'_>::native_player_item_frame_change",
        dispatch = "flat",
        side = "server",
        contract = "cancel",
        out = "cancel",
        neoforge = "PlayerInteractEvent.EntityInteract (cancelable for item frames)",
        cancellable = true,
        version = 2
    )]
    fn player_item_frame_change(
        player: u128,
        name: &str,
        entity_id: u32,
        action: &str,
        item: &str,
        rotation: u8,
        cancel: &mut bool,
    );
}
