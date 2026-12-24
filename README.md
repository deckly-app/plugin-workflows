# Deckly plugin workflows

The shared build for plugins in the [Deckly](https://github.com/deckly-app/Deckly)
Marketplace, and the check that a package really came from it.

Status: proven on GitHub with the sample here; not yet from another repository. See
[docs/hosted-proof.md](docs/hosted-proof.md).

## Build a plugin

Call the build from the plugin's repository by a full commit of this one. A
branch or tag can move, so evidence from it is not enough for the Marketplace.

```yaml
jobs:
  build:
    permissions:
      contents: read
      id-token: write
      attestations: write
    uses: deckly-app/plugin-workflows/.github/workflows/build-plugin.yml@<full commit>
```

It tests and packs the plugin on Linux (x86_64), Windows (x86_64) and macOS
(Apple silicon) and joins the packs into one `plugin.decklyPlugin`. The plugin
needs a committed `Cargo.lock`. `with: project-dir:` names its folder when that
is not the top of the repository. Later jobs download the package with
`artifact-ids: ${{ needs.build.outputs.artifact-id }}`; a name could be taken
by another job.

## Check a package

```sh
cargo run --locked -- \
  --repo <owner/repository> --commit <full source commit> \
  --builder deckly-app/plugin-workflows/.github/workflows/build-plugin.yml@<full commit> \
  plugin.decklyPlugin
```

It needs the [GitHub CLI](https://cli.github.com), signed in. It hashes the
file, has `gh attestation verify` find and check GitHub's signed evidence for
it, and then holds every verified record against the repository, the source
commit, the workflow and the workflow's commit. All must match, and each must
be about this one file. It prints what it found as JSON, or `refused:` with
the reason and exit code 1.

Run the verifier in a trusted checkout with a trusted `gh` on PATH. Supply
the expected repository, source commit and approved `--builder` from review
policy, never from the plugin or a submitted JSON report. The builder list
belongs to the registry. Keep the verified bytes immutable or compare their
digest again before use.

The verifier checks both the exact `@<commit>` in the signing workflow URI
and the resolved signer digest, separately from the source commit. See
[GitHub CLI verification](https://cli.github.com/manual/gh_attestation_verify)
and [GitHub's reusable workflow documentation](https://docs.github.com/en/actions/how-tos/reuse-automations/reuse-workflows).

## What each job can reach

| Job | Runs | May |
| --- | --- | --- |
| `build` | the plugin's code | read the plugin's repository |
| `merge` | `deckly-cli` on the packs | nothing |
| `attest` | two pinned GitHub actions | sign evidence |

No job takes a secret. The registry's signing key must never be stored here or
in a plugin's repository.

## What the evidence does not say

- That the plugin is safe. The plugin's code runs while it is built and can
  shape its own package, so the source at that commit still needs a review.
- Which runner built the packs. GitHub signs that only for `attest`. The build
  asks for GitHub's runners by label, and GitHub gives a called workflow the
  caller's own runners only when both have the same owner. So `deckly-app`
  must not give a runner of its own the labels used here.
- That a rebuild gives the same file. Rust, `deckly-cli` and the actions are
  pinned; GitHub updates its runner images weekly.

## Work on it

```sh
cargo fmt --all
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

`tests/workflows.rs` holds the build workflow to the table above. MIT licensed.
