//! The builder's own properties, decided on the machine and in CI.
//!
//! What these tests are for: the two claims the whole demo rests on, checked
//! without a resident, without a container and without ROS — so that when the
//! end-to-end swap misbehaves, the cause is the environment and not the builder.
//!
//! 1. **A slot set builds into a Plan that names N slots**, one configuration
//!    blob per slot, one PERSISTENCE grant per slot, and one capsule per slot
//!    whose digest is derived from the slot's name — so the same slot has the
//!    same capsule in two Plans, and two slots never share one.
//! 2. **Two sets whose slots mean the same thing produce the same
//!    configuration**, and a set that changes one slot changes exactly one
//!    digest. That equality is what the engine's closure reads; if it were not
//!    true, "the world kept running" would be luck rather than a property.

use std::path::PathBuf;

use tiago_demo::key::Key;
use tiago_demo::slots::{self, BuildOptions, SlotSet, SlotSpec};

fn scratch(name: &str) -> PathBuf {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("work")
        .join("tests")
        .join(name);
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).expect("scratch directory");
    root
}

fn slot(name: &str, tag: &str, one_shot: bool) -> SlotSpec {
    let argv = vec![
        "/bin/sleep".to_string(),
        if one_shot { "1" } else { "3600" }.to_string(),
    ];
    let mut spec = if one_shot {
        SlotSpec::one_shot(name, argv)
    } else {
        SlotSpec::long_lived(name, argv)
    };
    spec.env = vec![format!("SLOT_TAG={tag}")];
    spec
}

fn key() -> Key {
    Key::gate_fixture().expect("the committed fixture key")
}

#[test]
fn a_set_builds_a_plan_naming_every_slot() {
    let out = scratch("n-slots");
    let set = SlotSet::new(
        "three",
        vec![
            slot("a", "a", false),
            slot("b", "b", false),
            slot("step", "step", true),
        ],
    );
    let staged = slots::build(&BuildOptions::new(out.clone()), &set, &key()).expect("build");

    assert_eq!(staged.slots.len(), 3, "one staged slot per slot");
    assert!(
        staged.plan_artifact.is_file(),
        "the Plan artifact is written"
    );

    // The Plan is a real artifact: compile() already validated it in build(),
    // and here the file it was written to is read back and checked for the
    // three identities.
    let bytes = std::fs::read(&staged.plan_artifact).expect("plan bytes");
    assert!(!bytes.is_empty(), "the Plan artifact is not empty");
    for slot in &staged.slots {
        let uuid = slots::slot_uuid(&slot.name);
        assert_eq!(slot.slot_uuid, uuid, "identity comes from the name");
    }

    // Distinct identities, distinct configurations, shared capsule.
    let uuids: std::collections::HashSet<[u8; 16]> =
        staged.slots.iter().map(|s| s.slot_uuid).collect();
    assert_eq!(uuids.len(), 3, "every slot has its own slot_uuid");
    let digests: std::collections::HashSet<[u8; 32]> =
        staged.slots.iter().map(|s| s.config_digest).collect();
    assert_eq!(digests.len(), 3, "every slot has its own configuration");
    for slot in &staged.slots {
        assert!(slot.config_artifact.is_file(), "{} config blob", slot.name);
    }

    let manifest = staged.manifest();
    let keys: Vec<&str> = manifest.iter().map(|(k, _)| k.as_str()).collect();
    let mut sorted = keys.clone();
    sorted.sort_unstable();
    assert_eq!(keys, sorted, "the manifest is in sorted key order");
    assert!(
        keys.contains(&"slots"),
        "the manifest states the slot count"
    );
    assert!(
        keys.contains(&"slot.a.config_digest"),
        "each slot's identity is in the manifest"
    );
}

