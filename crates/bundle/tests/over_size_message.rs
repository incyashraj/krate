use krate_bundle::{BundleError, HUB_LIMITS, LOCAL_LIMITS};

#[test]
fn an_over_size_app_says_what_to_do_in_mb() {
    // A computer refuses an app over its 2 GB limit: say what to do, in MB.
    let err = BundleError::TooLarge {
        size: 3 * 1024 * 1024 * 1024,
        limit: LOCAL_LIMITS.bundle_bytes,
    };
    assert_eq!(
        err.user_message().as_deref(),
        Some("This app is 3072 MB; this version of Krate opens apps up to 2048 MB. Update Krate to open it.")
    );

    // The hub and `open_bytes` refuse at the smaller 256 MB limit. Updating
    // will not help there, so the existing desktop advice stays (no message here).
    let hub_refusal = BundleError::TooLarge {
        size: 398_062_976,
        limit: HUB_LIMITS.bundle_bytes,
    };
    assert_eq!(hub_refusal.user_message(), None);
}
