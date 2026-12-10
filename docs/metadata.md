# Metadata services

Sources that give only a file name (a folder of films, DLNA, tuner and IPTV items) can be filled in from TMDB and TheTVDB. The setting is per source and off by default. Jellyfin and Emby items are never touched unless you switch it on for that source.

## What leaves the box

Nothing, until you switch a source on and add a key. With it on the app sends only the parsed title, the year and a service id, to the service you chose. It never sends a path, a server name, a source name or an address. The User-Agent is `tvbench/<version>`. No other header is added besides `Accept` and, for a TMDB v4 token or a TheTVDB login, `Authorization`. A TMDB v3 key travels as the `api_key` query parameter, as that API requires. The request lines are asserted in `tv-providers/tests/metadata_clients.rs`.

Keys live in the `secrets` table of `config.db` as `metadata.tmdb`, `metadata.tvdb` and `metadata.tvdb.pin`. They are never in an export, never logged and never in a URL the app prints. Errors have the key scrubbed from their text.

A TMDB v3 API key is sent as the `api_key` query parameter, because that API requires it. A web address with a key in it can be logged by a proxy on the way. The TMDB v4 read access token goes in the `Authorization` header instead, so prefer it: the Metadata screen names the token field first and recommends it. A key that starts with `eyJ`, or is longer than 40 characters, is treated as a token.

## Settings

| Setting | Where | Default |
|---|---|---|
| `metadata_sources` | `config.db` settings, a map of source id to `off`, `tmdb`, `tvdb` or `tmdb_then_tvdb` | empty, so every source is off |
| `metadata_threshold` | `config.db` settings, 1 to 100 | 85 |
| match choices | `config.db` overrides, scope `metadata`, key is the item id | none |
| answers | `library.db` `metadata_entries` | empty |

Settings, Metadata sets the mode per source, takes the TMDB read access token (or a v3 key) and the TheTVDB project key through the secret field, tests a key, sets the threshold and clears the cache. There is no Back row: the Back key, Escape and the visible Back pill in pointer mode are the one way out. Details shows `from TMDB` beside the kind when a service filled the item, and a `Fix match` button on a source that has the setting on.

## The pieces

`tv_core::metadata` holds everything that is not HTTP.

| Part | File | Job |
|---|---|---|
| `parse_release_name` | `release.rs` | file or path to title, year, season, episode, absolute number, date, id hint, resolution, source, group |
| `MetadataService` | `service.rs` | `search`, `fetch`, `episode`, `image`, `find_imdb`, `test`, plus the attribution text |
| `Enricher` | `enricher.rs` | matching, cache, overrides, fill rules |
| `Enriched` | `wrapper.rs` | wraps a `Provider` and calls the enricher for `Browse`, `Search` and `DetailsCap` |

`tv-providers` holds `tmdb.rs`, `tvdb.rs`, the shared HTTP code with the token bucket and `Retry-After` handling, and the glue that builds a service from the stored key.

## How a lookup runs

1. The registry wraps each provider in `Enriched` when it is built.
2. Lists (Home, Library, Search) read only the cache. An item with no cached answer renders as the file name and is queued in the `queue` table for the background worker.
3. Opening Details runs the full lookup on the details thread, so the screen opens at once and fills in when the answer arrives. Focus and scroll are not moved by the fill.
4. A stored choice for the item wins. Then an id hint in the name, `{tmdb-123}`, `{tvdb-123}` or `[imdbid-tt1234567]`, wins over any search. Then a search runs.
5. Each candidate gets a confidence score. The best one is taken only when it reaches the threshold and no other candidate is within 5 points of it, unless the year settles it.
6. Below the threshold the item stays as it is and `Fix match` lists the candidates, takes a pasted id, or records that none fit.

Local data always wins. A field the source already has (a sidecar plot, an embedded tag) is never replaced. The service fills only empty fields, and artwork it adds goes in front of the generated placeholder.

## The score and the default threshold

The score is the edit distance similarity of the normalised titles, from 0 to 100, minus a year penalty: 0 for the same year, 4 for one year apart, 35 for more, 8 when either year is unknown. The shared fuzzy matcher in `text_match.rs` must also accept the pair, which stops unrelated titles scoring on length alone.

The default of 85 was measured on the table in `enricher_tests.rs`. The right pairs (an exact title, an accented against a plain spelling, a year off by one, a hyphen against a space) all score at or above it. The wrong pairs that must stay unmatched (a different film with a shared word, the same title a generation apart, a prefix of a longer title) all score below it. 85 sits in that gap, and `the_default_threshold_sits_between_the_right_and_wrong_pairs` fails if either side crosses it, so the default is derived from the table and not chosen by feel.

## The cache

Answers are stored in `library.db` with a time to live: searches 7 days, empty searches 1 day, details and episodes 30 days. An expired answer is refetched. When the refetch fails because the box is offline or the service timed out, the expired answer is served instead. `Clear metadata cache` empties the table.

