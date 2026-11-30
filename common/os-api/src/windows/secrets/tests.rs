use std::process;

use super::*;

#[test]
#[ignore = "needs Credential Manager, which does not work in an SSH session"]
fn a_secret_is_kept_until_it_is_deleted() {
    let store = SecretStore::new(&format!("fvm-os-api-test-{}", process::id()));
    let kept = |store: &SecretStore| {
        let mut kept: Vec<_> = store
            .load_all()
            .unwrap()
            .into_iter()
            .map(|(name, secret)| (name, secret.unwrap()))
            .collect();
        kept.sort();
        kept
    };
    assert_eq!(kept(&store), []);

    store.save("0000000001", b"first").unwrap();
    store.save("0000000002", b"other").unwrap();
    store.save("0000000001", b"second").unwrap();
    assert_eq!(
        kept(&store),
        [
            ("0000000001".to_owned(), b"second".to_vec()),
            ("0000000002".to_owned(), b"other".to_vec()),
        ]
    );

    store.delete("0000000001").unwrap();
    assert_eq!(kept(&store), [("0000000002".to_owned(), b"other".to_vec())]);
    store.delete("0000000001").unwrap();
    store.delete("0000000002").unwrap();
    assert_eq!(kept(&store), []);
}
