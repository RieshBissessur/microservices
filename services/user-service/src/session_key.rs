use rand::seq::SliceRandom;

const CHARSET: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789";

/// Generate a random 32-character alphanumeric session key (same shape as legacy).
pub fn generate_session_key() -> String {
    let mut rng = rand::thread_rng();
    (0..32)
        .filter_map(|_| CHARSET.choose(&mut rng).copied().map(char::from))
        .collect()
}

#[cfg(test)]
mod tests;
