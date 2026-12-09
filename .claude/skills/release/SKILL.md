---
name: release
description: Cut a release of physure (Python/PyPI, Rust core/crates.io, Java/Maven Central, or WASM/npm). Use when asked to release, publish, bump the version, or tag a version — there are four independent release flows and version numbers, each enforced by CI tag-match checks.
---

# Cutting a release

**Version bumps happen only via the bump workflows below — never by hand
in a feature/fix PR.** Each package has its own version and its own tag
prefix; CI rejects a release tag that doesn't match the package's
version file.

## The four release flows

| Package | Bump workflow (manual trigger) | Release workflow (started by the bump) | Tag prefix | Registry |
|---|---|---|---|---|
| `physure` (Python) | `bump-release.yml` — bumps `physure-python/physure/__init__.py` and `physure-python/pyproject.toml` | `release.yml` | `vX.Y.Z` | PyPI (Trusted Publishing) |
| `physure` (Rust crate) | `bump-core-release.yml` — bumps `[workspace.package] version` in root `Cargo.toml` | `core-release.yml` — also builds and attaches prebuilt `phs` + `physure-lsp` binaries (5 platforms) to the GitHub release | `core-vX.Y.Z` | crates.io (Trusted Publishing) |
| `physure-java` | `bump-java-release.yml` — bumps `physure-java/pom.xml` | `java-release.yml` — builds native JNI libs (5 platforms), publishes via Sonatype Central Portal | `java-vX.Y.Z` | Maven Central (`io.github.alexisrx96:physure`) |
| `physure` (npm/WASM) | `bump-wasm-release.yml` — no `bump` part: it brings `physure-wasm/package.json` to the workspace version and tags it, so run it **after** the core bump | `wasm-release.yml` | `wasm-vX.Y.Z` | npm (Trusted Publishing) |

No PyPI/crates.io/npm tokens exist locally for any of these — never try
`twine`, `cargo login`, or `npm login` locally. All four use short-lived,
per-run tokens (OIDC Trusted Publishing for PyPI, crates.io, and npm; stored
secrets in a required-reviewer GitHub environment for Maven Central).

## How a release really runs (read this first)

Verified on 0.3.0, 0.4.0 and 0.5.0. The order is:

1. The work is merged by PR (a merge commit keeps one commit per change).
2. A `docs(changelog): cut X.Y.Z` PR moves `[Unreleased]` to the new version
   with its tags and the UTC date of the `v*` tag (from 0.3.0; older headings carry the date of the cut) (as #66 did for 0.2.4 and #69
   for 0.3.0; fix the date if the tag lands on another day). A PR that
   only touches `*.md` runs no CI: `tests.yml` has `paths-ignore: '*.md'`.
3. Trigger the `bump-*` workflows **one at a time**, each with
   `-f bump=minor` (or `patch`/`major`). They commit, tag and push straight
   to main, so no version bump can go through a PR, and a hand edit of a
   version file would be bumped again by the workflow. The Python and core
   bumps put the lock files (`Cargo.lock`, `physure-python/uv.lock`) in the
   same commit (`scripts/sync_lock_versions.py` rewrites their version lines
   and nothing else), so no checkout is left with a lock-file diff.
