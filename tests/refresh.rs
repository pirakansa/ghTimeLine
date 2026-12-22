use ghtl::models::{AppConfig, HostConfig, HostKind, ItemType, Scheme, SortOrder, StreamSource};
use ghtl::storage::Storage;
use ghtl::sync;
use httptest::matchers::*;
use httptest::responders::*;
use httptest::{Expectation, Server};
use serde_json::json;

#[test]
fn refresh_writes_rest_results_and_graphql_enrichment_to_storage() {
    let server = Server::run();
    server.expect(
        Expectation::matching(all_of![
            request::method_path("GET", "/search/issues"),
            request::query(url_decoded(contains(("q", matches(r"^is:pr updated:>="))))),
        ])
        .respond_with(json_encoded(search_response())),
    );
    server.expect(
        Expectation::matching(request::method_path("POST", "/api/graphql"))
            .respond_with(json_encoded(graphql_response("APPROVED", true))),
    );

    let storage = Storage::in_memory().expect("storage");
    let config = config_for_server(&server);
    let host_id = storage.ensure_host(&config.host).expect("host");
    let query_id = storage
        .add_saved_query(host_id, "PRs", "is:pr")
        .expect("saved query");
    let saved_query = storage
        .list_saved_queries(host_id)
        .expect("queries")
        .into_iter()
        .find(|query| query.id == query_id)
        .expect("query");

    let stats = sync::refresh_saved_query(&config, &storage, host_id, &saved_query)
        .expect("refresh should succeed");
    let items = storage
        .list_items_for_saved_query(query_id, None, None, SortOrder::UpdatedDesc)
        .expect("items");
    let commenter_items = storage
        .list_items_for_saved_query(
            query_id,
            None,
            Some("involves:commenter"),
            SortOrder::UpdatedDesc,
        )
        .expect("commenter involves items");
    let mentioned_items = storage
        .list_items_for_saved_query(
            query_id,
            None,
            Some("involves:release-team"),
            SortOrder::UpdatedDesc,
        )
        .expect("mentioned involves items");

    assert_eq!(stats.processed_count, 1);
    assert_eq!(stats.changed_count, 1);
    assert_eq!(stats.changed_item_ids.len(), 1);
    assert_eq!(items.len(), 1);
    assert_eq!(stats.changed_item_ids[0], items[0].id);
    assert_eq!(items[0].repository_full_name(), "acme/project");
    assert_eq!(items[0].review_status.as_deref(), Some("approved"));
    assert_eq!(items[0].is_merged, Some(true));
    assert_eq!(items[0].assignees[0].login, "dev");
    assert_eq!(
        items[0].assignees[0].avatar_url.as_deref(),
        Some("https://avatars.githubusercontent.com/u/2?v=4")
    );
    assert_eq!(items[0].review_requests[0].login, "triage");
    assert_eq!(items[0].reviewers[0].login, "reviewer");
    assert_eq!(items[0].reviewers[0].state, "approved");
    assert_eq!(commenter_items[0].id, items[0].id);
    assert_eq!(mentioned_items[0].id, items[0].id);
    assert_eq!(
        items[0].updated_at_github,
        "2026-05-23T00:00:00Z".to_owned()
    );
}

#[test]
fn refresh_fetches_recently_updated_items_first() {
    let server = Server::run();
    server.expect(
        Expectation::matching(all_of![
            request::method_path("GET", "/search/issues"),
            request::query(url_decoded(all_of![
                contains(("q", matches(r"^is:pr updated:>="))),
                contains(("sort", "updated")),
                contains(("order", "desc")),
                contains(("per_page", "100")),
                contains(("page", "1")),
            ])),
        ])
        .respond_with(json_encoded(search_response())),
    );
    server.expect(
        Expectation::matching(request::method_path("POST", "/api/graphql"))
            .respond_with(json_encoded(graphql_response("APPROVED", true))),
    );

    let storage = Storage::in_memory().expect("storage");
    let config = config_for_server(&server);
    let host_id = storage.ensure_host(&config.host).expect("host");
    let query_id = storage
        .add_saved_query(host_id, "PRs", "is:pr")
        .expect("saved query");
    let saved_query = storage
        .list_saved_queries(host_id)
        .expect("queries")
        .into_iter()
        .find(|query| query.id == query_id)
        .expect("query");

    sync::refresh_saved_query(&config, &storage, host_id, &saved_query)
        .expect("refresh should use update ordering");
}

