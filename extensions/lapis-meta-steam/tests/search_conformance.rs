//! What `search` and `discover` send, read with the host's own types and rules.

mod support;

use support::search::{
    assert_candidates, assert_groups, by_tag_request, by_tag_transport, discover_transport,
    search_request, search_transport, tags_request,
};
use support::{exchange, result, DataDir};

#[test]
fn searches_read_as_the_hosts_candidates() {
    for term in ["celeste", "terraria"] {
        let transport = search_transport();
        let dir = DataDir::new(&format!("conf-{term}"));
        let found = result(exchange(&transport, &search_request(term, 50, &dir.0)));
        assert!(assert_candidates(&found) >= 3);
    }
}

#[test]
fn the_games_of_a_tag_read_as_the_hosts_candidates() {
    let transport = by_tag_transport();
    let dir = DataDir::new("conf-bytag");
    let found = result(exchange(&transport, &by_tag_request("1625", 12, &dir.0)));
    assert_eq!(assert_candidates(&found), 12);
}

#[test]
fn tags_read_as_the_hosts_groups() {
    let transport = discover_transport();
    let dir = DataDir::new("conf-tags");
    let found = result(exchange(&transport, &tags_request(&dir.0)));
    assert_eq!(assert_groups(&found), 28);
}
