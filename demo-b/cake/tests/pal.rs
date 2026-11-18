//! The real slot table's own properties, decided on the machine and in CI.
//!
//! Every assertion here corresponds to a defect the table has actually had, found by
//! reading PAL's files rather than by running anything (`DESIGN-swap-ordering.md`,
//! "Three defects this design found"). They are cheap to check and each one would have
//! cost a container run to rediscover:
//!
//! 1. the `gz` slot was the **aggregate** launch, which starts a second
//!    `robot_state_publisher` beside the `rsp` slot;
//! 2. the grasper pair named a **package that does not exist**;
//! 3. "has a gripper" was a **substring test** on the value's spelling;
//! 4. the ROS slots declared **no environment**, so `ros2` would start and die.

use std::path::PathBuf;

use tiago_demo::pal::{
    expected_controllers, model_worst_case_s, pal_set, pal_value, spawners_worst_case_s, EE_MARKER,
    GATE_WAIT_S, MODEL_WAIT_S, PER_CONTROLLER_S, SIGINT_STOP, SPAWNERS_TOTAL_S,
    SPAWNERS_WAIT_MODEL_S,
    VERDICT_DIR_RELATIVE,
};
use tiago_demo::ros;
use tiago_demo::slots::SlotSet;

fn deployment(name: &str) -> (PathBuf, PathBuf, PathBuf) {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("work")
        .join("tests")
        .join(name);
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).expect("scratch directory");
    let wrapper = ros::write_wrapper(&root).expect("the wrapper is written");
    let verdicts = root.join(VERDICT_DIR_RELATIVE);
    std::fs::create_dir_all(&verdicts).expect("verdict directory");
    (root, wrapper, verdicts)
}

fn gripper_set(root: &std::path::Path) -> SlotSet {
    let wrapper = root.join(ros::WRAPPER_RELATIVE);
    pal_set(
        "pal-gripper",
        pal_value("pal-gripper").expect("a known value"),
        &wrapper,
        &root.join(VERDICT_DIR_RELATIVE),
    )
}

fn noee_set(root: &std::path::Path) -> SlotSet {
    let wrapper = root.join(ros::WRAPPER_RELATIVE);
    pal_set(
        "pal-noee",
        pal_value("pal-noee").expect("a known value"),
        &wrapper,
        &root.join(VERDICT_DIR_RELATIVE),
    )
}

fn argv_of<'a>(set: &'a SlotSet, name: &str) -> &'a [String] {
    &set.slot(name).expect("the slot exists").argv
}

fn env_of<'a>(set: &'a SlotSet, name: &str) -> &'a [String] {
    &set.slot(name).expect("the slot exists").env
}

#[test]
fn a_slot_whose_child_is_pals_launch_is_gated_in_front_of_it() {
    // PAL's launch files cannot wait for a file of ours, and the transaction starts every
    // changed slot's child in the same millisecond wave, so the wait has to be a process in
    // front of the launch that then `exec`s it (S2 in `../DESIGN-swap-ordering.md`).
    let (root, _wrapper, _verdicts) = deployment("pal-gate");
    let gripper = gripper_set(&root);

    for slot in ["mg", "pm2", "gs1", "gs2"] {
        let argv = argv_of(&gripper, slot);
        let gate = argv.iter().position(|arg| arg.contains("gated_launch.py"));
        let separator = argv.iter().position(|arg| arg == "--");
        let pal = argv.iter().position(|arg| arg == "launch");
        assert!(
            gate.is_some() && separator.is_some() && pal.is_some(),
            "{slot} must start through the gate: {argv:?}"
        );
        assert!(
            matches!((separator, gate, pal), (Some(s), Some(g), Some(p)) if g < s && s < p),
            "{slot}'s PAL command must come after the separator, so the gate can exec it: {argv:?}"
        );
        let env = env_of(&gripper, slot).join(" ");
        assert!(env.contains("WAIT_VERDICT=spawners"), "{slot}: {env}");
        assert!(env.contains(&format!("SLOT={slot}")), "{slot}: {env}");
    }

    // The two slots that must *not* be gated: `rsp` is the provider everything else waits
    // for, and `gz` is never touched by a transaction at all.
    for slot in ["rsp", "gz"] {
        let argv = argv_of(&gripper, slot).join(" ");
        assert!(
            !argv.contains("gated_launch.py"),
            "{slot} must not be gated: {argv}"
        );
    }

    // And the inert grasper child on the no-EE Plan has nothing to wait for.
    let noee = noee_set(&root);
    for slot in ["gs1", "gs2"] {
        let argv = argv_of(&noee, slot).join(" ");
        assert!(
            !argv.contains("gated_launch.py"),
            "an inert slot needs no gate: {argv}"
        );
    }
}

