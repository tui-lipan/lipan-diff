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

## Open questions

1. **Can we close the five remaining edit-count gaps?** Compare a bounded
   multiword trace with local anchor refinement on the cases where Git
   minimal found shorter scripts. Track hunk placement and peak heap as
   well as time. Keep the 128-row boundary test in both orientations.
2. **Can small comparisons spend less on the index?** Six cases used
   more peak heap. Try reusing storage across gaps. Include the small
   AsciiDoc cases and verify that moving a block still takes one index.
3. **How much does reusing state matter?** Replay the same editing session
   with `Document::update`, fresh comparisons and retained imara interners.
   Account for initial indexing, refresh latency and retained bytes separately.
4. **Do the rankings transfer?** Freeze new revision pairs outside the
   current Git and tui-lipan corpus before tuning. Include small files, generated code, repeated
   text, CRLF and missing final newlines. Repeat on ARM and Windows.

## Recording a result

Add a dated Markdown note and link it here. Give the proposed mechanism,
base revision, workload and reproduction steps. Record the decision
(adopted, rejected or inconclusive), timing distribution, edit counts,
replay and memory checks where relevant. Include counterexamples and the
specific change that would warrant another trial. Keep raw numeric data
in `data/`. Leave external source trees, copied inputs, binaries and
machine-specific logs outside the repository. Link superseded notes to
the newer evidence so earlier outcomes stay discoverable.
