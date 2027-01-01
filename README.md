[![Codecov](https://codecov.io/github/lmeller-git/localTT/coverage.svg?branch=main)](https://codecov.io/gh/lmeller-git/localTT)
![CI Test](https://github.com/lmeller-git/localTT/actions/workflows/test.yml/badge.svg?branch=main)

# local-tt

A locally hosted D&D 5e campaign server with a browser client.
The command logic and the store stay synchronous; `localtt-server` runs
them on one actor thread with a current-thread Tokio runtime, behind the REST
adapter. The transport contract lives in
`localtt-protocol` (re-exported as `localtt-server::protocol`); the REST API,
`/ws` event stream, browser reads and the core browser command forms are built.

## Serve the API

```sh
just content    # once: downloads and converts the free rules (SRD 5.1)
cargo run -p localtt-server --bin localtt -- serve --create --name "My Campaign" --dm "DM"
```

This creates `<data>/campaigns/default.sqlite` in the platform local data
directory. Pass `--data DIR` or `--campaign FILE` to choose a location. Reopen
the same campaign by omitting `--create`. Content is the free rules plus
every namespace in `<data>/reference`. Write your own classes and items as a
[homebrew pack](docs/packs.md), or build packs from open books:

```sh
localtt packs                      # lists them, with their licences
localtt packs build heroes tob1    # or --all
```

This downloads the sources and takes a few seconds. The DM then finds them under "Books and
packs" in the menu (expanded view) with "Look again", chooses there what this campaign uses, or
adds a pack from another folder by its path. What may be used and why is in [`docs/content-sources.md`](docs/content-sources.md).

Homebrew that you have as a JSON file in the format of 5etools becomes a pack too:

```sh
localtt packs convert "My Subclass.json"    # several files may belong together; see --help
localtt packs convert wolves.json --using core.json    # wolves that are changed copies of others
```

The server binds `127.0.0.1:8787` by default and prints the DM bearer token.
Use `Authorization: Bearer <token>` on `GET /api/v1/health`, `GET /api/v1/campaign`,
`GET /api/v1/entities`, `POST /api/v1/commands`, the reference routes and the rest
of the table in [`docs/architecture.md`](docs/architecture.md#6-http-and-websocket-surface). The DM key is also kept in
`<campaign file>.dm.key` owner-only (`0600` on Unix), so a restart reuses the same
token; `--rotate-dm-key` replaces it and `--no-dm-key-file` keeps nothing and
mints a new key each start. A pre-M5 `<data>/server.token` is adopted once and
moved to `server.token.migrated`. `GET /ws?token=<token>` streams `StreamEventDto`
JSON text for the authenticated viewer; a browser cannot set an Authorization
header on a WebSocket, so it uses the query token. An open token-bound stream
receives a final `revoked` event and closes with code 1008 when that token is
revoked or rotated.
Bind another loopback address with `--bind`; a
non-loopback bind requires `--lan` (`--lan` alone binds `0.0.0.0:8787`), which
also allows detected LAN origins, and `--lan-host tt.local:8787` pins invite
links. Allow another browser origin with `--origin http://localhost:5173`.

Files attached to sheets and pages lie in `<campaign file>.files`, and which packs the campaign
uses in `<campaign file>.packs.json`. Copy both along when you move or back up a campaign; the
startup backups and the JSON export do not contain them. A removed file stays there for up to
30 days, out of reach of the app.

## Character builder

Players can make characters, level them up and try things out without a server. The result is
a PDF, which a campaign opens under "New..." and "Character", as a new character or as an update
of the one it has. "Save as PDF" on a sheet goes the other way. The rules are the free ones (SRD 5.1).

```sh
just builder-build   # needs Trunk, see below
```

This writes `web/dist-page/index.html`, one file that works when it is double-clicked, and
`localtt-character-builder.tar.gz` with the same file to pass on. The GitHub workflow `pages`
publishes both; start it by hand after switching on Pages in the repository settings with
"GitHub Actions" as the source. The browser keeps the characters, separately for each place the
page was opened from; the PDF moves them.

## Build and serve the browser

The shell is a nested Leptos workspace in `web/`, built with Trunk:

```sh
rustup target add wasm32-unknown-unknown
cargo install trunk --locked
just web-build
cargo run -p localtt-server --bin localtt -- serve --create --name "My Campaign" --dm "DM" --web-dir web/dist
```

Open `http://127.0.0.1:8787/` and paste the DM token (the server also prints a
`/#token=` link).

That default binds loopback, so invite links point at `127.0.0.1` and only
work on the DM's machine. The startup banner says so, and the roster panel marks
such a link as machine-local. To let another device join, bind the network:

```sh
cargo run -p localtt-server --bin localtt -- serve --create --name "My Campaign" --dm "DM" --web-dir web/dist --lan
```

`--lan` binds `0.0.0.0:8787`, allows the detected interface origins, and puts a
LAN address first in invite links and the startup banner. The default route's
address is preferred, so a container bridge does not win by sort order. Pass
`--lan-host 192.168.1.5:8787` (or a DNS name) when the detected address is not
the one players can reach. LAN play is cleartext HTTP/WebSocket; use it only on
a trusted network.

The shell stores the token in `localStorage`, reads health, campaign, entities,
sheets, feed and reference content over REST, resyncs from `/ws`, and posts the
core command forms:
sheets with guided creation and level-up, inventory, a party chest, pages and handouts with
files, battle, spells and attacks on targets, rests, dice, the clock and PDF import and export. A DM also gets a roster panel
for seats, one-time invite links, reissue, revoke and two-step removal; opening
an invite link joins as that player, and an existing session asks before the
link replaces it. Static assets are public; the
API and WebSocket stay guarded. Omitting `--web-dir` keeps the server API-only.
See `web/README.md` for browser test prerequisites.

### Let an agent take a seat

With `--mcp` the server is also an MCP server at `/mcp`. Create a seat for the agent in the
roster and give it the token of the invite link, the part after `#token=`:

```sh
claude mcp add --transport http localtt http://127.0.0.1:8787/mcp \
  --header "Authorization: Bearer <token>"
```

The agent sees and does what its seat may, and everybody sees that the seat is played by an
agent. It can look around, wait for something to happen, talk, read the reference, roll dice and
checks, attack, cast spells, create a character, level it up, and keep its sheet: use things
up, change hit points and give items and coins away. With `--diagnostics` the DM's debug panel also lists
what it did. Give every agent a seat of its own, because two at one seat take each other's news.

To call the tools by hand, open the MCP Inspector (needs Node.js). It marks the seat as an
agent's too, so take a seat made for testing:

```sh
export LOCALTT_TOKEN=<token>
just mcp-inspect
just mcp-inspect --cli --method tools/call --tool-name say --tool-arg 'text=Hello all'
```

`just clean` deletes everything that was built or downloaded in the checkout. Campaigns and packs
in the data directory stay, and so do files of your own. `just clean-data` deletes the data
directory itself, with every campaign and pack in it, after it lists them and asks.

## Install without the checkout

The binary finds the web client in the place you name and its campaigns in the data directory,
so a prefix such as `/usr/local` or `~/.local` holds everything:

```sh
prefix=~/.local
just web-build
cargo install --path crates/localtt-server --root "$prefix"
mkdir -p "$prefix/share/localtt"
cp -r web/dist "$prefix/share/localtt/web"
localtt packs build srd2014    # the free rules, into the data directory
localtt serve --create --name "My Campaign" --dm "DM" --web-dir "$prefix/share/localtt/web"
```

Remove `share/localtt/web` before copying a newer version over it. A newer version may also
convert the rules better, so build them again then. For all users of a machine they can lie in
`../share/localtt/reference` beside the directory of the binary: add `--out` with that path.

## Run in Docker

The image builds the headless server, the browser client and the free rules, and serves them:

```sh
docker build -t localtt .
docker run --rm -p 8787:8787 -v localtt-data:/data localtt
```

Open `http://localhost:8787/` and use the DM token printed in the container
logs. The campaign, its files, the DM key and backups live in the `/data` volume, so they
survive container replacement. The first start creates a campaign; set
`LOCALTT_CAMPAIGN_NAME` and `LOCALTT_DM_NAME` to name it.

For play from other devices, tell the server which address players will use.
The container cannot detect the host's LAN address, so pass it explicitly:

```sh
docker run --rm -p 8787:8787 -v localtt-data:/data \
  -e LOCALTT_LAN_HOST=192.168.1.5:8787 localtt
```

That address also enters the generated origin allowlist and CSP. Add more
origins with a comma-separated `LOCALTT_ORIGINS`, or use `--network host` on
Linux so the server sees the host's interfaces. `LOCALTT_BIND` changes the bind
address (default `0.0.0.0:8787`). If you publish a different host port, such as
`-p 9000:8787`, add `-e LOCALTT_ORIGINS=http://localhost:9000` so the browser
origin is accepted.

The entrypoint appends extra arguments to its generated `serve` command. To
take full control, pass `serve` first; that disables the automatic first-run
campaign creation:

```sh
docker run --rm -p 8787:8787 -v localtt-data:/data localtt \
  serve --data /data --web-dir /usr/local/share/localtt/web --bind 0.0.0.0:8787 --lan
```

A bind mount instead of a named volume must be writable by uid `10001`.

## Checks

```sh
just fmt
just lint
just check
just test
just e2e       # Firefox + geckodriver; rebuilds web/dist first
just ui-shot   # captures the browser loop into target/ui/latest
```

See [`docs/testing.md`](docs/testing.md) for the browser E2E harness, UI snapshot
report and artifact locations.

## Bundled fonts

The fonts in `web/fonts/` keep their own licences (CC-BY-SA 4.0 and OFL 1.1), separate
from the licence of this repository. See [`web/fonts/README.md`](web/fonts/README.md).
So do the fonts of the PDF in
[`crates/localtt-adapter/fonts/`](crates/localtt-adapter/fonts/README.md) (OFL 1.1).