#[test]
fn the_end_effector_value_is_one_pal_accepts() {
    // Measured in the container, 18 Nov (placement run 10): PAL's
    // `TiagoProArgs.end_effector_right` declares choices
    // `['pal-pro-gripper', 'custom', 'no-end-effector', 'allegro-hand']`, and the table used
    // the Plan's own name — `"gripper"` — which launch refused with
    // `Argument "end_effector_right" provided value "gripper" is not valid`.
    // The rsp slot then died three times (`restart_bound`), gave up, and the slot still
    // read ACTIVE, because a slot's state is not its module's health.
    assert_eq!(
        pal_value("pal-gripper").expect("known").value,
        "pal-pro-gripper",
        "PAL's own choice name, not the Plan's"
    );
    assert_eq!(
        pal_value("pal-noee").expect("known").value,
        "no-end-effector"
    );
}

#[test]
fn launch_shaped_slots_stop_with_sigint_and_our_helpers_with_sigterm() {
    // Measured in the container, 18 Nov (placement run 13): a clean shutdown left gzserver
    // and robot_state_publisher running. The module SIGTERMs its child; the child is
    // `python3 .../ros2 launch`, and launch runs its teardown on SIGINT — so on SIGTERM
    // python exits and the nodes it started are orphaned into the next generation's world.
    let (root, _wrapper, _verdicts) = deployment("pal-stop-signal");
    let set = gripper_set(&root);
    for slot in ["gz", "rsp", "mg", "pm2", "gs1", "gs2"] {
        assert_eq!(
            set.slot(slot).expect("the slot exists").stop_signal,
            SIGINT_STOP,
            "{slot} ends up being a `ros2 launch`, so it is stopped with SIGINT"
        );
    }
    for slot in ["model-swap", "spawners"] {
        assert_eq!(
            set.slot(slot).expect("the slot exists").stop_signal,
            0,
            "{slot} is one of our scripts and traps SIGTERM (0 is the schema default)"
        );
    }
    assert_eq!(SIGINT_STOP, 2, "SIGINT");
}

#[test]
fn the_fault_plan_differs_from_the_real_one_only_in_its_expectation() {
    // Criterion 3's injection: a Plan whose expectation names a controller the robot does not
    // have. The transaction commits — that is the point — and the spawners step must be the
    // thing that can no longer reach its expectation, by name, inside its deadline.
    let (root, _wrapper, _verdicts) = deployment("pal-fault");
    let real = noee_set(&root);
    let fault = tiago_demo::pal::tia_set(
        "pal-noee-fault",
        &root.join(tiago_demo::ros::WRAPPER_RELATIVE),
        &root.join(VERDICT_DIR_RELATIVE),
    )
    .expect("the fault set builds");

    let fault_spawners = env_of(&fault, "spawners").join(" ");
    assert!(
        fault_spawners.contains(tiago_demo::pal::MISSING_CONTROLLER),
        "the fault plan names the absent controller: {fault_spawners}"
    );
    assert!(
        fault_spawners.contains("EXPECTED_ACTIVATIONS=6"),
        "five real controllers plus the absent one: {fault_spawners}"
    );

    // Every other slot is untouched, so the fault cannot be confused with a robot change.
    for slot in ["gz", "rsp", "mg", "pm2", "gs1", "gs2", "model-swap"] {
        assert_eq!(
            argv_of(&fault, slot),
            argv_of(&real, slot),
            "{slot}'s command must be the real Plan's"
        );
        assert_eq!(
            env_of(&fault, slot),
            env_of(&real, slot),
            "{slot}'s environment must be the real Plan's"
        );
    }
}

#[test]
fn every_consumer_outwaits_its_producer() {
    // The chain is `model-swap -> spawners -> gate`. A consumer whose deadline is shorter
    // than its producer's whole budget fails a swap that was working, and the failure it
    // reports names the wrong step — the one thing a record must never do. This is
    // arithmetic, so it is checked rather than trusted.
    assert!(
        SPAWNERS_WAIT_MODEL_S > model_worst_case_s(),
        "spawners waits {SPAWNERS_WAIT_MODEL_S} s for a step whose budget is {}",
        model_worst_case_s()
    );
    assert!(
        GATE_WAIT_S > spawners_worst_case_s(),
        "a gate waits {GATE_WAIT_S} s for a chain whose budget is {}",
        spawners_worst_case_s()
    );
    assert_eq!(
        spawners_worst_case_s(),
        SPAWNERS_WAIT_MODEL_S + SPAWNERS_TOTAL_S,
        "the spawners' worst case is the wait plus the controller budget, and nothing else"
    );

    // And the numbers reach the slots: every consumer's configured deadline is the chain's.
    let (root, _wrapper, _verdicts) = deployment("pal-chain");
    let gripper = gripper_set(&root);
    let model = env_of(&gripper, "model-swap").join(" ");
    assert!(
        model.contains(&format!("WAIT_DEADLINE_S={MODEL_WAIT_S}")),
        "{model}"
    );
    let spawners = env_of(&gripper, "spawners").join(" ");
    assert!(
        spawners.contains(&format!("WAIT_DEADLINE_S={SPAWNERS_WAIT_MODEL_S}")),
        "{spawners}"
    );
    for slot in ["mg", "pm2", "gs1", "gs2"] {
        let env = env_of(&gripper, slot).join(" ");
        assert!(
            env.contains(&format!("WAIT_DEADLINE_S={GATE_WAIT_S}")),
            "{slot} must wait the chain's budget, not a per-hop guess: {env}"
        );
    }
}

