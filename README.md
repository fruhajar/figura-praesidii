# Figura Praesidii

Find out what the public record holds about **you**, then get it taken down.

You run it on your own machine, against your own name. It searches Czech public
registers within a locality, works out which of the results are actually you rather
than a namesake, shows you the evidence for each decision, and names the legal route
that works against each holder: an Article 15 access request where the entry cannot be
erased, an Article 21 objection plus Article 17 erasure against the commercial sites
that republish it, delisting against a search engine.

Nothing is uploaded. There is no account, no server, and no shared compute.

> **Status: early.** The correlation engine and the lookup pipeline work end to end and
> are covered by tests. No source in the shipped catalog has been checked against a
> live site yet, so treat an empty result as untested rather than clean. Request
> drafting, the encrypted findings store and the calendar export are not built.

*Praesidii* is the genitive: "figure of protection".

## Why self-lookup only

Looking up **other people** is permanently out of scope, and that is an architectural
boundary rather than a policy note. Searching by description instead of by a known
identifier makes a tool a reverse-identification engine; inferring "people this person
knows" makes it a stalking aid. Pointing the same plumbing at yourself fixes both at
once: the data subject is the consenting user, and the hard parts of the GDPR become
the feature set. The full reasoning, including why a device-ID lookup has no lawful
corpus to query, is in [docs/scope.md](docs/scope.md).

## Install

Needs Rust 1.85 or newer.

```sh
cargo build --release --manifest-path desktop/Cargo.toml
```

The binary lands at `desktop/target/release/fp`.

## Usage

Describe yourself in a JSON file. Only what you are willing to match on, and nothing
you would mind losing:

```json
{
  "names": ["Jana Dvořáková", "Jana Marková"],
  "birth_date": "14.3.1981",
  "localities": ["Nuselská 123/45, Praha 4, 140 00"],
  "emails": ["jana@example.cz"],
  "name_rarity": "common"
}
```

Then run a scan:

```sh
fp scan --identity me.json --locality Praha --cache ~/.cache/figprae
```

### Registers come from their open data

The Czech registers publish officer records as bulk open data, so `fp` reads a file you
download rather than scraping a web interface. Run `fp sources` for the download link,
put the file somewhere, and point the scan at it:

```sh
fp scan --identity me.json --dump ~/dumps/ks-actual-praha-2026.xml
```

The registration court in the filename is the locality scoping. Nothing is fetched, so
there is no rate limit to respect, and the schema is stable in a way guessed HTML labels
never are.

If you are a registered sole trader, put your IČO in the identity file as well. ARES,
the Ministry of Finance's register, answers over a documented REST interface, and for a
sole trader the entity is the person: the entity name is your name and the registered
address is usually your home. Looking yourself up by your own registration number needs
no name search and no guessing, which makes it the highest-confidence finding the tool
can produce.

Scraping is still how the commercial mirrors are read, because none of them publish open
data.

### Mirrors are a registry you keep yourself

A mirror is a commercial site that republishes a register and ranks on people's names.
The register's own entry cannot be erased; a mirror's can, which makes the mirrors the
targets that matter. One mirror is one JSON file, so adding one is adding a file:

```sh
fp scan --identity me.json --mirrors ~/figprae/mirrors
```

[mirrors/](mirrors/) documents the format and ships a template and nothing else. An
entry names a company and asserts that it republishes register data for its own
commercial ends, which is a legal claim about that company, and the person making it
should be the person sending the letter. Search your own name, see which sites rank
above the register, and write an entry for each.

Then draft the letters for what it found:

```sh
fp requests --identity me.json --cache ~/.cache/figprae --out-dir letters/
```

One Czech letter per finding, grounded on the route that target admits: an Article 15
access request where the entry is immovable, an Article 21 objection plus Article 17
erasure against a mirror, delisting against a search engine. Drafting is a separate
command on purpose, since sending one asserts to a controller that the record is yours.
Records that are only *possibly* yours are held back unless you pass
`--include-possible`.

Other commands:

```sh
fp sources           # every source, and whether it has been checked against the live site
fp verify-sources --identity me.json   # check the catalog's URL templates and labels
fp help
```

