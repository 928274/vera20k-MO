//! One object's draw transform at the current binary frame, read fresh for
//! each draw and never retained across draws.

use crate::sim::game_entity::GameEntity;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct RenderPose {
    pub screen: [f32; 2],
    pub body: u16,
    pub turret: u16,
    pub barrel: u16,
    /// Bank direction read from the native SecondaryFacing owner at this
    /// binary frame, without advancing or duplicating its timer.
    pub fly_bank_direction: Option<crate::sim::movement::facing_class::RotationDirection>,
    pub angles: [f32; 2],
    pub rocket_pitch: f32,
    pub visual_lift: f32,
    pub recoil: ([f32; 2], bool),
    pub slope: Option<crate::sim::movement::slope_transition::SlopeRenderPhase>,
}

/// Fly DrawMatrix4CF632/4CF659 reads SecondaryFacing for both its cache key
/// and rotation, like its separate ShadowMatrix. PrimaryFacing may already
/// point elsewhere while the plane turns. Other locomotors keep their owner.
pub(crate) fn body_draw_facing(entity: &GameEntity, binary_frame: u32) -> u16 {
    draw_facing(
        entity.locomotor.as_ref(),
        entity.barrel_facing.as_ref(),
        &entity.body_facing,
        binary_frame,
    )
}

fn draw_facing(
    locomotor: Option<&crate::sim::movement::locomotor::LocomotorState>,
    barrel: Option<&crate::sim::movement::FacingClass>,
    body: &crate::sim::movement::FacingClass,
    binary_frame: u32,
) -> u16 {
    if locomotor
        .is_some_and(|loco| loco.active_kind() == crate::rules::locomotor_type::LocomotorKind::Fly)
    {
        barrel.map_or_else(
            || body.current(binary_frame),
            |facing| facing.current(binary_frame),
        )
    } else {
        body.current(binary_frame)
    }
}

fn fly_bank_direction(
    entity: &GameEntity,
    binary_frame: u32,
) -> Option<crate::sim::movement::facing_class::RotationDirection> {
    entity
        .locomotor
        .as_ref()
        .filter(|loco| loco.active_kind() == crate::rules::locomotor_type::LocomotorKind::Fly)
        .and_then(|_| entity.barrel_facing.as_ref())
        .and_then(|facing| facing.rotation_direction_at(binary_frame))
}

/// VERA20K-only: cancel the part of the height lift the presentation has not
/// caught up with yet, so a unit rising onto a ramp cell is drawn a few pixels
/// lower for the next handful of frames instead of snapping up at once.
///
/// Buildings and aircraft keep their exact native lift: the former have no
/// exact coordinate and the latter change height by their own smooth movement.
fn smoothed_ground_z_screen_y(entity: &GameEntity, frame: u32, drawn_y: f32) -> f32 {
    if entity.category() != crate::map::entities::EntityCategory::Unit {
        return drawn_y;
    }
    let Some(exact_z) = entity.position.exact_z_leptons() else {
        return drawn_y;
    };
    let visual_z = crate::render::locomotor_visual::drawn_z_leptons(
        entity.stable_id(),
        frame,
        exact_z,
    );
    if visual_z == exact_z {
        return drawn_y;
    }
    let lift = crate::util::native_x87::adjust_for_z_standard;
    drawn_y + (lift(exact_z) - lift(visual_z)) as f32
}

impl RenderPose {
    pub(crate) fn read(entity: &GameEntity, frame: u32) -> Self {
        let (x, y) = crate::render::locomotor_visual::screen_position(entity);
        // VERA20K-only visual smoothing of a ground-surface step. The
        // simulation's exact Z stays authoritative; see `drawn_z_leptons`.
        let y = smoothed_ground_z_screen_y(entity, frame, y);
        let body = body_draw_facing(entity, frame);
        Self {
            screen: [x, y],
            body,
            barrel: entity.barrel_elevation().current(frame),
            fly_bank_direction: fly_bank_direction(entity, frame),
            angles: entity
                .rocking
                .as_ref()
                .map_or([0.; 2], |r| r.angles_native()),
            rocket_pitch: entity
                .locomotor
                .as_ref()
                .and_then(|l| l.rocket_runtime())
                .map_or(0., |r| r.draw_pitch()),
            visual_lift: f32::from(entity.ion_blast_lift_pixels()),
            recoil: entity.voxel_recoil(),
            slope: crate::sim::movement::slope_transition::phase_for_entity(
                entity,
                frame.wrapping_sub(1),
            ),
            turret: entity
                .barrel_facing
                .as_ref()
                .map_or(body, |f| f.current(frame)),
        }
    }
}