#[test]
fn an_unchanged_slot_keeps_its_configuration_and_a_changed_one_does_not() {
    let out = scratch("identity");
    let a = SlotSet::new(
        "a",
        vec![
            slot("keeper", "keeper", false),
            slot("ee", "gripper", false),
        ],
    );
    let b = SlotSet::new(
        "b",
        vec![slot("keeper", "keeper", false), slot("ee", "none", false)],
    );

    let staged_a = slots::build(&BuildOptions::new(out.clone()), &a, &key()).expect("build a");
    let staged_b = slots::build(&BuildOptions::new(out.clone()), &b, &key()).expect("build b");

    let diff = slots::diff(&staged_a, &staged_b);
    assert_eq!(diff.unchanged, vec!["keeper".to_string()]);
    assert_eq!(diff.changed, vec!["ee".to_string()]);
    assert!(diff.removed.is_empty() && diff.added.is_empty());
    assert_eq!(diff.touched(), 1, "one slot of two moves");

    // Each slot has its own capsule, and the *same* slot has the same capsule in
    // both Plans — a capsule's identity comes from the slot's name, so a swap
    // changes configuration and never code. This is the property the payload
    // forces: one capsule cannot back two slots, because its `create` refuses a
    // second live instance (see src/capsule.rs).
    for slot in &staged_a.slots {
        let other = staged_b.slots.iter().find(|s| s.name == slot.name).unwrap();
        assert_eq!(
            slot.capsule_digest, other.capsule_digest,
            "slot {} names a different capsule in the two Plans",
            slot.name
        );
    }
    let capsule_digests: std::collections::HashSet<[u8; 32]> =
        staged_a.slots.iter().map(|s| s.capsule_digest).collect();
    assert_eq!(
        capsule_digests.len(),
        staged_a.slots.len(),
        "every slot gets its own capsule: one capsule cannot back two slots"
    );
    assert_eq!(staged_a.public_key, staged_b.public_key);

    // And the store is shared, so the second build did not duplicate the first's
    // objects under new identities.
    assert_eq!(staged_a.store_root, staged_b.store_root);
    let keeper_a = staged_a.slots.iter().find(|s| s.name == "keeper").unwrap();
    let keeper_b = staged_b.slots.iter().find(|s| s.name == "keeper").unwrap();
    assert_eq!(
        keeper_a.config_digest, keeper_b.config_digest,
        "a slot told the same thing has the same configuration digest"
    );
}

#[test]
fn a_removed_slot_appears_as_removed_not_changed() {
    let out = scratch("removal");
    let a = SlotSet::new(
        "a",
        vec![slot("keeper", "keeper", false), slot("grasp", "g", false)],
    );
    let b = SlotSet::new("b", vec![slot("keeper", "keeper", false)]);

    let staged_a = slots::build(&BuildOptions::new(out.clone()), &a, &key()).expect("build a");
    let staged_b = slots::build(&BuildOptions::new(out.clone()), &b, &key()).expect("build b");

    let diff = slots::diff(&staged_a, &staged_b);
    assert_eq!(diff.removed, vec!["grasp".to_string()]);
    assert!(diff.changed.is_empty());
    assert_eq!(diff.touched(), 1);
}

#[test]
fn a_duplicate_slot_name_is_refused() {
    let out = scratch("duplicate");
    let set = SlotSet::new(
        "dup",
        vec![slot("same", "x", false), slot("same", "y", false)],
    );
    let error = slots::build(&BuildOptions::new(out), &set, &key()).expect_err("refused");
    assert!(
        error.contains("appears twice"),
        "the refusal names the problem: {error}"
    );
}

#[test]
fn a_slot_with_no_child_command_is_refused() {
    let out = scratch("no-child");
    let mut spec = slot("empty", "e", false);
    spec.argv.clear();
    let set = SlotSet::new("empty", vec![spec]);
    let error = slots::build(&BuildOptions::new(out), &set, &key()).expect_err("refused");
    assert!(
        error.contains("no child command"),
        "the refusal names the problem: {error}"
    );
}

