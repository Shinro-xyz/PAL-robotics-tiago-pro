# Demo A — the plan to make it general

Date: 29 Oct 2026 · Owner: Adil
Evidence: `evidence/coverage.txt`, `evidence/parity.txt`, `evidence/verified.txt`, `evidence/ee-comparison.txt`

Where we are: **4 blocks, 74 declaration files answered, 0 gaps, 37/37 assertions pass, 4/4 parity with
measurement.** That is two products, one target, four values. General means four axes at once.

---

## What "general" has to cover

| Axis | Now | General | What breaks if the design is naive |
| --- | --- | --- | --- |
| **values** | 4 menu values, 2 products | 5+ families: PAL gripper, Pro Gripper, Robotiq 2F-85/140, Robotiq **EPick vacuum**, Hey5, Allegro, custom, none | a `width` field is meaningless for vacuum and for a 16-DoF hand |
| **products** | TIAGo Pro, SEA arm | every PAL product with a launch menu | the SRDF root, module set and repo list are currently written into the blocks |
| **targets** | `humble_public_sim` + 3 more by hand | real robot / Gazebo / MuJoCo, per distro | admission is a property of (value × target), not of the value |
| **dimensions** | end effector only | FT sensor (`rokubi`, `ati`), wrist (`spherical`, `straight`), laser, camera | the same mechanism, so the EE must not be special-cased in the code |

---

## What is already general (and must stay that way)

1. **Blocks are data.** Four YAMLs, one schema, no code path per value.
2. **Assertions are data** (`checks/*.yaml`). Adding a value adds a checks file; the executor is generic.
3. **The file→field mapping is a rule table** (`RULES` in `check_coverage.py`), not `if end_effector == …`.
4. **Refusal is a first-class outcome.** `custom` has a block whose verdict is `refuse`; a missing block is
   also a refusal. Both are printed, neither crashes.
5. **The tools are value-agnostic.** `verify_blocks.py`, `check_coverage.py`, `parity.py` iterate over
   whatever is in `blocks/`.

## What is still product-specific (the work)

| Hard-coded now | Becomes | Why it matters |
| --- | --- | --- |
| repo list in three tools | `products/<product>.yaml` with the repo set | a third product must not need a code edit |
| `{robot}`, `{moveit}` path aliases in checks | product manifest supplies them | otherwise every product repeats paths |
| SRDF root path inside each block | product manifest, referenced by name | the same value ships on two products |
| `runtime.modules` list per block | product manifest (`supervised set`) + block delta | the six modules are TIAGo Pro's, not the hand's |
| `admission.targets` keys | a target registry (`humble`, `alum`, `sim`, `real`) | verdicts must compose: distro × target |

That refactor is mechanical and small — one manifest per product, three tools read it. It is the first
thing to do after G1, and it is a precondition for the fifth value.

---

## The ladder, with the test that closes each rung

| Rung | Deliverable | Test that must pass | Cost |
| --- | --- | --- | --- |
| **R0 — now** | 4 blocks, 3 tools | 74/0 coverage, 61/61 assertions, 4/4 parity | done |
| **R1 — product manifest** | `products/tiago_pro.yaml`, `products/pal_sea_arm.yaml`; no repo list in code | tools produce byte-identical evidence after the refactor | 0.5 d |
| **R2 — the fifth value** | a real, existing value from another product (Robotiq 2F-85, then **EPick vacuum**) as one block | **0 code edits**; coverage 0 gaps or an explicit, listed gap; schema needs no new field | 1–2 d |
| **R3 — the invented value** | a value with no packages, refused by name | refusal appears in parity output with a reason, no files written | hours |
| **R4 — generation** | PAL's files emitted from the blocks; the `.em` templates and collision generator driven by them | **round-trip: `diff` = 0** against the checked-in files | 2–4 d |
| **R5 — function** | generated tree runs in the image | **passed for the accepted value** (`pal-pro-gripper`): same 7 controllers, TF link present, `compute_ik` OK, `plan_kinematic_path` returns a trajectory — `evidence/r5-generated-tree.txt` | done, ~1 h |
| **R6 — the swap** | the same set under Cake | Demo B's criteria | Demo B |

**The EPick test is the acid test of the schema.** A vacuum gripper has: no fingers, no width, no
JointTrajectoryController for a gripper joint, and a suction action instead of a grasp service. If it fits
the current block without a new field, the schema generalises. If it needs `fingers`, `width` or a
`gripper`-shaped field, the schema is still one end effector's shape and we say so.

---

## Invariants (these are the definition of "general", not aspirations)

1. Every value in a product's launch menu has a block, **or** appears in the refusal list — never silently.
2. The menu is generated from the block set. No third list, in any language.
3. No code contains a literal end-effector value except the generic dispatch. Today there are two such
   literals (`gripper_grasper.launch.py`, `default_controllers.launch.py`); both must go before R2.
4. Adding a value = one file. Adding a product = one manifest. Adding a target = a row in the target
   registry.
5. A gap is a listed line in `evidence/coverage.txt`, never an absent row.

## What would falsify the whole approach

- Adding a value requires a code edit → the declaration is not the source of truth (rung 2 catches this).
- Two values need different schema fields → it is not one interface, it is a union (the EPick test).
- Round-trip diff is non-empty for reasons other than whitespace → the mapping was a story (rung 4).
- Parity disagrees on a value we can measure → the block encodes an opinion, not a fact (rung 0's test,
  which already caught one: see `checks/allegro-hand.yaml`, the SRDF-root correction).

## Order of work

R1 (half a day) → R2 with 2F-85, then EPick → R3 → **then decide**: R4's generation is where G1's
"stop at the mapping, or generate" question lands, and it is the only rung that costs real days.
