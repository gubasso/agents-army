# agents-army


<!-- BEGIN release-kit -->

## Workflow

- This repository runs the release-kit workflow. `rk method invariants` states what must stay true.
- Every commit that reaches the trunk MUST be a Conventional Commit.
- Run `rk status` before changing any file `.release-kit/manifest.json` names. Before reading a gap in `rk setup check` as a setup defect, run `rk setup status`. A credential this runtime cannot reach leaves a step unknown, which is an observation boundary and not drift.
- After an rk pin move, run the upgrade through the rk-setup skill of the rk in the devshell (`rk skill show rk-setup` before `rk upgrade`), never a host copy.
- The full method is `rk method --list`.

<!-- END release-kit -->
