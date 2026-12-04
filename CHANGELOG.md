# Changelog

Versions are bumped on a merge to `main`; see [docs/releasing.md](docs/releasing.md).
Dates are the merge date.

The project stays on 0.x while no source in the catalog has been checked against a live
site, because the shape of a finding could still change entirely once someone reads a
real page.

## [0.3.0] 2026-12-04

Pending merge to `main`.

### Added

- **An encrypted findings store.** `fp scan --store <file> --passphrase-file <file>`
  keeps a run in an [age](https://age-encryption.org) document; `fp store` lists runs and
  `fp forget` drops one, all, or anything before a date. Records ruled out as somebody
  else stay counts. Nothing expires on its own.
- **Corroborating surnames**, under the scope amendment of 2026-12-04.
  `fp connections --add <surname>` records a salted hash in the encrypted store;
  `fp scan --connections` lets it corroborate a record found under your own name. Opt-in,
  never a lookup subject, never stored in the clear, never discriminating so never
  decisive, never disclosed. Register dumps only for now.
- **The statutory clock.** `fp requests --store` records each drafted request;
  `fp track` shows drafted, waiting, overdue or answered, marks sending and answers with
  a date and an outcome, and exports the open deadlines as an ICS file that names the
  controller but never you.
- Versioning itself: `CHANGELOG.md`, [docs/releasing.md](docs/releasing.md), and
  `fp --version`, with the scan report's header carrying the version because a report is
  evidence and should say what produced it.
- `.gitignore` covers `*.age` and the usual passphrase filenames, so a store cannot be
  committed by accident.

### Dependencies

- `age` 0.13 for the store, which is the project's first cryptographic dependency and
  brings **129 transitive crates**, among them a localisation framework, embedded assets
  and post-quantum recipient types that this use has no need of. Default features are
  off and make no difference. What it buys is a specified format with an independent
  CLI, so a store can be opened without this binary. Whether that trade is worth it is
  recorded as open in [docs/roadmap.md](docs/roadmap.md).

## [0.2.0] 2026-12-04

Merged before the versioning policy existed, so its manifest still said 0.1.0. Recorded
here as 0.2.0 because that is what it was: the first batch of capability after the
initial commit.

### Added

- **GDPR request generator.** One Czech letter per finding, on the route that target
  admits: Article 15 for a register, Article 21 plus 17(1)(c) for a mirror, Costeja
  delisting for a search engine, plain Article 17 elsewhere. `fp requests`, with
  `--out-dir` writing one letter per file.
- **Registers read from their bulk open data.** `extract.kind: "xml"` streams a
  downloaded dump, blocking on the surname before anything is kept. `--dump`, `--dumps`.
- **ARES lookup by your own IČO.** `extract.kind: "json"` with dotted paths; `{ico}` in a
  URL template expands per registration number you assert.
- **The mirror registry.** `mirrors/` holds one JSON file per commercial mirror, merged
  into the catalog by `--mirrors <dir>`. Nothing real ships.
- **Evidence recording.** With `--cache`, every body a run reads is appended to
  `<cache>/evidence.jsonl` with a SHA-256, size and date, and each finding prints the
  hash it rests on. Nothing is sent to a third-party archive.
- CI on pull requests into `main` or on demand: format, clippy, tests and the offline
  demo.

### Changed

- `fp sources` and `fp verify-sources` report per extraction kind rather than assuming
  HTML labels, so a dump or a JSON source is no longer told its labels are wrong.
- The `or.justice.cz` and `rzp.cz` scrapers are disabled behind their open-data
  equivalents.

### Still cannot

- Verify any source. Every URL template, XML element name and JSON path is an informed
  guess, marked `verified: false` and named as unchecked in every report, because the
  machine that wrote them cannot reach the registers.
- Keep anything encrypted. The findings store, the deadline tracker and the ÚOOÚ
  complaint generator are described in `docs/roadmap.md` and not built.
- Cite an evidence hash inside a generated letter.

## [0.1.0] 2026-11-23

### Added

- Correlation engine with per-field evidence, the namesake gate and conflict vetoes.
- Locality-scoped lookup over a label-based HTML extractor, with a polite fetcher and an
  on-disk cache.
- The documentation set, and MPL-2.0 with DCO sign-off.