#[test]
fn refresh_persists_items_from_later_search_pages() {
    let server = Server::run();
    let mut results = paged_search_response(101);
    let second_page = json!({
        "total_count": 101,
        "incomplete_results": false,
        "items": results["items"].as_array_mut().expect("items").split_off(100),
    });
    expect_search_page(&server, "1", results);
    expect_search_page(&server, "2", second_page);

    let config = config_for_server(&server);
    let storage = Storage::in_memory().expect("storage");
    let host_id = storage.ensure_host(&config.host).expect("host");
    let id = storage
        .add_saved_query(host_id, "PRs", "is:pr")
        .expect("query");
    let query = storage
        .list_saved_queries(host_id)
        .expect("queries")
        .remove(0);
    let stats = sync::refresh_saved_query(&config, &storage, host_id, &query).expect("refresh");

    assert_eq!(stats.processed_count, 101);
    let items = storage
        .list_items_for_saved_query(id, None, None, SortOrder::UpdatedDesc)
        .expect("items");
    assert_eq!(items.len(), 101);
    assert!(items.iter().any(|item| item.number == 101));
    assert!(storage
        .saved_query_last_successful_sync_at(id)
        .expect("cursor")
        .is_some());
}

#[test]
fn refresh_saves_latest_thousand_and_advances_cursor_when_search_is_capped() {
    let server = Server::run();
    let mut results = paged_search_response(1001);
    let items = results["items"].as_array_mut().expect("items");
    let newest_update = chrono::Utc::now() - chrono::Duration::minutes(5);
    for (index, item) in items.iter_mut().enumerate() {
        let updated_at = newest_update - chrono::Duration::seconds(1000 - index as i64);
        item["updated_at"] = json!(updated_at.to_rfc3339());
    }
    items.reverse();
    for (index, page) in items[..1000].chunks(100).enumerate() {
        expect_search_page(
            &server,
            &(index + 1).to_string(),
            json!({
                "total_count": 1001,
                "incomplete_results": false,
                "items": page,
            }),
        );
    }

    let config = config_for_server(&server);
    let storage = Storage::in_memory().expect("storage");
    let host_id = storage.ensure_host(&config.host).expect("host");
    let id = storage
        .add_saved_query(host_id, "PRs", "is:pr")
        .expect("query");
    let previous = chrono::Utc::now() - chrono::Duration::days(7);
    storage
        .connection()
        .execute(
            "UPDATE saved_queries SET last_successful_sync_at = ?1 WHERE id = ?2",
            (previous.to_rfc3339(), id),
        )
        .expect("previous cursor");
    let queries = storage.list_saved_queries(host_id).expect("queries");

    let (refreshed_id, result) =
        sync::refresh_saved_queries(&config, &storage, host_id, &queries).remove(0);
    assert_eq!(refreshed_id, id);
    let stats = result.expect("capped refresh should succeed");
    assert_eq!(stats.processed_count, 1000);
    assert!(stats.search_limited);
    let saved = storage
        .connection()
        .query_row(
            "SELECT COUNT(*), MIN(i.number), MAX(i.number)
         FROM saved_query_matches m JOIN stream_items i ON i.id = m.stream_item_id
         WHERE m.saved_query_id = ?",
            [id],
            |row| {
                Ok((
                    row.get::<_, i64>(0)?,
                    row.get::<_, i64>(1)?,
                    row.get::<_, i64>(2)?,
                ))
            },
        )
        .expect("saved items");
    assert_eq!(saved, (1000, 2, 1001));
    let cursor = storage
        .saved_query_last_successful_sync_at(id)
        .expect("cursor")
        .expect("successful sync time");
    assert!(chrono::DateTime::parse_from_rfc3339(&cursor).expect("valid timestamp") > previous);
}

#[test]
fn refresh_keeps_the_cursor_and_cache_when_search_results_are_partial() {
    let fixture = paged_search_response(101);
    let page_two = |item_index: usize, incomplete| {
        json!({
            "total_count": 101,
            "incomplete_results": incomplete,
            "items": [fixture["items"][item_index]],
        })
    };
    let overflow = paged_search_response(1002);
    let shifted_page = json!({
        "total_count": 1001,
        "incomplete_results": false,
        "items": &overflow["items"].as_array().expect("items")[101..201],
    });
    for (page_one_total, status, second_page, expected_error) in [
        (101, 200, page_two(99, false), "same item appeared"),
        (
            101,
            200,
            page_two(100, true),
            "GitHub reported incomplete results",
        ),
        (101, 503, json!({}), "503"),
        (
            1002,
            200,
            shifted_page,
            "result count changed during pagination",
        ),
    ] {
        let server = Server::run();
        let mut results = fixture.clone();
        results["items"]
            .as_array_mut()
            .expect("items")
            .truncate(100);
        results["total_count"] = json!(page_one_total);
        expect_search_page(&server, "1", results);
        expect_search_page_response(&server, "2", status, second_page);

        let config = config_for_server(&server);
        let storage = Storage::in_memory().expect("storage");
        let host_id = storage.ensure_host(&config.host).expect("host");
        let id = storage
            .add_saved_query(host_id, "PRs", "is:pr")
            .expect("query");
        storage.connection().execute(
            "UPDATE saved_queries SET last_successful_sync_at = '2026-05-25T12:00:00Z' WHERE id = ?1",
            [id],
        ).expect("previous cursor");
        let queries = storage.list_saved_queries(host_id).expect("queries");

        let result = sync::refresh_saved_queries(&config, &storage, host_id, &queries)
            .remove(0)
            .1;
        let error = result.expect_err("incomplete refresh").to_string();
        assert!(
            error.contains(expected_error),
            "expected {expected_error:?} in {error:?}"
        );
        assert_eq!(
            storage
                .saved_query_last_successful_sync_at(id)
                .expect("cursor")
                .as_deref(),
            Some("2026-05-25T12:00:00Z")
        );
        assert!(storage
            .list_items_for_saved_query(id, None, None, SortOrder::UpdatedDesc)
            .expect("items")
            .is_empty());
    }
}

