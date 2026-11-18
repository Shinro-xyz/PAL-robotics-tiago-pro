//! The demo's real slot table: eight components, two end-effector values.
//!
//! One component per slot, both values sharing every slot, so a Plan difference is a
//! *configuration* difference and never a slot-set difference (CAKE-UPD-001 refuses
//! Add and Remove). The table lives here rather than in `tiago-plan` so it can be
//! asserted: every defect this file has had — the aggregate launch as the `gz` slot,
//! a grasper package that does not exist, a substring test standing in for a fact
//! about the robot, an empty environment for a `ros2` child — was found by reading
//! PAL's files, and each one is now pinned by a test in `tests/pal.rs`.
//!
//! `DESIGN-swap-ordering.md` is the document this file implements.

use std::path::Path;

use crate::ros;
use crate::slots::{SlotSet, SlotSpec};

/// The chain's deadlines, in seconds — one arithmetic, stated in one place.
///
/// A consumer's deadline must exceed its producer's whole budget, or the chain can fail
/// through no one's fault: `model-swap` gives up at 150 s having written a `fail`, and a
/// `spawners` that waited only 90 s would report `model-not-ready` for a step that was
/// still working. So the table is a chain, not a set of preferences:
///
/// ```text
/// model-swap   150                              (one overall deadline for its five stages)
/// spawners     180 to see that verdict + 90 for the controllers
/// gate         300 = spawners' whole worst case, plus room for a slow host
/// ```
///
/// The numbers themselves come from measurement, not taste: 1.5 s for a model spawn, 2.1 s
/// for the controllers (bimodal 2.4–12.2 s the other way), and one apply in eight taking
/// 4.1 s (`../FINDING-transaction-ordering.md`). They are backstops, not expectations.
pub const MODEL_WAIT_S: u32 = 150;
pub const SPAWNERS_WAIT_MODEL_S: u32 = 180;
pub const PER_CONTROLLER_S: u32 = 45;
pub const SPAWNERS_TOTAL_S: u32 = 90;
pub const GATE_WAIT_S: u32 = 300;

/// The signal a launch-shaped slot's child is stopped with: **SIGINT**, not the schema
/// default (SIGTERM).
///
/// Measured in the container, 18 Nov (placement run 13): a clean shutdown left `gzserver` and
/// `robot_state_publisher` running. The module SIGTERMs its child, the child is
/// `python3 .../ros2 launch`, and `launch` runs its teardown on **SIGINT** — the signal a
/// terminal sends and the one it documents — so on SIGTERM python dies and the nodes it
/// started are orphaned, still publishing TF into the next generation's world.
///
/// The slot table has a per-slot `stop_signal` for exactly this (`wire::DEFAULT_STOP_SIGNAL`
/// is applied only when the configuration names none), and our own helpers keep SIGTERM
/// because they trap it. So: SIGINT for anything whose child ends up being a `ros2 launch`,
/// SIGTERM for our scripts.
pub const SIGINT_STOP: u32 = 2;

/// `model-swap`'s worst case, which is what its consumer has to outwait.
pub const fn model_worst_case_s() -> u32 {
    MODEL_WAIT_S
}

/// `spawners`' worst case: waiting for the model, then bounding the controllers.
pub const fn spawners_worst_case_s() -> u32 {
    SPAWNERS_WAIT_MODEL_S + SPAWNERS_TOTAL_S
}

/// Where the swap's helper verdicts are written, relative to the deployment root.
///
/// A directory beside the store rather than a Cake mechanism: the engine gives
/// every affected slot's child to the world at the same moment and sequences
/// nothing (`DESIGN-swap-ordering.md`), so the three helpers that must run in
/// order hand each other a file. The path is absolute and deployment-local, the
/// same property `working_directory` already has.
pub const VERDICT_DIR_RELATIVE: &str = "child/verdicts";

