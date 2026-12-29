# APNIC allocation refresh

The initial `native/src/data/china_ranges.json` snapshot comes from the site's 2026-10-30 APNIC delegation data. It has 4,117 merged IPv4 ranges and 2,013 IPv6 ranges. No request requires a network lookup. A network allocation indicates the delegated network, not a visitor's nationality.

Given a reviewed copy of [APNIC's latest delegated file](https://ftp.apnic.net/stats/apnic/delegated-apnic-latest), run the Rust command from the checkout with a new output path.

```sh
native/target/release/jobs data:china-ranges --file .scrape/delegated-apnic-latest --out .scrape/china_ranges.json
```

The command selects apnic CN allocations, merges overlaps and adjacent ranges, and emits inclusive numeric pairs. IPv6 uses the top 64 bits. Prefixes longer than /64 are rejected to avoid admitting a wider range. Review the output, replace the checked-in JSON with the reviewed table and rebuild the server. The command has no network or database dependency.

The Rust middleware runs before homepage caching. For matching public GET requests the process admits 60 distinct client IPs per fixed minute. Repeats from already admitted IPs continue. Further addresses receive HTTP 429 and Retry-After until the window resets. Admins, eligible paid users, account and payment endpoints, authentication, static assets and recognized crawler page visits are exempt. The resolver uses the connection address unless the proxy hop is explicitly listed in `CHRONOPIN_TRUSTED_PROXIES`. Supply a comma-separated list of trusted IPs and restart to change it.

Run `cargo test --bin jobs china_ranges` and `cargo test --bin chronopin region_limit` in `native`. These tests cover APNIC conversion, mapped IPv4, IPv6, request classes, minute rollover and retry headers. This middleware covers the shared regional budget. The separate legacy crawler load-shedding and global per-client budgets are outside this module.
