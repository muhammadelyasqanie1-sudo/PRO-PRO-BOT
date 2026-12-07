//! Authenticated encryption for customer-owned Telegram bot tokens.
use ring::aead::{Aad, LessSafeKey, Nonce, UnboundKey, AES_256_GCM};
use ring::rand::{SecureRandom, SystemRandom};

fn key_from_hex(key_hex: &str) -> Result<[u8; 32], String> {
    let decoded = hex::decode(key_hex.trim())
        .map_err(|_| "BOT_TOKEN_ENCRYPTION_KEY must be 64 hexadecimal characters.".to_string())?;
    decoded
        .try_into()
        .map_err(|_| "BOT_TOKEN_ENCRYPTION_KEY must decode to exactly 32 bytes.".to_string())
}

/// Encrypt a token using AES-256-GCM. The hex envelope is nonce || ciphertext+tag.
pub fn encrypt_bot_token(key_hex: &str, token: &str) -> Result<String, String> {
    if token.is_empty() || token.len() > 256 {
        return Err("Invalid bot token length.".into());
    }
    let key_bytes = key_from_hex(key_hex)?;
    let unbound =
        UnboundKey::new(&AES_256_GCM, &key_bytes).map_err(|_| "Invalid encryption key.".to_string())?;
    let key = LessSafeKey::new(unbound);
    let rng = SystemRandom::new();
    let mut nonce_bytes = [0u8; 12];
    rng.fill(&mut nonce_bytes)
        .map_err(|_| "Unable to generate encryption nonce.".to_string())?;
    let nonce = Nonce::assume_unique_for_key(nonce_bytes);
    let mut in_out = token.as_bytes().to_vec();
    key.seal_in_place_append_tag(nonce, Aad::empty(), &mut in_out)
        .map_err(|_| "Unable to encrypt bot token.".to_string())?;
    let mut envelope = nonce_bytes.to_vec();
    envelope.extend_from_slice(&in_out);
    Ok(hex::encode(envelope))
}

/// Decrypt only inside backend code; never return plaintext to API responses or logs.
pub fn decrypt_bot_token(key_hex: &str, envelope_hex: &str) -> Result<String, String> {
    let key_bytes = key_from_hex(key_hex)?;
    let mut envelope = hex::decode(envelope_hex)
        .map_err(|_| "Invalid encrypted token envelope.".to_string())?;
    if envelope.len() < 12 + 16 {
        return Err("Invalid encrypted token envelope.".into());
    }
    let mut nonce_bytes = [0u8; 12];
    nonce_bytes.copy_from_slice(&envelope[..12]);
    let unbound =
        UnboundKey::new(&AES_256_GCM, &key_bytes).map_err(|_| "Invalid encryption key.".to_string())?;
    let key = LessSafeKey::new(unbound);
    let plaintext = key
        .open_in_place(
            Nonce::assume_unique_for_key(nonce_bytes),
            Aad::empty(),
            &mut envelope[12..],
        )
        .map_err(|_| "Token decryption failed; check BOT_TOKEN_ENCRYPTION_KEY.".to_string())?;
    String::from_utf8(plaintext.to_vec())
        .map_err(|_| "Decrypted token is not valid UTF-8.".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    const KEY: &str = "00112233445566778899aabbccddeeff00112233445566778899aabbccddeeff";

    #[test]
    fn token_round_trip_and_random_nonce() {
        let one = encrypt_bot_token(KEY, "123456:secret-token").unwrap();
        let two = encrypt_bot_token(KEY, "123456:secret-token").unwrap();
        assert_ne!(one, two);
        assert_eq!(
            decrypt_bot_token(KEY, &one).unwrap(),
            "123456:secret-token"
        );
    }

    #[test]
    fn rejects_wrong_key_and_tampering() {
        let encrypted = encrypt_bot_token(KEY, "123456:secret-token").unwrap();
        let wrong = "ffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffff";
        assert!(decrypt_bot_token(wrong, &encrypted).is_err());

        let mut bytes = hex::decode(encrypted).unwrap();
        let last = bytes.len() - 1;
        bytes[last] ^= 1;
        assert!(decrypt_bot_token(KEY, &hex::encode(bytes)).is_err());
    }

    #[test]
    fn rejects_invalid_key_and_token() {
        assert!(encrypt_bot_token("1234", "token").is_err());
        assert!(encrypt_bot_token(KEY, "").is_err());
    }
}
