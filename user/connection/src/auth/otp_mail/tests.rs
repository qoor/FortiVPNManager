use std::time::{Duration, UNIX_EPOCH};

use super::*;

const VERIFICATION_CODE: &str = "\u{C778}\u{C99D}\u{CF54}\u{B4DC}";

/// 2026-10-14 01:18:55 UTC.
fn earliest() -> SystemTime {
    UNIX_EPOCH + Duration::from_secs(1_791_940_735)
}

fn at(milliseconds_after_earliest: i64) -> SystemTime {
    let offset = Duration::from_millis(milliseconds_after_earliest.unsigned_abs());
    if milliseconds_after_earliest >= 0 {
        earliest() + offset
    } else {
        earliest() - offset
    }
}

fn mail(
    id: &str,
    milliseconds_after_earliest: Option<i64>,
    subject: Option<&str>,
    labels: &[&str],
) -> MessageMetadata {
    MessageMetadata {
        id: id.to_owned(),
        label_ids: labels.iter().map(|label| (*label).to_owned()).collect(),
        internal_date: milliseconds_after_earliest.map(at),
        subject: subject.map(str::to_owned),
    }
}

fn fresh(id: &str) -> MessageMetadata {
    mail(
        id,
        Some(3_200),
        Some("AuthCode: 482913"),
        &["UNREAD", "INBOX"],
    )
}

fn selected_code(messages: &[MessageMetadata]) -> Option<String> {
    select(messages, earliest()).map(|selection| selection.code.expose().to_owned())
}

#[test]
fn code_is_extracted() {
    for (subject, code) in [
        ("AuthCode: 123456", "123456"),
        ("AuthCode:123456", "123456"),
        ("AuthCode:   12345678", "12345678"),
        ("AuthCode:\t1234567 (valid for 60 seconds)", "1234567"),
        ("AuthCode:\u{00A0}654321", "654321"),
        ("Fwd: AuthCode: 654321", "654321"),
        (
            "[SPAM] \u{C778}\u{C99D}\u{CF54}\u{B4DC} AuthCode: 000001.",
            "000001",
        ),
        ("AuthCode: abc / AuthCode: 111222", "111222"),
    ] {
        assert_eq!(code_in_subject(subject), Some(code), "{subject:?}");
    }
}

#[test]
fn non_matching_subjects() {
    for subject in [
        "AuthCode: 12345",
        "AuthCode: 123456789",
        "authcode: 123456",
        "AuthCode 123456",
        "AuthCode: \u{FF11}\u{FF12}\u{FF13}\u{FF14}\u{FF15}\u{FF16}",
        "AuthCode: 12 3456",
        "Your code is 123456",
        "",
    ] {
        assert_eq!(code_in_subject(subject), None, "{subject:?}");
    }
}

#[test]
fn selects_a_fresh_message() {
    let messages = [fresh("19a01")];
    assert_eq!(
        select(&messages, earliest()),
        Some(Selection {
            code: Secret::new("482913".to_owned()),
            arrived_at: at(3_200),
        })
    );
    assert_eq!(candidates(&messages), ["19a01"]);
}

#[test]
fn the_earliest_time_counts() {
    for (milliseconds, included) in [
        (-6_000, false),
        (-1, false),
        (0, true),
        (1, true),
        (45_000, true),
    ] {
        let message = mail(
            "m",
            Some(milliseconds),
            Some("AuthCode: 482913"),
            &["INBOX"],
        );
        assert_eq!(
            select(&[message], earliest()).is_some(),
            included,
            "{milliseconds}"
        );
    }
}

#[test]
fn the_newest_arrival_wins_and_every_candidate_is_listed() {
    let inbox = &["UNREAD", "INBOX"];
    let messages = [
        mail("19a05", Some(2_000), Some("AuthCode: 222222"), inbox),
        mail("19a03", Some(6_000), Some("AuthCode: 333333"), inbox),
        mail("19a09", Some(-60_000), Some("AuthCode: 999999"), inbox),
        mail("19a07", Some(3_200), Some("Lunch on Friday?"), inbox),
        mail("19a08", Some(3_200), None, inbox),
    ];
    assert_eq!(
        select(&messages, earliest()),
        Some(Selection {
            code: Secret::new("333333".to_owned()),
            arrived_at: at(6_000),
        })
    );
    assert_eq!(candidates(&messages), ["19a09", "19a05", "19a03"]);
}

#[test]
fn the_same_instant_prefers_the_later_id() {
    let messages = [
        mail("19aff", Some(4_000), Some("AuthCode: 111111"), &["INBOX"]),
        mail("19a100", Some(4_000), Some("AuthCode: 222222"), &["INBOX"]),
        mail("19afe", Some(4_000), Some("AuthCode: 333333"), &["INBOX"]),
    ];
    assert_eq!(selected_code(&messages).as_deref(), Some("222222"));
    assert_eq!(candidates(&messages), ["19afe", "19aff", "19a100"]);
}

