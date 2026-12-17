//! Draw state of records the app captures (moved from
//! `render::draw_state`'s tests, which cannot reach the app).

use crate::app::presentation::frame::ObjectRecord;
use crate::map::entities::EntityCategory;
use crate::render::draw_state::*;
use crate::sim::combat::Health;
use crate::sim::game_entity::GameEntity;
use crate::sim::intern::InternedId;
use crate::sim::movement::teleport_movement::{TeleportPhase, TeleportState};

fn entity() -> GameEntity {
    GameEntity::new_at_frame_zero_for_test(
        1,
        0,
        0,
        0,
        0,
        InternedId::from_index(0),
        Health::new(100),
        InternedId::from_index(0),
        EntityCategory::Unit,
        0,
        1,
        true,
    )
    .0
}

/// The record of `entity`, an enemy's, captured for a local player whose
/// sensor covers its cell (`TechnoClass::IsSensorVisibleToPlayer`), the
/// observer the capture asks.
fn sensed_by_the_player(entity: &GameEntity) -> ObjectRecord {
    let mut sim = crate::sim::world::Simulation::new();
    *sim.interner_mut_for_test() = crate::sim::intern::test_interner();
    let viewer = sim.interner_mut_for_test().intern("SENSING-PLAYER");
    sim.session_mut_for_test()
        .set_current_house_for_test(Some(viewer));
    *sim.fog_mut_for_test() = crate::sim::vision::FogState::new(8, 8);
    let [x, y] = crate::sim::movement::ground_pose::object_center_xy(entity);
    let cell = |v| crate::util::lepton::lepton_to_cell(v) as u16;
    sim.fog_mut_for_test()
        .increment_sensor_at(viewer, cell(x), cell(y));
    sim.entities_mut_for_test().insert(entity.clone());
    crate::app::presentation::frame::PresentationFrame::of_test(
        &sim,
        crate::rules::ruleset::RuleSet::empty_for_test(),
    )
    .object(entity.stable_id())
    .cloned()
    .expect("the building has a record")
}

/// A fading building's body follows its GetVisualState (`0x004544A0`)
/// while its slot anims draw as at stage zero and fade only through the
/// `+0x178` it writes them (`0x00454E3A..0x00454E70`): at stage 11 an
/// unsensed enemy's body is gone and its anims still draw; at 15 their
/// ramp is 16 unless the player senses the building.
#[test]
fn a_fading_building_hands_its_slot_anims_a_ramp_not_its_visual_state() {
    let mut building = entity();
    building.set_category_for_test(EntityCategory::Structure);
    let mut cloak = crate::sim::cloak_disguise::CloakRuntime::new(0);
    let observer = ObserverDrawContext::default();
    for (stage, sensed, body_visible, ramp) in [
        (11, false, false, 11),
        (15, false, false, 16),
        (15, true, true, 15),
    ] {
        cloak.set_building_stage_for_test(stage);
        building.set_cloak_for_test(Some(Box::new(cloak)));
        let building = if sensed {
            sensed_by_the_player(&building)
        } else {
            ObjectRecord::of_test(&building)
        };
        let body = DrawState::for_entity(&building, 0, 3, observer);
        let anims = DrawState::for_building_slot_anims(&building, 0, 3, observer);
        assert_eq!(body.visible, body_visible, "stage {stage} body");
        assert!(anims.visible, "stage {stage} anims");
        assert_eq!(anims.state.fx_params[0], 1.0, "stage {stage} anim material");
        assert_eq!(
            building_slot_anim_ramp(&building, anims.native_visual_state),
            ramp,
            "stage {stage} ramp"
        );
    }
}

#[test]
fn teleport_adapter_uses_distinct_producer_flags() {
    let mut entity = entity();
    entity.install_teleport_state_for_test(Some(TeleportState::for_test(
        TeleportPhase::ChronoDelay,
        1,
        2,
        4,
    )));
    let state = DrawState::for_entity(
        &ObjectRecord::of_test(&entity),
        45,
        3,
        ObserverDrawContext::default(),
    )
    .state;
    assert_eq!(state.fx_flags, FX_WARP);
    assert_eq!(state.fx_params[0], 0.5);
}

