# Evidence — the run outputs both findings cite

These are the resident and probe outputs the two finding documents quote, copied out
of the gitignored `cake/work/` tree so a clone can read them. Each is a plain text
capture; nothing here was edited after the run.

| File | What it shows |
| --- | --- |
| `bisect-stub-one.out` | one slot activates: `plan active … resources=1 slots=1` |
| `bisect-stub-two.out` | two slots refused: `plan candidate failure creates=2 destroys=2 reason=port-refused stage=publish_pointers` |
| `bisect-stub-a.out` | three slots, same refusal with `creates=3` |
| `probe2-resident.out` | the one-slot resident used for the configuration experiment (activates, then clean shutdown) |
| `manual-resident.out` | the three-slot resident whose flight ring carries the aborted transaction |
| `manual-resident-apply.out` | the same run after `apply-plan` — `transaction_phase ABORTED` |
| `oneshot/verdict.txt` | `tests/fixture-oneshot.sh`: a one-shot slot runs `a,b,a`, and `RequestRollback` moves the plan record without recreating anything |
| `oneshot/runs.log` | that fixture's child output — one line per generation, `a` `b` `a` |

The apply/refusal results themselves (A→A `COMPLETED`, A→one-b `ABORTED`) were printed by
`admin-probe` and are quoted in `../FINDING-configuration-not-held.md`; the flight-ring
tail that names the abort is in that document's root-cause section.

## Regenerating them

```bash
cd ../cake
./generate.sh && cargo build --offline
# one / two / three slots, with the resident's own output kept:
for set in stub-one stub-two stub-a; do
  ./target/debug/tiago-plan build --out-dir "$PWD/work/bisect-$set" --set "$set" --gate-fixture-key
  # then start ./bin/plan-resident against a config naming that plan, as
  # tests/fixture-swap.sh does in its section 3, and keep its stdout
done
```

`tests/fixture-swap.sh` is the scripted version of all of it and is the thing to run
first: it is expected to stop after `apply-plan B`, which is the second finding.