fn paged_search_response(count: i64) -> serde_json::Value {
    let mut results = search_response_with_pull_requests(count);
    // These fixtures exercise REST without making GraphQL enrichment requests.
    for item in results["items"].as_array_mut().expect("items") {
        item["node_id"] = serde_json::Value::Null;
    }
    results
}

fn expect_search_page(server: &Server, page: &str, results: serde_json::Value) {
    expect_search_page_response(server, page, 200, results);
}

fn expect_search_page_response(
    server: &Server,
    page: &str,
    status: u16,
    results: serde_json::Value,
) {
    server.expect(
        Expectation::matching(all_of![
            request::method_path("GET", "/search/issues"),
            request::query(url_decoded(contains(("page", page.to_owned())))),
        ])
        .respond_with(
            status_code(status)
                .insert_header("Content-Type", "application/json")
                .body(results.to_string()),
        ),
    );
}

#[test]
fn refresh_uses_saved_query_last_successful_sync_at_for_delta_search() {
    let cursor = chrono::Utc::now() - chrono::Duration::days(7);
    let since =
        (cursor - chrono::Duration::seconds(60)).to_rfc3339_opts(chrono::SecondsFormat::Secs, true);
    let expected_query = format!("is:pr updated:>={since}");
    let server = Server::run();
    server.expect(
        Expectation::matching(all_of![
            request::method_path("GET", "/search/issues"),
            request::query(url_decoded(all_of![
                contains(("q", expected_query)),
                contains(("sort", "updated")),
                contains(("order", "desc")),
                contains(("per_page", "100")),
                contains(("page", "1")),
            ])),
        ])
        .respond_with(json_encoded(search_response_updated())),
    );
    server.expect(
        Expectation::matching(request::method_path("POST", "/api/graphql"))
            .respond_with(json_encoded(graphql_response("APPROVED", true))),
    );

    let storage = Storage::in_memory().expect("storage");
    let config = config_for_server(&server);
    let host_id = storage.ensure_host(&config.host).expect("host");
    let query_id = storage
        .add_saved_query(host_id, "PRs", "is:pr")
        .expect("saved query");
    storage
        .connection()
        .execute(
            "UPDATE saved_queries
             SET last_successful_sync_at = ?1
             WHERE id = ?2",
            (cursor.to_rfc3339(), query_id),
        )
        .expect("seed last sync timestamp");
    let saved_query = storage
        .list_saved_queries(host_id)
        .expect("queries")
        .into_iter()
        .find(|query| query.id == query_id)
        .expect("query");

    sync::refresh_saved_query(&config, &storage, host_id, &saved_query)
        .expect("refresh should use delta search");

    let items = storage
        .list_items_for_saved_query(query_id, None, None, SortOrder::UpdatedDesc)
        .expect("items");
    assert_eq!(items[0].title, "Improve stream after comment");
}

#[test]
fn refresh_fetches_discussions_through_graphql_source() {
    let server = Server::run();
    server.expect(
        Expectation::matching(request::method_path("POST", "/api/graphql"))
            .respond_with(json_encoded(discussion_search_response())),
    );

    let storage = Storage::in_memory().expect("storage");
    let config = config_for_server(&server);
    let host_id = storage.ensure_host(&config.host).expect("host");
    let query_id = storage
        .add_saved_query_for_source(
            host_id,
            "Discussions",
            "repo:acme/project feedback",
            StreamSource::Discussion,
        )
        .expect("saved discussion query");
    let saved_query = storage
        .list_saved_queries(host_id)
        .expect("queries")
        .into_iter()
        .find(|query| query.id == query_id)
        .expect("query");

    let stats = sync::refresh_saved_query(&config, &storage, host_id, &saved_query)
        .expect("discussion refresh should succeed");
    let items = storage
        .list_items_for_saved_query(query_id, None, None, SortOrder::UpdatedDesc)
        .expect("items");

    assert_eq!(saved_query.source, StreamSource::Discussion);
    assert_eq!(stats.processed_count, 1);
    assert_eq!(items[0].item_type, ItemType::Discussion);
    assert_eq!(items[0].title, "Release feedback");
    assert_eq!(items[0].state, "open");
    assert_eq!(items[0].closed_at_github, None);
    assert_eq!(items[0].comment_count, 3);
}