/// The record of `entity` captured for a local player whose sensor covers its
/// cell, under a caller's rules (MO's `CloakingStages` / `CloakDelay`).
fn sensed_by_the_player_with_rules(
    entity: &GameEntity,
    rules: &crate::rules::ruleset::RuleSet,
) -> ObjectRecord {
    let mut sim = crate::sim::world::Simulation::new();
    *sim.interner_mut_for_test() = crate::sim::intern::test_interner();
    let viewer = sim.interner_mut_for_test().intern("SENSING-PLAYER");
    sim.session_mut_for_test()
        .set_current_house_for_test(Some(viewer));
    *sim.fog_mut_for_test() = crate::sim::vision::FogState::new(8, 8);
    let [x, y] = crate::sim::movement::ground_pose::object_center_xy(entity);
    let cell = |v| crate::util::lepton::lepton_to_cell(v) as u16;
    sim.fog_mut_for_test()
        .increment_sensor_at(viewer, cell(x), cell(y));
    sim.entities_mut_for_test().insert(entity.clone());
    crate::app::presentation::frame::PresentationFrame::of_test(&sim, rules)
        .object(entity.stable_id())
        .cloned()
        .expect("the object has a record")
}


    /// Real-machine follow-up (2026-11-22): `[General] CloakingStages=1`
    /// plus a type's `CloakingSpeed=150` hold state 1 at depth 0 for 150
    /// frames after firing. Under a real sensor grid that window must draw
    /// a fully opaque body, not the 50% ghost; only the completed state 2
    /// may become the ghost. Walks `Seen::of` through `DrawState`.
    #[test]
    fn mo_cloaking_speed_window_draws_opaque_under_the_real_sensor_grid() {
        let rules = crate::rules::ruleset::RuleSet::from_ini(
            &crate::rules::ini_parser::IniFile::from_str(
                "[General]\nCloakingStages=1\nCloakDelay=0\n",
            ),
        )
        .expect("MO cloak rules");
        let mut unit = entity();
        let mut cloak = crate::sim::cloak_disguise::CloakRuntime::new(0);
        cloak.set_state_for_test(1);
        cloak.set_depth_for_test(0);
        unit.set_cloak_for_test(Some(Box::new(cloak)));
        let record = sensed_by_the_player_with_rules(&unit, &rules);
        assert_eq!(
            record.seen.visual_character, 0,
            "state 1 / depth 0 is opaque during the CloakingSpeed window"
        );
        let body = DrawState::for_entity(&record, 0, 3, ObserverDrawContext::default());
        assert!(body.visible, "the opaque body is drawn");
        assert_eq!(body.state.fx_params[0], 1.0, "no TRANSLUCENCY_50");
        assert_eq!(body.state.fx_flags & FX_CLOAK, 0, "no FX_CLOAK");

        // Control: once a progress step has landed, the same sensed cell
        // still draws the confirmed 50% ghost.
        let mut unit = entity();
        let mut cloak = crate::sim::cloak_disguise::CloakRuntime::new(0);
        cloak.set_state_for_test(1);
        cloak.set_depth_for_test(1);
        unit.set_cloak_for_test(Some(Box::new(cloak)));
        let record = sensed_by_the_player_with_rules(&unit, &rules);
        assert_eq!(record.seen.visual_character, 3, "progress 1 keeps the ghost");
        let body = DrawState::for_entity(&record, 0, 3, ObserverDrawContext::default());
        assert_eq!(body.state.fx_params[0], 0.5, "TRANSLUCENCY_50 restored");
    }

    /// MO's `[General] CloakingStages=1` / `CloakDelay=0`: a player whose
    /// `SensorsSight=` unit really deposits the sensor grid must see a fully
    /// cloaked enemy (state 2) as the Ghost Miner's steady 50% ghost. The
    /// 2026-11-21 replay showed `cloak_state=2` for every correctly drawn
    /// ghost. Once that unit decloaks to state 0 (fire / elite cloak), the
    /// very same sensed cell must draw an opaque body instead: the 2026-11-22
    /// real-machine report had it stuck as a 50% ghost. This walks the whole
    /// chain: Unlimbo's sensor deposit, the fog lookup in `Seen::of`, and
    /// `DrawState::for_entity`.
    #[test]
    fn mo_sensed_cloak_capable_enemy_draws_a_steady_ghost_from_the_real_sensor_grid() {
        use crate::map::playfield::PlayfieldBounds;
        use crate::rules::ini_parser::IniFile;
        use crate::rules::ruleset::RuleSet;
        let rules = RuleSet::from_ini(&IniFile::from_str(
            "[General]\nCloakingStages=1\nCloakDelay=0\n\
             [VehicleTypes]\n0=SENSOR\n1=TARGET\n\
             [SENSOR]\nStrength=600\nSpeed=6\nSensors=yes\nSensorsSight=3\n\
             [TARGET]\nStrength=600\nSpeed=4\nCloakable=yes\nCloakingSpeed=1\n",
        ))
        .unwrap();
        let mut sim = crate::sim::world::Simulation::with_seed(0x5E45_0A00);
        {
            let fog = sim.fog_mut_for_test();
            fog.set_width_for_test(64);
            fog.set_height_for_test(64);
        }
        sim.set_playfield_bounds_for_test(Some(PlayfieldBounds::from_normalized_local_size(
            64, 2, 2, 56, 52,
        )));
        let viewer = sim.interner_mut_for_test().intern("Americans");
        sim.session_mut_for_test()
            .set_current_house_for_test(Some(viewer));
        sim.spawn_object_at_height("SENSOR", "Americans", 40, 30, 0, 0, &rules)
            .expect("the player's sensor unit unlimbos");
        let target = sim
            .spawn_object_at_height("TARGET", "Soviet", 40, 30, 0, 0, &rules)
            .expect("the enemy cloak-capable unit unlimbos");
        assert!(
            sim.fog().has_sensor_for_house(viewer, 40, 30),
            "Unlimbo deposits the SensorsSight circle for the local house"
        );
        // state 2 = fully cloaked, the state every real-machine ghost showed.
        let mut cloak = crate::sim::cloak_disguise::CloakRuntime::new(0);
        cloak.set_state_for_test(2);
        sim.entity_mut_for_test(target)
            .unwrap()
            .set_cloak_for_test(Some(Box::new(cloak)));
        let frame = crate::app::presentation::frame::PresentationFrame::of_test(&sim, &rules);
        let record = frame.object(target).cloned().expect("captured object");
        assert_eq!(record.seen.visual_character, 3, "the steady ghost character");
        let decision = DrawState::for_entity(&record, 0, 3, ObserverDrawContext::default());
        assert!(decision.visible, "the ghost is still drawn");
        assert_eq!(decision.state.fx_params[0], 0.5, "TRANSLUCENCY_50");
        assert_eq!(
            decision.state.native_selector_bits(),
            TRANSLUCENCY_50 as u32,
            "the same 50% selector the real-machine draw plan carried"
        );
        assert_ne!(decision.state.fx_flags & FX_CLOAK, 0, "FX_CLOAK");

        // Same unit, same sensed cell, but now fully decloaked (state 0):
        // native GetVisualState answers an opaque 0 and the ghost shortcut
        // must not keep drawing it at 50% (real-machine report 2026-11-22).
        sim.entity_mut_for_test(target)
            .unwrap()
            .cloak_mut_for_test()
            .unwrap()
            .set_state_for_test(0);
        let frame = crate::app::presentation::frame::PresentationFrame::of_test(&sim, &rules);
        let record = frame.object(target).cloned().expect("captured object");
        assert_eq!(record.seen.visual_character, 0, "decloaked unit is opaque");
        let decision = DrawState::for_entity(&record, 0, 3, ObserverDrawContext::default());
        assert!(decision.visible, "the opaque body is still drawn");
        assert_eq!(decision.state.fx_params[0], 1.0, "no TRANSLUCENCY_50");

        // Without the grid the same state-0 unit keeps its opaque native body.
        let mut plain = crate::sim::world::Simulation::with_seed(0x5E45_0A01);
        {
            let fog = plain.fog_mut_for_test();
            fog.set_width_for_test(64);
            fog.set_height_for_test(64);
        }
        plain.set_playfield_bounds_for_test(Some(PlayfieldBounds::from_normalized_local_size(
            64, 2, 2, 56, 52,
        )));
        let viewer = plain.interner_mut_for_test().intern("Americans");
        plain.session_mut_for_test()
            .set_current_house_for_test(Some(viewer));
        let alone = plain
            .spawn_object_at_height("TARGET", "Soviet", 40, 30, 0, 0, &rules)
            .unwrap();
        plain.entity_mut_for_test(alone).unwrap().set_cloak_for_test(Some(Box::new(
            crate::sim::cloak_disguise::CloakRuntime::new(0),
        )));
        let frame = crate::app::presentation::frame::PresentationFrame::of_test(&plain, &rules);
        let record = frame.object(alone).cloned().expect("captured object");
        assert_eq!(record.seen.visual_character, 0, "no sensor, no ghost");
    }

    /// The other half of the anti-cloak requirement: a sensed, *fully* cloaked
    /// enemy must also stay attackable/selectable, not just translucent.
    /// `Evaluate_Candidate`'s G7 arm, T17's explicit sensor query, target
    /// retention and `ProcessClickCoords` all read the same
    /// `sensors_by_house` grid that `Seen::of` uses, so a broken deposit or a
    /// house id mismatch would lose the ghost AND the attack order together.
    #[test]
    fn mo_sensed_fully_cloaked_enemy_stays_attackable_and_pickable() {
        use crate::map::playfield::PlayfieldBounds;
        use crate::rules::ini_parser::IniFile;
        use crate::rules::ruleset::RuleSet;
        let rules = RuleSet::from_ini(&IniFile::from_str(
            "[General]\nCloakingStages=1\nCloakDelay=0\n\
             [VehicleTypes]\n0=SENSOR\n1=TARGET\n\
             [SENSOR]\nStrength=600\nSpeed=6\nSensors=yes\nSensorsSight=3\n\
             [TARGET]\nStrength=600\nSpeed=4\nCloakable=yes\nCloakingSpeed=1\n",
        ))
        .unwrap();
        let make_sim = |seed: u64, with_sensor: bool| {
            let mut sim = crate::sim::world::Simulation::with_seed(seed);
            {
                let fog = sim.fog_mut_for_test();
                fog.set_width_for_test(64);
                fog.set_height_for_test(64);
            }
            sim.set_playfield_bounds_for_test(Some(PlayfieldBounds::from_normalized_local_size(
                64, 2, 2, 56, 52,
            )));
            let viewer = sim.interner_mut_for_test().intern("Americans");
            sim.session_mut_for_test()
                .set_current_house_for_test(Some(viewer));
            if with_sensor {
                sim.spawn_object_at_height("SENSOR", "Americans", 40, 30, 0, 0, &rules)
                    .expect("the player's sensor unit unlimbos");
            }
            let target = sim
                .spawn_object_at_height("TARGET", "Soviet", 40, 30, 0, 0, &rules)
                .expect("the enemy cloak-capable unit unlimbos");
            let mut cloak = crate::sim::cloak_disguise::CloakRuntime::new(0);
            cloak.set_state_for_test(2);
            sim.entity_mut_for_test(target)
            .unwrap()
            .set_cloak_for_test(Some(Box::new(cloak)));
            (sim, viewer, target)
        };

        let (sensed, viewer, target) = make_sim(0x5E45_0A02, true);
        let entity = sensed.entities().get(target).expect("live target");
        assert!(entity.cloak().is_some_and(|c| c.is_fully_cloaked()));
        let grid = sensed.fog().has_sensor_for_house(viewer, 40, 30);
        assert!(grid, "the player's SensorsSight circle covers the enemy cell");
        assert!(
            !crate::sim::cloak_disguise::cloak_rejects_candidate(true, grid, false),
            "Evaluate_Candidate G7 admits the fully cloaked target once sensed"
        );
        assert!(
            sensed.fog().senses_object_for_house(viewer, entity),
            "the pick and the draw read the same sensor grid"
        );
        assert!(
            crate::app::input::entity_pick::pick_admits_object(
                entity,
                sensed.entities().status(target).unwrap(),
                Some(sensed.fog()),
                Some(viewer)
            ),
            "ProcessClickCoords still admits it for an attack order"
        );
        let frame = crate::app::presentation::frame::PresentationFrame::of_test(&sensed, &rules);
        let record = frame.object(target).cloned().expect("captured object");
        assert_eq!(record.seen.visual_character, 3, "still the 50% ghost");
        let decision = DrawState::for_entity(&record, 0, 3, ObserverDrawContext::default());
        assert_eq!(decision.state.fx_params[0], 0.5, "TRANSLUCENCY_50");

        // Fail-before side: remove the deposit and the very same fully cloaked
        // unit is rejected by both the attack and the click gates.
        let (blind, blind_viewer, blind_target) = make_sim(0x5E45_0A03, false);
        let blind_entity = blind.entities().get(blind_target).expect("live target");
        let no_grid = blind.fog().has_sensor_for_house(blind_viewer, 40, 30);
        assert!(!no_grid);
        assert!(
            crate::sim::cloak_disguise::cloak_rejects_candidate(true, no_grid, false),
            "without the grid the same target is rejected"
        );
        assert!(
            !crate::app::input::entity_pick::pick_admits_object(
                blind_entity,
                blind.entities().status(blind_target).unwrap(),
                Some(blind.fog()),
                Some(blind_viewer)
            ),
            "an unsensed fully cloaked enemy stays unpickable"
        );
    }

    /// MO anti-cloak, round 5. Native `CellClass::SensorsOfHouses` keeps one
    /// counter plane per house and `IsSensorVisibleToPlayer` reads only the
    /// viewer's own plane. A `SensorsSight=` circle deposited by a neutral or
    /// allied unit therefore revealed nothing to the local player: the cloaked
    /// enemy stayed `character=5`, invisible and unpickable. The client expects
    /// such a grid to uncloak enemies as steady 50% ghosts.
    #[test]
    fn mo_neutral_sensor_grid_uncloaks_enemies_for_the_local_house() {
        use crate::map::playfield::PlayfieldBounds;
        use crate::rules::ini_parser::IniFile;
        use crate::rules::ruleset::RuleSet;
        let rules = RuleSet::from_ini(&IniFile::from_str(
            "[General]\nCloakingStages=1\nCloakDelay=0\n\
             [VehicleTypes]\n0=SENSOR\n1=TARGET\n\
             [SENSOR]\nStrength=600\nSpeed=6\nSensors=yes\nSensorsSight=3\n\
             [TARGET]\nStrength=600\nSpeed=4\nCloakable=yes\nCloakingSpeed=1\n",
        ))
        .unwrap();
        let mut sim = crate::sim::world::Simulation::with_seed(0x5E45_0A05);
        {
            let fog = sim.fog_mut_for_test();
            fog.set_width_for_test(64);
            fog.set_height_for_test(64);
        }
        sim.set_playfield_bounds_for_test(Some(PlayfieldBounds::from_normalized_local_size(
            64, 2, 2, 56, 52,
        )));
        let viewer = sim.interner_mut_for_test().intern("Americans");
        sim.session_mut_for_test()
            .set_current_house_for_test(Some(viewer));

        // The local house owns no sensor at all: a neutral grid is the only
        // deposit on the enemy's cell, and a hostile grid sits elsewhere.
        sim.spawn_object_at_height("SENSOR", "Neutral", 40, 30, 0, 0, &rules)
            .expect("the neutral sensor unit unlimbos");
        sim.spawn_object_at_height("SENSOR", "Soviet", 50, 30, 0, 0, &rules)
            .expect("the hostile sensor unit unlimbos");
        let target = sim
            .spawn_object_at_height("TARGET", "Soviet", 40, 30, 0, 0, &rules)
            .expect("the enemy cloak-capable unit unlimbos");
        let mut cloak = crate::sim::cloak_disguise::CloakRuntime::new(0);
        cloak.set_state_for_test(2);
        sim.entity_mut_for_test(target)
            .unwrap()
            .set_cloak_for_test(Some(Box::new(cloak)));

        // The presentation boundary is where the sharing graph is refreshed,
        // for both the live world's fire view and the drawn copy.
        let copy = sim.presentation_copy(Some(viewer), None);
        let shared_grid = sim.fog().has_sensor_for_house(viewer, 40, 30);
        assert!(
            shared_grid,
            "the live fog shares the neutral sensor grid with the local house"
        );
        assert!(
            !sim.fog().has_sensor_for_house(viewer, 50, 30),
            "a hostile house's sensor grid is never shared"
        );
        assert!(
            !crate::sim::cloak_disguise::cloak_rejects_candidate(true, shared_grid, false),
            "Evaluate_Candidate G7 admits the fully cloaked target once sensed"
        );
        assert!(
            copy.fog().has_sensor_for_house(viewer, 40, 30),
            "the presentation copy carries the shared neutral grid"
        );
        // A presentation copy's entity store is detached in debug builds;
        // its records are read through the frame, not the store. The live
        // entity is fine to pass to a pure fog/pick query.
        let entity = sim.entities().get(target).expect("live target");
        assert!(
            copy.fog().senses_object_for_house(viewer, entity),
            "detects_cloak sees the neutral grid in the drawn copy"
        );
        assert!(
            crate::app::input::entity_pick::pick_admits_object(
                entity,
                sim.entities().status(target).unwrap(),
                Some(copy.fog()),
                Some(viewer)
            ),
            "the fully cloaked enemy is pickable for an attack order"
        );
        let frame = crate::app::presentation::frame::PresentationFrame::of_test(&sim, &rules);
        let record = frame.object(target).cloned().expect("captured object");
        assert_eq!(record.seen.visual_character, 3, "the 50% ghost character");
    }
