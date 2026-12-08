use super::parse_server;

#[test]
fn a_server_is_a_host_with_or_without_a_port() {
    assert_eq!(
        parse_server("vpn.example.com:10443"),
        Some(("vpn.example.com".to_owned(), 10443))
    );
    assert_eq!(
        parse_server(" 203.0.113.7:8443 "),
        Some(("203.0.113.7".to_owned(), 8443))
    );
    assert_eq!(
        parse_server("vpn.example.com"),
        Some(("vpn.example.com".to_owned(), 443))
    );
}

#[test]
fn other_server_forms_are_not_taken() {
    for value in [
        "",
        ":443",
        "vpn.example.com:",
        "vpn.example.com:0",
        "vpn.example.com:70000",
        "vpn.example.com:https",
        "https://vpn.example.com",
        "vpn.example.com/realm",
        "vpn.example.com:443/realm",
    ] {
        assert_eq!(parse_server(value), None, "{value}");
    }
}