#[test]
fn refresh_fetches_project_v2_items_through_graphql_source() {
    let server = Server::run();
    server.expect(
        Expectation::matching(request::method_path("POST", "/api/graphql"))
            .times(2)
            .respond_with(cycle(vec![
                Box::new(json_encoded(project_items_response("2026-05-24T00:00:00Z"))),
                Box::new(json_encoded(json!({ "data": { "nodes": [] } }))),
            ])),
    );

    let storage = Storage::in_memory().expect("storage");
    let config = config_for_server(&server);
    let host_id = storage.ensure_host(&config.host).expect("host");
    let query_id = storage
        .add_saved_query_for_source(
            host_id,
            "Project",
            "org:acme number:7",
            StreamSource::ProjectV2,
        )
        .expect("saved project query");
    let saved_query = storage
        .list_saved_queries(host_id)
        .expect("queries")
        .into_iter()
        .find(|query| query.id == query_id)
        .expect("query");

    let stats = sync::refresh_saved_query(&config, &storage, host_id, &saved_query)
        .expect("project refresh should succeed");
    let items = storage
        .list_items_for_saved_query(query_id, None, None, SortOrder::UpdatedDesc)
        .expect("items");

    assert_eq!(saved_query.source, StreamSource::ProjectV2);
    assert_eq!(stats.processed_count, 1);
    assert_eq!(items.len(), 1);
    assert_eq!(items[0].item_type, ItemType::Issue);
    assert_eq!(items[0].title, "Track project work");
    assert_eq!(items[0].updated_at_github, "2026-05-24T00:00:00+00:00");
    assert_eq!(items[0].labels, vec!["project".to_owned()]);
}

#[test]
fn project_v2_item_updates_mark_existing_items_unread() {
    let server = Server::run();
    server.expect(
        Expectation::matching(request::method_path("POST", "/api/graphql"))
            .times(4)
            .respond_with(cycle(vec![
                Box::new(json_encoded(project_items_response("2026-05-24T00:00:00Z"))),
                Box::new(json_encoded(json!({ "data": { "nodes": [] } }))),
                Box::new(json_encoded(project_items_response("2026-05-25T00:00:00Z"))),
                Box::new(json_encoded(json!({ "data": { "nodes": [] } }))),
            ])),
    );

    let storage = Storage::in_memory().expect("storage");
    let config = config_for_server(&server);
    let host_id = storage.ensure_host(&config.host).expect("host");
    let query_id = storage
        .add_saved_query_for_source(
            host_id,
            "Project",
            "org:acme number:7",
            StreamSource::ProjectV2,
        )
        .expect("saved project query");
    let saved_query = storage
        .list_saved_queries(host_id)
        .expect("queries")
        .into_iter()
        .find(|query| query.id == query_id)
        .expect("query");

    sync::refresh_saved_query(&config, &storage, host_id, &saved_query)
        .expect("first project refresh should succeed");
    storage
        .mark_saved_query_read(query_id)
        .expect("mark project query read");
    sync::refresh_saved_query(&config, &storage, host_id, &saved_query)
        .expect("second project refresh should succeed");
    let items = storage
        .list_items_for_saved_query(query_id, None, None, SortOrder::UpdatedDesc)
        .expect("items");

    assert_eq!(items.len(), 1);
    assert!(items[0].is_unread);
    assert_eq!(items[0].updated_at_github, "2026-05-25T00:00:00+00:00");
}

