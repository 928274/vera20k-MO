//! Phobos airburst/splits production-reader and emitter regressions.

use super::*;
use crate::rules::ini_parser::IniFile;
use crate::sim::projectile::ProjectileCoord;
use crate::sim::world::intern_rule_type_ids;
use crate::util::native_x87::NativeF64Bits;

const VERSES_ZERO: &str = "Verses=0%,0%,0%,0%,0%,0%,0%,0%,0%,0%,0%";
const VERSES_FULL: &str = "Verses=100%,100%,100%,100%,100%,100%,100%,100%,100%,100%,100%";

fn rules_ini(
    parent: &str,
    child_weapon: &str,
    child_projectile: &str,
    warhead: &str,
    globals: &str,
    extra: &str,
) -> IniFile {
    rules_ini_full(
        parent,
        child_weapon,
        child_projectile,
        warhead,
        globals,
        extra,
        VERSES_FULL,
        "",
    )
}

fn rules_ini_full(
    parent: &str,
    child_weapon: &str,
    child_projectile: &str,
    warhead: &str,
    globals: &str,
    extra: &str,
    child_verses: &str,
    victim_keys: &str,
) -> IniFile {
    let text = format!(
        "[CombatDamage]\n{globals}\n\
         [VehicleTypes]\n0=SOURCE\n1=VICTIM\n\
         [AircraftTypes]\n0=PLANE\n\
         [SOURCE]\nStrength=100\nPrimary=PARENT_GUN\nSecondary=CHILD_GUN\nSpeed=4\n\
         [VICTIM]\nStrength=1000\nArmor=none\nSpeed=4\n{victim_keys}\n\
         [PLANE]\nStrength=1000\nArmor=none\nSpeed=10\n\
         [PARENT_GUN]\nProjectile=PARENT_SHOT\nWarhead=QUIET\nDamage=0\nRange=10\nSpeed=40\n\
         [CHILD_GUN]\nProjectile=CHILD_SHOT\nWarhead=CHILD_WH\nDamage=10\nSpeed=50\n\
         Bright=yes\nRange=8\n{child_weapon}\n\
         [PARENT_SHOT]\n{parent}\n\
         [CHILD_SHOT]\n{child_projectile}\n\
         [Warheads]\n0=QUIET\n1=CHILD_WH\n\
         [QUIET]\nCellSpread=0\n{VERSES_ZERO}\n\
         [CHILD_WH]\nCellSpread=0\n{child_verses}\n{warhead}\n\
         {extra}\n",
    );
    crate::sim::arena_fixture::clear_ground_ini(&text)
}

struct Scene {
    world: Simulation,
    rules: RuleSet,
    parent: u64,
    request: ProjectileDetonation,
}

fn build_scene(
    ini: &IniFile,
    source_cell: (u16, u16),
    parent_cell: (u16, u16),
    parent_z: i32,
    (rx, ry): (u16, u16),
    parent_firepower: f64,
) -> Scene {
    let mut rules = RuleSet::from_ini(ini).unwrap();
    rules.set_weapon_speed_for_test("CHILD_GUN", 50);
    rules.set_weapon_speed_for_test("PARENT_GUN", 40);
    let mut world = crate::sim::arena_fixture::rival_arena(&rules, 31);
    intern_rule_type_ids(&mut world.interner, &rules);
    world.resolve_type_handles(&rules);
    world.session.set_binary_frame_for_test(100);
    let source = world
        .spawn_object(
            "SOURCE",
            "Americans",
            source_cell.0,
            source_cell.1,
            0,
            &rules,
        )
        .unwrap();
    world.add_entity_occupancy(source);
    world
        .substrate
        .entities
        .status_mut_for_test(source)
        .unwrap()
        .set_in_playfield_for_test(true);
    let target = ProjectileTarget::Cell { rx, ry };
    let payload = ProjectilePayload::new(
        0,
        world.interner.intern("QUIET"),
        Some(world.interner.intern("PARENT_SHOT")),
        true,
    )
    .with_firepower_multiplier(NativeF64Bits::from_bits(parent_firepower.to_bits()));
    let parent = world.construct_projectile(source, target, payload, &rules);
    let position = ProjectileCoord::new(
        i32::from(parent_cell.0) * 256 + 128,
        i32::from(parent_cell.1) * 256 + 128,
        parent_z,
    );
    world
        .projectiles
        .get_mut(parent)
        .unwrap()
        .set_position_for_test(position);
    let request = ProjectileDetonation {
        projectile_id: parent,
        source_id: source,
        target,
        impact: ProjectileCoord::new(position.x + 11, position.y + 11, position.z + 10),
        payload,
        reason: crate::sim::projectile::ProjectileDetonationReason::ReachedTarget,
    };
    Scene {
        world,
        rules,
        parent,
        request,
    }
}

