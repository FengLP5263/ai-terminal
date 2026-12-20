# Git collaboration and releases

[简体中文](SKILL.md) | English

Use this workflow for this repository's branches, commits, PRs, tags, and releases. See the development, testing, and packaging skills for their respective workflows. Read root [AGENTS.en.md](../../../AGENTS.en.md) and [CONTRIBUTING.en.md](../../../CONTRIBUTING.en.md). Inspection alone does not authorize commit, push, merge, publication, or deletion; honor existing task authorization without repeated questions. Do not bypass branch protection or review, rewrite shared history, or force-push without explicit authorization.

## Branches and daily work

- `main` is the single long-lived development and release branch. Create work branches from the latest upstream `main` as `feature/<name>` for features or `fix/<name>` for fixes. PRs from forks also target upstream `main` directly.
- Before work, check `git status --short --branch`, `git worktree list`, and upstreams. Fetch when remote collaboration is needed and record exact source/target SHAs. Preserve uncommitted work and do not switch another person's workspace.
- Test and review the changes in scope. Describe visible changes, compatibility, validation results, and gaps. Maintainers normally merge work branches into `main` locally and push directly when authorized. PRs are optional for maintainers. Contributors working from forks use PRs. When the user requests a PR, check for an existing one first. Commits, merges, pushes, PR creation, and branch deletion each require the relevant user authorization and repository permissions.
- Feature branches are temporary. After merge, inspect any associated PR, target code, unique commits, other open PRs, and worktree use. Delete only with authorization; remote deletion uses a lease on the exact old SHA. Do not automatically turn a rejected `git branch -d` into `-D`. Rebase/squash changes SHAs; equal patches or trees alone do not prove the original commit has another durable reference. Check and report recovery evidence; do not promise unreferenced objects will persist forever.

## Merge strategy and history

Run `git fetch origin` and check current branch protections, exact source and target SHAs, and ancestry. For a direct push, fast-forward local `main` to `origin/main` and prefer `git merge --ff-only <source-sha>` to integrate the verified commit. Inspect the outgoing changes before running `git push origin main`. If a fast-forward fails or a push is rejected, inspect the divergence and new commits, preserve history, and validate the merge result again. When using a PR, observe platform rules. Rebase and squash merges can change SHAs.

Record the SHA pushed from local `main` for direct pushes or the merge result SHA recorded by GitHub for PRs. Substitute that SHA for `<merge-sha>` below. Refresh remote refs and verify that `origin/main` contains the commit and the expected changes.

```text
git fetch origin
git merge-base --is-ancestor <merge-sha> origin/main
git show --stat <merge-sha>
```

The ancestry check returns 0 when the current `origin/main` contains the commit and 1 when it does not. Investigate other exit codes. If the merge method preserves the original commit identities, also check the source SHA. When the remote advances, history diverges, or conflicts appear, preserve existing refs and compare commits and actual changes. Obtain explicit authorization before rewriting shared history.

## Release delivery

Choose the version from the entire range since the previous stable tag using [Version and release rules](../../../docs/versioning.en.md): features advance minor, compatible fixes advance patch, and mixed scopes take the highest level. Check 0.x and stable-contract conventions; do not simply strip a preview suffix for a stable version. Never overwrite older tags/assets.

Before releasing, review the scope against the previous release tag and update the current-version entries in root CHANGELOG.md/CHANGELOG.en.md with actual additions, improvements, fixes, upgrade guidance, and unverified cases. Dates must match. Base historical summaries on existing releases without inventing unreleased versions. Generate GitHub Release notes from the same entries, then add validation and asset hashes. Packaging/governance reject missing, duplicate, empty, or date-mismatched entries. Verify both the online notes and both changelog files in the downloaded package.

When authorized, build from the clean commit verified to have entered `main` through review. Run the relevant testing skill checks and native acceptance; use the packaging skill to build and verify a clean-source ZIP, never a dirty preview as a clean release. Check version, existing tag, and target commit before creating and pushing an annotated `app-v<SemVer>` tag and, when authorized, a GitHub Release. Verify the remote tag, assets, and downloaded hashes. Once dual-source updates ship, the authorized release also mirrors the same commit and tag to Gitee, uploads the original GitHub ZIP before the matching update attachment, and verifies both public download sources. Build the artifact only once. Report the main commit, any associated PR, tag, package, and published release results separately. do not overwrite running binaries, close user sessions, or alter their data.


Use `AI Terminal <SemVer>` for release display titles, for example `AI Terminal 0.13.0`, with consistent capitalization. Put Chinese/English feature summaries in the bilingual body. Verify that the displayed version matches the tag. When the user requests historical title normalization, update only the Release name field and read back the body, tag targets, assets and publication status. See “Release display titles” in the versioning rules.
