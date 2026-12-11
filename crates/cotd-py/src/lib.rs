//! Zero-JSON C-ABI bindings writing into pinned host buffers for `cotd`.

pub fn invariant_smoke() -> bool {
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn smoke() { assert!(invariant_smoke()); }
}