fn detonate(scene: &mut Scene) {
    let mut run = crate::sim::combat::world_receiver::ReceiverRun::default();
    crate::sim::combat::world_receiver::commit_projectiles(
        &mut scene.world,
        &mut run,
        &[scene.request],
        &scene.rules,
        None,
    );
    run.finish();
}

fn child_ids(scene: &Scene) -> Vec<u64> {
    scene
        .world
        .projectiles
        .iter()
        .filter(|(id, _)| **id != scene.parent)
        .map(|(id, _)| *id)
        .collect()
}

fn child_targets(scene: &Scene) -> Vec<ProjectileTarget> {
    child_ids(scene)
        .into_iter()
        .map(|id| scene.world.projectiles.get(id).unwrap().target())
        .collect()
}

#[test]
fn airburst_target_as_source_uses_cell_get_coords_on_a_bridge() {
    let ini = rules_ini(
        "Airburst=yes\nAirburstWeapon=CHILD_GUN\nCluster=1\n\
         Airburst.UseCluster=yes\nAirburst.TargetAsSource=yes\n",
        "",
        "",
        "",
        "",
        "",
    );
    let mut scene = build_scene(&ini, (6, 20), (10, 20), 600, (10, 20), 1.0);
    let cell = scene
        .world
        .map
        .resolved_terrain
        .as_mut()
        .unwrap()
        .cell_mut_for_test(10, 20)
        .unwrap();
    cell.has_bridge_deck = true;
    cell.bridge_deck_level = 4;
    cell.bridge_facts = crate::map::bridge_facts::BridgeCellFacts {
        raw_flags: crate::map::bridge_facts::BRIDGE_FLAG_STRUCTURAL,
        fixed_deck_level: Some(4),
        ..Default::default()
    };

    let ground = target_get_coords(
        &scene.world.substrate.entities,
        &scene.world.substrate.voxel_anims,
        &scene.world.terrain_objects,
        scene.world.map.resolved_terrain.as_ref(),
        &scene.world.map.shared_cell_dummy,
        ProjectileTarget::Cell { rx: 10, ry: 20 },
    )
    .unwrap();
    let flight = target_coord(
        &scene.world.substrate.entities,
        &scene.world.substrate.voxel_anims,
        &scene.world.terrain_objects,
        scene.world.map.resolved_terrain.as_ref(),
        &scene.world.map.shared_cell_dummy,
        ProjectileTarget::Cell { rx: 10, ry: 20 },
    )
    .unwrap();
    assert_ne!(ground.z, flight.z, "bridge target coord differs from GetCoords");

    detonate(&mut scene);
    let children = child_ids(&scene);
    assert_eq!(children.len(), 1);
    let child_z = scene.world.projectiles.get(children[0]).unwrap().position().z;
    assert!(
        child_z < flight.z,
        "TargetAsSource starts from GetCoords, below the bridge deck: {child_z} vs {}",
        flight.z
    );
}

#[test]
fn airburst_ranged_child_carries_the_weapon_projectile_range() {
    let ini = rules_ini(
        "Airburst=yes\nAirburstWeapon=CHILD_GUN\nCluster=1\n\
         Airburst.UseCluster=yes\n",
        "",
        "Ranged=yes\n",
        "",
        "",
        "",
    );
    let mut scene = build_scene(&ini, (6, 20), (10, 20), 600, (10, 20), 1.0);
    detonate(&mut scene);
    let children = child_ids(&scene);
    assert_eq!(children.len(), 1);
    let child = scene.world.projectiles.get(children[0]).unwrap();
    assert_eq!(
        child.payload().ares_range_for_test(),
        Some(100_000),
        "child gets the weapon's ProjectileRange default, not INT_MAX"
    );
}

#[test]
fn airburst_use_cluster_limits_the_children_to_cluster() {
    let ini = rules_ini(
        "Airburst=yes\nAirburstWeapon=CHILD_GUN\nCluster=2\n\
         Airburst.UseCluster=yes\nAirburst.RandomClusters=no\n",
        "",
        "",
        "",
        "",
        "",
    );
    let mut scene = build_scene(&ini, (6, 20), (10, 20), 600, (10, 20), 1.0);
    detonate(&mut scene);
    let targets = child_targets(&scene);
    assert_eq!(targets.len(), 2, "UseCluster keeps only Cluster children");
    assert!(
        targets
            .iter()
            .all(|target| !matches!(target, ProjectileTarget::None)),
        "evenly selected cells are real targets"
    );
}

