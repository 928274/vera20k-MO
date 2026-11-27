use super::*;
use crate::rules::ini_parser::IniFile;
use crate::sim::house_state::HouseState;
use crate::sim::power_system::PowerState;
use crate::sim::rng::SimRng;
use serde_json::Value;

fn oracle() -> &'static Value {
    crate::test_fixture::json("tools/ai_base_building_oracle.json")
}

fn int(value: &Value) -> i64 {
    value.as_i64().unwrap()
}

fn flag(value: &Value) -> bool {
    value.as_bool().unwrap()
}

#[test]
fn suggest_new_object_matches_original_raw_factory_dispatch_table() {
    let corpus: Value = serde_json::from_str(crate::test_fixture::text(
        "tools/spatial_oracle/trigger_no_factories_events.json",
    ))
    .unwrap();
    let dispatch = &corpus["factory"]["suggest_dispatch"];
    let rules = RuleSet::from_ini(&IniFile::from_str(
        "[BuildingTypes]\n0=B\n[VehicleTypes]\n0=U\n[InfantryTypes]\n0=I\n[AircraftTypes]\n0=A\n[B]\n[U]\n[I]\n[A]\n",
    )).unwrap();
    let mut sim = Simulation::with_seed(31);
    let owner = sim.interner.intern("AI");
    let mut house = HouseState::new(owner, 0, None, false, 1000, 10);
    house.ai_production_mut().set_for_test(0, 0, true);
    for kind in [
        UnitChoiceKind::Unit,
        UnitChoiceKind::Infantry,
        UnitChoiceKind::Aircraft,
    ] {
        house.ai_unit_choices_mut().set(kind, 0);
    }
    sim.houses.register(house);
    // Original jump targets load the existing four House choices. The saved
    // byte table establishes aliases; this is control-flow/data evidence,
    // not an execution of a complete native production queue.
    for row in corpus["factory"]["rtti_name_table"].as_array().unwrap() {
        let rtti = int(&row["value"]) as i32;
        let entry = dispatch["aliases"]
            .as_array()
            .unwrap()
            .iter()
            .find(|alias| int(&alias["rtti"]) == i64::from(rtti))
            .map_or(int(&dispatch["default_entry"]), |alias| {
                int(&alias["entry"])
            });
        let expected = match entry {
            0x4fbddc => Some("B"),
            0x4fbdaf => Some("U"),
            0x4fbdc6 => Some("I"),
            0x4fbd99 => Some("A"),
            0x4fbdf3 => None,
            _ => panic!("unreviewed native jump target {entry:x}"),
        };
        assert_eq!(
            suggest_new_object(&sim, &rules, owner, rtti, false).map(|object| object.id.as_str()),
            expected,
            "{row}"
        );
    }
}

/// The oracle's BuildingTypes, in its array order, then the economy's lists
/// and the walls' types (the oracle's 13 and 14).
fn rules(advanced_prerequisite: &str) -> RuleSet {
    let text = format!(
        "[General]\nWallTower=WALLTOWER\nGDIPowerPlant=GPOWER\nNodRegularPower=NPOWER\n\
         NodAdvancedPower=NAPOWER\nThirdPowerPlant=TPOWER\nAIAlternateProductionCreditCutoff=2000\n\
         AIPickWallDefensePercent=30,50,70\n\
         [AI]\nBuildConst=YARD\nBuildBarracks=BARRA,BARRB\nBuildWeapons=WEAPA,WEAPB\n\
         ConcreteWalls=WALL\n\
         [InfantryTypes]\n[VehicleTypes]\n[AircraftTypes]\n\
         [BuildingTypes]\n0=GPOWER\n1=NPOWER\n2=NAPOWER\n3=TPOWER\n4=YARD\n5=DRAINER\n\
         6=WALLTOWER\n7=DOCK\n8=PLAIN\n9=BARRA\n10=BARRB\n11=WEAPA\n12=WEAPB\n\
         13=WALL\n14=GUARDED\n\
         [GPOWER]\nPower=100\n[NPOWER]\nPower=100\n[NAPOWER]\nPower=200\n{advanced_prerequisite}\n\
         [TPOWER]\nPower=100\n[YARD]\nConstructionYard=yes\nPower=-50\n[DRAINER]\nPower=-50\n\
         [WALLTOWER]\n[DOCK]\nNaval=yes\n[PLAIN]\n[BARRA]\n[BARRB]\n[WEAPA]\n[WEAPB]\n\
         [WALL]\nWall=yes\n[GUARDED]\nStrength=500\nProtectWithWall=yes\n"
    );
    RuleSet::from_ini_with_fixed_art_for_test(
        &crate::sim::arena_fixture::clear_ground_ini(&text),
        &IniFile::from_str("[GUARDED]\nFoundation=2x2\n"),
    )
    .unwrap()
}

fn computer_house(game_mode_nonzero: bool) -> (Simulation, InternedId) {
    let mut sim = Simulation::new();
    sim.session.set_game_mode(
        crate::sim::scenario_session::ScenarioGameMode::from_legacy_nonzero(game_mode_nonzero),
    );
    let owner = sim.interner.intern("AIHouse");
    let country = sim.interner.intern("Americans");
    sim.houses
        .register(HouseState::new(owner, 0, Some(country), false, 10_000, 10));
    (sim, owner)
}

#[test]
fn managed_ai_base_controls_reservation_and_production_together() {
    use crate::sim::scenario_session::ScenarioGameMode;

    let campaign = ScenarioGameMode::from_game_mode(0);
    let skirmish = ScenarioGameMode::from_game_mode(5);
    let campaign_rules = campaign.stock_rule_policy(None);
    let rules = rules("");
    let building = rules.object("PLAIN").unwrap();
    for (mode, policy, site_admitted, production_mode) in [
        (campaign, campaign_rules, true, 0),
        (skirmish, skirmish.stock_rule_policy(None), false, 2),
        (
            campaign,
            campaign_rules.with_uses_managed_ai_base(true),
            false,
            2,
        ),
        (campaign, campaign_rules.with_uses_ai_economy(true), true, 0),
    ] {
        let (mut sim, owner) = computer_house(false);
        sim.install_session_admission(mode, None, policy);
        sim.houses
            .get_mut(&owner)
            .unwrap()
            .economy_mut()
            .set_credits_for_test(0);

        assert_eq!(
            reserved_near(&sim, &rules, owner, building, (20, 20)),
            site_admitted,
        );
        economy_state_machine(
            &sim.interner,
            &sim.session,
            &mut sim.scenario_rng,
            &mut sim.houses,
            &sim.power_states,
            &rules,
            owner,
            true,
        );
        assert_eq!(sim.houses[&owner].ai_production().mode(), production_mode);
    }
}

/// Checks the native draws (stream `Scenario+0x218`, the range) and returns
/// the stream the port must leave: `sim`'s, advanced by those draws.
fn expect_draws(sim: &mut Simulation, draws: &[&Value], low: i32, high: i32) -> SimRng {
    if let Some(first) = draws.first() {
        *sim.scenario_rng = SimRng::answering(low, high, int(&first[4]) as i32);
    }
    let mut expected = (*sim.scenario_rng).clone();
    for draw in draws {
        assert_eq!(
            [int(&draw[1]), int(&draw[2]), int(&draw[3])],
            [0x218, i64::from(low), i64::from(high)]
        );
        expected.next_range_i32_inclusive(low, high);
    }
    expected
}

#[test]
fn the_production_mode_steps_as_native() {
    let oracle = oracle();
    let rules = rules("");
    assert_eq!(rules.general.ai_alternate_production_credit_cutoff, 2000);
    let rows = oracle["economy"].as_array().unwrap();
    for row in rows {
        assert_eq!(int(&row["cutoff"]), 2000);
        let (mut sim, owner) = computer_house(int(&row["game_mode"]) != 0);
        // The house owns the second type of each list (the oracle's too).
        let owned: Vec<(InternedId, i32)> = [("BARRB", "barracks"), ("WEAPB", "weapons")]
            .into_iter()
            .filter(|(_, list)| flag(&row[*list]))
            .map(|(name, _)| (sim.interner.intern(name), 1))
            .collect();
        let house = sim.houses.get_mut(&owner).unwrap();
        house.set_is_human_for_test(flag(&row["human"]));
        house.set_player_control_for_test(flag(&row["control"]));
        house
            .economy_mut()
            .set_credits_for_test(int(&row["money"]) as i32);
        house
            .ai_production_mut()
            .set_for_test(int(&row["mode"]) as i32, -1, true);
        house
            .tracking_mut_for_test()
            .set_for_test(0, &[], (0, 0, 0), &owned);
        let mut power_state = PowerState::default();
        power_state.set_total_output_for_test(int(&row["output"]) as i32);
        power_state.set_total_drain_for_test(int(&row["drain"]) as i32);
        sim.power_states
            .map_mut_for_test()
            .insert(owner, power_state);
        let draws: Vec<&Value> = row["draws"].as_array().unwrap().iter().collect();
        let expected = expect_draws(&mut sim, &draws, 0, 1);

        economy_state_machine(
            &sim.interner,
            &sim.session,
            &mut sim.scenario_rng,
            &mut sim.houses,
            &sim.power_states,
            &rules,
            owner,
            int(&row["kind"]) == 6,
        );

        assert_eq!(
            i64::from(sim.houses[&owner].ai_production().mode()),
            int(&row["mode_after"]),
            "{row}"
        );
        assert_eq!(
            sim.scenario_rng.logical_state(),
            expected.logical_state(),
            "{row}"
        );
    }
    // Mode 2 below the cutoff with both lists owned and enough power: two
    // kinds, two answers, output above or equal to the drain.
    assert_eq!(
        rows.iter()
            .filter(|row| !row["draws"].as_array().unwrap().is_empty())
            .count(),
        8
    );
}

