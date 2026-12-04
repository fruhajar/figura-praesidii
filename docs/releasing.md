# Releasing

## Where the version lives

`[workspace.package] version` in `desktop/Cargo.toml`, and nowhere else. Every crate
inherits it, `fp --version` prints it from `CARGO_PKG_VERSION`, the scan report's header
carries it, and the fetcher's user agent is built from it. Nothing holds a second copy,
so nothing can disagree.

If you ever add a place that states the version, derive it from the manifest. A hardcoded
copy in packaging shipped the wrong number through four tags in a sibling project.

## When it moves

**On every merge to `main`.** That is the only moment the project has a surface anyone
could be using, so it is the moment the number has to be right.

Behaviour-changing commits on `dev` may bump it too, when the level is already clear.
Doc-only and pure-refactor commits do not.

There is deliberately no CI check that the version moved. Patch, minor or major is a
judgement about what changed, and a gate that only knows "something moved" would either
nag on documentation commits or pass a major break as a patch.

## Which number

Semver, read against the CLI surface and the data contracts together:

| level | for |
|---|---|
| patch | a bug fix nobody has to change anything for |
| minor | a new flag, command, source kind or extract kind; a fix users would notice |
| major | a broken contract: a removed flag, a renamed catalog field, a changed report format that something parses |

**0.x until the sources are verified.** Every URL template, element name and JSON path in
`sources.json` is an informed guess today. Until someone has read a live register page
and marked a source verified, the shape of a finding can still change under anyone
building on it, which is not a 1.0.

## Cutting one

```fish
# on dev, with the work merged into main already
git checkout main
git pull --ff-only
git tag -a v0.2.0 -m "figprae 0.2.0"
git push origin v0.2.0
```

The tag is annotated, named `vX.Y.Z`, and created **after** the merge, so it names a
commit that exists on `main` and cannot point at a branch tip that was later squashed.

`CHANGELOG.md` gains its entry in the same change as the bump, not afterwards: the entry
is what the version means. Write what each version added and what it still cannot do.
The second half matters more here than in most projects, because an unverified source
looks exactly like a clean result.
