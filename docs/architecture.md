# Architecture

How the built thing works. The reasoning behind *what* it is, and the boundaries it
must not cross, are in [scope.md](scope.md) and [desktop.md](desktop.md).

A Rust workspace under `desktop/`, first built 2026-11-18. `cargo test` covers all of
it; nothing here has ever reached a live register, because the machine it was written on
has no route to one. Paths below are relative to `desktop/`.

```
crates/fp-core        domain types: identity, records, sources, legal routes
crates/fp-correlate   does this record describe the user, and on what evidence
crates/fp-lookup      locality-scoped queries, open data, fetching, extraction, the pipeline
crates/fp-request     the letter per finding, in Czech
crates/fp-cli         the `fp` binary
example/              a runnable offline demo
```

## Run the demo

From `desktop/`:

```sh
cargo run -p fp-cli -- scan \
  --identity example/me.json \
  --catalog example/catalog.json \
  --offline --cache example/cache
```

Fictional subject, two stand-in sources served from a cache. The run finds her register
entry and the mirror copying it, names the legal route for each, and drops two records
that belong to other people.

## Correlation

Fellegi-Sunter match weights in bits: a field agreement is worth `log2(m/u)`, with `u`
estimated from Czech population figures and deliberately pessimistic. The weights sit in
one table in `fp-correlate/src/weights.rs` and every verdict carries the per-field
evidence that produced it, printed beside the raw published value.

Two rules matter more than the arithmetic:

**A namesake can never be promoted.** `Match` needs 20 bits total *and* 12 bits from
fields that can tell two people apart: date of birth, a street address with a house
number, an exact e-mail, phone or IČO. A name and a town can agree perfectly and the
verdict stays `Possible`, because asserting otherwise would put a stranger's data in the
user's report and a stranger's record in a letter signed by the user.

**A contradiction excludes.** A different year or month of birth, or a different given
name in a source that carries legal names, rules the record out whatever else agrees.
Excluded records are counted and discarded, never stored. Addresses are exempt: people
move, so a different address is worth zero bits rather than a veto.

Czech specifics that carry real weight: diacritic folding, `Nováková` and `Novák` sharing
a surname root, either name order (`DVOŘÁKOVÁ Jana`), titles stripped out of the name
field, `14. března 1981` parsed, partial dates as a first-class case, IČO check digits,
and gmail dot-and-plus aliasing. `rodné číslo` is deliberately not collected: no register
publishes it, so it would add nothing to a comparison while making the findings store far
more damaging to lose.

## Lookup

Sources are data, not code: `crates/fp-lookup/sources.json` holds a URL template and the
field labels per source, with a `verified` flag. **Nothing ships verified.** An unchecked
source is named in every report, because a silently wrong selector produces an empty
result that looks exactly like a clean one. `fp verify-sources` checks reachability and
label presence from a machine that can reach the hosts; a human still has to read a page
before marking anything verified.

There are three extraction paths, chosen per source by `extract.kind`.

**Open data, for registers.** The Czech registers publish officer records as bulk
XML, so a dump is read from a file the user downloads rather than fetched: no rate limit
to respect, a stable schema, and the registration court in the filename doing the
locality scoping. The reader streams the file, so a court-year never lands in memory,
and both a record cap and a byte cap are reported rather than silently truncating.
Element names live in the catalog like everything else, because no dump could be read
from the machine that wrote them.

Value assembly is shared between the structured paths: `extract.rs` renders
`{placeholder}` templates and tidies the result, so a Czech address built from five
separate fields collapses cleanly when one of them is absent, and a locator URL keeps
its `https://`.

Two details carry weight in the dump path. A **surname block** runs before anything is kept: one
court-year holds hundreds of thousands of strangers, and blocking is a speed trick in
record linkage but the privacy rule here, since those people must never reach the user's
report. And the **locator is rendered from the subject's own fields**
(`https://ares.gov.cz/ekonomicke-subjekty?ico={ICO}`), so a request cites the register
entry rather than a file path on the user's laptop.

**JSON, for ARES.** The Ministry of Finance's register of economic entities answers
over a documented REST interface, and field paths are dotted (`sidlo.nazevUlice`), with
numeric segments indexing arrays. The entry point is the user's own IČO: `{ico}` in a URL
template expands to one URL per registration number the identity asserts, and a source
whose template needs an IČO is simply not asked when none was given. URLs are
deduplicated per source, because an IČO lookup is the same request however many names
the user has. For a sole trader this is the highest-confidence finding available, since
the entity is the person and the match rests on a registration number rather than on a
name.

**Labels, for everything else.** Extraction flattens HTML to labelled lines rather than
parsing it, because the Czech registers' label text outlives their markup. Page-level fields (the company a full
extract is about) are read separately from per-person fields, so one officer's company
cannot leak onto the next officer's record.

### The mirror registry

`mirrors/` holds one JSON file per commercial mirror, and `fp-lookup`'s loader merges a
directory of them into a `Catalog` as `commercial_mirror` sources. An entry is a catalog
source entry wrapped in registry metadata, so a mirror is read by the same label
extractor as any other scraped page and needs no Rust change to add.

Two things the loader decides rather than the file: the kind is always
`commercial_mirror`, because a registry file must not be able to claim a legal route it
is not entitled to, and the id is always the host, so one host is one controller. A
clash with a catalog id is an error naming both rather than a silent overwrite, which
would change which route a finding gets.

Nothing real ships in the registry, and a test enforces it: every shipped entry's host
must be a reserved `.example`, `.test` or `.invalid` name. An entry's `opt_out_url` is
folded into its notes, so it shows up in `fp sources`; getting it into a scan finding
would need a field on `fp_core::Source`, which is a separate change.