#[test]
fn failed_refresh_preserves_existing_items_and_records_sync_error() {
    let server = Server::run();
    server.expect(
        Expectation::matching(request::method_path("GET", "/search/issues"))
            .times(2)
            .respond_with(cycle(vec![
                Box::new(json_encoded(search_response())),
                Box::new(status_code(500)),
            ])),
    );
    server.expect(
        Expectation::matching(request::method_path("POST", "/api/graphql"))
            .respond_with(json_encoded(graphql_response("REVIEW_REQUIRED", false))),
    );

    let storage = Storage::in_memory().expect("storage");
    let config = config_for_server(&server);
    let host_id = storage.ensure_host(&config.host).expect("host");
    let query_id = storage
        .add_saved_query(host_id, "PRs", "is:pr")
        .expect("saved query");
    let saved_query = storage
        .list_saved_queries(host_id)
        .expect("queries")
        .into_iter()
        .find(|query| query.id == query_id)
        .expect("query");

    sync::refresh_saved_query(&config, &storage, host_id, &saved_query)
        .expect("first refresh should succeed");
    let results = sync::refresh_saved_queries(&config, &storage, host_id, &[saved_query]);
    let items = storage
        .list_items_for_saved_query(query_id, None, None, SortOrder::UpdatedDesc)
        .expect("items");
    let sync_error: Option<String> = storage
        .connection()
        .query_row(
            "SELECT last_sync_error FROM saved_queries WHERE id = ?1",
            [query_id],
            |row| row.get(0),
        )
        .expect("sync error query");

    assert!(results[0].1.is_err());
    assert_eq!(items.len(), 1);
    assert_eq!(items[0].review_status.as_deref(), Some("review_required"));
    assert!(sync_error
        .expect("last_sync_error should be set")
        .contains("500"));
}

#[test]
fn graphql_failure_preserves_existing_pull_request_enrichment() {
    let server = Server::run();
    server.expect(
        Expectation::matching(request::method_path("GET", "/search/issues"))
            .times(2)
            .respond_with(cycle(vec![
                Box::new(json_encoded(search_response())),
                Box::new(json_encoded(search_response_updated())),
            ])),
    );
    server.expect(
        Expectation::matching(request::method_path("POST", "/api/graphql"))
            .times(2)
            .respond_with(cycle(vec![
                Box::new(json_encoded(graphql_response("APPROVED", true))),
                Box::new(status_code(500)),
            ])),
    );

    let storage = Storage::in_memory().expect("storage");
    let config = config_for_server(&server);
    let host_id = storage.ensure_host(&config.host).expect("host");
    let query_id = storage
        .add_saved_query(host_id, "PRs", "is:pr")
        .expect("saved query");
    let saved_query = storage
        .list_saved_queries(host_id)
        .expect("queries")
        .into_iter()
        .find(|query| query.id == query_id)
        .expect("query");

    sync::refresh_saved_query(&config, &storage, host_id, &saved_query)
        .expect("first refresh should succeed");
    sync::refresh_saved_query(&config, &storage, host_id, &saved_query)
        .expect("REST data should still be saved when GraphQL fails");

    let items = storage
        .list_items_for_saved_query(query_id, None, None, SortOrder::UpdatedDesc)
        .expect("items");

    assert_eq!(items[0].title, "Improve stream after comment");
    assert_eq!(items[0].updated_at_github, "2026-05-25T00:00:00Z");
    assert_eq!(items[0].review_status.as_deref(), Some("approved"));
    assert_eq!(items[0].is_merged, Some(true));
    assert_eq!(items[0].review_requests[0].login, "triage");
    assert_eq!(items[0].reviewers[0].login, "reviewer");
}

#[test]
fn refreshing_overlapping_queries_updates_shared_item_metadata_once() {
    let server = Server::run();
    server.expect(
        Expectation::matching(request::method_path("GET", "/search/issues"))
            .times(2)
            .respond_with(json_encoded(search_response())),
    );
    server.expect(
        Expectation::matching(request::method_path("POST", "/api/graphql"))
            .respond_with(json_encoded(graphql_response("APPROVED", false))),
    );

    let storage = Storage::in_memory().expect("storage");
    storage
        .connection()
        .execute_batch(
            "CREATE TEMP TABLE stream_item_update_count (updates INTEGER NOT NULL);
             INSERT INTO stream_item_update_count (updates) VALUES (0);
             CREATE TEMP TRIGGER count_stream_item_updates
             AFTER UPDATE ON stream_items
             BEGIN
               UPDATE stream_item_update_count SET updates = updates + 1;
             END;",
        )
        .expect("update counter trigger");
    let config = config_for_server(&server);
    let host_id = storage.ensure_host(&config.host).expect("host");
    storage
        .add_saved_query(host_id, "PRs", "is:pr")
        .expect("first query");
    storage
        .add_saved_query(host_id, "Reviews", "review-requested:@me")
        .expect("second query");
    let saved_queries = storage.list_saved_queries(host_id).expect("queries");

    let results = sync::refresh_saved_queries(&config, &storage, host_id, &saved_queries);
    let update_count: i64 = storage
        .connection()
        .query_row("SELECT updates FROM stream_item_update_count", [], |row| {
            row.get(0)
        })
        .expect("update count");

    assert!(results.iter().all(|(_, result)| result.is_ok()));
    assert_eq!(update_count, 0);
}