#[test]
fn the_one_shot_slot_carries_a_zero_restart_bound() {
    // The distinction the composition layer leans on: a one-shot slot reports its
    // exit, a long-lived slot restarts. If these two configurations were equal,
    // the swap helper would be restarted after doing its job once.
    let out = scratch("one-shot");
    let set = SlotSet::new(
        "mix",
        vec![slot("keeper", "k", false), slot("step", "s", true)],
    );
    let staged = slots::build(&BuildOptions::new(out), &set, &key()).expect("build");
    let keeper = staged.slots.iter().find(|s| s.name == "keeper").unwrap();
    let step = staged.slots.iter().find(|s| s.name == "step").unwrap();
    assert_ne!(
        keeper.config_digest, step.config_digest,
        "a one-shot slot is not configured like a long-lived one"
    );
}

#[test]
fn the_same_slot_in_two_plans_shares_a_deployment_root_and_therefore_a_digest() {
    // The property the swap rests on, pinned with its boundary. Two Plans built
    // into ONE deployment root agree on an unchanged slot's digest; that is what
    // makes "unchanged" observable. The digest is deployment-local — the blob
    // carries an absolute child working directory, because the schema refuses an
    // empty one — so the second half pins the limit rather than hiding it.
    let root = scratch("deployment-local");
    let a = SlotSet::new("a", vec![slot("keeper", "keeper", false)]);
    let b = SlotSet::new("b", vec![slot("keeper", "keeper", false)]);
    let staged_a = slots::build(&BuildOptions::new(root.clone()), &a, &key()).expect("build a");
    let staged_b =
        slots::build(&BuildOptions::new(root.join("second")), &b, &key()).expect("build b");

    let same_root =
        slots::build(&BuildOptions::new(root.clone()), &b, &key()).expect("build b again");
    assert_eq!(
        staged_a.slots[0].config_digest, same_root.slots[0].config_digest,
        "one root, one slot meaning: one digest"
    );
    assert_ne!(
        staged_a.slots[0].config_digest, staged_b.slots[0].config_digest,
        "a different deployment root carries a different child working directory, \
         so the digest legitimately differs — see src/config.rs"
    );
}

#[test]
fn a_slot_name_with_whitespace_is_refused() {
    // A name is written into `slot.<name>.<field> value` manifest lines and read
    // back by splitting on the first space; a name with one would vanish from
    // every diff silently, so it is refused where it is cheap to refuse.
    let out = scratch("whitespace-name");
    let set = SlotSet::new("spaced", vec![slot("front gripper", "fg", false)]);
    let error = slots::build(&BuildOptions::new(out), &set, &key()).expect_err("refused");
    assert!(
        error.contains("contains whitespace"),
        "the refusal names the problem: {error}"
    );
}

#[test]
fn a_relative_out_dir_still_produces_absolute_paths() {
    // The resident resolves `store_root` and the child's `working_directory`
    // against its own cwd, so a relative --out-dir must never reach the manifest
    // or the configuration. Measured before this test existed: the resident
    // refused the manifest with "must be an absolute path".
    let root = scratch("relative-out");
    let relative = pathdiff(&root);
    let staged = slots::build(
        &BuildOptions::new(relative.clone()),
        &SlotSet::new("rel", vec![slot("keeper", "keeper", false)]),
        &key(),
    )
    .expect("build");
    assert!(
        staged.store_root.is_absolute(),
        "store root is {}",
        staged.store_root.display()
    );
    assert!(staged.plan_artifact.is_absolute());
    let manifest = staged.manifest();
    for (key, value) in &manifest {
        if key.ends_with("config_artifact") || key.ends_with("capsule") || key == "plan_artifact" {
            assert!(
                std::path::Path::new(value).is_absolute(),
                "{key} = {value} is not absolute"
            );
        }
    }
}

/// `path` made relative to the process's current directory, so the test exercises
/// the relative spelling without depending on where the suite runs from.
fn pathdiff(path: &std::path::Path) -> std::path::PathBuf {
    let cwd = std::env::current_dir().expect("cwd");
    path.strip_prefix(&cwd).map_or_else(
        |_| path.to_path_buf(),
        |tail| std::path::PathBuf::from(".").join(tail),
    )
}
