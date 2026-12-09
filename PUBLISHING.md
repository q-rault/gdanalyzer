# Publishing

A release is one run of **Cut release**, from the Actions tab. There is no local release command.

Cut release commits the new version and pushes a `v<version>` tag, which starts **Publish release** (`.github/workflows/release.yml`). Publish release checks that the tag matches the version in `Cargo.toml`, publishes to crates.io (trusted publishing, no token), then creates the GitHub release. Tags with a prerelease suffix (`v1.3.0-rc.1`) become GitHub prereleases.

## Releasing

**Actions → Cut release → Run workflow**, on `main`:

| Input | Values |
| --- | --- |
| bump | `patch`, `minor` or `major` |
| pre | `none` for a stable release, or `alpha`, `beta`, `rc` |
| version | an exact version instead, such as `1.3.0-rc.1` (overrides the two above) |
| dry run | pick the version and run the tests, push nothing |

It updates `Cargo.toml` and `Cargo.lock`, runs the tests (only `cargo check` when main's CI already passed on that commit), merges `release: v<version>` into `main` through a pull request it opens and merges itself (`main` takes no direct push), pushes the tag and starts Publish release. The run summary shows the version it picked.

How the version is picked, from the current one:

| Current | bump | pre | Next |
| --- | --- | --- | --- |
| 1.2.3 | patch | none | 1.2.4 |
| 1.2.3 | minor | none | 1.3.0 |
| 1.2.3 | major | none | 2.0.0 |
| 1.2.3 | minor | beta | 1.3.0-beta.1 |
| 1.3.0-beta.1 | minor | beta | 1.3.0-beta.2 |
| 1.3.0-beta.2 | minor | rc | 1.3.0-rc.1 |
| 1.3.0-rc.1 | minor | none | 1.3.0 |
| 1.3.0-rc.1 | major | none | 2.0.0 |

From a prerelease, a bump that already leads to its version stays on it, so keep the same `bump` through the betas, the release candidates and the release. Going back (from `rc` to `beta`) is refused. To see a pick without releasing, run Cut release with **dry run**, or `python scripts/release.py next-version minor rc`.

## When a release fails

- **Publish release failed on a transient error** (runner or network): open the run and use **Re-run failed jobs**.
- **It needs a fix, and crates.io does not have the version yet**: delete the tag (Code → Tags, or `git push origin --delete v<version>`) and the GitHub release if one was created, merge the fix to `main`, then run Cut release with **version** set to the same version. It tags `main` as it is, since the version is already there.
- **crates.io already has the version**: it cannot be published again. Release the fix as the next patch.

## The first release

crates.io trusted publishing can only be set up for a crate that exists, so the first version is published by hand:

1. Run Cut release with **version** `0.1.0` (the version already in `Cargo.toml`): it tags `main` as it is. Publish release then fails at the crates.io step, as no trusted publisher is set up yet; that is expected.
2. From the tag, with a crates.io API token (`cargo login`): `git checkout v0.1.0 && cargo publish --locked`.
3. On crates.io, gdanalyzer → Settings → Trusted Publishing → add GitHub: owner `q-rault`, repository `gdanalyzer`, workflow `release.yml`.
4. Create the GitHub release by hand: `gh release create v0.1.0 --verify-tag --generate-notes`. Re-running Publish release would fail, as crates.io already has the version.

From then on, releases need no token.

## Godot's test scripts in CI

The conformance test (`tests/conformance.rs`) runs Godot's GDScript test scripts, which gdsyntax vendors in `tests/godot/4.7`. CI and Cut release check out gdsyntax at the release `Cargo.lock` uses (`v<version>`, only `tests/godot`) into `.godot-tests/`, and point `GDANALYZER_GODOT_TESTS` at it. With `CI` set, the test fails if the folder is missing; locally, it uses a gdsyntax checkout next to this repository, or skips.

## Automation set up once

### Following gdsyntax: `DEPENDENCY_PR_TOKEN`

**Update gdsyntax** (`.github/workflows/update-gdsyntax.yml`, which calls gdsuite's reusable `update-crate.yml`) keeps one PR open, on the `auto/update-gdsyntax` branch, that moves the `gdsyntax = "..."` requirement in `Cargo.toml` and `Cargo.lock` to gdsyntax's latest stable release. gdsyntax's Publish release starts it after each stable release (its `DEPENDENTS_TRIGGER_TOKEN` must give access to `q-rault/gdanalyzer`, see [gdsyntax's PUBLISHING.md](https://github.com/q-rault/gdsyntax/blob/main/PUBLISHING.md)); it can also be run from the Actions tab. Once CI passes on its latest commit, **Merge automatic PRs** (`.github/workflows/merge-auto-prs.yml`, which calls gdsuite's reusable `merge-auto-pr.yml`) merges it with `DEPENDENCY_PR_TOKEN`. If the PR changed nothing but `Cargo.toml` and `Cargo.lock`, it then starts Cut release with a patch bump, so the update reaches the next repository without a click. If CI fails on the PR, push the needed changes to its branch: it merges once CI passes, and releasing is then yours (Cut release).

The weekly **differential** workflow keeps another PR, on the `auto/fidelity` branch, that updates `docs/fidelity.json` with the benches' totals (for the GDSuite docs' "How close to Godot" page). It is opened with the same token, and merged the same way once CI passes. It opens no PR when a bench finds a false error or a false warning.

A PR opened with a workflow's default token gets no CI, so the workflow uses a token of yours. The `gdsyntax update PRs` token that gdhealth, gdtest and gdtidy use serves here too:

1. Account settings → Developer settings → Personal access tokens → **Fine-grained tokens** → `gdsyntax update PRs` → Edit.
2. Repository access: add `q-rault/gdanalyzer` (permissions stay **Contents** and **Pull requests**: Read and write).
3. Store it as the `DEPENDENCY_PR_TOKEN` secret here: `gh secret set DEPENDENCY_PR_TOKEN -R q-rault/gdanalyzer` (it asks for the value; paste the token).

Without it, the PR is still opened but CI does not run on it (and the repository must allow GitHub Actions to create pull requests: Settings → Actions → General).

### Telling gdcompile, gdhealth and gdsuite: `DEPENDENTS_TRIGGER_TOKEN`

After each stable release, Publish release starts **Update gdanalyzer** in gdcompile, gdhealth and gdsuite, which open their PRs. It needs a fine-grained token with **Actions: Read and write** on those three repositories (the `DEPENDENTS_TRIGGER_TOKEN` of gdsyntax, with them added, serves), stored with `gh secret set DEPENDENTS_TRIGGER_TOKEN -R q-rault/gdanalyzer`. Without it, the release says so: run Update gdanalyzer in each of them by hand.