#[test]
fn splits_spawns_the_requested_cluster() {
    let ini = rules_ini(
        "Splits=yes\nAirburstWeapon=CHILD_GUN\nCluster=6\n\
         Splits.TargetCellRange=2\nSplits.AllowRepeatTargets=no\n",
        "",
        "",
        "",
        "",
        "",
    );
    let mut scene = build_scene(&ini, (6, 20), (10, 20), 600, (10, 20), 1.0);
    detonate(&mut scene);
    let targets = child_targets(&scene);
    assert_eq!(targets.len(), 6, "Splits emits Cluster children");
    assert!(
        targets
            .iter()
            .all(|target| !matches!(target, ProjectileTarget::None)),
        "Splits children keep the cell targets"
    );
}
#[test]
fn default_airburst_spread_is_the_native_three_by_three_area() {
    let ini = rules_ini(
        "Airburst=yes\nAirburstWeapon=CHILD_GUN\nCluster=2\n",
        "",
        "",
        "",
        "",
        "",
    );
    let mut scene = build_scene(&ini, (6, 20), (10, 20), 600, (10, 20), 1.0);
    detonate(&mut scene);
    let targets = child_targets(&scene);
    assert_eq!(targets.len(), 9, "AirburstSpread defaults to 1.5 cells");
    let mut cells: Vec<(u16, u16)> = targets
        .iter()
        .map(|target| match target {
            ProjectileTarget::Cell { rx, ry } => (*rx, *ry),
            other => panic!("unexpected {other:?}"),
        })
        .collect();
    cells.sort_unstable();
    let mut expected = Vec::new();
    for ry in 19..=21 {
        for rx in 9..=11 {
            expected.push((rx, ry));
        }
    }
    expected.sort_unstable();
    assert_eq!(cells, expected, "Cluster is ignored without UseCluster");
}

/// MO's `[EurekaBlastP]` -> `[EurekaBlastFrag]` chain: the `Dropping=yes`
/// carrier explodes at EUREKA's fire coordinate, then Phobos emits one
/// `ROT=100` child per cell of `AirburstSpread=5`. The child's `MADBLASTB`
/// impacts are the visible fan of shockwaves.
fn eureka_fan_scene(parent_z: i32) -> Scene {
    let _ares = crate::rules::ares_switch::read_ares_way(true);
    let ini = rules_ini_full(
        "Airburst=yes\nAirburstWeapon=CHILD_GUN\nCluster=9\nAirburstSpread=5\n\
         AroundTarget=yes\nDropping=yes\n",
        "",
        "ROT=100\nArm=2\nAcceleration=30\nAA=yes\nAG=yes\n",
        "AnimList=MADBLASTB\n",
        "",
        "[Animations]\n0=MADBLASTB\n[MADBLASTB]\nRate=600\n",
        VERSES_FULL,
        "",
    );
    let mut scene = build_scene(&ini, (6, 20), (10, 20), parent_z, (10, 20), 1.0);
    scene.rules.set_phobos_for_test(true);
    scene.rules.set_weapon_speed_for_test("CHILD_GUN", 25);
    let art = IniFile::from_str("[MADBLASTB]\nRate=600\n");
    scene
        .rules
        .install_art_data(crate::rules::art_data::ArtRegistry::from_ini(&art));
    scene.rules.bind_anim_frame_count_for_test("MADBLASTB", 60);
    scene
}

/// Phobos `SimulatedFiringUnlimbo` (`src/Ext/Bullet/Body.cpp`) and Ares
/// `BulletClass_DetonateAt_Splits @ 0x00469EBA` call `BulletClass::MoveTo
/// @ 0x00468670` with `velocity.Z = -pBullet->Speed`. FireAt's homing
/// normalization must not shrink that vector to unit length.
#[test]
fn phobos_airburst_children_keep_the_simulated_firing_speed() {
    let mut scene = eureka_fan_scene(600);
    detonate(&mut scene);
    let children = child_ids(&scene);
    assert_eq!(children.len(), 81, "one child per cell in AirburstSpread=5");
    let speeds: Vec<u16> = children
        .iter()
        .map(|id| {
            scene
                .world
                .projectiles
                .get(*id)
                .unwrap()
                .speed_leptons_per_frame()
        })
        .collect();
    assert!(
        speeds.iter().all(|speed| *speed == 25),
        "MoveTo keeps the child weapon's Speed=25, got {speeds:?}"
    );
}

