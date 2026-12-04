# The mirror registry

A **mirror** is a commercial site that republishes a public register and ranks on
people's names. The register's own entry cannot be erased, because publishing it
discharges a legal obligation. A mirror has no such duty, which is why an Article 21
objection followed by Article 17(1)(c) erasure is the request that actually bites, and
why knowing which sites carry your entry is worth as much as the correlation engine.

One mirror is one JSON file in this directory. Nothing here is compiled in: adding a
mirror is adding a file.

## Nothing real ships here

This directory holds a template and nothing else. An entry names a company and asserts
that it republishes register data for its own commercial ends, which is a legal claim
about that company, and the person making it should be the person sending the letter.
Write your own entries for the sites that rank on your own name, keep them locally, and
point the tool at them:

```sh
fp scan --identity me.json --mirrors ~/figprae/mirrors
```

The acceptance check refuses any shipped entry whose host is not a reserved
`.example`, `.test` or `.invalid` name, so a real host cannot be committed here by
accident.

## The format

See [template.example.json](template.example.json). The `query` and `extract` blocks are
the same shape the source catalog uses, so a mirror is read exactly like any other
scraped source and can be tested with the same fixtures.

| field | meaning |
|---|---|
| `host` | the site. Doubles as the source id, so one host is one entry. |
| `title` | what the report calls it. |
| `copies_from` | the register whose content it republishes. Naming it is what makes the objection concrete, because a copier cannot claim the statutory duty that protects the original. |
| `opt_out_url` | the site's own removal form, where it has one. Worth trying before a formal request, and recorded so the letter can say it was. |
| `controller` | name and contact, taken from the site's imprint. Without it there is nobody to address. |
| `verified` | whether a human has read the live page and confirmed the labels. Defaults to false, and an unverified source is named as such in every report. |
| `query`, `extract` | as in `desktop/crates/fp-lookup/sources.json`. |

The loader fixes two things regardless of what a file says: the source kind is always
`commercial_mirror`, so an entry cannot claim a legal route it is not entitled to, and
the id is always the host.

## Publishing it

"Which sites republish Czech register data, and what each one carries" is a useful
public dataset in its own right, and `docs/roadmap.md` proposes releasing this directory
as open data under CC0. That dedication is not made here: licensing belongs in `LICENSE`
and is the owner's to decide.
