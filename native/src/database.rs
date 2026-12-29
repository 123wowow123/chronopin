//! Bound checkout time and report aggregate latencies without request data.
use deadpool_postgres::{Manager, Object, Pool, PoolError, Runtime, TimeoutType};
use std::{
    env,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

type Error = Box<dyn std::error::Error>;

fn setting(key: &str, default: usize, min: usize, max: usize) -> Result<usize, Error> {
    match env::var(key) {
        Ok(value) => value
            .parse()
            .ok()
            .filter(|n| (min..=max).contains(n))
            .ok_or_else(|| format!("{key} must be an integer between {min} and {max}").into()),
        Err(env::VarError::NotPresent) => Ok(default),
        Err(e) => Err(e.into()),
    }
}

#[derive(Clone)]
pub struct Database {
    pool: Pool,
    stats: Option<Arc<Mutex<Stats>>>,
}

impl From<Pool> for Database {
    fn from(pool: Pool) -> Self {
        Self { pool, stats: None }
    }
}

fn build(config: tokio_postgres::Config, size: usize, wait_ms: u64) -> Result<Pool, Error> {
    Ok(Pool::builder(Manager::new(config, tokio_postgres::NoTls))
        .runtime(Runtime::Tokio1)
        .max_size(size)
        .wait_timeout(Some(Duration::from_millis(wait_ms)))
        .create_timeout(Some(Duration::from_secs(4)))
        .build()?)
}

impl Database {
    pub fn configured() -> Result<Self, Error> {
        let mut config: tokio_postgres::Config = env::var("DATABASE_URL")?.parse()?;
        config.options("-c timezone=UTC -c jit=off -c statement_timeout=10000");
        config.connect_timeout(Duration::from_secs(3));

        let size = setting("CHRONOPIN_POOL_SIZE", 24, 1, 512)?;
        let wait_ms = setting("CHRONOPIN_POOL_WAIT_MS", 2000, 1, 60000)? as u64;
        let interval = setting("CHRONOPIN_POOL_METRICS_SECS", 30, 0, 3600)?;
        let pool = build(config, size, wait_ms)?;
        let stats = (interval > 0)
            .then(|| Stats::start_reporting(&pool, Duration::from_secs(interval as u64)));
        Ok(Self { pool, stats })
    }

    pub async fn get(&self) -> Result<Object, PoolError> {
        let Some(stats) = &self.stats else {
            return self.pool.get().await;
        };
        let start = Instant::now();
        let result = self.pool.get().await;
        let elapsed = start.elapsed().as_micros() as u64;
        let mut s = stats.lock().unwrap_or_else(|e| e.into_inner());
        s.total += 1;
        match &result {
            Ok(c) if Object::metrics(c).recycle_count == 0 => s.created += 1,
            Ok(_) => s.record_reuse(elapsed),
            Err(PoolError::Timeout(TimeoutType::Wait)) => s.timeouts += 1,
            Err(_) => s.errors += 1,
        }
        result
    }
}

const BUCKETS: usize = 32;

// Count only reused connections here. This includes queueing and the driver's
// fast recycle check but excludes new TCP connections and execution of SQL.
#[derive(Default)]
struct Stats {
    total: u64,
    created: u64,
    timeouts: u64,
    errors: u64,
    reused: u64,
    micros: u64,
    max_us: u64,
    buckets: [u64; BUCKETS],
}

impl Stats {
    fn start_reporting(pool: &Pool, interval: Duration) -> Arc<Mutex<Self>> {
        let stats = Arc::new(Mutex::new(Self::default()));
        let shared = Arc::clone(&stats);
        // The reporter must not keep the application pool alive.
        let pool = pool.weak();
        tokio::spawn(async move {
            loop {
                tokio::time::sleep(interval).await;
                let Some(pool) = pool.upgrade() else { break };
                let snapshot =
                    std::mem::take(&mut *shared.lock().unwrap_or_else(|e| e.into_inner()));
                if snapshot.total > 0 {
                    snapshot.report(&pool, interval);
                }
            }
        });
        stats
    }

    fn report(&self, pool: &Pool, interval: Duration) {
        let status = pool.status();
        let event = serde_json::json!({
            "event": "db_pool",
            "interval_s": interval.as_secs(),
            "capacity": status.max_size,
            "size": status.size,
            "available": status.available,
            "waiting": status.waiting,
            "checkouts": self.total,
            "created": self.created,
            "wait_timeouts": self.timeouts,
            "other_errors": self.errors,
            "reused": self.reused,
            "reuse_wait_us": self.micros,
            "reuse_wait_p95_upper_us": self.p95_upper(),
            "reuse_wait_max_us": self.max_us,
        });
        eprintln!("{event}");
    }

    fn record_reuse(&mut self, us: u64) {
        self.micros += us;
        self.max_us = self.max_us.max(us);
        self.reused += 1;
        let bucket = (u64::BITS - us.saturating_sub(1).leading_zeros()) as usize;
        self.buckets[bucket.min(BUCKETS - 1)] += 1;
    }

    fn p95_upper(&self) -> Option<u64> {
        if self.reused == 0 {
            return None;
        }
        let rank = (95 * self.reused).div_ceil(100);
        let mut count = 0;
        for (i, n) in self.buckets.iter().enumerate() {
            count += n;
            if count >= rank {
                return Some(if i == BUCKETS - 1 {
                    self.max_us
                } else {
                    (1u64 << i).min(self.max_us)
                });
            }
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn bounds_reuse_latency() {
        let mut s = Stats::default();
        assert_eq!(s.p95_upper(), None);
        for _ in 0..18 {
            s.record_reuse(0)
        }
        s.record_reuse(5);
        s.record_reuse(1024);
        assert_eq!(s.p95_upper(), Some(8));
        assert_eq!(s.micros, 1029);
        assert_eq!(s.max_us, 1024);
    }

    #[test]
    fn last_bucket_covers_the_entire_tail() {
        let mut stats = Stats::default();
        stats.record_reuse(1 << (BUCKETS - 2));
        stats.record_reuse(1 << BUCKETS);
        assert_eq!(stats.buckets[BUCKETS - 2], 1);
        assert_eq!(stats.buckets[BUCKETS - 1], 1);
        assert_eq!(stats.p95_upper(), Some(1 << BUCKETS));
    }

    #[tokio::test]
    #[ignore = "requires private PostGIS network"]
    async fn pool_saturation_cycle() {
        let url = env::var("DATABASE_URL").unwrap();
        assert_eq!(
            url::Url::parse(&url).unwrap().host_str(),
            Some("cp-rust-test-db")
        );
        let mut db = Database::from(build(url.parse().unwrap(), 1, 50).unwrap());
        let stats = Arc::new(Mutex::new(Stats::default()));
        db.stats = Some(stats.clone());
        let c = db.get().await.unwrap();
        assert!(matches!(
            db.get().await,
            Err(PoolError::Timeout(TimeoutType::Wait))
        ));
        drop(c);
        db.get()
            .await
            .unwrap()
            .simple_query("SELECT 1")
            .await
            .unwrap();
        let s = stats.lock().unwrap();
        assert_eq!(
            (s.total, s.created, s.timeouts, s.errors, s.reused),
            (3, 1, 1, 0, 1)
        );
    }
}
