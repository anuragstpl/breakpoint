//! What a task costs: tokens from each reply, priced per model where the price is known.
//!
//! Prices are USD per million tokens, from the vendor's published list (Anthropic, November 2026).
//! Unknown models still show their token count, so the user can see what a task used.

use serde::Serialize;

/// Token counts of one reply, as the provider reports them.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Usage {
    /// Prompt tokens read at the full price (not from the cache).
    pub input: u64,
    /// Prompt tokens written to the cache (Anthropic bills these a little above input).
    pub cache_write: u64,
    /// Prompt tokens read from the cache.
    pub cache_read: u64,
    pub output: u64,
    /// The provider's own figure in USD, when it gives one (OpenRouter).
    pub cost: Option<f64>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Price {
    pub input: f64,
    pub output: f64,
    pub cache_read: f64,
    pub cache_write: f64,
}

const fn p(input: f64, output: f64, cache_read: f64) -> Price {
    Price { input, output, cache_read, cache_write: input * 1.25 }
}

/// The price list for a provider's model, when known.
pub fn price(provider: &str, model: &str) -> Option<Price> {
    let m = model.trim().to_lowercase();
    let m = m.rsplit('/').next().unwrap_or(&m); // "anthropic/claude-sonnet-5-5" on OpenRouter
    if provider != "anthropic" && !m.starts_with("claude-") {
        return None;
    }
    Some(match m {
        x if x.starts_with("claude-fable-5-2") || x.starts_with("claude-mythos-5-2") => p(8.0, 40.0, 0.20),
        x if x.starts_with("claude-fable-5") || x.starts_with("claude-mythos-5") => p(10.0, 50.0, 1.0),
        x if x.starts_with("claude-opus-5-5") => p(4.0, 20.0, 0.20),
        x if x.starts_with("claude-opus-") => p(5.0, 25.0, 0.50),
        x if x.starts_with("claude-sonnet-5-5") => p(2.0, 10.0, 0.10),
        x if x.starts_with("claude-sonnet-5") => p(2.0, 10.0, 0.20),
        x if x.starts_with("claude-sonnet-4") => p(3.0, 15.0, 0.30),
        x if x.starts_with("claude-haiku-5-5") => p(0.10, 0.50, 0.01),
        x if x.starts_with("claude-haiku-4") => p(1.0, 5.0, 0.10),
        _ => return None,
    })
}

/// How a provider is paid for, which decides what the bar shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Billing {
    /// Pay per token: show the cost, or tokens when the price isn't known.
    Metered,
    /// Runs on this computer: free.
    Local,
    /// A subscription the user already has (ChatGPT, Google account, GitHub Models): no per-task cost.
    Plan,
}

pub fn billing(provider: &str) -> Billing {
    match provider {
        "ollama" | "lmstudio" => Billing::Local,
        "chatgpt" | "gemini-cli" | "opencode" | "github" => Billing::Plan,
        _ => Billing::Metered,
    }
}

/// A task's running total.
#[derive(Clone, Debug, Default, Serialize)]
pub struct Tally {
    pub input: u64,
    pub output: u64,
    pub cached: u64,
    pub requests: u32,
    /// USD; None when the price of some reply is unknown.
    pub usd: Option<f64>,
    pub billing: Option<Billing>,
}

impl Tally {
    pub fn new(provider: &str) -> Self {
        Tally { usd: Some(0.0), billing: Some(billing(provider)), ..Default::default() }
    }

    pub fn add(&mut self, u: &Usage, price: Option<Price>) {
        self.input += u.input + u.cache_write;
        self.cached += u.cache_read;
        self.output += u.output;
        self.requests += 1;
        let reply = u.cost.or_else(|| {
            price.map(|p| {
                (u.input as f64 * p.input + u.cache_write as f64 * p.cache_write + u.cache_read as f64 * p.cache_read + u.output as f64 * p.output)
                    / 1_000_000.0
            })
        });
        self.usd = match (self.usd, reply) {
            (Some(a), Some(b)) => Some(a + b),
            _ => None,
        };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prices_a_task() {
        let price = price("anthropic", "claude-sonnet-5-5");
        let mut t = Tally::new("anthropic");
        // A first step: 10k tokens written to the cache, 2k new, 300 out.
        t.add(&Usage { input: 2_000, cache_write: 10_000, cache_read: 0, output: 300, cost: None }, price);
        // A later step mostly read from the cache.
        t.add(&Usage { input: 1_500, cache_write: 2_000, cache_read: 10_000, output: 200, cost: None }, price);
        let usd = t.usd.unwrap();
        // 3.5k input * $2 + 12k writes * $2.50 + 10k reads * $0.10 + 500 out * $10, per million.
        assert!((usd - (0.007 + 0.03 + 0.001 + 0.005)).abs() < 1e-9, "{usd}");
        assert_eq!((t.input, t.cached, t.output, t.requests), (15_500, 10_000, 500, 2));
    }

    #[test]
    fn unknown_and_reported_prices() {
        assert!(price("deepseek", "deepseek-flash").is_none());
        assert!(price("openrouter", "anthropic/claude-haiku-5-5").is_some());
        let mut t = Tally::new("deepseek");
        t.add(&Usage { input: 1000, output: 10, ..Default::default() }, None);
        assert!(t.usd.is_none() && t.input == 1000);
        let mut o = Tally::new("openrouter");
        o.add(&Usage { input: 1000, output: 10, cost: Some(0.0042), ..Default::default() }, None);
        assert_eq!(o.usd, Some(0.0042));
        assert_eq!(billing("ollama"), Billing::Local);
    }
}