## Services and their terms

Both services need your own key. The project has none, so a real call has not been made by anyone yet.

TMDB: the free API is for non commercial use and needs the notice `This product uses the TMDB API but is not endorsed or certified by TMDB.` and the TMDB logo. The notice is in Settings, Metadata, beside the key row. The logo is not yet drawn on the screen, it is tracked in the issue tracker as "Show the approved TMDB logo in Settings, Metadata". The API FAQ says attribution belongs in an About or Credits type section, only an approved unmodified logo may be used, and it must be less prominent than the app's own mark. The logos page refused an automated read, so the artwork licence is not read yet and no artwork is in the repo. The terms page refused an automated read, so the terms above are from secondary summaries and must be re read at themoviedb.org/api-terms-of-use before a release. tvbench is free and open source with no income, which is the non commercial case.

TheTVDB: the API page says it is available to commercial projects and to individual developers and offers discounts to free and open source software. Attribution with a direct link to TheTVDB.com must be shown where its metadata is shown. The sample text is in Settings, Metadata. The key rules and any caching limits are not on that page and need reading from the agreement you accept when you create a project key.

## Season orders

TheTVDB episodes are fetched through a season type: `default`, `dvd` or `absolute`. The default is `default`. Anime absolute numbering uses `absolute`, which looks an episode up by its number alone.

## The background worker

A thread named `metadata-worker` (never the render thread) walks the `work` table of `library.db` and fills what is missing. It starts with the app and does nothing while every source is off: no request is made, proven by a recording fake in `worker_tests.rs`.

### Queue

A row is (source, key, kind, state, priority, attempts, next_try_at, lease_until, last_error, detail). States: pending, leased, done, failed, skipped. Priority: 100 for items on screen (Home rails, the open Library page), 50 for the rest of what the user browses, 10 for the slow sweep. Rows are taken by priority, then oldest first. A lease lasts 120 s, so a row left leased by a crash is taken again after it expires and a start releases leases at once. The queue survives restarts and a key is unique per source, so a row is never duplicated. A low confidence match ends as `skipped` with the reason `low confidence` and the scored candidates in `detail`, which Fix match can read. `Clear metadata cache` puts finished rows back to pending.

### Order of fill rules

A stored choice (`config.db` overrides) wins and is never written by the worker. An id hint in the name comes next, then a search. Fields the source already has are never replaced.

### Limits

| Rule | Value | Source |
|---|---|---|
| TMDB pace | 20 requests per second burst and sustained in the client bucket | TMDB removed its old 40 per 10 s limit in December 2019 and now says only that an upper limit around 40 requests per second exists and may change, and to respect a 429 |
| TMDB concurrency | 1 in flight | the developer docs state no concurrency limit, so the worker takes the cautious value |
| TheTVDB concurrency | 1 in flight | the v4 API page gives no limit, one until the terms say otherwise |
| TheTVDB token | login again on a 401 | the token expires, the client logs in once more |
| 429 | wait `Retry-After` when sent, else the backoff below, and hold that service | HTTP semantics, RFC 9110 section 10.2.3 |
| 5xx and 429 without a header | 30 s doubled each attempt, capped at 1 hour, spread 75 to 125 percent by a hash of the key, 6 attempts then failed | no service documents a base, so 30 s is a chosen floor, not a published figure |
| Network down | rows are parked 30 s without counting an attempt, nothing is sent while the system says the network is down | |
| Daily budget | TMDB 20000, TheTVDB 5000 requests a day, counted per day in `budget`, changed in Settings, Metadata | chosen from the pace above, neither service publishes a daily cap |
| Playing video | the worker waits unless `Fetch while playing` is on | |
| Pause | `Pause` and `Resume` in Settings, Metadata, stored in `metadata_paused` | |

Battery and metered gates exist in the worker through `Conditions`, but the app wires no OS source for them yet, so they never close.

### Images

A poster, backdrop and still found by a match are fetched through the service client and resized once to the sizes the UI draws (poster 240 by 360, backdrop 512 by 288, still 384 by 216) into the existing poster cache, which keeps its 256 MB cap and drops the least recently used file first. Nothing is fetched when the source setting is off.

### Satellite channels

`Enricher::queue_logo` and `queue_programme` put channel logos and live programmes in the same queue. A programme is keyed by normalised title and year, so a zap to a title already looked up sends nothing. Both do nothing while the source is off.

### Settings screen

Settings, Metadata shows the worker state, the counts of waiting, done, failed and skipped, the current item, Pause or Resume, Retry failed, Fetch while playing, requests used today beside the budget, and Clear metadata cache. A small chip in the menu bar reads `Fetching details` while a row is being worked. A finished row sends a change notice and the open Home or Library view refreshes only that item from the cache, so focus and scroll do not move.

## Not covered

Real calls to TMDB and TheTVDB have never been made. The clients follow the documented shapes and are tested against local fakes only.
