use base32::Alphabet::Crockford;
use blake3::Hasher;

/// Computes a base32-encoded hash of the input data.
///
/// This function accepts any type that can be converted to a byte slice (`AsRef<[u8]>`).
/// The hash is computed using BLAKE3 and encoded using the Crockford base32 alphabet.
///
/// # Arguments
/// * `data` - The input data to hash
///
/// # Returns
/// A string containing the base32-encoded hash value
pub fn compute_hash<T: AsRef<[u8]>>(data: T) -> String {
    compute(data.as_ref())
}

fn compute(data: &[u8]) -> String {
    let mut hasher = Hasher::new();
    let hash = hasher.update(data);
    let data = hash.finalize();
    let data = data.as_bytes();

    base32::encode(Crockford, &data[..6])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_compute_empty_string() {
        let result = compute(b"");
        assert!(!result.is_empty());
        assert_eq!(result.len(), 10);
    }

    #[test]
    fn test_compute_simple_string() {
        let result = compute(b"hello world");
        assert!(!result.is_empty());
        assert_eq!(result.len(), 10);
    }

    #[test]
    fn test_compute_same_input_same_hash() {
        let result1 = compute(b"test data");
        let result2 = compute(b"test data");
        assert_eq!(result1, result2);
    }

    #[test]
    fn test_compute_different_input_different_hash() {
        let result1 = compute(b"test data 1");
        let result2 = compute(b"test data 2");
        assert_ne!(result1, result2);
    }

    #[test]
    fn test_compute_binary_data() {
        let data = vec![0u8, 1u8, 2u8, 3u8];
        let result = compute(&data);
        assert!(!result.is_empty());
        assert_eq!(result.len(), 10);
    }
}