/// One TIAGo Pro value, and what it means for the affected set.
///
/// `has_gripper` is a fact about the robot, stated once. It used to be a substring
/// test on `ee` (`ee.contains("end-effector")`), which was true for
/// `"no-end-effector"` and false for the value the Plans carried — the right answer for
/// these two spellings by coincidence, and silently wrong for a third.
pub struct Ee {
    /// The value PAL's own launch files take as `end_effector_right`/`_left`.
    ///
    /// Not the Plan's name: PAL declares its choices, and a launch refuses anything else
    /// (see the note on `pal-gripper` below).
    pub value: &'static str,
    /// Whether this value carries a gripper, i.e. whether the grasper pair has anything to
    /// serve and whether the link the model-swap predicate looks for exists.
    pub has_gripper: bool,
}

/// The two values this demo builds Plans for, or `None` for a stub set.
pub fn pal_value(name: &str) -> Option<Ee> {
    match name {
        "pal-gripper" => Some(Ee {
            // PAL's own `choices` list, not the Plan's name: `TiagoProArgs.end_effector_right`
            // accepts exactly `pal-pro-gripper | custom | no-end-effector | allegro-hand`, and a
            // launch refuses anything else (`Argument "end_effector_right" provided value
            // "gripper" is not valid`). Measured in the container, 18 Nov — the value was
            // "gripper" until this run, and the rsp slot died three times and gave up.
            value: "pal-pro-gripper",
            has_gripper: true,
        }),
        "pal-noee" => Some(Ee {
            value: "no-end-effector",
            has_gripper: false,
        }),
        _ => None,
    }
}

/// The link that exists on the robot only when the gripper is fitted.
///
/// One marker and a presence flag, rather than a link per value: the marker is what
/// `model-swap` looks for in `/robot_description`, and a marker that is *present* on
/// one Plan and *absent* on the other carries the same information with half the
/// configuration (`../pal-findings/test-swap.sh:33-34` names the link).
pub const EE_MARKER: &str = "gripper_right_grasping_link";

/// The controllers PAL's own `default_controllers.launch.py` activates, per value.
///
/// Measured, not derived: `../pal-findings/runs/*/after/controllers.txt` — 7 with the
/// gripper, 5 without, and the failure this list exists to name is `rswap-2`'s, where
/// `arm_right_controller` never activated and the count was 6.
const CONTROLLERS_ALWAYS: [&str; 5] = [
    "arm_left_controller",
    "arm_right_controller",
    "head_controller",
    "joint_state_broadcaster",
    "torso_controller",
];
const CONTROLLERS_GRIPPER: [&str; 2] = ["gripper_left_controller", "gripper_right_controller"];

/// The expected controller set for one value, sorted so two builds of one Plan
/// cannot disagree about the order of a comma list.
pub fn expected_controllers(ee: &Ee) -> Vec<&'static str> {
    let mut out: Vec<&'static str> = CONTROLLERS_ALWAYS.to_vec();
    if ee.has_gripper {
        out.extend(CONTROLLERS_GRIPPER.iter().copied());
    }
    out.sort_unstable();
    out
}

/// A per-node launch: PAL's own arguments, with the value under test.
fn launch_argv(pkg: &str, file: &str, value: &str) -> Vec<String> {
    vec![
        "/opt/ros/humble/bin/ros2".to_string(),
        "launch".to_string(),
        pkg.to_string(),
        file.to_string(),
        format!("end_effector_right:={value}"),
        format!("end_effector_left:={value}"),
        "use_sim_time:=True".to_string(),
    ]
}

/// `gz`: gzserver and nothing else, with the model path the aggregate used to compose
/// for it (`tiago_pro_gazebo.launch.py::start_gazebo`).
///
/// Its configuration is byte-identical across the two values, so the engine leaves it
/// alone: witness 1, by construction rather than by luck. Nothing in a slot's *argv* may
/// vary with the end effector here, which is why the world is named in the argv and the
/// rest of the environment is fixed.
fn gz_slot() -> SlotSpec {
    let mut gz = SlotSpec::long_lived(
        "gz",
        vec![
            "/opt/ros/humble/bin/ros2".to_string(),
            "launch".to_string(),
            "pal_gazebo_worlds".to_string(),
            "pal_gazebo.launch.py".to_string(),
            "world_name:=empty".to_string(),
            "gzclient:=False".to_string(),
            "gazebo_version:=classic".to_string(),
        ],
    );
    gz.env = vec![format!("GAZEBO_MODEL_PATH={}", gazebo_model_path())];
    gz.stop_signal = SIGINT_STOP;
    gz
}