/// The same chain through production frames: without the simulated firing
/// vector the 81 children stay course-locked, fall straight down and all 81
/// `MADBLASTB` impacts pile up on the carrier's own cell. The carrier's Z is
/// MO's `[EUREKA] PrimaryFireFLH` height, not a synthetic 600-lepton tower.
#[test]
fn mo_eureka_airburst_children_fan_out_to_their_target_cells() {
    let mut scene = eureka_fan_scene(250);
    detonate(&mut scene);
    let mut flight_cells = std::collections::BTreeSet::new();
    let mut blast_cells = std::collections::BTreeSet::new();
    for _ in 1..=40 {
        let commands = scene.world.take_due_commands();
        scene
            .world
            .advance_tick(&commands, Some(&scene.rules), None, None, 33);
        for (_, projectile) in scene.world.projectiles.iter() {
            let at = projectile.position();
            flight_cells.insert((at.x / 256, at.y / 256));
        }
        for (_, anim) in scene.world.anims() {
            if scene
                .world
                .interner
                .resolve(anim.type_id())
                .eq_ignore_ascii_case("MADBLASTB")
            {
                let at = anim.world_coord();
                blast_cells.insert((at.x / 256, at.y / 256));
            }
        }
    }
    assert!(
        flight_cells.len() >= 10,
        "the children fan out over the target cells, got {flight_cells:?}"
    );
    assert!(
        blast_cells.len() >= 20,
        "each child detonates at its own cell, got {blast_cells:?}"
    );
}

/// MO's EUREKA (`[EUREKA] PrimaryFireFLH=150,0,250`) fires an invisible
/// `Dropping=` carrier. FireAt's fire coordinate keeps that FLH height even
/// when Dropping zeroes the FLH offset and VERA swaps in the firer's
/// GetCoords; losing it puts the carrier on the ground, where Phobos'
/// drop-down children all detonate on the carrier's own cell.
#[test]
fn dropping_launch_coordinate_keeps_the_flh_height() {
    let ini = crate::sim::arena_fixture::clear_ground_ini(
        "[InfantryTypes]\n0=DROPER\n\
         [DROPER]\nLocomotor={4A582744-9839-11D1-B709-00A024DDAFD1}\n\
         MovementZone=Infantry\nSpeed=4\nPrimary=DROPW\n\
         [DROPW]\nProjectile=DROPP\nWarhead=QUIET\nDamage=0\nRange=9\nSpeed=1\n\
         [DROPP]\nDropping=yes\nROT=100\n\
         [Warheads]\n0=QUIET\n[QUIET]\nVerses=0%,0%,0%,0%,0%,0%,0%,0%,0%,0%,0%\n",
    );
    let art = IniFile::from_str("[DROPER]\nPrimaryFireFLH=150,0,250\n");
    let rules = RuleSet::from_ini_with_fixed_art_for_test(&ini, &art).unwrap();
    let mut world = crate::sim::arena_fixture::rival_arena(&rules, 31);
    intern_rule_type_ids(&mut world.interner, &rules);
    world.resolve_type_handles(&rules);
    let id = world
        .spawn_object("DROPER", "Americans", 10, 20, 0, &rules)
        .unwrap();
    let fire = {
        let (actor, facing) = world
            .substrate
            .entities
            .get_mut_with_body_facing(id)
            .unwrap();
        let source = crate::sim::combat::fire_coord::FireSource::of_entity(actor, *facing, None);
        crate::sim::combat::fire_coord::fire_coordinate(
            &world.substrate.entities,
            &world.interner,
            &world.terrain_objects,
            world.map.resolved_terrain.as_ref(),
            world.session.binary_frame(),
            &rules,
            &source,
            rules.object("DROPER").unwrap(),
            0,
            0,
            crate::rules::flh::Flh::default(),
        )
    };
    let get_coords = crate::sim::combat::world_fire::object_get_coords(
        &world.substrate.entities,
        &world.substrate.voxel_anims,
        &world.terrain_objects,
        world.map.resolved_terrain.as_ref(),
        id,
    )
    .unwrap();
    assert!(
        fire.coord.z - get_coords.z >= 200,
        "the FLH height reaches the fire coordinate: flh={} get_coords={}",
        fire.coord.z,
        get_coords.z
    );
    assert_eq!(
        crate::sim::combat::world_fire::dropping_launch_z(get_coords.z, fire.coord.z),
        fire.coord.z,
        "Dropping keeps FireAt's fire-coordinate Z"
    );
}
