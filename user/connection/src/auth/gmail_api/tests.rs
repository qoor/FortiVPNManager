use super::*;

fn get(url: &str, query: &[(&'static str, &str)]) -> Request {
    Request {
        method: Method::Get,
        url: url.to_owned(),
        query: query
            .iter()
            .map(|(name, value)| (*name, (*value).to_owned()))
            .collect(),
    }
}

fn message(id: &str, label_ids: &[&str]) -> MessageRef {
    MessageRef {
        id: id.to_owned(),
        label_ids: label_ids.iter().map(|label| (*label).to_owned()).collect(),
    }
}

fn metadata(body: &str) -> Result<MessageMetadata, ApiError> {
    message_metadata_response(200, body.as_bytes())
}

fn refused(reason: &str, description: &str) -> ApiError {
    ApiError::Refused {
        reason: reason.to_owned(),
        description: description.to_owned(),
    }
}

/// 2026-12-11 11:11:17 UTC.
fn eleven_past_eleven() -> SystemTime {
    UNIX_EPOCH + Duration::from_secs(1_796_987_477)
}

#[test]
fn requests() {
    assert_eq!(
        profile(),
        get(
            "https://gmail.googleapis.com/gmail/v1/users/me/profile",
            &[]
        )
    );
    assert_eq!(
        history("9876543", None),
        get(
            "https://gmail.googleapis.com/gmail/v1/users/me/history",
            &[
                ("startHistoryId", "9876543"),
                ("historyTypes", "messageAdded")
            ]
        )
    );
    assert_eq!(
        history("9876543", Some("page2")),
        get(
            "https://gmail.googleapis.com/gmail/v1/users/me/history",
            &[
                ("startHistoryId", "9876543"),
                ("historyTypes", "messageAdded"),
                ("pageToken", "page2")
            ]
        )
    );
    assert_eq!(
        message_metadata("19a1b2c3d4e5f607"),
        get(
            "https://gmail.googleapis.com/gmail/v1/users/me/messages/19a1b2c3d4e5f607",
            &[("format", "metadata"), ("metadataHeaders", "Subject")]
        )
    );
    assert_eq!(
        trash("19a1b2c3d4e5f607"),
        Request {
            method: Method::Post,
            url: "https://gmail.googleapis.com/gmail/v1/users/me/messages/19a1b2c3d4e5f607/trash"
                .to_owned(),
            query: Vec::new(),
        }
    );
}

#[test]
fn the_spam_search_rounds_the_time_down() {
    let url = "https://gmail.googleapis.com/gmail/v1/users/me/messages";
    assert_eq!(
        spam_search(eleven_past_eleven() + Duration::from_millis(999), None),
        get(
            url,
            &[
                ("q", "in:spam subject:AuthCode after:1796987477"),
                ("includeSpamTrash", "true")
            ]
        )
    );
    assert_eq!(
        spam_search(eleven_past_eleven(), Some("next")),
        get(
            url,
            &[
                ("q", "in:spam subject:AuthCode after:1796987477"),
                ("includeSpamTrash", "true"),
                ("pageToken", "next")
            ]
        )
    );
}

#[test]
fn profile_answer() {
    let body = br#"{"emailAddress": "otp@example.com", "messagesTotal": 1234, "threadsTotal": 900, "historyId": "9876543"}"#;
    assert_eq!(
        profile_response(200, body),
        Ok(Profile {
            email_address: "otp@example.com".to_owned(),
            history_id: "9876543".to_owned(),
        })
    );
    for body in [
        &br#"{"emailAddress": "otp@example.com"}"#[..],
        br#"{"emailAddress": "otp@example.com", "historyId": ""}"#,
        br#"{"emailAddress": "otp@example.com", "historyId": 9876543}"#,
        b"not json",
    ] {
        assert_eq!(
            profile_response(200, body),
            Err(ApiError::Unreadable { status: 200 })
        );
    }
}

#[test]
fn history_answer() {
    let body = br#"{
      "history": [
        {"id": "100", "messages": [{"id": "a1", "threadId": "a1"}],
         "messagesAdded": [{"message": {"id": "19a0000000000001", "threadId": "t1", "labelIds": ["UNREAD", "INBOX"]}}]},
        {"id": "101", "labelsAdded": [{"message": {"id": "x/y"}, "labelIds": ["STARRED"]}]},
        {"id": "102", "messagesAdded": [
          {"message": {"id": "19a0000000000002", "threadId": "t2", "labelIds": ["SPAM"]}},
          {"message": {"id": "19a0000000000003", "threadId": "t3"}}
        ]}
      ],
      "nextPageToken": "page2",
      "historyId": "103"
    }"#;
    assert_eq!(
        history_response(200, body),
        Ok(HistoryPage {
            added: vec![
                message("19a0000000000001", &["UNREAD", "INBOX"]),
                message("19a0000000000002", &["SPAM"]),
                message("19a0000000000003", &[]),
            ],
            history_id: Some("103".to_owned()),
            next_page_token: Some("page2".to_owned()),
        })
    );
}

#[test]
fn an_empty_history_answer() {
    assert_eq!(
        history_response(200, br#"{"historyId": "555"}"#),
        Ok(HistoryPage {
            added: Vec::new(),
            history_id: Some("555".to_owned()),
            next_page_token: None,
        })
    );
    assert_eq!(
        history_response(200, b"{}"),
        Ok(HistoryPage {
            added: Vec::new(),
            history_id: None,
            next_page_token: None,
        })
    );
}

#[test]
fn a_history_answer_with_an_invalid_id_is_unreadable() {
    for body in [
        &br#"{"historyId": "1 2"}"#[..],
        br#"{"history": [{"messagesAdded": [{"message": {"id": "../profile"}}]}], "historyId": "5"}"#,
        br#"{"history": [{"messagesAdded": [{"message": {"labelIds": []}}]}], "historyId": "5"}"#,
    ] {
        assert_eq!(
            history_response(200, body),
            Err(ApiError::Unreadable { status: 200 })
        );
    }
}

#[test]
fn message_list_answer() {
    let body = br#"{"messages": [{"id": "m2", "threadId": "t"}, {"id": "m1", "threadId": "t"}], "nextPageToken": "next", "resultSizeEstimate": 2}"#;
    assert_eq!(
        message_list_response(200, body),
        Ok(MessageList {
            ids: vec!["m2".to_owned(), "m1".to_owned()],
            next_page_token: Some("next".to_owned()),
        })
    );
    assert_eq!(
        message_list_response(200, br#"{"resultSizeEstimate": 0}"#),
        Ok(MessageList {
            ids: Vec::new(),
            next_page_token: None,
        })
    );
    assert_eq!(
        message_list_response(200, br#"{"messages": [{"id": "a-b"}]}"#),
        Err(ApiError::Unreadable { status: 200 })
    );
}

#[test]
fn message_metadata_answer() {
    let body = r#"{
      "id": "19a1b2c3d4e5f607",
      "threadId": "19a1b2c3d4e5f607",
      "labelIds": ["UNREAD", "IMPORTANT", "CATEGORY_UPDATES", "INBOX"],
      "snippet": "",
      "payload": {
        "partId": "", "mimeType": "text/plain", "filename": "",
        "headers": [
          {"name": "Date", "value": "Wed, 14 Oct 2026 10:19:03 +0900"},
          {"name": "SUBJECT", "value": " =?UTF-8?Q?AuthCode:_482913?= "},
          {"name": "Subject", "value": "second"}
        ]
      },
      "sizeEstimate": 3051,
      "historyId": "9876600",
      "internalDate": "1791940743123"
    }"#;
    assert_eq!(
        metadata(body),
        Ok(MessageMetadata {
            id: "19a1b2c3d4e5f607".to_owned(),
            label_ids: ["UNREAD", "IMPORTANT", "CATEGORY_UPDATES", "INBOX"]
                .map(str::to_owned)
                .to_vec(),
            internal_date: Some(UNIX_EPOCH + Duration::from_millis(1_791_940_743_123)),
            subject: Some(" =?UTF-8?Q?AuthCode:_482913?= ".to_owned()),
        })
    );
}

#[test]
fn sparse_message_metadata() {
    let sparse = || MessageMetadata {
        id: "m".to_owned(),
        label_ids: Vec::new(),
        internal_date: None,
        subject: None,
    };
    for body in [
        r#"{"id": "m"}"#,
        r#"{"id": "m", "payload": {}}"#,
        r#"{"id": "m", "payload": {"headers": [{"name": "From", "value": "x"}]}}"#,
    ] {
        assert_eq!(metadata(body), Ok(sparse()), "{body}");
    }
}

#[test]
fn unreadable_message_metadata() {
    for body in [
        r#"{"labelIds": []}"#,
        r#"{"id": ""}"#,
        r#"{"id": "m/trash"}"#,
        r#"{"id": "m", "internalDate": ""}"#,
        r#"{"id": "m", "internalDate": "-5"}"#,
        r#"{"id": "m", "internalDate": "+5"}"#,
        r#"{"id": "m", "internalDate": "12x"}"#,
        r#"{"id": "m", "internalDate": "99999999999999999999"}"#,
        r#"{"id": "m", "internalDate": 1791940743000}"#,
    ] {
        assert_eq!(
            metadata(body),
            Err(ApiError::Unreadable { status: 200 }),
            "{body}"
        );
    }
}

#[test]
fn a_success_is_no_error() {
    assert_eq!(trash_response(200, br#"{"id": "m"}"#), Ok(()));
    assert_eq!(trash_response(204, b""), Ok(()));
}

#[test]
fn status_classes() {
    let unauthorized = br#"{"error": {"code": 401, "message": "Request had invalid authentication credentials.", "status": "UNAUTHENTICATED"}}"#;
    assert_eq!(
        trash_response(401, unauthorized),
        Err(ApiError::Unauthorized)
    );
    assert_eq!(
        trash_response(
            429,
            br#"{"error": {"code": 429, "message": "Too many requests"}}"#
        ),
        Err(ApiError::RateLimited {
            description: "Too many requests".to_owned()
        })
    );
    let not_found = br#"{"error": {"code": 404, "message": "Requested entity was not found.", "status": "NOT_FOUND"}}"#;
    assert_eq!(
        trash_response(404, not_found),
        Err(ApiError::Failed {
            status: 404,
            description: "Requested entity was not found.".to_owned()
        })
    );
    assert_eq!(
        trash_response(503, b"<html>"),
        Err(ApiError::Failed {
            status: 503,
            description: String::new()
        })
    );
    assert_eq!(
        trash_response(
            400,
            br#"{"error": {"code": 400, "status": "INVALID_ARGUMENT"}}"#
        ),
        Err(ApiError::Failed {
            status: 400,
            description: String::new()
        })
    );
}

#[test]
fn every_parser_reads_the_error() {
    let body = br#"{"error": {"code": 500, "message": "Backend Error"}}"#;
    let failed = || ApiError::Failed {
        status: 500,
        description: "Backend Error".to_owned(),
    };
    assert_eq!(profile_response(500, body), Err(failed()));
    assert_eq!(history_response(500, body), Err(failed()));
    assert_eq!(message_list_response(500, body), Err(failed()));
    assert_eq!(message_metadata_response(500, body), Err(failed()));
    assert_eq!(trash_response(500, body), Err(failed()));
}

#[test]
fn forbidden_reasons() {
    let rate_limited = |description: &str| ApiError::RateLimited {
        description: description.to_owned(),
    };
    for (body, expected) in [
        (
            r#"{"error": {"code": 403, "message": "Rate Limit Exceeded", "errors": [{"domain": "usageLimits", "reason": "rateLimitExceeded"}], "status": "PERMISSION_DENIED"}}"#,
            rate_limited("Rate Limit Exceeded"),
        ),
        (
            r#"{"error": {"errors": [{"reason": "userRateLimitExceeded"}]}}"#,
            rate_limited(""),
        ),
        (
            r#"{"error": {"code": 403, "message": "Insufficient Permission", "errors": [{"domain": "global", "reason": "insufficientPermissions"}], "status": "PERMISSION_DENIED"}}"#,
            refused("insufficientPermissions", "Insufficient Permission"),
        ),
        (
            r#"{"error": {"code": 403, "status": "PERMISSION_DENIED", "details": [{"@type": "type.googleapis.com/google.rpc.ErrorInfo", "reason": "ACCESS_TOKEN_SCOPE_INSUFFICIENT"}]}}"#,
            refused("ACCESS_TOKEN_SCOPE_INSUFFICIENT", ""),
        ),
        (
            r#"{"error": {"code": 403, "status": "PERMISSION_DENIED", "details": [{"reason": "SERVICE_DISABLED"}], "errors": [{"reason": "accessNotConfigured"}]}}"#,
            refused("accessNotConfigured", ""),
        ),
        (
            r#"{"error": {"code": 403, "status": "PERMISSION_DENIED", "details": [{"@type": "type.googleapis.com/google.rpc.Help"}]}}"#,
            refused("PERMISSION_DENIED", ""),
        ),
        (
            r#"{"error": {"errors": [{"reason": ""}], "status": "PERMISSION_DENIED"}}"#,
            refused("PERMISSION_DENIED", ""),
        ),
        ("", refused("", "")),
        ("not json", refused("", "")),
    ] {
        assert_eq!(
            trash_response(403, body.as_bytes()),
            Err(expected),
            "{body}"
        );
    }
}

#[test]
fn imf_fixdates() {
    assert_eq!(
        http_date("Fri, 11 Dec 2026 11:11:17 GMT"),
        Some(eleven_past_eleven())
    );
    assert_eq!(http_date("Thu, 01 Jan 1970 00:00:00 GMT"), Some(UNIX_EPOCH));
}

#[test]
fn other_date_forms_are_not_read() {
    for value in [
        "",
        "Fri, 11 Dec 2026 11:11:17 +0000",
        "Fri, 11 Dec 2026 20:11:17 +0900",
        "Fri, 11 Dec 2026 11:11:17 UT",
        "Fri, 11 Dec 2026 11:11 GMT",
        "11 Dec 2026 11:11:17 GMT",
        "Fri,  1 Dec 2026 11:11:17 GMT",
        "fri, 11 dec 2026 11:11:17 GMT",
        "Thu, 11 Dec 2026 11:11:17 GMT",
        "Friday, 11-Dec-26 11:11:17 GMT",
        "Fri Dec 11 11:11:17 2026",
        " Fri, 11 Dec 2026 11:11:17 GMT",
        "Fri, 11 Dec 2026 11:11:17 GMT ",
        "Fri, 11 Dec 2026 11:11:17 GMT (UTC)",
        "Fri, 11 Dec 2026 11:11:60 GMT",
    ] {
        assert_eq!(http_date(value), None, "{value:?}");
    }
}
