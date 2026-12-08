use super::*;

const FULL_FILE: &str = r#"{
  "loginItemRegistered": true,
  "lastNotifiedUpdateVersion": "26.3.0",
  "updateTargetVersion": "26.2.0",
  "connectedBeforeUpdate": true
}"#;

fn full_state() -> AppStateFile {
    AppStateFile {
        state: AppState {
            last_notified_version: Some("26.3.0".to_owned()),
            install_target_version: Some("26.2.0".to_owned()),
            connected_before_update: true,
        },
        login_item_registered: true,
    }
}

#[test]
fn one_wrong_value_is_dropped_alone() {
    let read = |key: &str, value: &str| {
        let mut file: Value = serde_json::from_str(FULL_FILE).unwrap();
        file[key] = serde_json::from_str(value).unwrap();
        parse(&serde_json::to_vec(&file).unwrap())
    };
    for value in [r#""soon""#, r#""026.3.0""#, "7", "null", r#"{"major":26}"#] {
        let mut expected = full_state();
        expected.state.last_notified_version = None;
        assert_eq!(read(LAST_NOTIFIED_VERSION, value), expected, "{value}");

        let mut expected = full_state();
        expected.state.install_target_version = None;
        assert_eq!(read(INSTALL_TARGET_VERSION, value), expected, "{value}");
    }
    for value in [r#""yes""#, "1", "null", "[]"] {
        let mut expected = full_state();
        expected.state.connected_before_update = false;
        assert_eq!(read(CONNECTED_BEFORE_UPDATE, value), expected, "{value}");

        let mut expected = full_state();
        expected.login_item_registered = false;
        assert_eq!(read(LOGIN_ITEM_REGISTERED, value), expected, "{value}");
    }
}

#[test]
fn applying_one_value_keeps_the_rest() {
    let written = |value: AppStateValue| {
        let mut file = full_state();
        apply(&mut file, value);
        parse(&to_bytes(&file))
    };

    let mut expected = full_state();
    expected.state.last_notified_version = Some("26.4.0".to_owned());
    assert_eq!(
        written(AppStateValue::LastNotifiedVersion(Some(
            "26.4.0".to_owned()
        ))),
        expected
    );

    let mut expected = full_state();
    expected.state.install_target_version = None;
    assert_eq!(written(AppStateValue::InstallTargetVersion(None)), expected);

    let mut expected = full_state();
    expected.state.connected_before_update = false;
    assert_eq!(
        written(AppStateValue::ConnectedBeforeUpdate(false)),
        expected
    );
}