#[test]
fn the_table_is_one_component_per_slot() {
    let (root, _wrapper, _verdicts) = deployment("pal-table");
    let set = gripper_set(&root);
    let names: Vec<&str> = set.slots.iter().map(|s| s.name.as_str()).collect();
    assert_eq!(
        names,
        vec![
            "gz",
            "rsp",
            "mg",
            "pm2",
            "gs1",
            "gs2",
            "model-swap",
            "spawners"
        ],
        "the slot set is frozen at start, so both Plans must carry all eight"
    );
    // The two one-shots are the only slots whose exit is a step.
    for slot in &set.slots {
        let one_shot = slot.restart_bound == Some(0);
        assert_eq!(
            one_shot,
            matches!(slot.name.as_str(), "model-swap" | "spawners"),
            "{} is a one-shot slot only if it is a step",
            slot.name
        );
    }
}

#[test]
fn the_gz_slot_is_gazebo_and_not_the_aggregate_launch() {
    let (root, _wrapper, _verdicts) = deployment("pal-gz");
    let set = gripper_set(&root);
    let gz = argv_of(&set, "gz").join(" ");
    assert!(
        gz.contains("pal_gazebo_worlds") && gz.contains("pal_gazebo.launch.py"),
        "the gz slot starts gazebo itself: {gz}"
    );
    assert!(
        !gz.contains("tiago_pro_gazebo.launch.py"),
        "the aggregate launch also starts robot_state_publisher, robot_spawn and the \
         controller spawners (tiago_pro_gazebo.launch.py:209-250), so as a slot it is a \
         second rsp beside the rsp slot: {gz}"
    );
    let env = env_of(&set, "gz").join(" ");
    assert!(
        env.contains("GAZEBO_MODEL_PATH=/opt/ros/humble/share/tiago_pro_description"),
        "gzserver needs the same model path the aggregate composed for it: {env}"
    );
}

#[test]
fn every_slot_is_started_through_the_ros_wrapper() {
    let (root, wrapper, _verdicts) = deployment("pal-wrapper");
    for value in ["pal-gripper", "pal-noee"] {
        let set = pal_set(
            value,
            pal_value(value).expect("a known value"),
            &wrapper,
            &root.join(VERDICT_DIR_RELATIVE),
        );
        for slot in &set.slots {
            assert_eq!(
                slot.argv.first().map(String::as_str),
                Some(wrapper.to_str().expect("a utf-8 path")),
                "{value}/{} must start through the wrapper: the module execve's with the \
                 configuration's environment and inherits nothing, so ros2 would fail to \
                 import ament_index_python",
                slot.name
            );
            assert_eq!(
                slot.env.first().map(String::as_str),
                Some(ros::CHILD_PATH),
                "{value}/{} needs a PATH for the wrapper",
                slot.name
            );
            assert_eq!(
                slot.env.get(1).map(String::as_str),
                Some(ros::CHILD_HOME),
                "{value}/{} needs a HOME for ~/.ros/log",
                slot.name
            );
        }
    }
}

#[test]
fn the_wrapper_sources_the_distribution_and_becomes_its_argument() {
    let wrapper =
        ros::write_wrapper(&std::env::temp_dir().join("tiago-wrapper-test")).expect("written");
    let body = std::fs::read_to_string(&wrapper).expect("readable");
    assert!(
        body.contains(". /opt/ros/humble/setup.bash"),
        "the wrapper sources PAL's own setup: {body}"
    );
    assert!(
        body.trim_end().ends_with("exec \"$@\""),
        "exec, not a subshell: the stop signal must reach the launch, not a shell: {body}"
    );
    let mode = std::os::unix::fs::PermissionsExt::mode(
        &std::fs::metadata(&wrapper).expect("metadata").permissions(),
    );
    assert_eq!(
        mode & 0o111,
        0o111,
        "the module execs it, so it is executable"
    );
    let _ = std::fs::remove_file(&wrapper);
}