To see the output shape without touching the network, run the bundled demo. The subject
is fictional and the two sources are stand-ins served from a cache:

```sh
cargo run --manifest-path desktop/Cargo.toml -p fp-cli -- scan \
  --identity desktop/example/me.json \
  --catalog desktop/example/catalog.json \
  --offline --cache desktop/example/cache \
  --dump desktop/example/dump-sample.xml
```

(The three sources in the demo stand in for open data, a REST API and a scraped page, so
all three extraction paths are exercised.)

It finds her sole-trader entity in ARES, her officer record in the register's open
data, the same record scraped from the register's web interface, and the mirror copying
it; names the route for each; and discards three records belonging to other people.

### What the scan preserves

With `--cache <dir>`, every body a run reads is recorded in `<dir>/evidence.jsonl`: the
source, a SHA-256, the size and the date. The preserved copy is the cached page itself.
Each finding in the report then names the hash it rests on, so a controller taking a page
down later does not take your evidence with it, and a complaint to ÚOOÚ can quote
exactly what you saw and when.

Nothing is sent to a third-party archive, not even to timestamp it. The address of a page
about you is itself an identifier, and handing it to the Wayback Machine would tell a
stranger which page about you is being examined.

### Keeping what you found

A controller's answer arrives weeks after the request, so exposure has to be comparable
over time. `--store` keeps a run in an encrypted file:

```sh
fp scan --identity me.json --dump ~/dumps/ks-actual-praha-2026.xml \
  --store ~/figprae/findings.age --passphrase-file ~/figprae/pass
fp store --store ~/figprae/findings.age --passphrase-file ~/figprae/pass
fp forget --store ~/figprae/findings.age --passphrase-file ~/figprae/pass --before 2026-06-01
```