/// `rsp`: the first provider, and the only slot that must not be gated — everything
/// else in the chain waits for what it publishes.
fn rsp_slot(value: &str) -> SlotSpec {
    let mut rsp = SlotSpec::long_lived(
        "rsp",
        launch_argv(
            "tiago_pro_description",
            "robot_state_publisher.launch.py",
            value,
        ),
    );
    rsp.stop_signal = SIGINT_STOP;
    rsp
}

/// The placement probe (ledger O.4): the two slots whose environment, launch shape and
/// teardown are the questions, plus a witness that is not a ROS process at all.
///
/// It exists so the first container run costs one gazebo start rather than a whole
/// demo, and so a failure names one of three things instead of one of eight. The
/// witness is deliberately started *through* the same wrapper as the ROS slots: if the
/// wrapper works, it works for a non-ROS child too, and if it does not, the witness
/// fails instead of quietly succeeding.
pub fn probe_set(name: &str, wrapper: &Path, _verdict_dir: &Path) -> SlotSet {
    let mut witness = SlotSpec::long_lived(
        "witness",
        vec!["/bin/sleep".to_string(), "infinity".to_string()],
    );
    witness.env = vec!["SLOT_TAG=witness".to_string()];
    let set = SlotSet::new(name, vec![gz_slot(), rsp_slot("pal-pro-gripper"), witness]);
    with_ros_wrapper(&set, wrapper)
}

/// The criterion-3 fault injection: a Plan whose **expectation** is wrong.
///
/// It is the no-end-effector Plan with one extra controller named in the spawners slot's
/// `EXPECTED_CONTROLLERS` — a controller this robot does not have and cannot activate. Nothing
/// about the robot changes, so the transaction commits exactly as it would have; what changes is
/// that `spawner_step.py` can no longer reach its expectation and must name what is missing
/// inside its deadline, the gates then refuse, and the driver has a failed swap to roll back
/// from. That is the whole of criterion 3: a swap can commit and still be wrong, so the question
/// is whether the record names the check and whether the rollback puts Plan A back.
///
/// It is a real Plan, built the same way, so the fault travels through the same configuration
/// path as any other change (and shows up in a diff as one slot's environment).
pub const MISSING_CONTROLLER: &str = "criterion_three_absent_controller";

/// [`pal_set`] with the fault injection applied to the spawners slot.
pub fn fault_set(name: &str, ee: Ee, wrapper: &Path, verdict_dir: &Path) -> SlotSet {
    // The expectation the real Plan carries, read before `ee` is moved into `pal_set`.
    let real = expected_controllers(&ee).len();
    let mut set = pal_set(name, ee, wrapper, verdict_dir);
    for slot in &mut set.slots {
        if slot.name != "spawners" {
            continue;
        }
        slot.env = slot
            .env
            .iter()
            .map(|entry| {
                if let Some(names) = entry.strip_prefix("EXPECTED_CONTROLLERS=") {
                    let mut all: Vec<&str> = names.split(',').collect();
                    all.push(MISSING_CONTROLLER);
                    all.sort_unstable();
                    return format!("EXPECTED_CONTROLLERS={}", all.join(","));
                }
                if entry.starts_with("EXPECTED_ACTIVATIONS=") {
                    return format!("EXPECTED_ACTIVATIONS={}", real + 1);
                }
                entry.clone()
            })
            .collect();
    }
    set
}

/// Every set this builder can make for the TIAGo Pro, or `None` for a stub set.
///
/// One entry point so the binary cannot grow a second idea of what a TIAGo set is, and
/// so a misspelling is refused with the list rather than falling through to the stubs.
pub fn tia_set(name: &str, wrapper: &Path, verdict_dir: &Path) -> Option<SlotSet> {
    match name {
        "pal-probe" => Some(probe_set(name, wrapper, verdict_dir)),
        "pal-noee-fault" => pal_value("pal-noee").map(|ee| fault_set(name, ee, wrapper, verdict_dir)),
        _ => pal_value(name).map(|ee| pal_set(name, ee, wrapper, verdict_dir)),
    }
}

