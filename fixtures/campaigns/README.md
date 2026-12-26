# Campaign fixtures

One export bundle of the golden party per schema version, as that version wrote it.
`crates/localtt-integration/tests/campaign_fixtures.rs` checks that every bundle loads
and that the current one matches what this build writes.

- **The stored shape changed:** bump `SchemaVersion::CURRENT`, then run
  `just campaign-fixture`. It adds a directory for the new version. If older bundles
  stop loading, register a document migration.
- **Only the golden party's data changed:** run `just campaign-fixture` to rewrite the
  current version.
- **Never edit or regenerate an older version.** Those files stand in for real
  campaigns.
