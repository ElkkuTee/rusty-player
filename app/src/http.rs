/// One way to the internet for the whole app. Android has no OpenSSL to share, so it brings its own TLS and certificates.
pub fn client() -> reqwest::Client {
    let builder = reqwest::Client::builder().user_agent("Rusty Player");
    #[cfg(target_os = "android")]
    let builder = builder.tls_backend_preconfigured(tls());
    builder.build().expect("http client")
}

#[cfg(target_os = "android")]
#[expect(deprecated, reason = "ring builds for every phone without a C toolchain of its own")]
pub fn provider() -> rustls::crypto::CryptoProvider {
    rustls::crypto::ring::default_provider()
}

#[cfg(target_os = "android")]
fn tls() -> rustls::ClientConfig {
    let roots = rustls::RootCertStore::from_iter(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());
    rustls::ClientConfig::builder_with_provider(provider().into())
        .with_safe_default_protocol_versions()
        .expect("tls versions")
        .with_root_certificates(roots)
        .with_no_client_auth()
}