#[test]
fn has_a_gripper_is_a_fact_about_the_robot_not_a_substring() {
    // The old test was `ee.contains("end-effector")`, which is true for
    // `no-end-effector` and false for `gripper`: right for these two spellings by
    // coincidence. The flag is the answer; the spelling is not consulted.
    assert!(pal_value("pal-gripper").expect("known").has_gripper);
    assert!(!pal_value("pal-noee").expect("known").has_gripper);
    assert!(pal_value("stub-a").is_none(), "a stub set is not a value");

    let (root, _wrapper, _verdicts) = deployment("pal-gripper-fact");
    let gripper = gripper_set(&root);
    for (slot, side) in [("gs1", "right"), ("gs2", "left")] {
        let argv = argv_of(&gripper, slot).join(" ");
        assert!(
            argv.contains("pal_pro_gripper_wrapper") && argv.contains(&format!("side:={side}")),
            "{slot} must launch the package the executable lives in: {argv}"
        );
        let env = env_of(&gripper, slot).join(" ");
        assert!(env.contains(&format!("SIDE={side}")), "{slot}: {env}");
    }

    let noee = noee_set(&root);
    for slot in ["gs1", "gs2"] {
        assert_eq!(
            argv_of(&noee, slot).last().map(String::as_str),
            Some("infinity"),
            "on the no-end-effector Plan the grasper slot is inert, not absent: the slot set \
             is frozen at start and Remove is refused"
        );
    }
}

#[test]
fn the_expected_controller_set_is_the_measured_one() {
    let gripper = pal_value("pal-gripper").expect("known");
    let noee = pal_value("pal-noee").expect("known");
    let with_gripper = expected_controllers(&gripper);
    let without = expected_controllers(&noee);
    assert_eq!(with_gripper.len(), 7, "measured: 7 with the gripper");
    assert_eq!(without.len(), 5, "measured: 5 without it");
    assert_eq!(
        with_gripper,
        vec![
            "arm_left_controller",
            "arm_right_controller",
            "gripper_left_controller",
            "gripper_right_controller",
            "head_controller",
            "joint_state_broadcaster",
            "torso_controller",
        ],
        "the rswap-2 failure is named by this list: arm_right_controller missing"
    );
    assert!(without.iter().all(|name| !name.starts_with("gripper_")));
    let mut sorted = with_gripper.clone();
    sorted.sort_unstable();
    assert_eq!(
        sorted, with_gripper,
        "sorted, so two builds cannot disagree"
    );
}

#[test]
fn the_ordering_predicates_are_configuration_so_a_plan_diff_shows_them() {
    let (root, _wrapper, _verdicts) = deployment("pal-predicates");
    let gripper = gripper_set(&root);
    let noee = noee_set(&root);

    let model = env_of(&gripper, "model-swap").join(" ");
    assert!(
        model.contains("EE_MARKER=gripper_right_grasping_link"),
        "{model}"
    );
    assert!(model.contains("EE_MARKER_PRESENT=1"), "{model}");
    assert!(
        model.contains(&format!("WAIT_DEADLINE_S={MODEL_WAIT_S}")),
        "{model}"
    );
    let noee_model = env_of(&noee, "model-swap").join(" ");
    assert!(
        noee_model.contains("EE_MARKER_PRESENT=0"),
        "the same marker, absent: one fact, two Plans: {noee_model}"
    );

    let spawners = env_of(&gripper, "spawners").join(" ");
    assert!(spawners.contains("EXPECTED_ACTIVATIONS=7"), "{spawners}");
    assert!(
        spawners.contains("PER_CONTROLLER_DEADLINE_S=45"),
        "{spawners}"
    );
    assert!(spawners.contains("WAIT_VERDICT=model-swap"), "{spawners}");

    for slot in ["mg", "pm2"] {
        let env = env_of(&gripper, slot).join(" ");
        assert!(
            env.contains("WAIT_VERDICT=spawners"),
            "{slot} must wait for the controllers it was configured against: {env}"
        );
    }

    // The one structural claim the whole swap rests on: `gz`'s configuration is
    // byte-identical across the two values, so the closure leaves it alone and
    // criterion 1 holds by construction.
    assert_eq!(
        argv_of(&gripper, "gz"),
        argv_of(&noee, "gz"),
        "the gz slot's command is the same in both Plans"
    );
    assert_eq!(
        env_of(&gripper, "gz"),
        env_of(&noee, "gz"),
        "and so is its environment — a single differing byte would recreate gzserver"
    );
    assert_eq!(EE_MARKER, "gripper_right_grasping_link");
}