#[test]
fn excluded_labels() {
    for labels in [&["SPAM"][..], &["TRASH", "INBOX"], &["DRAFT"]] {
        let excluded = || mail("m", Some(3_200), Some("AuthCode: 482913"), labels);
        assert_eq!(select(&[excluded()], earliest()), None, "{labels:?}");
        let messages = [
            excluded(),
            mail("n", Some(3_200), Some("AuthCode: 654321"), &["INBOX"]),
        ];
        assert_eq!(
            selected_code(&messages).as_deref(),
            Some("654321"),
            "{labels:?}"
        );
        assert_eq!(candidates(&messages), ["n"], "{labels:?}");
    }
}

#[test]
fn a_message_without_labels_counts() {
    let messages = [mail("m", Some(3_200), Some("AuthCode: 482913"), &[])];
    assert_eq!(selected_code(&messages).as_deref(), Some("482913"));
    assert_eq!(candidates(&messages), ["m"]);
}

#[test]
fn a_message_without_an_arrival_time_is_a_candidate_but_never_selected() {
    let undated = || mail("m", None, Some("AuthCode: 111111"), &["INBOX"]);
    assert_eq!(select(&[undated()], earliest()), None);
    let messages = [fresh("n"), undated()];
    assert_eq!(selected_code(&messages).as_deref(), Some("482913"));
    assert_eq!(candidates(&messages), ["m", "n"]);
}

#[test]
fn only_stale_or_unrelated_messages_yield_none() {
    assert_eq!(select(&[], earliest()), None);
    assert_eq!(candidates(&[]), Vec::<String>::new());
    let stale = [mail(
        "m",
        Some(-30_000),
        Some("AuthCode: 482913"),
        &["INBOX"],
    )];
    assert_eq!(select(&stale, earliest()), None);
    assert_eq!(candidates(&stale), ["m"]);
    for subject in [None, Some("AuthCode: 12345"), Some("Your code is 123456")] {
        let messages = [mail("m", Some(3_200), subject, &["INBOX"])];
        assert_eq!(select(&messages, earliest()), None, "{subject:?}");
        assert_eq!(candidates(&messages), Vec::<String>::new(), "{subject:?}");
    }
}

#[test]
fn subjects_are_decoded_before_the_code_is_read() {
    for subject in [
        "=?UTF-8?B?7J247Kad7L2U65OcIEF1dGhDb2RlOiA0ODI5MTM=?=",
        "=?UTF-8?Q?AuthCode:_482913?=",
        " =?UTF-8?Q?AuthCode:_482913?= ",
        "=?UTF-8?Q?=EC=9D=B8=EC=A6=9D?= AuthCode: 482913",
        "=?EUC-KR?B?wM7B9cTateUgQXV0aENvZGU6IDQ4MjkxMw==?=",
        "\u{C778}\u{C99D}\u{CF54}\u{B4DC} AuthCode: 482913",
        "[External] AuthCode: 482913 (valid 60 s)",
    ] {
        let messages = [mail("m", Some(3_200), Some(subject), &["INBOX"])];
        assert_eq!(
            selected_code(&messages).as_deref(),
            Some("482913"),
            "{subject}"
        );
        assert_eq!(candidates(&messages), ["m"], "{subject}");
        assert!(has_fresh_code(&messages, earliest()), "{subject}");
    }
}

#[test]
fn the_spam_check_ignores_labels_but_not_the_time() {
    let spam = &["SPAM"];
    for (message, fresh) in [
        (mail("s", Some(3_200), Some("AuthCode: 482913"), spam), true),
        (mail("s", Some(0), Some("AuthCode: 482913"), spam), true),
        (mail("s", Some(-1), Some("AuthCode: 482913"), spam), false),
        (mail("s", None, Some("AuthCode: 482913"), spam), false),
        (mail("s", Some(3_200), Some("Hi"), spam), false),
        (mail("s", Some(3_200), None, spam), false),
    ] {
        assert_eq!(
            has_fresh_code(std::slice::from_ref(&message), earliest()),
            fresh,
            "{message:?}"
        );
    }
    assert!(!has_fresh_code(&[], earliest()));
}

#[test]
fn subjects_are_trimmed() {
    assert_eq!(decoded_subject("  AuthCode: 123456\t"), "AuthCode: 123456");
    assert_eq!(
        decoded_subject("\u{3000}=?UTF-8?Q?AuthCode:_1?=\u{A0}"),
        "AuthCode: 1"
    );
}