#[test]
fn the_building_choice_handles_nodes_as_native() {
    let oracle = oracle();
    for row in oracle["chooser"].as_array().unwrap() {
        let prerequisite = match row["advanced_prereqs"].as_array().unwrap().as_slice() {
            [] => "",
            [index] => match int(index) {
                4 => "Prerequisite=YARD",
                -1 => "Prerequisite=POWER",
                -6 => "Prerequisite=PROC",
                other => panic!("no fixture for prerequisite {other}"),
            },
            more => panic!("no fixture for prerequisites {more:?}"),
        };
        let rules = rules(prerequisite);
        // The rows that splice a plant run the stock choice Ares replaces
        // (`0x004FE782..0x004FE893`); its gates still apply.
        if rules.ares_form()
            && row["nodes_after"].as_array().unwrap().len()
                == row["nodes"].as_array().unwrap().len() + 1
        {
            continue;
        }
        let (mut sim, owner) = computer_house(true);
        // `0x0042E820`'s answers: the house's buildings on those nodes.
        let node_buildings = row["node_buildings"].as_array().unwrap();
        if !node_buildings.is_empty() {
            crate::sim::arena_fixture::flat_ground(&mut sim, &rules);
        }
        for building in node_buildings {
            let node = &row["nodes"][int(&building[0]) as usize];
            let ty = rules.building_type_at(int(&node[0]) as i32).unwrap();
            let (x, y) = (int(&building[1]) / 256, int(&building[2]) / 256);
            sim.spawn_object(&ty.id, "AIHouse", x as u16, y as u16, 0, &rules)
                .unwrap();
        }
        let house = sim.houses.get_mut(&owner).unwrap();
        house.ai_production_mut().set_for_test(
            0,
            int(&row["choice"]) as i32,
            flag(&row["naval_allowed"]),
        );
        house.set_build_const_order_for_test(
            (0..int(&row["yards"]) as u64).map(|id| 1000 + id).collect(),
        );
        house.set_side_index_for_test(int(&row["side"]) as i32);
        house.set_difficulty_for_test(
            crate::sim::house_state::HouseDifficulty::from_native(int(&row["difficulty"]) as i32)
                .unwrap(),
        );
        house.base_plan_mut().set_nodes_for_test(
            row["nodes"]
                .as_array()
                .unwrap()
                .iter()
                .map(|node| BasePlanNode {
                    type_or_control: int(&node[0]) as i32,
                    packed_cell: pack_base_plan_cell(int(&node[1]) as i32, int(&node[2]) as i32),
                    filled: node.get(3).is_some_and(|filled| int(filled) != 0),
                    retry_count: 0,
                })
                .collect(),
        );
        let mut power_state = PowerState::default();
        power_state.set_total_output_for_test(int(&row["output"]) as i32);
        power_state.set_total_drain_for_test(int(&row["drain"]) as i32);
        power_state.start_blackout(0, int(&row["blackout"]) as i32);
        power_state.set_has_drained_power_source_for_test(flag(&row["drained_source"]));
        sim.power_states
            .map_mut_for_test()
            .insert(owner, power_state);
        let draws: Vec<&Value> = row["events"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|event| event[0] == "draw")
            .collect();
        let expected = expect_draws(&mut sim, &draws, 0, 99);

        choose_building(&mut sim, &rules, owner, None);

        let label = row["label"].as_str().unwrap();
        let house = &sim.houses[&owner];
        assert_eq!(
            i64::from(house.ai_production().building_choice()),
            int(&row["choice_after"]),
            "{label}"
        );
        let nodes: Vec<[i64; 5]> = house
            .base_plan()
            .nodes()
            .iter()
            .map(|node| {
                let (x, y) = unpack_base_plan_cell(node.packed_cell);
                [
                    i64::from(node.type_or_control),
                    i64::from(x),
                    i64::from(y),
                    i64::from(node.filled),
                    i64::from(node.retry_count),
                ]
            })
            .collect();
        let native: Vec<[i64; 5]> = row["nodes_after"]
            .as_array()
            .unwrap()
            .iter()
            .map(|node| std::array::from_fn(|field| int(&node[field])))
            .collect();
        assert_eq!(nodes, native, "{label}");
        assert_eq!(
            sim.scenario_rng.logical_state(),
            expected.logical_state(),
            "{label}"
        );
    }
}

/// The walls of `0x0050C340` for the oracle's rows: the wall type through
/// the production rules read, the nodes through [`wall_nodes`] answering
/// `0x0042E820` with the row's buildings.
#[test]
fn the_walls_match_native() {
    let oracle = oracle();
    // name, AIBasePlanningSide, ProtectWithWall, foundation, bib, native
    // width, native height.
    let types = oracle["wall_types"].as_array().unwrap();
    let rules_with = |walls: &[&str]| {
        let mut text = format!(
            "[AI]\nConcreteWalls={}\n[InfantryTypes]\n[VehicleTypes]\n[AircraftTypes]\n\
             [BuildingTypes]\n",
            walls.join(",")
        );
        for (index, ty) in types.iter().enumerate() {
            text += &format!("{index}={}\n", ty[0].as_str().unwrap());
        }
        let mut art_text = String::new();
        for ty in types {
            let foundation = crate::rules::foundation::FOUNDATION_TABLE[int(&ty[3]) as usize].name;
            text += &format!(
                "[{}]\nAIBasePlanningSide={}\nProtectWithWall={}\n",
                ty[0].as_str().unwrap(),
                int(&ty[1]),
                flag(&ty[2])
            );
            // The native corpus supplies the Foundation index in type memory.
            art_text += &format!("[{}]\nFoundation={foundation}\n", ty[0].as_str().unwrap());
        }
        RuleSet::from_ini_with_fixed_art_for_test(
            &IniFile::from_str(&text),
            &IniFile::from_str(&art_text),
        )
        .unwrap()
    };
    // The native Width and Height tables (`0x008192B8`, `0x00819310`) that
    // `0x0045EC90` and `0x0045ECA0(0)` read, for every foundation; the
    // foundation rows below execute both inside `AI_BuildWalls`. VERA's size
    // has no bib term: `Height(0)` skips the bib branch, which only the
    // oracle's bib rows exercise.
    let all = rules_with(&[]);
    for ty in types {
        let name = ty[0].as_str().unwrap();
        assert_eq!(
            crate::sim::ai_base_site::foundation_size(all.object(name).unwrap()),
            (int(&ty[5]) as i32, int(&ty[6]) as i32),
            "{name}"
        );
    }
    let mut placed = 0;
    for row in oracle["walls"].as_array().unwrap() {
        let label = row["label"].as_str().unwrap();
        let walls: Vec<&str> = row["walls"]
            .as_array()
            .unwrap()
            .iter()
            .map(|index| types[int(index) as usize][0].as_str().unwrap())
            .collect();
        let rules = rules_with(&walls);
        // A HouseType side of -1 matches only a -1 type, as no u8 side does.
        let wall = wall_type(&rules, int(&row["side"]) as i32);

        let node = |value: &Value| BasePlanNode {
            type_or_control: int(&value[0]) as i32,
            packed_cell: pack_base_plan_cell(int(&value[1]) as i32, int(&value[2]) as i32),
            filled: false,
            retry_count: 0,
        };
        let mut plan = crate::sim::base_plan::BasePlanState::default();
        plan.set_nodes_for_test(row["nodes"].as_array().unwrap().iter().map(node).collect());
        let nodes = plan.nodes();
        let buildings = row["node_buildings"].as_array().unwrap();
        // `0x0042E820`'s answers, the row's buildings: the node's cell always
        // equals the building's (`0x0041BEA0`, Location / 256), so these
        // rows' Location offsets only move where inside the cell it stands.
        let walled = wall_nodes(nodes, int(&row["index"]) as usize, wall, |at| {
            let building = buildings
                .iter()
                .find(|building| int(&building[0]) as usize == at)?;
            let ty = rules.building_type_at(nodes[at].type_or_control)?;
            let cell = (
                (int(&building[1]) / 256) as i16,
                (int(&building[2]) / 256) as i16,
            );
            ty.protect_with_wall
                .then(|| (cell, crate::sim::ai_base_site::foundation_size(ty)))
        });
        assert_eq!(i64::from(walled.is_some()), int(&row["result"]), "{label}");
        if let Some((at, walls)) = walled {
            for wall in walls {
                plan.insert_after(at, wall);
            }
            placed += 1;
        }
        let after: Vec<BasePlanNode> = row["nodes_after"]
            .as_array()
            .unwrap()
            .iter()
            .map(node)
            .collect();
        assert_eq!(plan.nodes(), after, "{label}");
    }
    assert!(placed >= 40, "{placed} rows walled");
}

