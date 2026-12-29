# The free rules in a checkout

`srd2014/` is not in the repository. `just content` downloads and converts it into this
directory, where the tests, the builder page and a server started from the checkout find it.
The recipes that need it call `just content`, which does nothing while it is up to date.

The build is `localtt packs build srd2014` with the pinned recipe in
[`src/reference/build/recipes.toml`](../src/reference/build/recipes.toml): two revisions of
Open5e, because the older one has no gear, one entry for all variants of a magic item, and lacks
21 chapters of the rules. Every file is checked against its SHA-256, and the converter module
documents the mapping. `index.json` stores byte offsets into `entries.jsonl`, so do not edit
either.

## License

The rules are the System Reference Document 5.1, not covered by the MIT license of the software.
Every built copy has the text below in `LICENSE.txt` and in its `index.json`:

> This work includes material taken from the System Reference Document 5.1
> ("SRD 5.1") by Wizards of the Coast LLC and available at
> https://dnd.wizards.com/resources/systems-reference-document. The SRD 5.1 is
> licensed under the Creative Commons Attribution 4.0 International License
> available at https://creativecommons.org/licenses/by/4.0/legalcode.

Changes: this is a conversion, not a verbatim copy. Records are reformatted into the snapshot
schema of this project, only the mapped files are used, and some fields are normalized or
dropped.