#[test]
fn refresh_batches_graphql_enrichment_for_large_pull_request_sets() {
    let server = Server::run();
    server.expect(
        Expectation::matching(request::method_path("GET", "/search/issues"))
            .respond_with(json_encoded(search_response_with_pull_requests(51))),
    );
    server.expect(
        Expectation::matching(request::method_path("POST", "/api/graphql"))
            .times(2)
            .respond_with(json_encoded(json!({ "data": { "nodes": [] } }))),
    );

    let storage = Storage::in_memory().expect("storage");
    let config = config_for_server(&server);
    let host_id = storage.ensure_host(&config.host).expect("host");
    storage
        .add_saved_query(host_id, "PRs", "is:pr")
        .expect("query");
    let saved_queries = storage.list_saved_queries(host_id).expect("queries");

    let results = sync::refresh_saved_queries(&config, &storage, host_id, &saved_queries);

    assert_eq!(results[0].1.as_ref().expect("refresh").processed_count, 51);
}

#[test]
fn failed_graphql_batch_does_not_block_successful_batch_enrichment() {
    let server = Server::run();
    server.expect(
        Expectation::matching(request::method_path("GET", "/search/issues"))
            .respond_with(json_encoded(search_response_with_pull_requests(51))),
    );
    server.expect(
        Expectation::matching(request::method_path("POST", "/api/graphql"))
            .times(2)
            .respond_with(cycle(vec![
                Box::new(status_code(500)),
                Box::new(json_encoded(graphql_response_for_node(
                    "PR_51", "APPROVED", true,
                ))),
            ])),
    );

    let storage = Storage::in_memory().expect("storage");
    let config = config_for_server(&server);
    let host_id = storage.ensure_host(&config.host).expect("host");
    let query_id = storage
        .add_saved_query(host_id, "PRs", "is:pr")
        .expect("query");
    let saved_queries = storage.list_saved_queries(host_id).expect("queries");

    let results = sync::refresh_saved_queries(&config, &storage, host_id, &saved_queries);
    let items = storage
        .list_items_for_saved_query(query_id, None, None, SortOrder::UpdatedDesc)
        .expect("items");
    let last_item = items
        .iter()
        .find(|item| item.number == 51)
        .expect("last item");

    assert!(results[0].1.is_ok());
    assert_eq!(last_item.review_status.as_deref(), Some("approved"));
    assert_eq!(last_item.is_merged, Some(true));
}

fn config_for_server(server: &Server) -> AppConfig {
    AppConfig {
        host: HostConfig {
            name: "Mock GHES".to_owned(),
            scheme: Scheme::Http,
            hostname: server.addr().to_string(),
            rest_api_base_path: "/".to_owned(),
            kind: HostKind::Ghes,
        },
        auth: ghtl::models::AuthConfig {
            pat: "ghp_test".to_owned(),
        },
        ui: ghtl::models::UiConfig {
            theme: ghtl::models::Theme::System,
            accent_color: "#4F8CC9".to_owned(),
            default_sort: SortOrder::UpdatedDesc,
            font_size: ghtl::models::FontSize::Default,
        },
        refresh: ghtl::models::RefreshConfig {
            polling_interval_seconds: 180,
        },
    }
}

fn search_response() -> serde_json::Value {
    json!({
        "total_count": 1,
        "incomplete_results": false,
        "items": [{
            "url": "https://api.github.com/repos/acme/project/issues/7",
            "repository_url": "https://api.github.com/repos/acme/project",
            "html_url": "https://github.com/acme/project/pull/7",
            "node_id": "PR_kwDO",
            "number": 7,
            "title": "Improve stream",
            "user": {
                "login": "octo",
                "avatar_url": "https://avatars.githubusercontent.com/u/1?v=4"
            },
            "labels": [{ "name": "enhancement" }],
            "state": "open",
            "assignees": [{
                "login": "dev",
                "avatar_url": "https://avatars.githubusercontent.com/u/2?v=4"
            }],
            "comments": 5,
            "created_at": "2026-05-22T00:00:00Z",
            "updated_at": "2026-05-23T00:00:00Z",
            "closed_at": null,
            "draft": false,
            "pull_request": { "url": "https://api.github.com/repos/acme/project/pulls/7" }
        }]
    })
}

fn discussion_search_response() -> serde_json::Value {
    json!({
        "data": {
            "search": {
                "nodes": [{
                    "id": "D_kwDO",
                    "number": 12,
                    "title": "Release feedback",
                    "url": "https://github.com/acme/project/discussions/12",
                    "createdAt": "2026-05-22T00:00:00Z",
                    "updatedAt": "2026-05-23T00:00:00Z",
                    "closed": false,
                    "closedAt": null,
                    "repository": { "nameWithOwner": "acme/project" },
                    "author": { "login": "octo", "avatarUrl": null },
                    "comments": { "totalCount": 3 }
                }]
            }
        }
    })
}