#[test]
fn the_placement_retry_wait_matches_native() {
    let oracle = oracle();
    let mut general = rules("").general;
    for row in oracle["placement_delay"].as_array().unwrap() {
        general.placement_delay = f64::from_bits(row["minutes_bits"].as_u64().unwrap());
        assert_eq!(
            i64::from(general.placement_delay_frames()),
            int(&row["frames"]),
            "{row}"
        );
    }
}

/// The dormant branches the module residuals name: no retail BuildingType
/// sets `CloakGenerator=` (production reader) or `PowersUpBuilding=` (not
/// parsed; any value in the section).
#[test]
fn retail_building_types_set_no_cloak_generator_or_upgrade() {
    let Some(ini) = crate::rules::retail_ini_fixture::retail_ini("rulesmd.ini") else {
        return;
    };
    let rules =
        crate::rules::retail_ini_fixture::retail_rulesmd_rules().expect("retail rulesmd.ini");
    assert!(rules.building_ids.len() > 100);
    for name in &rules.building_ids {
        let ty = rules.object(name).unwrap();
        assert!(!ty.cloak_generator, "{name}");
        assert!(
            ini.section(name)
                .is_none_or(|section| section.get_for_test("PowersUpBuilding").is_none()),
            "{name}"
        );
    }
}

/// The retail values that decide the walls, through the production reader:
/// the percent by difficulty, and each playable side's wall type (the
/// `ConcreteWalls=` value and GAFWLL's section header both carry comments).
/// No other retail INI gamemd reads sets either key.
#[test]
fn retail_walls_by_difficulty_and_side() {
    let Some(rules) = crate::rules::retail_ini_fixture::retail_rulesmd_rules() else {
        return;
    };
    assert_eq!(rules.general.ai_pick_wall_defense_percent, [50, 25, 10]);
    assert_eq!(rules.concrete_wall_types, ["GAWALL", "NAWALL", "GAFWLL"]);
    for (side, name) in [(0, "GAWALL"), (1, "NAWALL"), (2, "GAFWLL")] {
        assert_eq!(
            wall_type(&rules, side),
            rules.building_type_index(name).unwrap(),
            "side {side}"
        );
    }
}

const EXIT_RULES: &str = "[General]\nAIAlternateProductionCreditCutoff=2000\n\
    MaximumBuildingPlacementFailures=2\n\
    [InfantryTypes]\n[AircraftTypes]\n[VehicleTypes]\n0=TANK\n\
    [BuildingTypes]\n0=YARD\n1=PLAIN\n\
    [YARD]\nStrength=1000\nConstructionYard=yes\n\
    [PLAIN]\nStrength=1000\n\
    [TANK]\nStrength=300\nSpeed=5\nLocomotor={4A582741-9839-11d1-B709-00A024DDAFD1}\n\
    [Clear]\nBuildable=yes\n";

/// A skirmish computer house with a yard at (12, 12) and one plan node, PLAIN
/// at (16, 16) with its foundation reserved, inside the fixture's
/// `In_Bounds` diamond; the finished PLAIN waits in limbo. Returns the yard
/// and the product.
fn exit_fixture() -> (Simulation, RuleSet, InternedId, u64, u64) {
    let rules = RuleSet::from_ini_with_fixed_art_for_test(
        &IniFile::from_str(EXIT_RULES),
        &IniFile::from_str("[YARD]\nFoundation=2x2\n[PLAIN]\nFoundation=2x2\n"),
    )
    .unwrap();
    let mut sim = Simulation::new();
    crate::sim::arena_fixture::flat_ground(&mut sim, &rules);
    sim.session
        .set_game_mode(crate::sim::scenario_session::ScenarioGameMode::from_legacy_nonzero(true));
    let owner = sim.interner.intern("AIHouse");
    let country = sim.interner.intern("Americans");
    sim.houses
        .register(HouseState::new(owner, 0, Some(country), false, 10_000, 10));
    let yard = sim
        .spawn_object("YARD", "AIHouse", 12, 12, 0, &rules)
        .unwrap();
    let plain = rules.building_type_index("PLAIN").unwrap();
    let house = sim.houses.get_mut(&owner).unwrap();
    house.base_plan_mut().set_nodes_for_test(vec![BasePlanNode {
        type_or_control: plain,
        packed_cell: pack_base_plan_cell(16, 16),
        filled: false,
        retry_count: 0,
    }]);
    for (x, y) in [(16, 16), (17, 16), (16, 17), (17, 17)] {
        sim.substrate
            .base_reservations
            .reserve(sim.resolved_terrain.as_ref(), x, y, 0);
    }
    let product = sim
        .construct_object_limbo_at_height(
            "PLAIN",
            "AIHouse",
            0,
            0,
            0,
            0,
            &rules,
            &mut crate::sim::world::FrameEffects::default(),
        )
        .unwrap();
    (sim, rules, owner, yard, product)
}

fn node_state(sim: &Simulation, owner: InternedId) -> Vec<((i16, i16), i32)> {
    sim.houses[&owner]
        .base_plan()
        .nodes()
        .iter()
        .map(|node| (unpack_base_plan_cell(node.packed_cell), node.retry_count))
        .collect()
}

#[test]
fn a_computer_yard_places_its_building_on_the_node_cell() {
    let (mut sim, rules, owner, yard, product) = exit_fixture();
    let plain = rules.building_type_index("PLAIN").unwrap();
    let house = sim.houses.get_mut(&owner).unwrap();
    house.economy_mut().set_credits_for_test(100);
    house.ai_production_mut().set_for_test(0, plain, true);

    let exit = exit_building(
        &mut sim,
        &rules,
        yard,
        product,
        None,
        &mut crate::sim::world::FrameEffects::default(),
    );

    assert_eq!(exit, BuildingExit::Placed);
    let building = sim.substrate.entities.get(product).unwrap();
    assert!(!building.lifecycle.in_limbo());
    assert_eq!((building.position.rx(), building.position.ry()), (16, 16));
    assert!(building.building_up(), "the placed building builds up");
    let house = &sim.houses[&owner];
    // Below the cutoff a building exit moves mode 0 to 2, and the choice is
    // forgotten.
    assert_eq!(house.ai_production().mode(), 2);
    assert_eq!(house.ai_production().building_choice(), -1);
    assert_eq!(node_state(&sim, owner), [((16, 16), 0)]);
}

/// The placed building's Unlimbo queues Construction (`TechnoClass::Unlimbo`
/// `0x006F6E2A` -> `0x0044D6BD..0x0044D6D0`) before its DiscoveredBy(owner)
/// (`0x00440E76`), whose computer arm asks Get_Mission (`0x0044D679`) and so
/// leaves it unopened. The exit commences that Construction
/// (`0x00445329..0x0044533F`). From the placement frame on, each of its
/// Updates matches the native computer `route` rows
/// (`tools/spatial_oracle/building_construction.json`), up to the opening.
#[test]
fn a_computer_yards_building_follows_the_native_computer_route() {
    use crate::sim::building_construction::native_route;
    use crate::sim::mission::{MissionId, MissionType};
    let rows = native_route::rows("computer");
    assert_eq!(rows.len(), 6);
    for row in &rows {
        let name = row["input"]["name"].as_str().unwrap();
        let (mut sim, rules, owner, yard, product) = exit_fixture();
        // The native rows run at GameSpeed 0.
        sim.session.game_options_mut_for_test().game_speed = 0;
        let plain = rules.building_type_index("PLAIN").unwrap();
        let house = sim.houses.get_mut(&owner).unwrap();
        house.economy_mut().set_credits_for_test(100);
        house.ai_production_mut().set_for_test(0, plain, true);
        sim.substrate
            .entities
            .get_mut(product)
            .unwrap()
            .bind_building_construction_control(native_route::control(row));

        let exit = exit_building(
            &mut sim,
            &rules,
            yard,
            product,
            None,
            &mut crate::sim::world::FrameEffects::default(),
        );

        assert_eq!(exit, BuildingExit::Placed, "{name}");
        let building = sim.substrate.entities.get(product).unwrap();
        assert!(
            !building.building_art.actually_placed(),
            "{name}: opened at placement"
        );
        assert_eq!(
            building.mission.current(),
            MissionId::from_known(MissionType::Construction),
            "{name}"
        );
        assert_eq!(building.mission.queued(), MissionId::NONE, "{name}");
        let placed_at = sim.session.binary_frame();
        for frame in row["frames"].as_array().unwrap() {
            let now = placed_at + frame["frame"].as_u64().unwrap() as u32;
            sim.session.set_binary_frame_for_test(now);
            sim.object_ai_visit_one(
                product,
                Some(&rules),
                &mut crate::sim::world::ObjectAiCtx::default(),
            );
            let building = sim.substrate.entities.get(product).unwrap();
            if native_route::assert_frame(building, frame, &format!("{name} frame {now}")) {
                break;
            }
        }
    }
}

