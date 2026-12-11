//! Baked dense u16 static game definitions for `cotd`.

pub fn invariant_smoke() -> bool {
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn smoke() { assert!(invariant_smoke()); }
}
