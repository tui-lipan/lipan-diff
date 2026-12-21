# Performance experiments

Start with the workload you want to improve. Each entry links to the
decision, evidence and conditions for trying an idea again. Use the
[benchmark guide](../../BENCHMARKS.md) for current commands.

| Topic | Decision | Evidence |
|---|---|---|
| Scattered edits and the 128/129 threshold | Adopted the disjoint replacement test | [Why it works](2026-12-16-alignment.md#isolated-replacements) |
| Line scanning | Adopted eight-byte masks and a separate bare CR check | [Variants and failure modes](2026-12-16-alignment.md#finding-line-endings) |
| One-sided edits and sparse exact matching | Adopted with an explicit memory trade-off | [Solver decisions](2026-12-16-alignment.md#general-alignment) |
| Shrinking the search radius globally | Rejected after an oracle failure | [Radius experiment](2026-12-16-alignment.md#fallback-experiments) |
| Filtering through two hash sets | Rejected as a default after regressions | [Filtering experiment](2026-12-16-alignment.md#fallback-experiments) |
| End-to-end effect | Measured separately in OpenCode | [Full frames](2026-12-16-alignment.md#opencode) |
| First comparison with Git, imara-diff and similar | Fastest on 9 of 15 inputs, 1 of 5 real file revisions | [Eight-engine comparison](2026-12-16-engines.md) |
| Shared index and moved blocks | Adopted four-byte positions and checked rotations | [Pruning and collisions](2026-12-16-shared-index.md#what-changed) |
| Short, dense remainders | Adopted a bit-parallel LCS trace | [Alignment and memory](2026-12-16-shared-index.md#paired-results) |
| Extended eight-engine run | Lowest median on 35 of 35 inputs, one practical tie | [Results and limits](2026-12-16-shared-index.md#eight-engines) |
| Multiword alignment and supported anchors | Closed all five length gaps and two more on the extended corpus | [55 inputs and trade-offs](2026-12-16-multiword.md) |
| Unseen CPython and curl revisions | Fastest on 41 of 45 pairs, four scripts above minimum length | [All losses and replay checks](2026-12-21-unseen.md) |
| Reusing matching rows and widening bounded traces | Fastest on all 100 development pairs, four shorter scripts | [Timing, replay and peak heap](2026-12-21-alignment.md) |
| Native full-file comparisons | 596 wins across six runners before reducing temporary allocations | [Platform results and follow-up](2026-12-21-native.md) |
| Repeated editing sessions | Share offsets and reuse untouched pieces when byte ranges are known | [Range edits, full snapshots and retained imara](2026-12-16-editing.md) |
| Thousands of scattered changes | Keep relative line and byte counts in a balanced piece tree | [Rewrites, newline shifts, saves and live memory](2026-12-16-piece-tree.md) |
| Line shifts and viewport queries | Store relative line counts for long histories and preserve eager full reads | [Read frequency, timing and memory](2026-12-16-relative-edits.md) |
| Recorded sessions and memory retention | Release oversized local buffers after large deletions | [Latency, retention, soak and fuzz tests](2026-12-16-hardening.md) |
| Native editor checks | Verified packaged builds, replay and memory retention on macOS and Windows | [Native results and a repeated Svelte slowdown](2026-12-16-native.md) |
| Multi-cursor transactions | Validate all ranges up front and align nearby patches together | [Timing, allocations and sparse cases](2026-12-16-batch.md) |

## Open questions

1. **Can we preserve shorter scripts with fewer fragmented hunks?**
   The additional DiffView case saved 80 changes and gained three hunks.
   Compare tie-breaking on repeated rows while checking the distance
   oracle and the [placement baseline](2026-12-16-multiword.md#results).
2. **Can small comparisons spend less on the index?** The trace now
   reuses storage across gaps. Investigate asymmetric gaps such as
   `source-files.c` and measure both peak space and comparison latency.
3. **What does a real editor read after a line split?** The
   [recorded traces](2026-12-16-hardening.md) contain real edits with
   simulated reads. Capture viewport sizes and full reads per frame
   from an editor. Include promotion, switching costs and time spent
   copying the remaining text when a large deletion releases storage.
4. **Do close platform results hold on dedicated hardware?** Check
   [the native comparisons](2026-12-21-native.md) on idle machines.
   Both corpora informed tuning. Freeze fresh inputs before assessing
   performance on unseen revisions.
5. **Can wide gaps use less space?** Try recomputing rows from periodic
   checkpoints. Check the peak on `setopt.c` while preserving script
   lengths and the speedups on both large generated files.

## Recording a result

Add a dated Markdown note and link it here. Give the proposed mechanism,
base revision, workload and reproduction steps. Record the decision
(adopted, rejected or inconclusive), timing distribution, edit counts,
replay and memory checks where relevant. Include counterexamples and the
specific change that would warrant another trial. Keep raw numeric data
in `data/`. Leave external source trees, copied inputs, binaries and
machine-specific logs outside the repository. Link superseded notes to
the newer evidence so earlier outcomes stay discoverable.
