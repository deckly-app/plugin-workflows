# Proof on GitHub

Plan for [T04](https://github.com/deckly-app/Deckly/issues/21). It leaves public,
permanent signature records, so the owner approves each hosted run first. Run 1
was approved on 2026-12-24. Its first attempt (51475135806) built on all three
systems but could not join the packs: Windows had written `assets/hello.svg`
with CRLF. Nothing was signed. The builder now keeps line endings as committed.

## Before the run

1. Review this branch and decide which branch to push. `sample.yml` starts by
   hand only, and GitHub offers that only for a workflow on the default
   branch. The repository on GitHub is empty, so check after the push which
   branch became the default. Preserve both commits: squashing away the
   pinned builder would break the sample. Confirm the repository is public
   and the caller can use the pinned workflow before dispatch.
2. Actions must be allowed to run GitHub's own actions. No secret, environment
   or runner is needed.

## Run 1: the sample in this repository

```sh
R=deckly-app/plugin-workflows
gh workflow run sample.yml -R $R --ref <branch>
gh run list -R $R --workflow sample.yml        # note the number as RUN
```

When it is finished, in a new empty folder:

```sh
gh run download $RUN -R $R -n deckly-package -n impostor
C=$(gh run view $RUN -R $R --json headSha --jq .headSha)
B=$R/.github/workflows/build-plugin.yml
PIN=5b10a54fe1ebcda03845b64735ae68c61dfc2562
P=deckly-package/plugin.decklyPlugin
I=impostor/impostor.decklyPlugin
OTHER=$(printf '0%.0s' $(seq 40))
```

`C` is the sample source. Confirm it is the reviewed caller commit and that
`PIN` is the independently approved builder commit in `sample.yml`.

| # | `deckly-verify-build` with | Must |
| --- | --- | --- |
| 1 | `--repo $R --commit $C --builder $B@$PIN $P` | accept, and print the file's `sha256sum` |
| 2 | `--repo $R --commit $C --builder $B@$PIN $I` | refuse: signed by an unapproved workflow |
| 3 | control: `gh attestation verify "$I" --repo "$R" --source-digest "$C" --signer-workflow "$R/.github/workflows/sample.yml" --signer-digest "$C"` | accept: shows that 2 failed on the builder, not on a broken signature |
| 4 | as 1, on a copy of `$P` with a different change than the impostor (e.g. append `x`) | refuse: another file |
| 5 | as 1, with `--commit $OTHER` | refuse: another source |
| 6 | as 1, with `--builder $B@$OTHER` | refuse: another revision of the build |

Also record:

- `unzip -p $P com.deckly.build-sample/deckly-plugin.json`: `programs` names
  `x86_64-unknown-linux-gnu`, `x86_64-pc-windows-msvc` and
  `aarch64-apple-darwin`.
- In each job's log, "Set up job", "GITHUB_TOKEN Permissions": `build` has
  Contents read, `merge` nothing of its own, and only `attest` (and the
  sample's `impostor`) has attestations write. GitHub adds Metadata read.
- In the same place, that every job ran on a GitHub-hosted runner.

## Result of run 1

[Run 51479684361](https://github.com/deckly-app/plugin-workflows/actions/runs/51479684361),
source `4a4d6fd5d7528251f518fcf88c04d43cf53cd501`, checked on 2026-12-24.

- Checks 1 and 3 accepted; 2, 4, 5 and 6 refused, for the reasons in the table.
- Package SHA-256: `aee1a87f9eedaffee9dfcbb3a3389bce0018864e7f65d7bd8175686cab31ff6c`.
  Its manifest names all three systems.
- The logs show Contents read for `build`, only Metadata read for `merge`, and
  Attestations write only for `attest` and `impostor`. Every job ran on a
  GitHub image.

## Run 2: a plugin in another repository

Run 1 distinguishes the commits but uses the same repository for both.
Before T04 is closed, repeat checks 1, 5 and 6 with the same inert sample
in a separately approved public repository. Use its source commit and
repository for verification but keep the same builder path and pin. Check
also that `--repo deckly-app/plugin-workflows` refuses that package.

## Result of run 2

[Run 51633456447](https://github.com/deckly-app/build-sample/actions/runs/51633456447),
attempt 2, source `deckly-app/build-sample@0d42abaa92f99c85afbb30bf2c927f3dd4b28607`,
checked on 2026-12-24. In attempt 1 GitHub had no macOS runner free; nothing
was signed.

- Checks 1, 5 and 6 gave the results in the table, as did a changed file.
  `--repo deckly-app/plugin-workflows` was refused.
- Package SHA-256: `db517121a15a01aa557d9d367deff4a2f357b9465ff46da6de86fc06db187c3f`.
  Its manifest names all three systems.
- The job permissions and GitHub images were as in run 1.

## Checked locally on 2026-12-23

- The verifier against real signed evidence of the same kind: a file of
  `taiki-e/cargo-hack` v0.6.48, built by a workflow in `taiki-e/github-actions`
  that is called by a full commit. It was accepted for the right source and
  builder. It was refused for another commit, builder revision, builder,
  repository and for a changed file. This proves the check, not our build.
- The workflows: the contract tests, `actionlint` 1.7.12 and `zizmor` 1.33.1
  (offline).
- The sample: tests, lints and `deckly-cli` 0.0.2 `pack` on Linux only. The
  verifier refused this unsigned package; the digest in gh's failed lookup
  matched `sha256sum` of the package.

Not shown by any local check: that the build runs on GitHub, that Windows and
macOS packs build and join, that GitHub limits each job as written, and that
the evidence it signs is accepted.
