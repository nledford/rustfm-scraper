# Local patch for `jose-jwk` 0.1.2

`jose-jwk` 0.1.2 enables its optional `rsa` dependency (`rsa 0.9`) through the default `crypto` feature. `rsa < 0.10` is affected by CVE-2023-49092 (Marvin Attack timing side channel) and has no patched 0.9 release.

`rustfm-scraper` uses ATProto OAuth with ES256/P-256 DPoP keys, not RSA. This vendored copy changes `crypto` to enable only `p256` and `p384`, removes the `rsa` dependency, and keeps a disabled `rsa` feature name for source-level cfg compatibility. Revisit and remove this patch when `jose-jwk` releases with `rsa >= 0.10` or drops the RSA default feature.
