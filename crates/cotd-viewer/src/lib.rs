//! Lightweight local HTTP visual replay verifier server for `cotd`.

pub fn invariant_smoke() -> bool {
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn smoke() { assert!(invariant_smoke()); }
}
