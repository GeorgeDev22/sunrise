//! A living entity's `SteppedInterpolationHandler` step on this client, and its `adjustInterpolationPosition` fit.
use super::*;
use sunrise_core::geometry::{Aabb, COLLISION_EPSILON};
use sunrise_gameplay_common::game::collision_source::{CollisionSourceGameExt1 as _, Mover};
use sunrise_level::collisions::{
    EntityCollisions, PowderSnowSubject, SceneCollisions, no_collision_with_context,
};
use sunrise_world::collision_context::CollisionContext;

#[cfg(feature = "client")]
impl crate::game::ClientGame<'_> {
    /// `CollisionGetter.noCollision(entity, bounds)` for an entity at `at`: blocks and border first, then `mover`'s entities.
    pub(in crate::game::client_side) fn interpolation_fits(
        &self,
        bounds: Aabb,
        (context, subject): (CollisionContext<'_>, PowderSnowSubject<'_>),
        at: Vec3,
        mover: Mover<'_>,
    ) -> bool {
        let scene = SceneCollisions {
            world: &self.common.world,
            binding: self.common.collision,
            subject: Some(subject),
        };
        let mut blocks =
            EntityCollisions::with_border(scene, self.common.border.geometry(), [at.x, at.z]);
        if !no_collision_with_context(&mut blocks, bounds, context) {
            return false;
        }
        // `EntityGetter.getEntityCollisions`: a box under 1e-7 (a marker stand's) meets no entity.
        if bounds.average_size() < COLLISION_EPSILON {
            return true;
        }
        let area = bounds.inflate(Vec3::new(
            COLLISION_EPSILON,
            COLLISION_EPSILON,
            COLLISION_EPSILON,
        ));
        let mut blocked = false;
        self.each_solid(mover, |c, _| blocked |= c.bounds.intersects(area));
        !blocked
    }

    /// [`Self::interpolation_fits`] for `mobs[i]` moved to `to`; `player` for another player.
    fn mob_fits_at(&self, i: usize, to: [f64; 3], player: bool) -> bool {
        let mob = &self.common.entities.mobs[i];
        let tags = &self
            .common
            .server_items
            .as_deref()
            .unwrap_or_else(|| self.common.res.items())
            .entity_type_tags;
        self.interpolation_fits(
            mob.bounds_at(Vec3::new(to[0], to[1], to[2])),
            mob.support_collision(Some(tags)),
            mob.core.position,
            Mover::Interpolated { mob, player },
        )
    }

    /// `AbstractInterpolationHandler.interpolate` for `mobs[i]`: whether it still interpolates after the step, None without one.
    pub(in crate::game::client_side) fn step_mob_interpolation(
        &mut self,
        i: usize,
        player: bool,
    ) -> Option<bool> {
        let id = self.common.entities.mobs[i].core.id as i32;
        // Out of the map for the step, so the fit query can read the whole level.
        let mut handler = self.client.remote.as_mut()?.stepped.remove(&id)?;
        let pose = mob_pos_rot(&self.common.entities.mobs[i]);
        let stepped = handler
            .step(pose, |to| self.mob_fits_at(i, to, player))
            .map(|at| {
                let m = &mut self.common.entities.mobs[i];
                place_interpolated(m, at);
                handler.placed(mob_pos_rot(m));
                handler.active()
            });
        if let Some(r) = self.client.remote.as_mut() {
            r.stepped.insert(id, handler);
        }
        stepped
    }

    /// The same step for the armor stand `armor_stands[i]`, after its `setOldPosAndRot`.
    pub(in crate::game::client_side) fn step_stand_interpolation(&mut self, i: usize) {
        let id = self.common.entities.armor_stands[i].core.id as i32;
        let handler = self
            .client
            .remote
            .as_mut()
            .and_then(|r| r.stepped.remove(&id));
        let Some(mut handler) = handler else {
            self.common.entities.armor_stands[i].interpolate(None);
            return;
        };
        let pose = |a: &sunrise_sim::entities::ArmorStand| PosRot {
            position: a.core.position.components(),
            yaw: a.yaw,
            pitch: a.pitch,
        };
        let step = handler.step(pose(&self.common.entities.armor_stands[i]), |to| {
            let a = &self.common.entities.armor_stands[i];
            self.interpolation_fits(
                a.bounds_at(Vec3::new(to[0], to[1], to[2])),
                a.support_collision(),
                a.core.position,
                Mover::Passive,
            )
        });
        let a = &mut self.common.entities.armor_stands[i];
        a.interpolate(step.map(|at| {
            let p = at.position;
            (Vec3::new(p[0], p[1], p[2]), at.yaw, at.pitch)
        }));
        if step.is_some() {
            handler.placed(pose(a));
        }
        if let Some(r) = self.client.remote.as_mut() {
            r.stepped.insert(id, handler);
        }
    }
}
