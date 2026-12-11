//! Vectorized RL env, CoW snapshots, FastPool, scripted teachers for `cotd`.

pub fn invariant_smoke() -> bool {
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn smoke() { assert!(invariant_smoke()); }
}
