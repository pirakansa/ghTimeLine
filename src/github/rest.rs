use std::collections::HashSet;

use crate::github::FetchedStreamItem;
use crate::github::{client, GitHubError};
use crate::models::{HostConfig, ItemPerson, ItemType};
use crate::storage::items::StreamItemUpsert;

pub const SEARCH_PER_PAGE: u16 = 100;
pub(crate) const SEARCH_RESULT_LIMIT: i64 = 1_000;
const SEARCH_SORT: &str = "updated";
const SEARCH_ORDER: &str = "desc";

pub fn test_connection(host: &HostConfig, pat: &str) -> Result<(), GitHubError> {
    let endpoint = api_url(host, "user");
    let response = client::authenticated_get(host, pat, &endpoint)?;
    client::ensure_success(host, &response)
}

pub fn search_issues_and_pull_requests(
    host: &HostConfig,
    pat: &str,
    host_id: i64,
    query: &str,
) -> Result<Vec<StreamItemUpsert>, GitHubError> {
    Ok(fetch_issues_and_pull_requests(host, pat, query)?
        .into_iter()
        .map(|item| super::legacy::into_upsert(host_id, item, false))
        .collect())
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SearchPage {
    pub items: Vec<StreamItemUpsert>,
    pub total_count: i64,
}

pub fn search_issues_and_pull_requests_page(
    host: &HostConfig,
    pat: &str,
    host_id: i64,
    query: &str,
    page: u16,
    per_page: u16,
) -> Result<SearchPage, GitHubError> {
    let page = fetch_issues_and_pull_requests_page(host, pat, query, page, per_page)?;
    Ok(SearchPage {
        items: page
            .items
            .into_iter()
            .map(|item| super::legacy::into_upsert(host_id, item, false))
            .collect(),
        total_count: page.total_count,
    })
}

pub(crate) fn fetch_issues_and_pull_requests(
    host: &HostConfig,
    pat: &str,
    query: &str,
) -> Result<Vec<FetchedStreamItem>, GitHubError> {
    Ok(fetch_issues_and_pull_requests_page(host, pat, query, 1, SEARCH_PER_PAGE)?.items)
}

fn incomplete_search(host: &HostConfig, message: &str) -> GitHubError {
    GitHubError::IncompleteSearch {
        host: host.name.clone(),
        message: message.to_owned(),
    }
}

fn search_item_key(item: &FetchedStreamItem) -> (String, String, i64) {
    (
        item.repository_owner.to_ascii_lowercase(),
        item.repository_name.to_ascii_lowercase(),
        item.number,
    )
}

pub(crate) fn fetch_issues_and_pull_requests_for_sync(
    host: &HostConfig,
    pat: &str,
    query: &str,
) -> Result<(Vec<FetchedStreamItem>, bool), GitHubError> {
    let mut items = Vec::new();
    let mut seen = HashSet::new();
    let mut expected_total = None;
    let page_size = i64::from(SEARCH_PER_PAGE);

    for page in 1..=SEARCH_RESULT_LIMIT / page_size {
        let result =
            fetch_issues_and_pull_requests_page(host, pat, query, page as u16, SEARCH_PER_PAGE)?;
        if result.incomplete_results {
            return Err(incomplete_search(
                host,
                "GitHub reported incomplete results",
            ));
        }
        let total = *expected_total.get_or_insert(result.total_count);
        let available = total.min(SEARCH_RESULT_LIMIT);
        let expected_page_size = (available - (page - 1) * page_size).min(page_size);
        if result.total_count != total || result.items.len() as i64 != expected_page_size {
            return Err(incomplete_search(
                host,
                "result count changed during pagination",
            ));
        }
        for item in result.items {
            if !seen.insert(search_item_key(&item)) {
                return Err(incomplete_search(
                    host,
                    "the same item appeared more than once during pagination",
                ));
            }
            items.push(item);
        }
        if items.len() as i64 == available {
            return Ok((items, total > SEARCH_RESULT_LIMIT));
        }
    }
    Err(incomplete_search(
        host,
        "result count exceeded the supported page range",
    ))
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct FetchedSearchPage {
    pub(crate) items: Vec<FetchedStreamItem>,
    pub(crate) total_count: i64,
    incomplete_results: bool,
}

pub(crate) fn fetch_issues_and_pull_requests_page(
    host: &HostConfig,
    pat: &str,
    query: &str,
    page: u16,
    per_page: u16,
) -> Result<FetchedSearchPage, GitHubError> {
    let endpoint = format!(
        "{}?q={}&sort={SEARCH_SORT}&order={SEARCH_ORDER}&per_page={per_page}&page={page}",
        api_url(host, "search/issues"),
        urlencoding::encode(query)
    );
    let mut response = client::authenticated_get(host, pat, &endpoint)?;
    client::ensure_success(host, &response)?;
    let body = client::read_body(host, pat, &mut response)?;
    parse_search_response(host, &body)
}

pub fn api_url(host: &HostConfig, path: &str) -> String {
    let base = host.rest_api_base_url();
    let path = path.trim_start_matches('/');
    format!("{base}{path}")
}

fn parse_search_response(host: &HostConfig, body: &str) -> Result<FetchedSearchPage, GitHubError> {
    let response =
        serde_json::from_str::<SearchResponse>(body).map_err(|error| GitHubError::Parse {
            host: host.name.clone(),
            message: error.to_string(),
        })?;

    let items = response
        .items
        .into_iter()
        .map(|item| search_item_to_fetched(host, item))
        .collect::<Result<Vec<_>, _>>()?;

    Ok(FetchedSearchPage {
        items,
        total_count: response.total_count,
        incomplete_results: response.incomplete_results,
    })
}

fn search_item_to_fetched(
    host: &HostConfig,
    item: SearchItem,
) -> Result<FetchedStreamItem, GitHubError> {
    let (repository_owner, repository_name) = parse_repository_url(&item.repository_url)
        .ok_or_else(|| GitHubError::Parse {
            host: host.name.clone(),
            message: "search result repository_url did not include owner and repository".to_owned(),
        })?;
    let item_type = if item.pull_request.is_some() {
        ItemType::PullRequest
    } else {
        ItemType::Issue
    };
    let review_status = matches!(item_type, ItemType::PullRequest).then(|| "unknown".to_owned());

    Ok(FetchedStreamItem {
        node_id: item.node_id,
        repository_owner,
        repository_name,
        number: item.number,
        item_type,
        title: item.title,
        author_login: item.user.as_ref().map(|user| user.login.clone()),
        author_avatar_url: item.user.and_then(|user| user.avatar_url),
        html_url: item.html_url,
        api_url: Some(item.url),
        state: item.state,
        is_draft: item.draft,
        is_merged: None,
        review_status,
        comment_count: item.comments,
        created_at_github: item.created_at,
        updated_at_github: item.updated_at,
        closed_at_github: item.closed_at,
        merged_at_github: None,
        labels: item.labels.into_iter().map(|label| label.name).collect(),
        assignees: item
            .assignees
            .into_iter()
            .map(|assignee| ItemPerson {
                login: assignee.login,
                avatar_url: assignee.avatar_url,
            })
            .collect(),
        review_requests: Vec::new(),
        reviewers: Vec::new(),
        participants: Vec::new(),
        mentions: Vec::new(),
    })
}

fn parse_repository_url(repository_url: &str) -> Option<(String, String)> {
    let (_, suffix) = repository_url.rsplit_once("/repos/")?;
    let mut parts = suffix.split('/');
    let owner = parts.next()?.to_owned();
    let name = parts.next()?.to_owned();
    if owner.is_empty() || name.is_empty() {
        None
    } else {
        Some((owner, name))
    }
}

#[derive(Debug, serde::Deserialize)]
struct SearchResponse {
    total_count: i64,
    incomplete_results: bool,
    items: Vec<SearchItem>,
}

#[derive(Debug, serde::Deserialize)]
struct SearchItem {
    url: String,
    repository_url: String,
    html_url: String,
    node_id: Option<String>,
    number: i64,
    title: String,
    user: Option<SearchUser>,
    labels: Vec<SearchLabel>,
    state: String,
    assignees: Vec<SearchUser>,
    comments: i64,
    created_at: String,
    updated_at: String,
    closed_at: Option<String>,
    draft: Option<bool>,
    pull_request: Option<serde_json::Value>,
}

#[derive(Debug, serde::Deserialize)]
struct SearchUser {
    login: String,
    avatar_url: Option<String>,
}

#[derive(Debug, serde::Deserialize)]
struct SearchLabel {
    name: String,
}

#[cfg(test)]
mod tests {
    use crate::models::{AppConfig, HostKind};

    use super::*;

    #[test]
    fn api_url_uses_normalized_rest_base_path() {
        let mut config = AppConfig::default_with_pat("token".to_owned());
        config.host.kind = HostKind::Ghes;
        config.host.hostname = "ghe.example.test".to_owned();
        config.host.rest_api_base_path = "/api/v3/".to_owned();

        assert_eq!(
            api_url(&config.host, "/user"),
            "https://ghe.example.test/api/v3/user"
        );
    }

    #[test]
    fn parses_search_response_into_stream_items() {
        let config = AppConfig::default_with_pat("token".to_owned());
        let body = r#"{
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
                "locked": false,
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
        }"#;

        let page = parse_search_response(&config.host, body).expect("search response");
        assert_eq!(page.total_count, 1);
        let items = page.items;
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].repository_owner, "acme");
        assert_eq!(items[0].repository_name, "project");
        assert_eq!(items[0].item_type, ItemType::PullRequest);
        assert_eq!(items[0].review_status.as_deref(), Some("unknown"));
        assert_eq!(
            items[0].author_avatar_url.as_deref(),
            Some("https://avatars.githubusercontent.com/u/1?v=4")
        );
        assert_eq!(items[0].labels, vec!["enhancement"]);
        assert_eq!(
            items[0].assignees,
            vec![ItemPerson {
                login: "dev".to_owned(),
                avatar_url: Some("https://avatars.githubusercontent.com/u/2?v=4".to_owned())
            }]
        );
    }
}