#[test]
fn encoded_words_are_decoded() {
    let cases = [
        (
            "=?UTF-8?B?7J247Kad7L2U65OcIEF1dGhDb2RlOiA0ODI5MTM=?=",
            format!("{VERIFICATION_CODE} AuthCode: 482913"),
        ),
        (
            "=?utf-8?b?7J247Kad7L2U65OcIEF1dGhDb2RlOiA0ODI5MTM?=",
            format!("{VERIFICATION_CODE} AuthCode: 482913"),
        ),
        ("=?UTF-8?Q?AuthCode:_123456?=", "AuthCode: 123456".into()),
        (
            "=?UTF-8?Q?=EC=9D=B8=EC=A6=9D_AuthCode:_123456?=",
            "\u{C778}\u{C99D} AuthCode: 123456".into(),
        ),
        ("=?utf-8?q?=ec=9d=b8?=", "\u{C778}".into()),
        (
            "=?EUC-KR?B?wM7B9cTateUgQXV0aENvZGU6IDQ4MjkxMw==?=",
            format!("{VERIFICATION_CODE} AuthCode: 482913"),
        ),
        (
            "=?euc-kr?B?wM7B9cTateUgQXV0aENvZGU6IDQ4MjkxMw==?=",
            format!("{VERIFICATION_CODE} AuthCode: 482913"),
        ),
        (
            "=?ks_c_5601-1987?B?wM7B9cTateUgQXV0aENvZGU6IDQ4MjkxMw==?=",
            format!("{VERIFICATION_CODE} AuthCode: 482913"),
        ),
        (
            "=?CP949?B?wM7B9cTateUgQXV0aENvZGU6IDQ4MjkxMw==?=",
            format!("{VERIFICATION_CODE} AuthCode: 482913"),
        ),
        (
            "=?ISO-8859-1?Q?caf=E9?= AuthCode: 1",
            "caf\u{E9} AuthCode: 1".into(),
        ),
        ("=?UTF-8*ko?B?7J247Kad?=", "\u{C778}\u{C99D}".into()),
        (
            "=?UTF-8?Q?AuthCode:?= =?UTF-8?Q?_123456?=",
            "AuthCode: 123456".into(),
        ),
        (
            "=?UTF-8?Q?Auth?=\r\n =?UTF-8?Q?Code:_1?=",
            "AuthCode: 1".into(),
        ),
        (
            "=?UTF-8?B?7J247A==?= =?UTF-8?B?pp0=?=",
            "\u{C778}\u{C99D}".into(),
        ),
        (
            "=?EUC-KR?B?wM4=?= =?UTF-8?B?7Kad?=",
            "\u{C778}\u{C99D}".into(),
        ),
        ("=?UTF-8?Q?AuthCode:?= 123456", "AuthCode: 123456".into()),
        (
            "Re: =?UTF-8?B?7J247Kad?= AuthCode: 1",
            "Re: \u{C778}\u{C99D} AuthCode: 1".into(),
        ),
        ("AuthCode:=?UTF-8?Q?_777888?=", "AuthCode: 777888".into()),
        ("=?UTF-8?Q??=", String::new()),
    ];
    for (encoded, decoded) in cases {
        assert_eq!(decoded_subject(encoded), decoded, "{encoded:?}");
    }
}

#[test]
fn malformed_words_stay_as_written() {
    for text in [
        "AuthCode: 123456",
        "100% =? sure",
        "=?UTF-8?B?7J247Kad",
        "=?x-unknown-charset?B?QUJD?=",
        "=?UTF-8?X?QUJD?=",
        "=?UTF-8?Q?bad=ZZ?=",
        "=?UTF-8?Q?a=E?=",
        "=?UTF-8?B?Q?=",
        "=?UTF-8?B?QUJD=====?=",
        "=?UTF-8?B?/w==?=",
        "=?UTF-8?Q?has space?=",
        "=??B?QUJD?=",
        "=?ISO-2022-KR?B?QUJD?=",
    ] {
        assert_eq!(decoded_subject(text), text, "{text:?}");
    }
}

#[test]
fn known_charsets() {
    for charset in [
        "UTF-8",
        "utf-8",
        "utf8",
        "EUC-KR",
        "euc-kr",
        "ISO-8859-1",
        "us-ascii",
        "ks_c_5601-1987",
        "CP949",
        "windows-1252",
        "UTF-8*ko",
    ] {
        assert!(encoding(charset.as_bytes()).is_some(), "{charset}");
    }
    assert_eq!(encoding(b"UTF-8"), Some(encoding_rs::UTF_8));
    assert_eq!(encoding(b"cp949"), Some(encoding_rs::EUC_KR));
    assert_eq!(encoding(b"x-no-such-charset"), None);
}
