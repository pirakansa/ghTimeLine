# Refresh And API Strategy

This reference defines refresh scope, polling, API usage, and refresh write
flow.

## Manual Refresh

- Refreshes the selected saved query when a saved query is selected.
- Refreshes the parent saved query when a filter stream is selected.
- Refreshes all enabled saved queries when a library entry is selected.
- Persists remote results immediately, but does not automatically redraw the
  current item list when those results change its displayed contents.

## Automatic Polling

- Runs against enabled saved queries.
- Defaults to a 180 second interval.
- Uses the interval stored in the YAML configuration.
- Persists interval changes to the YAML configuration.
- Persists remote results immediately, but does not automatically redraw the
  current item list when those results change its displayed contents.

## API Strategy

- REST Search is the discovery source for issues and pull requests.
- REST Search discovery always requests results ordered by most recently updated
  first (`sort=updated&order=desc`) so display preferences do not displace
  newly updated items from the fetched page.
- REST Search discovery requests consecutive pages of up to 100 results. It
  rejects results when GitHub reports an incomplete search, the count exceeds
  1,000, or pagination returns inconsistent counts or duplicate items.
- A failed page fails discovery for the entire saved query. No items from that
  attempt are saved and its previous sync timestamp remains in effect.
- GitHub does not provide a snapshot across search pages. The consistency
  checks catch some changes during pagination, and the existing delta overlap
  helps pick up updates that occur during a refresh.
- After an issue and pull request saved query has a successful sync timestamp,
  refresh appends an `updated:>=TIMESTAMP` qualifier to that saved query's base
  GitHub Search query. The timestamp is the discovery start time of the last successfully persisted
  refresh for that query minus a 60 second overlap window, formatted as UTC
  seconds when the stored value is valid RFC 3339. Each query captures its own
  start time before discovery, so time spent fetching other queries, enriching,
  or saving does not create a gap in the next delta window. Failed saves do not
  advance this timestamp.
- If the stored successful sync timestamp cannot be parsed as RFC 3339, refresh
  still appends `updated:>=` with the stored timestamp value.
- REST Search results are parsed into normalized stream item data.
- Discussion saved queries use GraphQL `search(type: DISCUSSION)` discovery and
  are stored as discussion stream items.
- Discussion discovery adds recently updated ordering to the GitHub search
  query and does not run pull request enrichment.
- ProjectV2 saved queries use GraphQL ProjectV2 item discovery. The query string
  identifies the project as a project URL, `node:PROJECT_ID`,
  `org:OWNER number:N`, or `user:OWNER number:N`.
- ProjectV2 discovery pages through up to 500 non-archived project items, stores
  issue and pull request content, and skips draft issues and redacted items.
- ProjectV2 item updates are reflected in the stream item update timestamp so
  project field changes can mark the item unread even when the underlying issue
  or pull request did not change.
- ProjectV2 discovery requires a GitHub token with `read:project`.
- Issues and pull requests with node IDs are enriched through GraphQL.
- GraphQL enrichment fills draft state, merge state, merged timestamp, review
  status, reviewer metadata, and local involvement metadata such as
  participants/commenters and parsed mentions when available.
- Failed GraphQL enrichment must not prevent REST Search data from being stored
  or rendered.
- Failed GraphQL enrichment must preserve previously stored merge and review
  metadata for an existing pull request.
- Successful GraphQL enrichment updates review requests, reviewers, participants,
  and mentions even when the remote item update timestamp has not advanced.
  Changed enrichment refreshes sidebar counts and participates in the view update
  banner, but does not by itself mark a read item unread. Identical enrichment
  does not report another change.
- When multiple saved queries refresh together, REST Search requests remain
  sequential and query-specific.
- GraphQL enrichment deduplicates pull request node IDs across those REST Search
  results and fetches enrichment in batches of at most 50 node IDs.
- A failed GraphQL enrichment batch must not prevent other batches from being
  applied or REST Search data from being stored.

## Refresh Write Flow

1. Fetch results using the saved query source: REST Search for issue and pull
   request streams, GraphQL Search for discussion streams, or GraphQL ProjectV2
   items for ProjectV2 streams. Issue and pull request streams use the saved
   query sync timestamp to narrow repeat REST Search fetches; discussion and
   ProjectV2 streams do not use that REST Search delta qualifier.
2. Attempt GraphQL enrichment for discovered issue and pull request stream
   items only, including items discovered from ProjectV2 streams.
3. Upsert stream items and query matches into SQLite; identical items returned
   by multiple saved queries in one refresh reuse a single metadata save.
4. Mark query sync success using its captured discovery start time, or store a
   short sync error. If the query was deleted or its search expression or source
   changed before persistence, discard its fetched results without restoring old
   matches or advancing its sync timestamp.
5. Update refresh status and reload sidebar counts when stored items changed or
   a query refresh failed.
6. If the refresh changes the displayed current view, retain the visible item
   list snapshot and show an update banner until the user selects **Show
   updates** or otherwise reloads the view.

If a refresh worker exits before reporting a result, the app records an error
and allows the next manual or scheduled refresh to proceed.

The app must not assume polling can infer every GitHub state transition. Cached
matches may remain when an item stops appearing in a later search result.

ProjectV2 streams do not currently store draft issues, redacted items, or full
project field values. They use ProjectV2 item timestamps for change detection
but render the underlying issue or pull request as the stream item.