/// The demo's real slot table: **one component per slot**, both end-effector values
/// sharing it, so a Plan difference is a *configuration* difference and never a
/// slot-set difference (CAKE-UPD-001 refuses Add and Remove).
///
/// Every argv is the per-node form the swap rehearsal measured
/// (`pal-findings/test-swap.sh` lines 131-186), not the aggregate launch: a slot
/// supervises one launch tree, and `tiago_pro_gazebo.launch.py` is the aggregate — it
/// includes `robot_state_publisher`, `robot_spawn` and `tiago_pro_bringup`
/// (`tiago_pro_simulation/tiago_pro_gazebo/launch/tiago_pro_gazebo.launch.py:209-250`),
/// so as a slot it would start a second `rsp` beside the `rsp` slot.
///
/// The two one-shot slots and the grasper pair are the exceptions the design names:
/// the controller spawners are 7 (or 5) processes that live two seconds each, so they
/// sit behind one `spawner_step.py` driver whose exit is the step's verdict.
pub fn pal_set(name: &str, ee: Ee, wrapper: &Path, verdict_dir: &Path) -> SlotSet {
    const ROS: &str = "/opt/ros/humble/bin/ros2";
    let value = ee.value;
    let verdict = verdict_dir.display().to_string();

    let launch = |pkg: &str, file: &str| launch_argv(pkg, file, value);

    let gz = gz_slot();

    let rsp = rsp_slot(value);

    // The model swap: one-shot, and its completion is its exit. It carries the
    // target value and the predicate it must satisfy, so a Plan that changes when
    // the swap may start is a Plan that diffs.
    let mut model_swap = SlotSpec::one_shot(
        "model-swap",
        vec![
            "/usr/bin/python3".to_string(),
            "/opt/demo/model_swap.py".to_string(),
        ],
    );
    model_swap.env = vec![
        format!("TARGET_EE={value}"),
        format!("EE_MARKER={EE_MARKER}"),
        format!("EE_MARKER_PRESENT={}", u8::from(ee.has_gripper)),
        "ENTITY=tiago-pro".to_string(),
        format!("VERDICT_DIR={verdict}"),
        format!("WAIT_DEADLINE_S={MODEL_WAIT_S}"),
    ];

    // The controller spawners, bounded. PAL's own launch is authoritative for the
    // parameter files; the driver watches the line the relaunch baseline also uses
    // (`Configured and activated`), so criterion 4's two sides keep one instrument.
    let mut spawners = SlotSpec::one_shot(
        "spawners",
        vec![
            "/usr/bin/python3".to_string(),
            "/opt/demo/spawner_step.py".to_string(),
        ],
    );
    let expected = expected_controllers(&ee);
    spawners.env = vec![
        format!("TARGET_EE={value}"),
        format!("EXPECTED_ACTIVATIONS={}", expected.len()),
        format!("EXPECTED_CONTROLLERS={}", expected.join(",")),
        format!("VERDICT_DIR={verdict}"),
        "WAIT_VERDICT=model-swap".to_string(),
        format!("WAIT_DEADLINE_S={SPAWNERS_WAIT_MODEL_S}"),
        format!("PER_CONTROLLER_DEADLINE_S={PER_CONTROLLER_S}"),
        format!("TOTAL_DEADLINE_S={SPAWNERS_TOTAL_S}"),
    ];

    // A slot whose child is PAL's own launch cannot wait: PAL's launch has no idea a
    // swap is happening. So the wait is a process in front of it — `gated_launch.py`,
    // which waits for the named verdict and then `exec`s the command, so what the
    // module ends up supervising is PAL's launch and not a shell of ours.
    let gate = |slot: &str, argv: Vec<String>| {
        // The gate's deadline is the chain's cumulative budget, not a per-hop guess: it is
        // the last consumer, so it has to outwait everything in front of it — the model
        // step's whole budget and the spawners' whole budget. A gate that gave up sooner
        // would fail a swap that was working. (`GATE_WAIT_S` is derived from those two in
        // this file's constants, and `tests/pal.rs` checks the arithmetic.)
        let deadline = GATE_WAIT_S;
        let mut gated = vec![
            "/usr/bin/python3".to_string(),
            "/opt/demo/gated_launch.py".to_string(),
            "--".to_string(),
        ];
        gated.extend(argv);
        let mut s = SlotSpec::long_lived(slot, gated);
        // The gate `exec`s, so this slot's child *is* PAL's launch by the time a stop
        // arrives: SIGINT, for the reason `SIGINT_STOP` gives.
        s.stop_signal = SIGINT_STOP;
        s.env = vec![
            format!("SLOT={slot}"),
            format!("TARGET_EE={value}"),
            format!("VERDICT_DIR={verdict}"),
            "WAIT_VERDICT=spawners".to_string(),
            format!("WAIT_DEADLINE_S={deadline}"),
        ];
        s
    };

    // The grasper pair serves a gripper and has nothing to serve otherwise: on the
    // no-end-effector Plan it is an inert child, because the slot set is frozen at
    // start and a slot cannot be removed (measured: `executable_action` refuses
    // Remove). The launcher is `pal_pro_gripper_wrapper`: the executable the old
    // table named (`gripper_grasper_srv`) lives in that package, not in one of its
    // own, and the node takes a `side` (verified in the image:
    // `/opt/ros/humble/lib/pal_pro_gripper_wrapper/gripper_grasper_srv`).
    let grasper = |slot: &str, side: &str| {
        if !ee.has_gripper {
            // Inert, and deliberately not gated: a slot with nothing to serve has
            // nothing to wait for, and a gate here would only add a process.
            return SlotSpec::long_lived(
                slot,
                vec!["/bin/sleep".to_string(), "infinity".to_string()],
            );
        }
        let mut s = gate(
            slot,
            vec![
                ROS.to_string(),
                "launch".to_string(),
                "pal_pro_gripper_wrapper".to_string(),
                "pal_pro_gripper_wrapper.launch.py".to_string(),
                format!("side:={side}"),
            ],
        );
        s.env.insert(0, format!("SIDE={side}"));
        s
    };

    let mut set = SlotSet::new(
        name,
        vec![
            gz,
            rsp,
            gate(
                "mg",
                launch("tiago_pro_moveit_config", "move_group.launch.py"),
            ),
            gate(
                "pm2",
                launch("tiago_pro_bringup", "tiago_pro_play_motion2.launch.py"),
            ),
            grasper("gs1", "right"),
            grasper("gs2", "left"),
            model_swap,
            spawners,
        ],
    );
    set = with_ros_wrapper(&set, wrapper);
    set
}

