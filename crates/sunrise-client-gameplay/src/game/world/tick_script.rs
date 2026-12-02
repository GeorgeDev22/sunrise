//! `SUNRISE_TICK_SCRIPT=PATH` (tools/test_wire_stream_parity.py): a server's client plays a tick-indexed
//! script, the one the vanilla client plays in `VanillaTickScript.java`, so the two clients' serverbound
//! streams can be compared tick by tick. The harness writes the scenario to PATH (JSON `{"name", "ticks",
//! "steps": {"TICK": [LINE...]}}`, LINE a sunrise-ctl line: `key w down`, `mouse left click`, `look 90 0`,
//! or one of the script's own: `click-slot`, `mouse-move`, `menu-button`, `select-trade`, `beacon`,
//! `open-stats`, `close`), then creates PATH with the extension `go`. From the next client tick the script
//! plays: its first tick sends `/wire-mark`, which marks it in the capture, then each tick's lines act
//! before the tick runs, as a player's input in the frame before it; when its ticks have run, the client
//! writes the scenario's name to PATH with the extension `done`.
use super::event_loop::EventLoopCtl;
use crate::game::ClientGame;
pub(in crate::game) use sunrise_client_gameplay::tick_script::{TickScript, parse};

impl ClientGame<'_> {
    /// Before a client tick: start the scenario the harness handed over, or play this tick's lines.
    pub(in crate::game::client_side) fn tick_script_step(&mut self, event_loop: &dyn EventLoopCtl) {
        let Some(path) = self
            .client
            .tick_script
            .path()
            .map(std::path::Path::to_path_buf)
        else {
            return;
        };
        if !self.client.tick_script.playing() {
            let go = path.with_extension("go");
            if self.client.remote.is_none() || !go.exists() {
                return;
            }
            let _ = std::fs::remove_file(&go);
            let Some(script) = std::fs::read_to_string(&path).ok().and_then(|t| parse(&t)) else {
                log::warn!("Sunrise: tick script {} is not a scenario", path.display());
                return;
            };
            self.client.tick_script.start(script);
            if self.chat_abilities().allows("/wire-mark") {
                let _ = self.send_server_command("wire-mark");
            }
        }
        let Some((lines, finished)) = self.client.tick_script.advance() else {
            return;
        };
        // A tick's clicks go to the menu together, as a screen's drag does at its release (one
        // menu session, so a quick craft keeps its state from start to end).
        let mut clicks = Vec::new();
        for line in lines {
            if let Some(click) = sunrise_client_gameplay::tick_script::click(&line) {
                clicks.extend(click);
                continue;
            }
            // Any other line acts after the clicks before it, in the script's order (a beacon's
            // payment click goes before its confirm).
            self.tick_script_clicks(&mut clicks);
            if !self.tick_script_line(&line) {
                self.replay_line(&line, event_loop);
            }
        }
        self.tick_script_clicks(&mut clicks);
        if let Some(name) = finished {
            self.client.tick_script.finish();
            let _ = std::fs::write(path.with_extension("done"), name);
        }
    }
}

impl ClientGame<'_> {
    /// `click-slot` lines without a renderer: sunrise-ctl's version clicks where the slot is
    /// drawn, and `--headless` draws nothing. The vanilla driver clicks the menu itself
    /// (`MultiPlayerGameMode.handleContainerInput`), and so does this, with the tick's clicks in
    /// one batch. -999 is outside the menu.
    fn tick_script_clicks(&mut self, clicks: &mut Vec<(i16, i32, sunrise_sim::menu::Input)>) {
        if clicks.is_empty() {
            return;
        }
        let ops: Vec<_> = clicks
            .drain(..)
            .map(|(slot, button, input)| (usize::try_from(slot).ok(), button, input))
            .collect();
        self.remote_menu_ops(&ops);
    }

    /// The script's own lines, which a player does on a screen sunrise-ctl can't reach
    /// headless. False for a line sunrise-ctl plays.
    fn tick_script_line(&mut self, line: &str) -> bool {
        // `mouse-move DX DY`: the motion a grabbed pointer adds between frames
        // (MouseHandler.onMove), which the frame turns the view by, not sunrise-ctl's glide (one
        // at a time), so a move every tick counts.
        if let Some((dx, dy)) = sunrise_client_gameplay::tick_script::mouse_move(line) {
            self.client.mouse.add_motion(dx, dy);
            self.client.agent_pointer = true;
            return true;
        }
        // `menu-button N`: what a station screen does with its button (a stonecutter's recipe, a
        // loom's pattern): the menu's clickMenuButton, then handleInventoryButtonClick when the
        // menu took it.
        if let Some(button) = line
            .strip_prefix("menu-button ")
            .and_then(|n| n.trim().parse::<i32>().ok())
        {
            let mut taken = false;
            let flag = &mut taken;
            self.menu_session(|menu, env, _| {
                *flag = menu.button(env, button);
                Some(*flag)
            });
            if taken {
                self.remote_station_button(button);
            }
            return true;
        }
        // `select-trade N`: a merchant's offer button, only on a merchant's screen, as the vanilla
        // driver presses a MerchantScreen's button.
        if let Some(n) = line
            .strip_prefix("select-trade ")
            .and_then(|n| n.trim().parse::<usize>().ok())
        {
            if self
                .common
                .station
                .as_ref()
                .is_some_and(|s| s.merchant.is_some())
            {
                self.try_move_items(n);
            }
            return true;
        }
        // `beacon EFFECT`: the beacon screen's confirm with that primary power.
        if let Some(effect) = line.strip_prefix("beacon ") {
            let effect = effect.trim();
            let open = self
                .common
                .station
                .as_ref()
                .is_some_and(|s| s.kind == super::stations::Kind::Beacon);
            if let Some(i) = super::beacon::EFFECTS
                .iter()
                .position(|e| open && e.0 == effect)
            {
                self.confirm_beacon([Some(i), None]);
                self.close_beacon_screen();
            }
            return true;
        }
        match line.trim() {
            // The pause menu's Statistics button.
            "open-stats" => {
                self.open_stats();
                true
            }
            // The open screen's own close, as the vanilla driver's `screen.onClose()` (a sign
            // editor sends its text, a container its close), and nothing with no screen open.
            // sunrise-ctl's `close` sends a container close whatever is open.
            "close" => {
                self.close_screen();
                true
            }
            _ => false,
        }
    }
}
