/// Latency metrics collected during upstream request forwarding.
pub struct ProxyMetrics {
    /// Time to establish TCP + TLS connection to upstream (ms).
    pub upstream_connect_ms: u64,
}

impl Default for ProxyMetrics {
    fn default() -> Self {
        Self {
            upstream_connect_ms: 0,
        }
    }
}