#[test]
fn a_unit_of_the_house_on_the_site_makes_the_yard_try_later() {
    let (mut sim, rules, owner, yard, product) = exit_fixture();
    let tank = sim
        .spawn_object("TANK", "AIHouse", 17, 17, 0, &rules)
        .unwrap();

    for count in 1..=2 {
        let exit = exit_building(
            &mut sim,
            &rules,
            yard,
            product,
            None,
            &mut crate::sim::world::FrameEffects::default(),
        );
        assert_eq!(exit, BuildingExit::TryLater);
        assert!(
            sim.substrate
                .entities
                .get(product)
                .unwrap()
                .lifecycle
                .in_limbo()
        );
        assert_eq!(node_state(&sim, owner), [((16, 16), count)]);
    }
    assert!(sim.substrate.entities.get(tank).is_some());
    let mut retained = sim.clone();
    retained.install_session_admission(
        crate::sim::scenario_session::ScenarioGameMode::Skirmish,
        None,
        sim.session
            .rule_policy()
            .with_ai_base(crate::rules::rule_policy::AiBasePolicy::RetainAuthoredNodes),
    );
    assert_eq!(
        exit_building(
            &mut retained,
            &rules,
            yard,
            product,
            None,
            &mut crate::sim::world::FrameEffects::default(),
        ),
        BuildingExit::TryLater
    );
    assert_eq!(node_state(&retained, owner), [((16, 16), 3)]);

    // The third failure passes MaximumBuildingPlacementFailures=2: the node
    // goes.
    let exit = exit_building(
        &mut sim,
        &rules,
        yard,
        product,
        None,
        &mut crate::sim::world::FrameEffects::default(),
    );
    assert_eq!(exit, BuildingExit::TryLater);
    assert!(node_state(&sim, owner).is_empty());
}

#[test]
fn an_enemy_on_the_site_fails_the_exit_and_the_node_forgets_its_cell() {
    let (mut sim, rules, owner, yard, product) = exit_fixture();
    let enemy = sim.interner.intern("Enemy");
    sim.houses
        .register(HouseState::new(enemy, 1, None, false, 10_000, 10));
    sim.spawn_object("TANK", "Enemy", 16, 16, 0, &rules)
        .unwrap();

    let exit = exit_building(
        &mut sim,
        &rules,
        yard,
        product,
        None,
        &mut crate::sim::world::FrameEffects::default(),
    );

    assert_eq!(exit, BuildingExit::Failed);
    assert!(
        sim.substrate
            .entities
            .get(product)
            .unwrap()
            .lifecycle
            .in_limbo()
    );
    assert_eq!(node_state(&sim, owner), [((0, 0), 0)]);
}

#[test]
fn a_human_yard_places_nothing() {
    let (mut sim, rules, owner, yard, product) = exit_fixture();
    sim.houses
        .get_mut(&owner)
        .unwrap()
        .set_is_human_for_test(true);

    let exit = exit_building(
        &mut sim,
        &rules,
        yard,
        product,
        None,
        &mut crate::sim::world::FrameEffects::default(),
    );

    assert_eq!(exit, BuildingExit::Failed);
    assert!(
        sim.substrate
            .entities
            .get(product)
            .unwrap()
            .lifecycle
            .in_limbo()
    );
    assert_eq!(node_state(&sim, owner), [((16, 16), 0)]);
}

/// NPSE gives a naval producer its own vehicle choice: `0x4FBDAF -> 0xC2F130`
/// reads `House+0x16130` while the producing building is `Naval=`, and
/// `House+0x5650` otherwise. A stock game has no naval slot and keeps reading
/// the war factory's pick. `DisableParallelAIQueues=no` is the NPatch key that
/// turns the `npatch_switch` on for this fixture.
#[test]
fn a_naval_producer_reads_its_own_vehicle_choice() {
    // `FactoryType::for_production_rtti`: 1 and 40 are the unit factory RTTIs.
    let unit_type_rtti = 40;
    let rules = RuleSet::from_ini(&IniFile::from_str(
        "[BuildingTypes]\n0=B\n[VehicleTypes]\n0=U\n1=SHIP\n[General]\n\
         DisableParallelAIQueues=no\n[U]\n[SHIP]\nNaval=yes\n",
    ))
    .unwrap();
    assert!(
        rules.npatch(),
        "the fixture's NPatch key turns the switch on"
    );
    let mut sim = Simulation::with_seed(37);
    let owner = sim.interner.intern("AI");
    let mut house = HouseState::new(owner, 0, None, false, 1000, 10);
    house.ai_unit_choices_mut().set(UnitChoiceKind::Unit, 0);
    house
        .ai_unit_choices_mut()
        .set(UnitChoiceKind::NavalUnit, 1);
    sim.houses.register(house);

    assert_eq!(
        suggest_new_object(&sim, &rules, owner, unit_type_rtti, false)
            .map(|object| object.id.as_str()),
        Some("U"),
        "a land producer keeps the land channel"
    );
    let naval = suggest_new_object(&sim, &rules, owner, unit_type_rtti, true)
        .map(|object| object.id.as_str());
    assert_eq!(
        naval,
        Some("SHIP"),
        "the NPatch game's naval producer reads its own channel"
    );
}

/// Ares hook body `0x1001DDC0`: when no candidate passes CanBuild and the
/// prerequisite filter (this house has no Construction Yard), the splice takes
/// the country's first listed plant (`0x1001DEA2..0x1001DEC6`) without a draw.
#[test]
fn ares_power_plants_fall_back_to_the_first_candidate_without_a_draw() {
    let _ares = crate::rules::ares_switch::read_ares_way(true);
    let rules = RuleSet::from_ini(&IniFile::from_str(
        "[Countries]\n0=Greece\n[Greece]\nAI.PowerPlants=NAAPWR,NAPOWR\n\
         [BuildingTypes]\n0=GAPOWR\n1=NAAPWR\n2=NAPOWR\n3=RADAR\n\
         [GAPOWR]\n[NAAPWR]\n[NAPOWR]\n[RADAR]\nPower=-50\n\
         [General]\nGDIPowerPlant=GAPOWR\n",
    ))
    .expect("country power plant rules");
    let mut sim = Simulation::new();
    let country = sim.interner.intern("Greece");
    let owner = sim.interner.intern("AI");
    sim.houses
        .register(HouseState::new(owner, 0, Some(country), false, 10_000, 10));
    sim.power_states
        .map_mut_for_test()
        .insert(owner, PowerState::default());
    let before = sim.scenario_rng.logical_state();
    let radar = rules.object("RADAR").expect("consumer type");
    assert_eq!(
        super::power_plant_to_splice(&mut sim, &rules, owner, radar),
        rules.building_type_index("NAAPWR"),
    );
    assert_eq!(sim.scenario_rng.logical_state(), before, "no draw");
}

/// Phobos `[AI] EnablePowerSurplus=yes` makes House+0x160B4 `PowerSurplus`,
/// which the splice takes off the output (`0x004FE6FC..0x004FE71D`, `JLE`
/// past the splice): drain 100 plus the radar's 50 fits under 200 less 50
/// exactly, but not under 200 less 51, so that house builds a plant first.
/// Without the switch the stock `PowerSurplus=` changes nothing.
#[test]
fn phobos_spare_power_puts_a_power_plant_first() {
    let (mut sim, owner) = computer_house(true);
    let mut power = PowerState::default();
    power.set_total_output_for_test(200);
    power.set_total_drain_for_test(100);
    sim.power_states.map_mut_for_test().insert(owner, power);
    for (ai, plant) in [
        ("PowerSurplus=51", None),
        ("EnablePowerSurplus=yes\nPowerSurplus=50", None),
        ("EnablePowerSurplus=yes\nPowerSurplus=51", Some("GAPOWR")),
    ] {
        let rules = RuleSet::from_ini(&IniFile::from_str(&format!(
            "[BuildingTypes]\n0=GAPOWR\n1=RADAR\n[GAPOWR]\nPower=200\n[RADAR]\nPower=-50\n\
             [General]\nGDIPowerPlant=GAPOWR\n[AI]\n{ai}\n"
        )))
        .expect("spare power rules");
        assert_eq!(
            rules.phobos(),
            ai.starts_with("Enable") || crate::rules::PHOBOS_ENABLED
        );
        let radar = rules.object("RADAR").expect("consumer type");
        assert_eq!(
            super::power_plant_to_splice(&mut sim, &rules, owner, radar),
            plant.and_then(|name| rules.building_type_index(name)),
            "{ai:?}"
        );
    }
}

