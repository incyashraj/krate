use krate_bundle::BundleError;

#[test]
fn an_over_size_app_says_what_to_do_in_mb() {
    // The Veloren case from the issue: 398062976 bytes, against a 256 MB limit.
    let err = BundleError::TooLarge {
        size: 398_062_976,
        limit: 268_435_456,
    };
    assert_eq!(
        err.user_message().as_deref(),
        Some("This app is 380 MB; this version of Krate opens apps up to 256 MB. Update Krate to open it.")
    );
}