4. **The bump starts its own release.** A tag pushed with `GITHUB_TOKEN`
   starts no workflow (GitHub does not let that token cause runs; seen on
   0.3.0, when no run followed any of the three tags), so the last step of
   each bump, "Start the release pipeline", runs
   `gh workflow run <release>.yml --ref <tag>`. `workflow_dispatch` is the
   exception to the rule, and the release workflows accept it. Their
   `check-version` jobs compare the ref with the version file, so a dispatch
   from a branch fails before anything is built. **This path ran on 0.4.0: the Python, core and Java bumps started their releases by
   dispatch and the runs passed (OIDC trusted publishing accepted a `workflow_dispatch` run). The
   WASM bump's dispatch failed with HTTP 422 because `wasm-release.yml` had no
   `workflow_dispatch` trigger; that is fixed, and it was the only failure of its kind. On 0.5.0
   the dispatch started all four releases (Python, core, Java, WASM) with no failure.** If the
   step failed or the release run is missing, start it by hand:

   ```bash
   gh workflow run release.yml --ref v0.4.0        # core-release.yml / core-v0.4.0, java-release.yml / java-v0.4.0
   ```

   If the dispatch itself does not work (for instance the OIDC trusted
   publisher refuses a `workflow_dispatch` run), the old way still does:
   recreate the tag at the same commit, as the user.

   ```bash
   SHA=$(git rev-parse origin/main)   # the commit "chore: release <tag>"
   gh api -X DELETE repos/Alexisrx96/physure/git/refs/tags/<tag>
   gh api repos/Alexisrx96/physure/git/refs -f ref=refs/tags/<tag> -f sha="$SHA"
   ```

   The API call pushes no objects. A tag nobody has used yet is safe to
   delete; check there is no GitHub release for it first. `git push origin
   <tag>` works too: the pre-push hook (`scripts/pre_push_clean_test.py`)
   skips the build and the tests for a push that only creates or deletes
   tags, provided the tag points to a commit that is already on a remote
   branch. A push that carries a branch, or a tag on a commit the remote has
   never seen, runs everything (about 12 minutes on 0.3.0, longer since: run it
   in the background). Never skip the hook with `--no-verify`.
5. Wait for each release run and verify it before the next bump (steps
   below). Publishing to PyPI, crates.io and Maven Central cannot be undone.
   On 0.5.0 the order Python, core, Java, WASM worked as written: each
   release finished before the next bump.

## Two independent versions worth knowing about

- `physure-wasm/Cargo.toml` has `version.workspace = true` — it silently
  moves whenever `bump-core-release.yml` bumps the workspace version. It
  is **not** independently bumpable via a Cargo.toml edit alone.