/// Retail rules through the production layers: no retail country sets
/// `AI.PowerPlants=`, so with Ares a Soviet computer house is offered
/// `[NodRegularPower, NodAdvancedPower]`, NAPOWR and NANRCT
/// (`0x1001BD6C..0x1001BD8C`). With its Construction Yard and Battle Lab
/// (NANRCT's `Prerequisite=NATECH,NACNST`) both pass, and one
/// `Randomizer(0, 1)` on Scenario+0x218 picks the reactor. Stock gamemd
/// always splices NAPOWR here.
#[test]
fn ares_retail_soviet_computer_draws_between_both_nod_plants() {
    let _ares = crate::rules::ares_switch::read_ares_way(true);
    let Some(retail) = crate::rules::retail_ini_fixture::retail_battle_rules() else {
        return;
    };
    let rules = retail.rules;
    let plants = &rules.general.building_types;
    assert_eq!(plants.nod_regular_power.as_deref(), Some("NAPOWR"));
    assert_eq!(plants.nod_advanced_power.as_deref(), Some("NANRCT"));
    let mut sim = crate::sim::arena_fixture::rival_arena(&rules, 7);
    let owner = sim.interner.intern("Russians");
    sim.houses
        .get_mut(&owner)
        .unwrap()
        .set_side_index_for_test(1);
    for (name, x) in [("NACNST", 4), ("NATECH", 12)] {
        sim.spawn_object_at_height(name, "Russians", x, 4, 0, 0, &rules)
            .unwrap_or_else(|| panic!("{name} spawns"));
    }
    sim.power_states
        .map_mut_for_test()
        .insert(owner, PowerState::default());
    *sim.scenario_rng = SimRng::answering(0, 1, 1);
    let mut expected = sim.scenario_rng.clone();
    expected.next_range_i32_inclusive(0, 1);
    let radar = rules.object("NARADR").expect("retail NARADR");
    assert_eq!(
        super::power_plant_to_splice(&mut sim, &rules, owner, radar),
        rules.building_type_index("NANRCT"),
    );
    assert_eq!(
        sim.scenario_rng.logical_state(),
        expected.logical_state(),
        "one Randomizer(0, 1)"
    );
}

/// One Allied-style country with `AI.PowerPlants=PLANT,UPGRADE`, a built
/// Construction Yard and one bare host plant. The two VERA20K opt-in flags
/// are set directly here; their INI parsing has its own test in `ruleset.rs`.
fn ares_power_plant_scene(aggressive: bool, fix: bool) -> (RuleSet, Simulation, InternedId) {
    let mut rules = RuleSet::from_ini(&crate::sim::arena_fixture::clear_ground_ini(
        "[Countries]\n0=Greece\n[Greece]\nAI.PowerPlants=PLANT,UPGRADE\n\
         [BuildingTypes]\n0=PLANT\n1=UPGRADE\n2=RADAR\n3=YARD\n\
         [PLANT]\nPower=100\nUpgrades=1\nTechLevel=1\nOwner=Greece\n\
         [UPGRADE]\nPowersUpBuilding=PLANT\nAIBuildThis=yes\nTechLevel=7\nOwner=Greece\n\
         [RADAR]\nPower=-50\nOwner=Greece\n\
         [YARD]\nFactory=BuildingType\nConstructionYard=yes\nOwner=Greece\n\
         [General]\nGDIPowerPlant=PLANT\nBuildConst=YARD\n",
    ))
    .expect("country power plant rules");
    rules.general.ai_aggressive_power_upgrades = aggressive;
    rules.general.ai_fix_power_upgrades = fix;
    let mut sim = crate::sim::arena_fixture::rival_arena(&rules, 7);
    let owner = sim.interner.intern("Russians");
    let country = sim.interner.intern("Greece");
    sim.houses
        .get_mut(&owner)
        .unwrap()
        .set_country_for_test(Some(country));
    let yard = sim
        .spawn_object_at_height("YARD", "Russians", 4, 4, 0, 0, &rules)
        .expect("construction yard spawns");
    let host = sim
        .spawn_object_at_height("PLANT", "Russians", 10, 4, 0, 0, &rules)
        .expect("host plant spawns");
    sim.append_house_base_building_for_test(host);
    sim.houses
        .get_mut(&owner)
        .unwrap()
        .set_build_const_order_for_test(vec![yard]);
    sim.power_states
        .map_mut_for_test()
        .insert(owner, PowerState::default());
    (rules, sim, owner)
}

/// `0x1001DDC0`: both candidates pass, so the native uniform draw decides.
/// Without the opt-in boost an upgrade gets exactly its share of the splices,
/// as in the original game.
#[test]
fn ares_power_plants_draw_uniformly_by_default() {
    let _ares = crate::rules::ares_switch::read_ares_way(true);
    let (rules, mut sim, owner) = ares_power_plant_scene(false, false);
    let radar = rules.object("RADAR").expect("consumer type");
    for (answer, expected) in [(0, "PLANT"), (1, "UPGRADE")] {
        *sim.scenario_rng = SimRng::answering(0, 1, answer);
        let mut expected_rng = sim.scenario_rng.clone();
        expected_rng.next_range_i32_inclusive(0, 1);
        assert_eq!(
            super::power_plant_to_splice(&mut sim, &rules, owner, radar),
            rules.building_type_index(expected),
            "the draw answers {answer}"
        );
        assert_eq!(
            sim.scenario_rng.logical_state(),
            expected_rng.logical_state(),
            "one Randomizer(0, 1)"
        );
    }
}

/// `[AI] VERA20K.AggressivePowerUpgrades=yes`: the installable upgrade wins
/// even when the native draw would have picked the plain plant. The draw
/// still runs, so the Scenario RNG cadence is unchanged.
#[test]
fn the_aggressive_power_upgrades_key_prefers_an_upgrade() {
    let _ares = crate::rules::ares_switch::read_ares_way(true);
    let (rules, mut sim, owner) = ares_power_plant_scene(true, false);
    *sim.scenario_rng = SimRng::answering(0, 1, 0);
    let mut expected_rng = sim.scenario_rng.clone();
    expected_rng.next_range_i32_inclusive(0, 1);
    let radar = rules.object("RADAR").expect("consumer type");
    assert_eq!(
        super::power_plant_to_splice(&mut sim, &rules, owner, radar),
        rules.building_type_index("UPGRADE"),
    );
    assert_eq!(
        sim.scenario_rng.logical_state(),
        expected_rng.logical_state(),
        "one Randomizer(0, 1)"
    );
}

/// The no-candidate fallback (`0x1001DEA2..0x1001DEC6`) must skip an upgrade
/// when the house owns no host: splicing it would again produce a node that
/// can never be placed.
#[test]
fn ares_power_plant_fallback_skips_an_upgrade_without_a_host() {
    let _ares = crate::rules::ares_switch::read_ares_way(true);
    let rules = RuleSet::from_ini(&IniFile::from_str(
        "[Countries]\n0=Greece\n[Greece]\nAI.PowerPlants=UPGRADE,PLANT\n\
         [BuildingTypes]\n0=UPGRADE\n1=PLANT\n2=RADAR\n\
         [UPGRADE]\nPowersUpBuilding=PLANT\nAIBuildThis=yes\n[PLANT]\n\
         [RADAR]\nPower=-50\n[General]\nGDIPowerPlant=PLANT\n",
    ))
    .expect("country power plant rules");
    let mut sim = Simulation::new();
    let country = sim.interner.intern("Greece");
    let owner = sim.interner.intern("AI");
    sim.houses.register(HouseState::new(
        owner,
        0,
        Some(country),
        false,
        10_000,
        10,
    ));
    sim.power_states
        .map_mut_for_test()
        .insert(owner, PowerState::default());
    let radar = rules.object("RADAR").expect("consumer type");
    assert_eq!(
        super::power_plant_to_splice(&mut sim, &rules, owner, radar),
        rules.building_type_index("PLANT"),
    );
}

/// With both keys off, a bare host with power to spare gets no upgrade: the
/// original game's splice waits for a shortage, and the MO-only accelerated
/// splice is disabled.
#[test]
fn no_upgrade_is_spliced_without_a_shortage_by_default() {
    let _ares = crate::rules::ares_switch::read_ares_way(true);
    let (rules, mut sim, owner) = ares_power_plant_scene(false, false);
    let plant = rules.object("PLANT").expect("host plant type");
    assert_eq!(
        super::power_plant_to_splice(&mut sim, &rules, owner, plant),
        None,
        "the stock splice needs a shortage"
    );
    assert_eq!(
        super::upgrade_to_splice(&sim, &rules, owner, plant),
        None,
        "the accelerated splice is opt-in"
    );
}

/// With the boost on, the turbine's own host node is the moment to install
/// it. A bare host with power to spare would otherwise never see a turbine:
/// the first turbine removes the shortage that the stock splice waits for.
#[test]
fn a_host_power_plant_node_splices_an_upgrade_without_a_power_shortage() {
    let _ares = crate::rules::ares_switch::read_ares_way(true);
    let (rules, mut sim, owner) = ares_power_plant_scene(true, false);
    let plant = rules.object("PLANT").expect("host plant type");
    let upgrade = rules.building_type_index("UPGRADE").expect("upgrade index");
    assert_eq!(
        super::power_plant_to_splice(&mut sim, &rules, owner, plant),
        None,
        "the stock splice needs a shortage"
    );
    assert_eq!(
        super::upgrade_to_splice(&sim, &rules, owner, plant),
        Some(upgrade)
    );
    let consumer = rules.object("RADAR").expect("consumer type");
    assert_eq!(
        super::upgrade_to_splice(&sim, &rules, owner, consumer),
        None,
        "only the upgrade's host triggers the splice"
    );
}