### The store

`fp-store` keeps runs in an age document under a passphrase. A run is the unit: it can be
compared with another and forgotten on its own. The crate depends on serde and age only,
and holds plain records rather than engine types, so the stored format does not churn
every time the correlator does; `fp-cli` maps between them.

Four properties are load-bearing. A wrong passphrase is an error naming the store, never
an empty store, because reading it as empty would invite a user to overwrite their own
evidence. `Debug` is written by hand so a passphrase cannot print into a terminal. The
format carries a version, so a store from another build is refused with its number
rather than deserialised into something half-right. And records ruled out as another
person stay counts: invariant 3 means the store has no quarantine table to put them in.

Retention is explicit. `fp forget --all`, `--run <id>` or `--before <date>`, never a
sweep on open.

### Corroborating surnames

Permitted by the scope amendment of 2026-12-04, built so the five conditions are
mechanical rather than promised.

`fp-store::connections` holds salted hashes of folded surname roots and nothing else.
The salt is random per store, generated on first use, so a hash cannot be checked against
a precomputed table and two stores cannot be compared for shared connections; forgetting
drops the salt as well. The name the user typed is never written.

The parser is handed a **predicate**, never the connections: `XmlPlan::corroborates` asks
"is this root recorded" and the dump reader tests every person in a subject, including
the ones the surname block is about to drop, because that is the only place
co-occurrence exists. Only the verdict leaves the parse, as a boolean per record.

The engine takes that boolean. `fp_correlate::link_corroborated` adds `Field::Connection`
at four bits, which is **not discriminating**, so the namesake gate is untouched whatever
the number is: the nine existing namesake tests pass unchanged. The evidence row carries
`published: withheld`, because the name is the one value that must not reappear while the
user still needs to see that corroboration happened.

Baseline scope: register dumps only, where subjects group people structurally. Scraped
pages and JSON responses would need a defensible answer to what "the same subject" means
on a page whose shape is unverified.

### The statutory clock

Drafting with a store records a `TrackedRequest` per letter, keyed by the letter's own
filename stem so the file on disk and the row share a name. `fp track` lists them,
marks one sent or answered, and exports an ICS calendar.

Three properties worth keeping. Statuses are computed from dates on read rather than
stored, because a stored status goes stale the moment the clock passes it and the only
thing that makes a request overdue is a comparison anyone can repeat. Sending is always
a user action: the tool drafts and never posts, so the clock cannot start by itself. And
re-running `fp requests` does not reset a clock already started, because `track` leaves
an existing row alone.

The ICS carries a request id, a due date and the controller, and no identifier of the
subject, because a calendar file usually ends up on a server somebody else runs. Events
are all-day: a statutory deadline is a date with no time of day. Date arithmetic lives
in `fp-store::date`, Hinnant's civil-date algorithms with cross-checked vectors, so the
project still has no clock dependency.

### Evidence

With a cache directory, the scan appends a row per body it reads to
`<cache>/evidence.jsonl`: source, SHA-256, size, date, and the path of the preserved
copy. A dump is recorded the same way, hashed by streaming so a court-year never lands
in memory just to be measured. Rows are appended, never rewritten, so a later run cannot
quietly revise what an earlier one recorded, and a repeated row is itself a fact: the
same page, read again on another date.

Three decisions worth keeping: the hash comes from `sha2` rather than a hand-rolled
implementation, because the whole point is that someone else can reproduce it in a
dispute; a body that matched nobody is recorded too, since an absence is also a claim;
and the manifest is written only inside the `--cache` directory, which is the one place
the user asked for writing.

No third-party archive is ever contacted. Submitting a URL to one would disclose which
page about the user is being examined, which is the online tier's invariant wearing a
different coat.

Politeness is built in on the fetching path: GET only, one locality at a time, a
per-host minimum interval, a per-run request budget, an on-disk cache, and a user agent
that says plainly it is one person looking themselves up. The open-data path sidesteps
all of it by not making requests.

## Requests

`fp requests` drafts one letter per finding. The route comes from `fp-core::protect`, so
the pairing is decided once: Article 15 only against a register, because Article 17(3)(b)
defeats erasure and a refusal costs the statutory month; Article 21 objection then
Article 17(1)(c) against a mirror, naming the register it copies, since that is what
breaks its legitimate-interest claim; Article 17 delisting on *Costeja* and *GC v CNIL*
against a search engine; plain Article 17 where nothing competes.

Two rules shape the text. The identification block is built from what the recipient
already published, taken from the linkage evidence rather than from the identity file, so
a letter never hands a controller an e-mail address or phone number they did not have.
And warnings stay outside the letter: a file written with `--out-dir` is the letter and
nothing else, while "this record could be a namesake's" and "this source is unverified"
print to the terminal.

Drafting is a separate command rather than part of `scan` because a request asserts to a
controller that the record is the sender's, which deserves a second deliberate step.

## Not built yet

The findings store and its encryption, the ICS deadline export, HIBP, and the mirror
sweep. [roadmap.md](roadmap.md) ranks those against what comparable tools do, and
records the one finding that would reshape the register adapters: the Czech registers
publish officer records as official open data, which makes the HTML scraper unnecessary
for registers and leaves it useful only against commercial mirrors. The report ends by naming them rather than implying the free tier
covers them.

Known gaps, in the order they bite:

- Every URL template is a guess. ISIR needs a form POST the fetcher cannot drive, and the
  land registry gates person search behind a captcha.
- No mirror is shipped in the catalog, so the route where erasure actually bites has no
  source to run against. Mirrors have to be added by hand, per name.
- The report has no encryption and `--out` writes plain text. It is off by default for
  that reason.
