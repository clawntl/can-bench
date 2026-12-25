//! Downloads of adapter firmware. The app's own updates are tidy-update's.

use std::sync::OnceLock;

/// HTTP client for GitHub. Uses the operating system's certificate store, so it also works behind
/// company proxies that inspect HTTPS with their own certificate.
pub fn http() -> ureq::Agent {
    static AGENT: OnceLock<ureq::Agent> = OnceLock::new();
    AGENT
        .get_or_init(|| {
            let tls = ureq::tls::TlsConfig::builder().root_certs(ureq::tls::RootCerts::PlatformVerifier).build();
            ureq::Agent::config_builder()
                .tls_config(tls)
                .user_agent(concat!("can-bench/", env!("CARGO_PKG_VERSION")))
                .timeout_connect(Some(std::time::Duration::from_secs(15)))
                .build()
                .new_agent()
        })
        .clone()
}