/// One open upgrade node at a time: without this guard every revisit of a
/// plant node would push another upgrade in front of it forever.
#[test]
fn an_open_upgrade_node_blocks_a_second_splice() {
    let _ares = crate::rules::ares_switch::read_ares_way(true);
    let (rules, mut sim, owner) = ares_power_plant_scene(true, false);
    let upgrade = rules.building_type_index("UPGRADE").expect("upgrade index");
    sim.houses
        .get_mut(&owner)
        .unwrap()
        .base_plan_mut()
        .set_nodes_for_test(vec![BasePlanNode {
            type_or_control: upgrade,
            packed_cell: 0,
            filled: false,
            retry_count: 0,
        }]);
    let plant = rules.object("PLANT").expect("host plant type");
    assert_eq!(super::upgrade_to_splice(&sim, &rules, owner, plant), None);
}

/// End-to-end: `AI_Choose_Building` meets a plant node and splices the
/// turbine in front of it, leaving the choice open for the next tick.
#[test]
fn choose_building_splices_an_upgrade_ahead_of_the_host_plant() {
    let _ares = crate::rules::ares_switch::read_ares_way(true);
    let (rules, mut sim, owner) = ares_power_plant_scene(true, false);
    let plant = rules.building_type_index("PLANT").expect("plant index");
    let upgrade = rules.building_type_index("UPGRADE").expect("upgrade index");
    sim.houses
        .get_mut(&owner)
        .unwrap()
        .base_plan_mut()
        .set_nodes_for_test(vec![BasePlanNode {
            type_or_control: plant,
            packed_cell: 0,
            filled: false,
            retry_count: 0,
        }]);
    super::choose_building(&mut sim, &rules, owner, None);
    let house = &sim.houses[&owner];
    let nodes = house.base_plan().nodes();
    assert_eq!(nodes.len(), 2, "one upgrade spliced ahead of the plant");
    assert_eq!(nodes[0].type_or_control, upgrade);
    assert_eq!(nodes[1].type_or_control, plant);
    assert_eq!(
        house.ai_production().building_choice(),
        -1,
        "the splice does not consume the choice"
    );
}

// --- `AIBuildThis=yes` upgrade nodes in the one-shot Recalc ----------------

/// A full `[AI]` tail plus a host, its upgrade and a Construction Yard. The
/// host's `Power=` is the switch for the original game's upgrade defect.
fn upgrade_plan_rules(host_power: i32, upgrade_power: i32) -> RuleSet {
    let text = format!(
        "[Countries]\n0=Greece\n[General]\n\
         [AI]\nBaseSizeAdd=5\nRefineryRatio=.5\nRefineryLimit=10\n\
         BuildPower=POWER\nBuildRefinery=REF\nBuildBarracks=BARR\nBuildWeapons=WEAP\n\
         BuildDefense=DEF\nBuildAA=AA\nBuildPDefense=TESLA\nBuildHelipad=HELI\n\
         [BuildingTypes]\n0=POWER\n1=REF\n2=BARR\n3=WEAP\n4=DEF\n5=AA\n\
         6=TESLA\n7=HELI\n8=HOST\n9=UPGRADE\n10=YARD\n\
         [POWER]\nPower=100\n[REF]\n[BARR]\n[WEAP]\n[DEF]\n[AA]\n[TESLA]\n[HELI]\n\
         [HOST]\nPower={host_power}\nUpgrades=1\nTechLevel=1\nOwner=Greece\nAIBuildThis=yes\n\
         [UPGRADE]\nPowersUpBuilding=HOST\nPower={upgrade_power}\nAIBuildThis=yes\n\
         TechLevel=7\nOwner=Greece\n\
         [YARD]\nFactory=BuildingType\nConstructionYard=yes\nOwner=Greece\n"
    );
    RuleSet::from_ini(&crate::sim::arena_fixture::clear_ground_ini(&text))
        .expect("upgrade plan rules")
}

fn upgrade_plan_scene(
    host_power: i32,
    upgrade_power: i32,
    fix: bool,
    with_host: bool,
) -> (RuleSet, Simulation, InternedId) {
    let mut rules = upgrade_plan_rules(host_power, upgrade_power);
    rules.general.ai_fix_power_upgrades = fix;
    let mut sim = crate::sim::arena_fixture::rival_arena(&rules, 7);
    let owner = sim.interner.intern("Russians");
    let country = sim.interner.intern("Greece");
    sim.houses
        .get_mut(&owner)
        .unwrap()
        .set_country_for_test(Some(country));
    let yard = sim
        .spawn_object_at_height("YARD", "Russians", 4, 4, 0, 0, &rules)
        .expect("construction yard spawns");
    sim.houses
        .get_mut(&owner)
        .unwrap()
        .set_build_const_order_for_test(vec![yard]);
    if with_host {
        let host = sim
            .spawn_object_at_height("HOST", "Russians", 10, 4, 0, 0, &rules)
            .expect("host spawns");
        sim.append_house_base_building_for_test(host);
    }
    (rules, sim, owner)
}

fn upgrade_node(index: i32, filled: bool, packed_cell: u32) -> BasePlanNode {
    BasePlanNode {
        type_or_control: index,
        packed_cell,
        filled,
        retry_count: 0,
    }
}

/// The one-shot Recalc keeps the upgrade node in the plan but defers it while
/// no host exists; the original's per-tick recalc would re-derive it later.
#[test]
fn an_upgrade_node_waits_for_an_installable_host() {
    let (rules, mut sim, owner) = upgrade_plan_scene(100, -50, false, false);
    let upgrade = rules.building_type_index("UPGRADE").unwrap();
    sim.houses
        .get_mut(&owner)
        .unwrap()
        .base_plan_mut()
        .set_nodes_for_test(vec![upgrade_node(upgrade, false, 0)]);
    assert_eq!(
        super::find_node(&mut sim, &rules, owner, -1, None),
        None,
        "no host with a free slot yet"
    );
    let host = sim
        .spawn_object_at_height("HOST", "Russians", 10, 4, 0, 0, &rules)
        .expect("host spawns");
    sim.append_house_base_building_for_test(host);
    assert_eq!(
        super::find_node(&mut sim, &rules, owner, -1, None),
        Some(0),
        "the host opens the upgrade node"
    );
}

/// `[AI] VERA20K.FixPowerUpgrades=no` reproduces the documented YR defect:
/// with a host that has no positive `Power=`, the computer never takes the
/// `AIBuildThis=yes` upgrade node. `yes` repairs it.
#[test]
fn the_fix_power_upgrades_key_admits_a_negative_power_host() {
    let (mut rules, sim, owner) = upgrade_plan_scene(-10, -50, false, true);
    let upgrade = rules.building_type_index("UPGRADE").unwrap();
    let node = upgrade_node(upgrade, false, 0);
    assert!(
        !super::upgrade_node_ready(&sim, &rules, owner, &node),
        "the original defect stands with the key off"
    );
    rules.general.ai_fix_power_upgrades = true;
    assert!(
        super::upgrade_node_ready(&sim, &rules, owner, &node),
        "the opt-in fix admits the upgrade"
    );
}

/// The same key also repairs the other half of the defect: after the host is
/// rebuilt, a filled upgrade node whose installed type is gone may be
/// planned again, without the stock `AIRestrictReplaceTime` wait.
#[test]
fn the_fix_key_replans_a_filled_upgrade_node() {
    for (fix, expected) in [(false, None), (true, Some(0))] {
        let (rules, mut sim, owner) = upgrade_plan_scene(100, -50, fix, true);
        sim.session.set_game_mode(
            crate::sim::scenario_session::ScenarioGameMode::from_legacy_nonzero(true),
        );
        let upgrade = rules.building_type_index("UPGRADE").unwrap();
        sim.houses
            .get_mut(&owner)
            .unwrap()
            .base_plan_mut()
            .set_nodes_for_test(vec![upgrade_node(
                upgrade,
                true,
                pack_base_plan_cell(10, 4),
            )]);
        assert_eq!(
            super::find_node(&mut sim, &rules, owner, -1, None),
            expected,
            "fix={fix}"
        );
    }
}

/// A deferred upgrade node is not unfinished work: `find_node` skips it, so
/// the `[AI]` base-size tail must still be able to append. Without this the
/// whole base freezes at its initial plan.
#[test]
fn a_deferred_upgrade_node_does_not_block_base_expansion() {
    let (rules, mut sim, owner) = upgrade_plan_scene(-10, -50, false, false);
    sim = with_rival(sim, 10);
    let power = rules.building_type_index("POWER").unwrap();
    let upgrade = rules.building_type_index("UPGRADE").unwrap();
    sim.houses
        .get_mut(&owner)
        .unwrap()
        .base_plan_mut()
        .set_nodes_for_test(vec![
            upgrade_node(power, true, 0),
            upgrade_node(upgrade, false, 0),
        ]);
    assert!(
        super::expand_base_plan_if_needed(&mut sim, &rules, owner),
        "the tail still appends a node"
    );
    assert_eq!(
        sim.houses.get(&owner).unwrap().base_plan().nodes().len(),
        3
    );
}