The file is an [age](https://age-encryption.org) document under a passphrase, so you can
open your own store with the `age` CLI and are not locked into this tool. Records ruled
out as somebody else are counted and never kept. Nothing expires on its own: deleting
your own evidence silently would be invisible exactly when it mattered, so `fp forget`
is a command you run.

A passphrase in a file is only as good as the file. Keep it off the same disk as the
store if you can, and nowhere near a repository.

### Corroborating surnames, if you want them

A register entry listing two officers is likelier to be yours if the other is a name from
your household. You can record surnames you already know, and they will corroborate a
record found under your own name:

```sh
fp connections --store ~/figprae/findings.age --passphrase-file ~/figprae/pass --add Novák
fp scan --identity me.json --dump ~/dumps/ks-actual-praha-2026.xml \
  --store ~/figprae/findings.age --passphrase-file ~/figprae/pass --connections
```

Five conditions hold mechanically, each with a test behind it. It is **opt-in** at both
ends: nothing is recorded unless you record it, and no scan uses it without
`--connections`. A connection can **never be looked up**: it corroborates your records
and is never a subject. It is **never stored in the clear**, only as a salted hash of the
folded surname root, and cannot be printed back. It is **never decisive**, because the
weight is not discriminating, so it can raise a record to "possibly yours" and can never
on its own make one "yours". And it is **never disclosed**: no report, letter or calendar
carries it.

The honest limit: a Czech surname has too little entropy for a hash to hide it from
anyone willing to run a dictionary. The protection that counts is the store's encryption.
The hash is there so that a store opened for one purpose does not hand over a list of
your family as a side effect.

### The statutory clock

A controller has one month to answer, extensible to three if it tells you so inside the
first month. Drafting with a store records each request, and `fp track` is the clock:

```sh
fp requests --identity me.json --store ~/figprae/findings.age --passphrase-file ~/figprae/pass
fp track --store ~/figprae/findings.age --passphrase-file ~/figprae/pass
fp track ... --sent register-dump-test-1-pristup-cl15 --on 2026-01-05
fp track ... --answered register-dump-test-1-pristup-cl15 --outcome "refused, cites 17(3)(b)"
fp track ... --ics ~/deadlines.ics
```

Sending is a step you record, because the tool never sends anything itself. A request
with no answer past its date reads as overdue, which is the point at which a complaint
to ÚOOÚ under Article 77 becomes available.

The calendar file names the controller, the request id and the due date, and nothing
that identifies you: a calendar usually ends up on somebody else's server, and no server
should hold your request state.

### The report is a dossier on you

A finished report is the highest-value file on your disk: everything a stranger would
have to assemble by hand, assembled. It prints to the terminal and is written to disk
only when you pass `--out`. Keep it out of synced folders.

## How it decides a record is yours

Field agreements are scored in bits, Fellegi-Sunter style, and every verdict carries
the per-field evidence that produced it next to the value the source published, so you
can check the reasoning against the page. Two rules matter more than the arithmetic:

- **A namesake is never promoted.** Calling a record yours takes 20 bits in total *and*
  12 bits from fields that can tell two people apart: a date of birth, a street address
  with a house number, an exact e-mail, phone or IČO. A name and a town can agree
  perfectly and the verdict stays "possibly yours".
- **A contradiction excludes.** A different birth year or month, or a different given
  name in a source that carries legal names, rules a record out whatever else agrees.
  Excluded records are counted and discarded, never stored. Addresses are exempt,
  because people move.

Czech specifics carry real weight here: diacritic folding, `Nováková` and `Novák`
sharing a surname root, either name order, titles stripped out of the name field,
`14. března 1981` parsed, partial dates as a first-class case, IČO check digits.
`rodné číslo` is deliberately never collected.

## Limitations

- Every URL template and every open-data element name in the catalog is unverified. Run
  `fp verify-sources` from a machine that can reach the hosts, and read a real dump
  before trusting the element names in `sources.json`.
- No commercial mirror ships in the catalog, so the route where erasure actually bites
  has nothing to run against until you add the sites that rank on your own name.
- The insolvency register needs a form POST the fetcher cannot drive; the land registry
  gates person search behind a captcha.
- Letters are Czech only, and they are templates rather than legal advice: each one has
  bracketed placeholders to fill in and should be read before it is sent.
- Breach and broker exposure, deadline tracking and the mobile emission measurement are
  described in the docs and not implemented.

## Versions

`CHANGELOG.md` says what each version added and what it still cannot do, and
[docs/releasing.md](docs/releasing.md) is the policy: the workspace version in
`desktop/Cargo.toml` is the only copy, it moves on every merge to `main`, and the project
stays on 0.x until a source in the catalog has been checked against a live site.

```sh
fp --version
```

## Documentation

| Document | What is in it |
|---|---|
| [docs/scope.md](docs/scope.md) | What this is and is not, and why. Read first. |
| [docs/architecture.md](docs/architecture.md) | How the code works, and what is not built. |
| [docs/desktop.md](docs/desktop.md) | The desktop tool: pipeline, slices, storage. |
| [docs/online.md](docs/online.md) | The hosted surface, and the invariant it must keep. |
| [docs/mobile.md](docs/mobile.md) | Device emission measurement on Android. |
| [docs/roadmap.md](docs/roadmap.md) | Possible expansions, drafted against comparable tools. |
| [docs/releasing.md](docs/releasing.md) | Where the version lives and when it moves. |
| [docs/agents.md](docs/agents.md) | Instructions for coding agents working in this repo. |

## Contributing

`main` is protected; work on `dev` and open a pull request. Before pushing, run
`cargo test`, `cargo clippy --all-targets` and `cargo fmt --all` from `desktop/`. CI
runs those plus the offline demo on pull requests into `main`, or on demand.

Sign off commits under the Developer Certificate of Origin with `git commit -s`.
There is no CLA. See [CONTRIBUTING.md](CONTRIBUTING.md). Never put real personal
data in a test, a fixture or an example.

## Licence

**MPL-2.0**, the same terms as Figura Munda and for the same reason. Any paid
expansion lives in a separate private repository that *links* this engine rather than
absorbing its source, which file-level copyleft permits, so no contribution is ever
relicensed and no CLA is needed. Nobody can close a fork of the lookup and correlation
engine, which for a tool about your own exposure is the point rather than a side effect.

Which expansion is paid is still open. That is a product question, and it no longer
blocks anything: whatever lands in this repository is MPL-2.0. See
[CONTRIBUTING.md](CONTRIBUTING.md).