/// The model path the aggregate launch used to compose for gzserver, as one
/// environment value: every package whose `share` directory holds a mesh or a URDF
/// fragment (`tiago_pro_gazebo.launch.py::start_gazebo`, `packages`).
pub fn gazebo_model_path() -> String {
    const SHARES: [&str; 6] = [
        "tiago_pro_description",
        "pal_sea_arm_description",
        "omni_base_description",
        "pal_pro_gripper_description",
        "tiago_pro_head_description",
        "pal_urdf_utils",
    ];
    SHARES
        .iter()
        .map(|pkg| format!("/opt/ros/humble/share/{pkg}"))
        .collect::<Vec<_>>()
        .join(":")
}

/// Start every ROS slot's child through the wrapper that sources the distribution.
///
/// The module `execve`s with exactly the configuration's environment and inherits
/// nothing (`lekiwi-supervisor/src/demo.rs::CHILD_ENVIRONMENT`), so without this the
/// container's `ros2` starts and immediately fails to import `ament_index_python`.
/// `PATH` and `HOME` are declared here and are the only ambient facts a child gets.
pub fn with_ros_wrapper(set: &SlotSet, wrapper: &Path) -> SlotSet {
    let slots = set
        .slots
        .iter()
        .map(|slot| {
            let mut env = vec![ros::CHILD_PATH.to_string(), ros::CHILD_HOME.to_string()];
            env.extend(slot.env.iter().cloned());
            SlotSpec {
                argv: ros::wrapped_argv(wrapper, &slot.argv),
                env,
                ..slot.clone()
            }
        })
        .collect();
    SlotSet {
        name: set.name.clone(),
        slots,
    }
}