fn upgrade_path_rules() -> RuleSet {
    RuleSet::from_ini(&crate::sim::arena_fixture::clear_ground_ini(
        "[BuildingTypes]\n0=PLANT\n1=UPGRADE\n\
         [PLANT]\nPower=100\nUpgrades=1\n\
         [UPGRADE]\nPowersUpBuilding=PLANT\nPowersUpToLevel=-1\nAIBuildThis=yes\n",
    ))
    .expect("upgrade rules")
}

fn upgrade_path_scene(rules: &RuleSet) -> (Simulation, InternedId, u64) {
    let mut sim = crate::sim::arena_fixture::rival_arena(rules, 7);
    let owner = sim.interner.intern("Russians");
    let host = sim
        .spawn_object_at_height("PLANT", "Russians", 10, 4, 0, 0, rules)
        .expect("host plant spawns");
    sim.append_house_base_building_for_test(host);
    (sim, owner, host)
}

/// `0x00444F65..0x004451AA`: the computer's upgrade takes its host's cell,
/// not a base-perimeter site that has no host to install onto.
#[test]
fn an_upgrade_takes_its_host_cell_instead_of_a_perimeter_site() {
    let rules = upgrade_path_rules();
    let (mut sim, owner, host) = upgrade_path_scene(&rules);
    let upgrade = rules.object("UPGRADE").expect("upgrade type");
    let (host_id, host_cell) =
        super::upgrade_host_site(&sim, &rules, owner, upgrade).expect("a free host slot");
    assert_eq!(host_id, host);
    assert_eq!(
        super::building_site(&mut sim, &rules, owner, upgrade, None),
        host_cell,
    );
}

/// `0x0042E820`'s `PowersUpBuilding=` arm: an installed upgrade satisfies
/// its node. Without it `find_node` would splice the same node forever,
/// since the product is consumed and leaves no building object.
#[test]
fn an_installed_upgrade_satisfies_its_base_plan_node() {
    let rules = upgrade_path_rules();
    let (mut sim, owner, host) = upgrade_path_scene(&rules);
    let index = rules
        .building_type_index("UPGRADE")
        .expect("upgrade index");
    let node = BasePlanNode {
        type_or_control: index,
        packed_cell: pack_base_plan_cell(10, 4),
        filled: false,
        retry_count: 0,
    };
    assert!(
        !super::node_satisfied(&sim, &rules, owner, &node, None),
        "no upgrade is installed yet"
    );
    let product = sim
        .construct_object_limbo_at_height(
            "UPGRADE",
            "Russians",
            10,
            4,
            0,
            0,
            &rules,
            &mut FrameEffects::default(),
        )
        .expect("upgrade product");
    assert!(
        sim.try_install_building_upgrade(
            product,
            host,
            &rules,
            crate::sim::world::UninitContext::new(&rules),
        ),
        "the upgrade installs on its host"
    );
    assert!(
        super::node_satisfied(&sim, &rules, owner, &node, None),
        "the installed upgrade satisfies its node"
    );
}

/// A turbine installed on one plant must not satisfy the node of another.
/// Reading "any host of the house carries the upgrade" caps a computer base
/// at one turbine: every later upgrade node is marked done on sight.
#[test]
fn an_upgrade_node_is_satisfied_only_by_its_own_host() {
    let rules = upgrade_path_rules();
    let (mut sim, owner, host) = upgrade_path_scene(&rules);
    sim.spawn_object_at_height("PLANT", "Russians", 14, 4, 0, 0, &rules)
        .expect("second host plant spawns");
    let index = rules
        .building_type_index("UPGRADE")
        .expect("upgrade index");
    let node = |packed_cell| BasePlanNode {
        type_or_control: index,
        packed_cell,
        filled: false,
        retry_count: 0,
    };
    let first_cell = pack_base_plan_cell(10, 4);
    let second_cell = pack_base_plan_cell(14, 4);
    assert!(
        !super::node_satisfied(&sim, &rules, owner, &node(0), None),
        "an unassigned node is not built"
    );
    let product = sim
        .construct_object_limbo_at_height(
            "UPGRADE",
            "Russians",
            10,
            4,
            0,
            0,
            &rules,
            &mut FrameEffects::default(),
        )
        .expect("upgrade product");
    assert!(
        sim.try_install_building_upgrade(
            product,
            host,
            &rules,
            crate::sim::world::UninitContext::new(&rules),
        ),
        "the upgrade installs on the first host"
    );
    assert!(
        super::node_satisfied(&sim, &rules, owner, &node(first_cell), None),
        "the host at the node's cell carries the upgrade"
    );
    assert!(
        !super::node_satisfied(&sim, &rules, owner, &node(second_cell), None),
        "a bare host does not satisfy another node"
    );
    assert!(
        !super::node_satisfied(&sim, &rules, owner, &node(0), None),
        "a node with no host cell still waits for its installation"
    );
}

/// `0x00445614`: the exit's Unlimbo consumes the upgrade onto its host,
/// bypassing the ordinary clear-to-build test (the host's cell is occupied).
#[test]
fn the_computer_exit_installs_an_upgrade_onto_its_host() {
    let rules = upgrade_path_rules();
    let (mut sim, owner, host) = upgrade_path_scene(&rules);
    let upgrade = rules.object("UPGRADE").expect("upgrade type");
    let (_, site) =
        super::upgrade_host_site(&sim, &rules, owner, upgrade).expect("a free host slot");
    let product = sim
        .construct_object_limbo_at_height(
            "UPGRADE",
            "Russians",
            u16::try_from(site.0).unwrap(),
            u16::try_from(site.1).unwrap(),
            0,
            0,
            &rules,
            &mut FrameEffects::default(),
        )
        .expect("upgrade product");
    assert!(
        super::place_building(
            &mut sim,
            &rules,
            owner,
            upgrade,
            product,
            site,
            None,
            &mut FrameEffects::default(),
        ),
        "the exit installs the upgrade"
    );
    let installed = sim.interner.get("UPGRADE").expect("upgrade id");
    assert!(
        sim.substrate
            .entities
            .get(host)
            .expect("host still stands")
            .building_upgrades()
            .types()
            .iter()
            .any(|entry| *entry == Some(installed)),
        "the host carries the installed upgrade"
    );
}

// --- `[AI]` base-size tail (ReadAI672AE0) ---------------------------------

fn ai_tail_rules(tail: &str) -> RuleSet {
    let text = format!(
        "[General]\n[AI]\nBuildPower=POWER\nBuildRefinery=REF\nBuildBarracks=BARR\n\
         BuildWeapons=WEAP\nBuildDefense=DEF\nBuildAA=AA\nBuildPDefense=TESLA\n\
         BuildHelipad=HELI\n{tail}\
         [BuildingTypes]\n0=POWER\n1=REF\n2=BARR\n3=WEAP\n4=DEF\n5=AA\n\
         6=TESLA\n7=HELI\n\
         [POWER]\nPower=100\n[REF]\n[BARR]\n[WEAP]\n[DEF]\n[AA]\n[TESLA]\n[HELI]\n"
    );
    RuleSet::from_ini_with_fixed_art_for_test(
        &crate::sim::arena_fixture::clear_ground_ini(&text),
        &IniFile::from_str("[POWER]\nFoundation=2x2\n"),
    )
    .unwrap()
}

fn with_rival(mut sim: Simulation, human_buildings: i32) -> Simulation {
    let human = sim.interner.intern("HumanHouse");
    let mut house = HouseState::new(human, 1, None, true, 10_000, 10);
    house.tracking_mut_for_test().set_buildings_for_test(human_buildings);
    sim.houses.register(house);
    sim
}

#[test]
fn an_ini_without_the_ai_tail_never_expands_the_plan() {
    let rules = ai_tail_rules("");
    let (mut sim, owner) = computer_house(true);
    sim = with_rival(sim, 10);
    assert!(!rules.general.ai_base_size.enabled);
    assert!(!expand_base_plan_if_needed(&mut sim, &rules, owner));
    assert_eq!(sim.houses.get(&owner).unwrap().base_plan().nodes().len(), 0);
}

/// A plan Recalc already produced and the house has finished building:
/// every node filled, so the plan holds no work of its own.
fn built_out_plan(sim: &mut Simulation, owner: InternedId, rules: &RuleSet, nodes: usize) {
    let power = rules.building_type_index("POWER").unwrap();
    sim.houses
        .get_mut(&owner)
        .unwrap()
        .base_plan_mut()
        .set_nodes_for_test(vec![
            BasePlanNode {
                type_or_control: power,
                packed_cell: 0,
                filled: true,
                retry_count: 0,
            };
            nodes
        ]);
}

/// Stand in for the house finishing every node: the next append waits for the
/// node it just added to be built, exactly like a real base grows.
fn complete_all_nodes(sim: &mut Simulation, owner: InternedId) {
    let nodes = sim
        .houses
        .get_mut(&owner)
        .unwrap()
        .base_plan_mut()
        .nodes_mut_for_test();
    for node in nodes.iter_mut() {
        node.filled = true;
    }
}