fn project_items_response(project_item_updated_at: &str) -> serde_json::Value {
    json!({
        "data": {
            "organization": {
                "projectV2": {
                    "items": {
                        "pageInfo": {
                            "hasNextPage": false,
                            "endCursor": null
                        },
                        "nodes": [{
                            "id": "PVTI_1",
                            "type": "ISSUE",
                            "isArchived": false,
                            "updatedAt": project_item_updated_at,
                            "content": {
                                "__typename": "Issue",
                                "id": "I_1",
                                "number": 10,
                                "title": "Track project work",
                                "url": "https://github.com/acme/project/issues/10",
                                "state": "OPEN",
                                "createdAt": "2026-05-22T00:00:00Z",
                                "updatedAt": "2026-05-23T00:00:00Z",
                                "closedAt": null,
                                "comments": { "totalCount": 2 },
                                "repository": { "nameWithOwner": "acme/project" },
                                "author": { "login": "octo", "avatarUrl": null },
                                "labels": { "nodes": [{ "name": "project" }] },
                                "assignees": {
                                    "nodes": [{
                                        "login": "dev",
                                        "avatarUrl": "https://avatars.githubusercontent.com/u/2?v=4"
                                    }]
                                }
                            }
                        }]
                    }
                }
            }
        }
    })
}

fn search_response_updated() -> serde_json::Value {
    let mut response = search_response();
    let item = response["items"][0].as_object_mut().expect("search item");
    item.insert(
        "title".to_owned(),
        serde_json::Value::String("Improve stream after comment".to_owned()),
    );
    item.insert(
        "updated_at".to_owned(),
        serde_json::Value::String("2026-05-25T00:00:00Z".to_owned()),
    );
    response
}

fn search_response_with_pull_requests(count: i64) -> serde_json::Value {
    let items = (1..=count)
        .map(|number| {
            json!({
                "url": format!("https://api.github.com/repos/acme/project/issues/{number}"),
                "repository_url": "https://api.github.com/repos/acme/project",
                "html_url": format!("https://github.com/acme/project/pull/{number}"),
                "node_id": format!("PR_{number}"),
                "number": number,
                "title": format!("Pull request {number}"),
                "user": null,
                "labels": [],
                "state": "open",
                "assignees": [],
                "comments": 0,
                "created_at": "2026-05-22T00:00:00Z",
                "updated_at": "2026-05-23T00:00:00Z",
                "closed_at": null,
                "draft": false,
                "pull_request": { "url": format!("https://api.github.com/repos/acme/project/pulls/{number}") }
            })
        })
        .collect::<Vec<_>>();
    json!({
        "total_count": count,
        "incomplete_results": false,
        "items": items
    })
}

fn graphql_response(review_decision: &str, merged: bool) -> serde_json::Value {
    graphql_response_for_node("PR_kwDO", review_decision, merged)
}

fn graphql_response_for_node(
    node_id: &str,
    review_decision: &str,
    merged: bool,
) -> serde_json::Value {
    json!({
        "data": {
            "nodes": [{
                "id": node_id,
                "number": 7,
                "title": "Improve stream",
                "state": if merged { "MERGED" } else { "OPEN" },
                "isDraft": false,
                "merged": merged,
                "mergedAt": if merged {
                    serde_json::Value::String("2026-05-24T00:00:00Z".to_owned())
                } else {
                    serde_json::Value::Null
                },
                "body": "Ping @release-team before merge",
                "reviewDecision": review_decision,
                "reviewRequests": {
                    "totalCount": 1,
                    "nodes": [{
                        "requestedReviewer": {
                            "login": "triage",
                            "avatarUrl": "https://avatars.githubusercontent.com/u/3?v=4"
                        }
                    }]
                },
                "latestReviews": {
                    "nodes": [{
                        "state": "APPROVED",
                        "body": "Approved with @review-buddy",
                        "author": {
                            "login": "reviewer",
                            "avatarUrl": "https://avatars.githubusercontent.com/u/4?v=4"
                        }
                    }]
                },
                "participants": {
                    "nodes": [{
                        "login": "participant",
                        "avatarUrl": "https://avatars.githubusercontent.com/u/5?v=4"
                    }]
                },
                "comments": {
                    "nodes": [{
                        "body": "Following up with @comment-buddy",
                        "author": {
                            "login": "commenter",
                            "avatarUrl": "https://avatars.githubusercontent.com/u/6?v=4"
                        }
                    }]
                }
            }]
        }
    })
}