- `physure-wasm/package.json`'s `"version"` is a separate field.
  `wasm-release.yml`'s `check-version` job requires the tag,
  `Cargo.toml`'s (workspace-inherited) version, and `package.json`'s
  version to all match. `bump-wasm-release.yml` does that: it reads the
  workspace version, writes it into `package.json`, commits, tags and
  starts the release. It takes no `bump` part (the version is the
  workspace's, which `bump-core-release.yml` moves), and it refuses a tag
  that already exists.

## Tag-prefix overlaps worth knowing about

The "Tag prefix" column above shows the prefix each *bump workflow*
produces — but the release workflows themselves accept more than that:

- `release.yml` actually triggers on `v*`, `py-v*`, **and** `py-core-v*`
  (not just `vX.Y.Z`) — its `check-version` job strips whichever prefix
  matched, trying `py-core-v`, then `py-v`, then `v`, before comparing
  against `__version__`. Neither bump workflow ever produces `py-v*` or
  `py-core-v*`; these only matter if you're tagging by hand.
- `core-release.yml` triggers on `core-v*` **and** `py-core-v*` too. That
  overlap means pushing a `py-core-v*` tag fires *both* `release.yml` and
  `core-release.yml` at once — two independent, differently-versioned
  release pipelines simultaneously. Avoid tagging `py-core-v*` unless you
  specifically intend to trigger both.

## Steps: Python release

1. Confirm main is green: `gh run list --branch main --limit 3`.
2. Trigger the bump: `gh workflow run bump-release.yml -f bump=patch` (or
   `minor`/`major`).
3. Watch it commit + tag + push:
   `gh run watch $(gh run list --workflow bump-release.yml --limit 1 --json databaseId -q '.[0].databaseId')`.
   Its last step starts `release.yml` for the tag `vX.Y.Z` (see "How a release
   really runs").
4. Watch the release run: `gh run watch` (jobs: `check-version` →
   `wheels` / `sdist` → `publish` → `github-release`).
5. Verify: `pip index versions physure` or
   https://pypi.org/project/physure/ (`curl -s https://pypi.org/pypi/physure/json`
   lists the files), then smoke-test the published wheel in an isolated
   environment: `uv run --no-project --isolated --with physure==X.Y.Z python -I -c "import physure; print(physure.__version__)"`.

## Steps: Rust core release

1. Confirm main is green.
2. Trigger: `gh workflow run bump-core-release.yml -f bump=patch`.
3. Watch it tag `core-vX.Y.Z` and push; its last step starts
   `core-release.yml` (see "How a release really runs").
4. Watch the release run: jobs `check-version` → `publish` (crates.io) +
   `phs-binaries` (5-platform matrix) → `github-release`.
5. Verify: https://crates.io/crates/physure, or the API with a generic
   `User-Agent` (it refuses a request without one):
   `curl -s -A "release-check" https://crates.io/api/v1/crates/physure` (`max_version`),
   and check the GitHub release has all 5 `phs-*` binary archives attached.

## Steps: Java release

1. Confirm main is green.
2. Trigger: `gh workflow run bump-java-release.yml -f bump=patch`.
3. Watch it tag `java-vX.Y.Z` and push; its last step starts
   `java-release.yml` (see "How a release really runs").
4. Watch the release run: jobs `check-version` → `native-libs` (5-platform
   matrix) + `bindings-tests` (the strict tests of the Java and WASM
   bindings, on every LTS Java and on every platform the jar ships a library
   for, `bindings.yml`) → `publish` (Maven Central via Sonatype Central
   Portal, GPG-signed; `-DskipTests`, the tests ran in `bindings-tests`).
5. **A green `publish` job is a public release.** `physure-java/pom.xml` sets
   `autoPublish` to `true` (decided 2026-10-30), so the portal publishes the
   deployment once it has validated it, and Maven Central cannot be undone.
   It can take long: on 0.5.0 the publish job finished at 22:34 UTC, the
   portal showed the deployment validated, and `maven-metadata.xml` listed
   0.5.0 only at 00:22 UTC, 1 h 48 min later. Do not conclude it failed, or
   publish again, within the first two hours: check
   https://central.sonatype.com/publishing/deployments and the metadata below.
   The artifact is `io.github.alexisrx96:physure`: the directory is
   `physure-java`, and `physure-java` was the artifact id up to 0.2.3, which
   is why a lookup under that name shows 0.2.3 as the latest. Until the
   artifact propagates,
   `https://repo1.maven.org/maven2/io/github/alexisrx96/physure/X.Y.Z/`
   can still answer 404. 0.3.0 is there (released from the portal under the
   old setting); 0.2.4 never reached Maven Central, so if its deployment is
   still staged in https://central.sonatype.com/publishing/deployments,
   publish it or drop it.
6. Verify: `curl -s https://repo1.maven.org/maven2/io/github/alexisrx96/physure/maven-metadata.xml`
   lists the released versions, and
   https://central.sonatype.com/artifact/io.github.alexisrx96/physure shows
   the page (propagation to the search can take a few hours).

## Steps: WASM/npm release

1. Confirm main is green.
2. Check the current workspace version: `grep -m1 '^version' Cargo.toml`. It is
   the version that will be published: run `bump-core-release.yml` first if it
   must change (the npm package follows the workspace version, not its own).
3. Trigger: `gh workflow run bump-wasm-release.yml`. It writes that version
   into `physure-wasm/package.json`, commits `chore: release wasm-vX.Y.Z`
   (no commit if `package.json` is already at it), tags `wasm-vX.Y.Z`, pushes,
   and starts `wasm-release.yml` (see "How a release really runs"). On 0.4.0 its
   dispatch step failed (no `workflow_dispatch` trigger in `wasm-release.yml`, since fixed);
   on 0.5.0 it worked. Check that a `WASM Release` run started; if the bump or the dispatch
   fails, the by-hand way still works:
   ```bash
   git add physure-wasm/package.json
   git commit -m "chore: release wasm-vX.Y.Z"
   git tag wasm-vX.Y.Z
   git push origin main wasm-vX.Y.Z
   ```
4. Watch the release run: `gh run watch` (jobs `check-version` →
   `bindings-tests` (the golden-file tests of the Java and WASM bindings,
   `bindings.yml`) → `publish`, builds `bundler` + `nodejs` targets via
   `wasm-pack`, publishes to npm). `bindings-tests` is the whole of
   `bindings.yml`: npm waits for the native libraries of five platforms and
   the Java matrix too, not only for the WASM tests.
5. Verify: `npm view physure versions`, then a smoke test in an empty directory:
   `npm install physure@X.Y.Z` and `node -e "const p = require('physure'); console.log(new p.Quantity(10, 'km').toString())"`.
   A published npm version cannot be changed: the README, `keywords` and
   `homepage` of `physure-wasm/package.json` must be in the commit the tag points to *before* the
   release, or the package page stays without them until the next version (0.4.0 shipped without;
   0.5.0 has them).

## If it fails

- Any `bump-*.yml` fails to push → main moved or is protected; rerun
  after rebasing, or push manually with the version it computed.
- No run of the release workflow after a bump → look at the "Start the
  release pipeline" step of the bump run (it needs `actions: write`), then
  start the release by hand with `gh workflow run <release>.yml --ref <tag>`;
  if the dispatch is refused, recreate the tag (see "How a release really
  runs").
- Any `check-version` job failure → tag doesn't match the package's
  version file; delete the bad tag (the `gh api -X DELETE` call above, or
  `git push origin :<tag>`), fix the version file, re-tag.
- `release.yml`/`core-release.yml`/`wasm-release.yml` publish failure mentioning
  trusted publisher / OIDC → the PyPI/crates.io/npm Trusted Publisher config
  (repo, workflow filename, environment name) is missing or wrong — that's set
  in the registry's web UI, the user must fix it.
- `wasm-release.yml` `publish` fails with `npm error code ENEEDAUTH` ("This
  command requires you to be logged in") after building → npm has no Trusted
  Publisher for the package. It must exist before the first OIDC release:
  npmjs.com → the package → Settings → Trusted Publisher: GitHub Actions, user
  `Alexisrx96`, repository `physure`, workflow `wasm-release.yml`, environment
  `npm`. Then re-run the failed job (0.5.0 published that way).
- A job cancelled before any step, with the annotation "The job was not
  acquired by Runner of type hosted even after multiple attempts" → no hosted
  macOS (arm64) runner was free. It happened on the first attempt of the
  Python, core and WASM releases of 0.5.0. Re-run only the failed jobs:
  `gh run rerun <run-id> --failed`. That works while the run's artifacts exist:
  the release workflows' artifacts keep the repository default (90 days), but
  `bindings.yml` keeps its native libraries for one day (`retention-days: 1`),
  so after a day re-run the whole run (`gh run rerun <run-id>`). A run whose
  `publish` job has not run yet is safe to re-run: nothing was published.
- `java-release.yml` publish failure → check the `maven-central`
  environment's `CENTRAL_USERNAME`/`CENTRAL_TOKEN`/`GPG_PRIVATE_KEY`/
  `GPG_PASSPHRASE` secrets exist and the GPG key hasn't expired.
- `bindings-tests` failure in `java-release.yml` or `wasm-release.yml` → a
  binding no longer returns what `tests/golden/unit_dimension_scale.tsv` says;
  nothing was published. Fix the binding (or, if the core's answer changed on
  purpose, bless the file: `PHYSURE_BLESS_GOLDEN=1 cargo test -p physure --test
  binding_contract_golden`, and review the diff) and bump again.
- `wasm-release.yml` `check-version` failure → `physure-wasm/package.json`
  wasn't bumped to match the (workspace-inherited) Cargo version — fix
  and re-tag.
- crates.io "already exists" → someone tagged `core-vX.Y.Z` for a version
  already published; bump again.