#[test]
fn an_empty_plan_belongs_to_recalc() {
    // `house_base` only regenerates a plan while it is empty, so filling one
    // here first would deny the house its `AIBuildCounts` plan for the whole
    // match. Measured on `(8) Perseverance`: three of five computer houses
    // ended up with 24 `GAPOWR` nodes this way.
    let rules = ai_tail_rules(
        "BaseSizeAdd=5
RefineryRatio=.5
RefineryLimit=10
",
    );
    let (mut sim, owner) = computer_house(true);
    sim = with_rival(sim, 10);
    for _ in 0..10 {
        expand_base_plan_if_needed(&mut sim, &rules, owner);
    }
    assert_eq!(
        sim.houses.get(&owner).unwrap().base_plan().nodes().len(),
        0,
        "Recalc, not this path, fills a fresh plan"
    );
}

#[test]
fn an_unfinished_plan_is_left_to_its_own_nodes() {
    let rules = ai_tail_rules(
        "BaseSizeAdd=5
RefineryRatio=.5
RefineryLimit=10
",
    );
    let (mut sim, owner) = computer_house(true);
    sim = with_rival(sim, 10);
    let power = rules.building_type_index("POWER").unwrap();
    sim.houses
        .get_mut(&owner)
        .unwrap()
        .base_plan_mut()
        .set_nodes_for_test(vec![
            BasePlanNode {
                type_or_control: power,
                packed_cell: 0,
                filled: true,
                retry_count: 0,
            },
            BasePlanNode {
                type_or_control: power,
                packed_cell: 0,
                filled: false,
                retry_count: 0,
            },
        ]);
    for _ in 0..10 {
        expand_base_plan_if_needed(&mut sim, &rules, owner);
    }
    assert_eq!(
        sim.houses.get(&owner).unwrap().base_plan().nodes().len(),
        2,
        "the unfinished node still has its own work"
    );
}

#[test]
fn base_size_add_sets_the_ai_target_against_the_largest_human_base() {
    let rules = ai_tail_rules(
        "BaseSizeAdd=2\nPowerSurplus=0\nPowerEmergency=0%\nRefineryRatio=.5\nRefineryLimit=10\n",
    );
    let (mut sim, owner) = computer_house(true);
    sim = with_rival(sim, 3);
    built_out_plan(&mut sim, owner, &rules, 2);
    let rng_before = sim.scenario_rng.logical_state();
    for _ in 0..10 {
        expand_base_plan_if_needed(&mut sim, &rules, owner);
        complete_all_nodes(&mut sim, owner);
    }
    assert_eq!(
        sim.houses.get(&owner).unwrap().base_plan().nodes().len(),
        5,
        "3 human buildings + BaseSizeAdd=2, one node per exhausted-plan call"
    );
    assert_eq!(
        sim.scenario_rng.logical_state(),
        rng_before,
        "expansion draws no RNG"
    );
}

#[test]
fn ratio_limits_cap_the_expansion_even_with_a_huge_base_size_add() {
    let rules = ai_tail_rules(
        "BaseSizeAdd=50\nPowerSurplus=0\nPowerEmergency=0%\n\
         RefineryRatio=1.0\nRefineryLimit=2\nBarracksLimit=0\nWarLimit=0\n\
         DefenseLimit=0\nAALimit=0\nTeslaLimit=0\nHelipadLimit=0\nAirstripLimit=0\n",
    );
    let (mut sim, owner) = computer_house(true);
    sim = with_rival(sim, 0);
    built_out_plan(&mut sim, owner, &rules, 1);
    for _ in 0..20 {
        expand_base_plan_if_needed(&mut sim, &rules, owner);
        complete_all_nodes(&mut sim, owner);
    }
    assert_eq!(
        sim.houses.get(&owner).unwrap().base_plan().nodes().len(),
        3,
        "the built node plus RefineryLimit=2; every other limit is 0"
    );
}

#[test]
fn a_house_without_an_assessed_power_state_gets_no_power_plant_bias() {
    // The old `map_or((0, 0))` read a missing state as an empty grid, so the
    // surplus was always below `PowerSurplus` and every appended node became a
    // power plant. An absent state must mean "no opinion", not "blackout".
    let rules = ai_tail_rules("BaseSizeAdd=5\nPowerSurplus=150\nRefineryRatio=1.0\n");
    let (mut sim, owner) = computer_house(true);
    sim = with_rival(sim, 0);
    built_out_plan(&mut sim, owner, &rules, 1);
    assert!(expand_base_plan_if_needed(&mut sim, &rules, owner));
    let node = sim.houses.get(&owner).unwrap().base_plan().nodes()[1];
    assert_eq!(
        Some(node.type_or_control),
        rules.building_type_index("REF"),
        "the ratio group fills the node, not the power list"
    );
}

#[test]
fn power_surplus_biases_the_next_node_to_a_power_plant() {
    let rules = ai_tail_rules(
        "BaseSizeAdd=5\nPowerSurplus=150\nPowerEmergency=75%\nRefineryRatio=.5\nRefineryLimit=10\n",
    );
    let (mut sim, owner) = computer_house(true);
    sim = with_rival(sim, 0);
    built_out_plan(&mut sim, owner, &rules, 1);
    let mut power = PowerState::default();
    power.set_total_output_for_test(10);
    power.set_total_drain_for_test(5);
    sim.power_states.map_mut_for_test().insert(owner, power);
    assert!(expand_base_plan_if_needed(&mut sim, &rules, owner));
    let node = sim.houses.get(&owner).unwrap().base_plan().nodes()[1];
    assert_eq!(
        Some(node.type_or_control),
        rules.building_type_index("POWER"),
        "5 surplus is below PowerSurplus=150"
    );
}

#[test]
fn power_emergency_biases_the_next_node_even_when_the_surplus_target_is_met() {
    let rules = ai_tail_rules(
        "BaseSizeAdd=5\nPowerSurplus=0\nPowerEmergency=75%\nRefineryRatio=.5\nRefineryLimit=10\n",
    );
    let (mut sim, owner) = computer_house(true);
    sim = with_rival(sim, 0);
    built_out_plan(&mut sim, owner, &rules, 1);
    let mut power = PowerState::default();
    power.set_total_output_for_test(10);
    power.set_total_drain_for_test(100);
    sim.power_states.map_mut_for_test().insert(owner, power);
    assert!(expand_base_plan_if_needed(&mut sim, &rules, owner));
    let node = sim.houses.get(&owner).unwrap().base_plan().nodes()[1];
    assert_eq!(
        Some(node.type_or_control),
        rules.building_type_index("POWER"),
        "10/100 output is below PowerEmergency=75%"
    );
}

#[test]
fn infantry_reserve_and_base_mult_gate_the_infantry_pressure() {
    use crate::rules::ruleset::AiBaseSizeRules;

    let mut cfg = AiBaseSizeRules::default();
    assert!(
        !infantry_pressure(&cfg, 100_000, 100, 0),
        "an INI without the tail keeps the old chooser"
    );
    cfg.enabled = true;
    cfg.infantry_reserve = 50_000;
    cfg.infantry_base_mult = 5;
    assert!(infantry_pressure(&cfg, 50_001, 0, 0), "cash above reserve");
    assert!(
        infantry_pressure(&cfg, 100, 10, 1),
        "buildings * mult above the infantry count"
    );
    assert!(!infantry_pressure(&cfg, 100, 1, 100), "neither threshold");
}

#[test]
fn the_choice_cadence_grows_a_built_out_plan_towards_the_base_size_target() {
    // Regression: `expand_base_plan_if_needed` was only ever reached from its
    // own tests, so `[AI] BaseSizeAdd` had no runtime effect at all and every
    // computer base froze once its one-shot plan was built out.
    let rules = ai_tail_rules(
        "BaseSizeAdd=2\nPowerSurplus=0\nPowerEmergency=0%\nRefineryRatio=.5\nRefineryLimit=10\n",
    );
    let (mut sim, owner) = computer_house(true);
    sim = with_rival(sim, 3);
    // A fresh session has an empty plan: Recalc owns it, the cadence adds
    // nothing.
    super::update_production_choices(&mut sim, &rules, owner, None);
    assert_eq!(
        sim.houses.get(&owner).unwrap().base_plan().nodes().len(),
        0,
        "an empty plan is Recalc's"
    );
    built_out_plan(&mut sim, owner, &rules, 2);
    for _ in 0..5 {
        super::update_production_choices(&mut sim, &rules, owner, None);
        complete_all_nodes(&mut sim, owner);
    }
    assert_eq!(
        sim.houses.get(&owner).unwrap().base_plan().nodes().len(),
        5,
        "3 human buildings + BaseSizeAdd=2 caps the plan"
    );
    for _ in 0..5 {
        super::update_production_choices(&mut sim, &rules, owner, None);
    }
    assert_eq!(
        sim.houses.get(&owner).unwrap().base_plan().nodes().len(),
        5,
        "the target bounds the plan, so the cadence stops appending"
    );
}