#[test]
fn graphql_recovery_updates_relations_without_marking_read_items_unread() {
    let server = Server::run();
    server.expect(
        Expectation::matching(request::method_path("GET", "/search/issues"))
            .times(3)
            .respond_with(json_encoded(search_response())),
    );
    server.expect(
        Expectation::matching(request::method_path("POST", "/api/graphql"))
            .times(3)
            .respond_with(cycle(vec![
                Box::new(status_code(500)),
                Box::new(json_encoded(graphql_response("APPROVED", true))),
                Box::new(json_encoded(graphql_response("APPROVED", true))),
            ])),
    );
    let storage = Storage::in_memory().expect("storage");
    let config = config_for_server(&server);
    let host_id = storage.ensure_host(&config.host).expect("host");
    let id = storage
        .add_saved_query(host_id, "PRs", "is:pr")
        .expect("query");
    let queries = storage.list_saved_queries(host_id).expect("queries");
    let first =
        sync::refresh_saved_query(&config, &storage, host_id, &queries[0]).expect("first refresh");
    let item_id = first.changed_item_ids[0];
    storage.set_read_state(item_id, false).expect("read");
    let recovered = sync::refresh_saved_queries(&config, &storage, host_id, &queries);
    assert_eq!(
        recovered[0].1.as_ref().expect("recovery").changed_item_ids,
        vec![item_id]
    );
    let items = storage
        .list_items_for_saved_query(id, None, None, SortOrder::UpdatedDesc)
        .expect("items");
    assert!(!items[0].is_unread);
    assert_eq!(items[0].review_status.as_deref(), Some("approved"));
    assert_eq!(items[0].review_requests[0].login, "triage");
    assert_eq!(items[0].reviewers[0].login, "reviewer");
    for filter in ["involves:commenter", "involves:release-team"] {
        assert_eq!(
            storage
                .list_items_for_saved_query(id, None, Some(filter), SortOrder::UpdatedDesc)
                .expect("filtered items")
                .len(),
            1
        );
    }
    let repeated =
        sync::refresh_saved_query(&config, &storage, host_id, &queries[0]).expect("repeat");
    assert_eq!(repeated.changed_count, 0);
}

#[test]
fn edited_query_refresh_discovers_older_items_without_the_previous_delta() {
    let server = Server::run();
    server.expect(
        Expectation::matching(all_of![
            request::method_path("GET", "/search/issues"),
            request::query(url_decoded(contains((
                "q",
                matches(r"^repo:acme/project is:pr updated:>=")
            )))),
        ])
        .respond_with(json_encoded(search_response())),
    );
    server.expect(
        Expectation::matching(request::method_path("POST", "/api/graphql"))
            .respond_with(json_encoded(graphql_response("APPROVED", true))),
    );
    let storage = Storage::in_memory().expect("storage");
    let config = config_for_server(&server);
    let host_id = storage.ensure_host(&config.host).expect("host");
    let id = storage
        .add_saved_query(host_id, "Old", "repo:acme/old")
        .expect("query");
    storage.mark_saved_query_sync_success(id).expect("sync");
    storage
        .update_saved_query_configured(
            id,
            "New",
            "repo:acme/project is:pr",
            StreamSource::IssueOrPullRequest,
            true,
        )
        .expect("edit");
    let queries = storage.list_saved_queries(host_id).expect("queries");
    let stats =
        sync::refresh_saved_query(&config, &storage, host_id, &queries[0]).expect("refresh");
    assert_eq!(stats.processed_count, 1);
}

#[test]
fn obsolete_refresh_cannot_restore_matches_after_a_query_edit() {
    let server = Server::run();
    server.expect(
        Expectation::matching(request::method_path("GET", "/search/issues"))
            .respond_with(json_encoded(search_response())),
    );
    server.expect(
        Expectation::matching(request::method_path("POST", "/api/graphql"))
            .respond_with(json_encoded(graphql_response("APPROVED", true))),
    );
    let storage = Storage::in_memory().expect("storage");
    let config = config_for_server(&server);
    let host_id = storage.ensure_host(&config.host).expect("host");
    let id = storage
        .add_saved_query(host_id, "Old", "is:pr")
        .expect("query");
    let obsolete = storage
        .list_saved_queries(host_id)
        .expect("queries")
        .remove(0);
    storage
        .update_saved_query(id, "New", "repo:acme/new")
        .expect("edit");
    let stats =
        sync::refresh_saved_query(&config, &storage, host_id, &obsolete).expect("obsolete refresh");
    assert_eq!(stats.processed_count, 0);
    assert_eq!(
        storage
            .saved_query_last_successful_sync_at(id)
            .expect("cursor"),
        None
    );
    assert!(storage
        .list_items_for_saved_query(id, None, None, SortOrder::UpdatedDesc)
        .expect("items")
        .is_empty());
}
